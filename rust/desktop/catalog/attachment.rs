//! File attachments are staged until Apply. A worker reads the local file,
//! validates the resulting archive, and returns a candidate to the UI thread.
//! Cancelling drops the receiver, so a late result cannot write into a tab.
use super::*;
use crate::desktop::files::{Export, Saved, native_available};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use tamus::storage::{MAX_BYTES, read_file};

#[derive(Clone, Copy)]
struct Cell {
    id: Id,
    attr: Id,
    revision: u64,
}

pub(in crate::desktop) struct Draft {
    cell: Cell,
    original: String,
    name: String,
    path: String,
    remove: bool,
    discard: bool,
    error: String,
    focus: bool,
    busy: Option<Receiver<Result<Project>>>,
    export: Option<Export>,
}

fn read_attachment(mut p: Project, cell: Cell, path: &Path) -> Result<Project> {
    let file = std::fs::metadata(path)
        .with_context(|| format!("Не удалось открыть {}", path.display()))?;
    ensure!(file.is_file(), "Выберите обычный файл");
    ensure!(file.len() <= MAX_BYTES, "Размер файла превышает 128 МБ");
    let name = path
        .file_name()
        .and_then(|v| v.to_str())
        .context("Используйте имя в кодировке Юникод")?;
    let data = read_file(path)?;
    p.db.attach_file(cell.id, cell.attr, name, data)?;
    // The total size limit applies to the whole RSF including existing
    // attachments, not just the incoming file.
    p.rsf()
        .context("После добавления файла проект нельзя сохранить")?;
    Ok(p)
}

fn amount(n: usize) -> String {
    if n < 1024 {
        format!("{n} байт")
    } else if n < 1024 * 1024 {
        format!("{:.1} КБ", n as f64 / 1024.)
    } else {
        format!("{:.2} МБ", n as f64 / (1024. * 1024.))
    }
}

impl Draft {
    pub(super) fn new(doc: &Session, id: Id, attr: Id) -> Self {
        let name = doc.project().db.cell(id, attr);
        Self {
            cell: Cell {
                id,
                attr,
                revision: doc.revision(),
            },
            original: name.clone(),
            name,
            path: String::new(),
            remove: false,
            discard: false,
            error: String::new(),
            focus: false,
            busy: None,
            export: None,
        }
    }
    fn pending(&self) -> bool {
        self.remove || !self.path.trim().is_empty() || self.original != self.name
    }
    pub(in crate::desktop) fn guard(&mut self) -> bool {
        if self.export.take().is_some() {
            return true;
        }
        if self.busy.take().is_some() {
            return true;
        }
        self.discard = self.pending();
        self.discard
    }
    fn choose(&mut self, path: &Path) {
        if let Some(s) = path.to_str() {
            self.path = s.to_owned();
            self.remove = false;
            self.error.clear();
        } else {
            self.error = "Используйте имя файла в кодировке Юникод".into();
        }
    }
    fn check(&self, doc: &Session) -> Result<()> {
        ensure!(
            self.cell.revision == doc.revision(),
            "Проект изменился. Откройте вложение ещё раз."
        );
        Ok(())
    }
    fn accept(&mut self, doc: &mut Session) -> Result<()> {
        self.check(doc)?;
        let Cell { id, attr, .. } = self.cell;
        if self.remove {
            doc.edit("Удаление вложения", |p| {
                p.set_user_cell(id, attr, "")
            })?;
        } else if self.name != self.original {
            doc.edit("Переименование вложения", |p| {
                p.db.rename_attachment(id, attr, &self.name)
            })?;
        }
        Ok(())
    }
    fn start(&mut self, ctx: &Context, doc: &Session) -> Result<()> {
        self.check(doc)?;
        let path = PathBuf::from(self.path.trim().trim_matches('"'));
        ensure!(!path.as_os_str().is_empty(), "Укажите путь к файлу");
        let ctx = ctx.clone();
        let p = doc.project().clone();
        let cell = self.cell;
        let (send, recv) = channel();
        std::thread::Builder::new()
            .name("tamus-attachment".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                let _ = send.send(read_attachment(p, cell, &path));
                ctx.request_repaint();
            })?;
        self.busy = Some(recv);
        self.error.clear();
        Ok(())
    }
    fn poll(&mut self, doc: &mut Session) -> Result<bool> {
        let Some(recv) = self.busy.as_ref() else {
            return Ok(false);
        };
        let ready = match recv.try_recv() {
            Err(TryRecvError::Empty) => return Ok(false),
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("Обработка вложения прервана")),
            Ok(result) => result,
        };
        self.busy = None;
        self.check(doc)?;
        let candidate = ready?;
        doc.edit("Прикрепление файла", |p| {
            *p = candidate;
            Ok(())
        })?;
        Ok(true)
    }
    fn copy(
        &mut self,
        doc: &Session,
        project: Option<&Path>,
        manual: bool,
    ) -> Result<Option<PathBuf>> {
        self.check(doc)?;
        let data = doc
            .project()
            .db
            .attachment(self.cell.id, self.cell.attr)
            .context("В проекте отсутствует содержимое файла")?;
        let mut export = Export::attachment(&self.original, data, project);
        match export.pick(manual) {
            Saved::Done(path) => return Ok(Some(path)),
            Saved::Pending => self.export = Some(export),
            Saved::Cancelled => {}
        }
        Ok(None)
    }
}

impl Editor {
    pub(in crate::desktop) fn attachment_dialog(&mut self, ui: &mut Ui, d: &mut Draft) -> bool {
        if let Some(export) = &mut d.export {
            match export.show(ui) {
                Saved::Pending => return true,
                Saved::Cancelled => {}
                Saved::Done(path) => self.notify(format!("Копия сохранена · {}", path.display())),
            }
            d.export = None;
            return true;
        }
        ui.set_width((ui.ctx().screen_rect().width() - 90.).clamp(406., 540.));
        if d.discard {
            ui.heading("Закрыть без сохранения изменений?");
            let mut keep = true;
            ui.horizontal(|ui| {
                if primary(ui, "Продолжить правку").clicked() {
                    d.discard = false;
                }
                if ui.button("Закрыть без сохранения").clicked() {
                    keep = false;
                }
            });
            return keep;
        }
        if d.busy.is_some() {
            match d.poll(&mut self.doc) {
                Ok(true) => {
                    self.notify("Вложение добавлено");
                    return false;
                }
                Err(e) => d.error = format!("{e:#}"),
                Ok(false) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Чтение файла и проверка размера проекта…");
                    });
                    if ui.button("Отменить добавление").clicked() {
                        d.busy = None;
                    }
                    return true;
                }
            }
        }
        let Cell { id, attr, .. } = d.cell;
        let db = &self.doc.project().db;
        let title = db.attribute(attr).map_or("", |r| r.get("ATTRIBUTE_NAME"));
        ui.heading("Вложение");
        ui.add(egui::Label::new(subtle(format!("{}   /   {title}", db.label(id)))).truncate());
        let data = db.attachment(id, attr);
        let present = !d.original.is_empty() || data.is_some();
        let drop = ui.input(|i| i.raw.dropped_files.clone());
        if let [file] = drop.as_slice()
            && let Some(path) = &file.path
        {
            d.choose(path);
        } else if !drop.is_empty() {
            d.error = "Перенесите один файл за раз".into();
        }
        let submit = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
        let mut copy = false;
        if present {
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(bold("Файл в проекте", 14.));
                ui.label(subtle(data.map_or_else(
                    || "Нет данных".into(),
                    |bytes| amount(bytes.len()),
                )));
                if ui
                    .add_enabled(data.is_some(), egui::Button::new("Сохранить копию…"))
                    .on_hover_text("Сохранить текущий файл. Shift открывает ручной ввод пути.")
                    .clicked()
                {
                    copy = true;
                }
                if ui
                    .button(if d.remove {
                        "Вернуть"
                    } else {
                        "Убрать"
                    })
                    .clicked()
                {
                    d.remove = !d.remove;
                    d.error.clear();
                }
            });
            if d.remove {
                ui.label(
                    RichText::new("После применения вложение будет удалено из проекта.")
                        .color(palette().danger),
                );
            } else if !d.path.trim().is_empty() || data.is_none() {
                ui.add(egui::Label::new(&d.original).truncate());
            } else {
                let edit = ui.add(
                    TextEdit::singleline(&mut d.name)
                        .desired_width(f32::INFINITY)
                        .hint_text("Имя вложения"),
                );
                if edit.changed() {
                    d.error.clear();
                }
                edit.on_hover_text(
                    "Здесь можно изменить имя сохранённой копии. Исходный файл останется прежним.",
                );
            }
        }
        if !d.remove {
            ui.separator();
            ui.label(bold(
                if present {
                    "Заменить файлом с компьютера"
                } else {
                    "Добавить файл"
                },
                14.,
            ));
            ui.horizontal(|ui| {
                let native = native_available();
                let browse = if native { 91. } else { 0. };
                let path = ui.add(
                    TextEdit::singleline(&mut d.path)
                        .desired_width((ui.available_width() - browse - 51.).max(230.))
                        .hint_text("Укажите путь или перетащите файл в окно"),
                );
                if std::mem::take(&mut d.focus) {
                    path.request_focus();
                }
                if path.changed() {
                    d.error.clear();
                }
                if !d.path.is_empty()
                    && ui
                        .button("×")
                        .on_hover_text("Отменить выбор файла")
                        .clicked()
                {
                    d.path.clear();
                    d.focus = true;
                    d.error.clear();
                }
                if native
                    && ui.button("Обзор…").clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_title("Выберите вложение")
                        .pick_file()
                {
                    d.choose(&path);
                }
            });
            if !d.path.trim().is_empty() {
                let name = Path::new(d.path.trim().trim_matches('"'))
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy();
                let hint = if present {
                    format!("Файл «{}» заменит «{}» после применения.", name, d.original)
                } else {
                    format!("В проект будет добавлена копия «{name}».")
                };
                ui.add(egui::Label::new(subtle(&hint)).truncate())
                    .on_hover_text(hint);
            } else {
                ui.label(subtle(
                    "В проекте сохраняется копия файла. Путь с компьютера не записывается.",
                ));
            }
        }
        if copy {
            match d.copy(
                &self.doc,
                self.file.as_deref(),
                ui.input(|i| i.modifiers.shift),
            ) {
                Ok(Some(path)) => self.notify(format!("Копия сохранена · {}", path.display())),
                Err(e) => d.error = format!("{e:#}"),
                Ok(None) => {}
            }
        }
        if !d.error.is_empty() {
            ui.add(egui::Label::new(RichText::new(&d.error).color(palette().danger)).truncate())
                .on_hover_text(&d.error);
        }
        ui.separator();
        let mut keep = true;
        ui.horizontal(|ui| {
            let pending = d.pending();
            let clicked = ui
                .add_enabled_ui(pending, |ui| primary(ui, "Применить").clicked())
                .inner;
            if pending && (submit || clicked) {
                let result = if d.remove || d.path.trim().is_empty() {
                    d.accept(&mut self.doc).map(|()| keep = false)
                } else {
                    d.start(ui.ctx(), &self.doc)
                };
                if let Err(e) = result {
                    d.error = format!("{e:#}");
                }
            }
            if ui
                .button(if pending {
                    "Отмена"
                } else {
                    "Закрыть"
                })
                .clicked()
            {
                keep = d.guard();
            }
        });
        keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    fn demo() -> (Editor, Draft) {
        let mut p = Project::demo();
        let q = p.add_catalog("Акты").unwrap();
        let a = p.add_column(q, "Бланк", "File", -1).unwrap();
        let id = p.add_item(q, -1, "Монтаж").unwrap();
        p.db.attach_file(id, a, "До.pdf", vec![0, 255, 1]).unwrap();
        let mut e = Editor::new(Preferences::default());
        e.doc = Session::new(p, true);
        e.switch(View::Catalog);
        e.select_data_source(q);
        e.catalog.item = id;
        e.edit_cell(id, a);
        let Some(Dialog::Attachment(d)) = e.dialog.take() else {
            panic!()
        };
        (e, *d)
    }
    fn finish(d: &mut Draft, doc: &mut Session) -> Result<bool> {
        let ready = d
            .busy
            .take()
            .unwrap()
            .recv_timeout(Duration::from_secs(10))
            .unwrap();
        let (send, recv) = channel();
        send.send(ready).unwrap();
        d.busy = Some(recv);
        d.poll(doc)
    }
    #[test]
    fn reloading_and_cancelling_a_copy_are_non_destructive_and_replacement_has_one_undo() {
        let (mut e, mut d) = demo();
        let Cell { id, attr, .. } = d.cell;
        assert!(d.copy(&e.doc, None, true).unwrap().is_none());
        assert!(d.export.is_some() && d.guard() && d.export.is_none());
        assert!(!d.pending() && !e.doc.dirty());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Новый файл.bin");
        fs::write(&path, [22, 0, 254, 5]).unwrap();
        let ctx = Context::default();
        d.choose(&path);
        d.start(&ctx, &e.doc).unwrap();
        assert_eq!(e.project().db.attachment(id, attr).unwrap(), [0, 255, 1]);
        assert!(finish(&mut d, &mut e.doc).unwrap());
        assert_eq!(
            e.project().db.attachment(id, attr).unwrap(),
            [22, 0, 254, 5]
        );
        assert_eq!(e.project().db.cell(id, attr), "Новый файл.bin");
        assert_eq!(
            e.project()
                .db
                .value("attached_files", id, attr)
                .unwrap()
                .get("PATH"),
            ""
        );
        assert!(e.doc.undo() && !e.doc.dirty());
        assert_eq!(e.project().db.attachment(id, attr).unwrap(), [0, 255, 1]);
        assert!(e.doc.redo());
        assert_eq!(e.project().db.cell(id, attr), "Новый файл.bin");
    }
    #[test]
    fn invalid_paths_and_stale_or_cancelled_workers_never_overwrite_an_attachment() {
        let (mut e, mut d) = demo();
        let ctx = Context::default();
        let Cell { id, attr, .. } = d.cell;
        let dir = tempfile::tempdir().unwrap();
        d.choose(dir.path());
        d.start(&ctx, &e.doc).unwrap();
        assert!(finish(&mut d, &mut e.doc).is_err());
        assert!(!e.doc.dirty());
        let path = dir.path().join("README");
        fs::write(&path, b"data").unwrap();
        d.choose(&path);
        d.start(&ctx, &e.doc).unwrap();
        assert!(d.guard() && d.busy.is_none());
        assert!(!d.poll(&mut e.doc).unwrap());
        d.start(&ctx, &e.doc).unwrap();
        e.doc
            .edit("Переименовать", |p| {
                p.db.rename_attachment(id, attr, "Мой файл")
            })
            .unwrap();
        assert!(finish(&mut d, &mut e.doc).is_err());
        assert_eq!(e.project().db.cell(id, attr), "Мой файл");
        assert_eq!(e.project().db.attachment(id, attr).unwrap(), [0, 255, 1]);
    }
    #[test]
    fn replacement_and_removal_are_staged_even_when_a_file_is_dropped() {
        let (mut e, d) = demo();
        let Cell { id, attr, .. } = d.cell;
        let ctx = Context::default();
        theme::install(&ctx);
        e.dialog = Some(Dialog::Attachment(Box::new(d)));
        let path = PathBuf::from("заявление.txt");
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(820., 560.))),
            dropped_files: vec![egui::DroppedFile {
                path: Some(path.clone()),
                ..Default::default()
            }],
            focused: true,
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| e.frame(ctx));
        let Some(Dialog::Attachment(mut f)) = e.dialog.take() else {
            panic!()
        };
        assert_eq!(Path::new(&f.path), path);
        assert!(f.guard() && f.discard);
        assert!(!e.doc.dirty());
        f.path.clear();
        f.discard = false;
        f.name = "Подписано.pdf".into();
        f.accept(&mut e.doc).unwrap();
        assert_eq!(e.project().db.cell(id, attr), "Подписано.pdf");
        let mut f = Draft::new(&e.doc, id, attr);
        f.remove = true;
        assert!(f.guard() && f.discard);
        f.accept(&mut e.doc).unwrap();
        assert!(e.project().db.attachment(id, attr).is_none());
        assert!(e.doc.undo());
        assert_eq!(e.project().db.attachment(id, attr).unwrap(), [0, 255, 1]);
    }
}
