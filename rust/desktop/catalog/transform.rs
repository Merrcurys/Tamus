//! Convert a snapshot in the background. The project is replaced by the
//! exact result shown in the preview, only if the revision still matches.
use super::*;
use egui::{Label, Sense};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use tamus::catalog::{
    CatalogTransform,
    TransformMode::{self, *},
};

struct Prepared {
    project: Project,
    summary: CatalogTransform,
}
enum Preview {
    Start,
    Waiting(Receiver<Result<Prepared>>),
    Ready(Box<Prepared>),
    Failed(String),
}
pub(in crate::desktop) struct Draft {
    q: Id,
    name: String,
    revision: u64,
    mode: TransformMode,
    preview: Preview,
}

fn prepare(mut project: Project, q: Id, mode: TransformMode) -> Result<Prepared> {
    let summary = project.transform_catalog(q, mode)?;
    // A wide table with many top-level entries can multiply the number
    // of field links. Verify the resulting RSF fits before enabling Apply.
    project
        .rsf()
        .context("Проект после преобразования нельзя сохранить")?;
    Ok(Prepared { project, summary })
}

impl Draft {
    fn new(doc: &Session, q: Id) -> Result<Self> {
        let row = doc
            .project()
            .catalog_tree()
            .into_iter()
            .find(|r| r.qualifier == q)
            .context("Нет классификатора")?;
        Ok(Self {
            q,
            name: row.name,
            revision: doc.revision(),
            mode: if row.children > 0 { Combine } else { Promote },
            preview: Preview::Start,
        })
    }
    fn start(&mut self, doc: &Session, ctx: &Context) -> Result<()> {
        let q = self.q;
        let mode = self.mode;
        let p = doc.project().clone();
        let ctx = ctx.clone();
        let (send, recv) = channel();
        std::thread::Builder::new()
            .name("tamus-transform".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                let _ = send.send(prepare(p, q, mode));
                ctx.request_repaint();
            })?;
        self.preview = Preview::Waiting(recv);
        Ok(())
    }
    fn update(&mut self, doc: &Session, ctx: &Context) -> Result<()> {
        ensure!(
            self.revision == doc.revision(),
            "Проект изменился. Откройте преобразование заново."
        );
        match &self.preview {
            Preview::Start => self.start(doc, ctx)?,
            Preview::Waiting(recv) => match recv.try_recv() {
                Ok(value) => self.preview = Preview::Ready(Box::new(value?)),
                Err(TryRecvError::Disconnected) => anyhow::bail!("Проверка прервана"),
                Err(TryRecvError::Empty) => {}
            },
            _ => {}
        }
        Ok(())
    }
    fn apply(&self, doc: &mut Session) -> Result<()> {
        ensure!(
            self.revision == doc.revision(),
            "Проект изменился. Откройте преобразование заново."
        );
        let Preview::Ready(next) = &self.preview else {
            anyhow::bail!("Сначала проверьте результат")
        };
        ensure!(next.summary.mode == self.mode, "Повторите проверку");
        let text = if self.mode == Combine {
            "Сборка группы в таблицу"
        } else {
            "Разделение на классификаторы"
        };
        doc.edit(text, |p| {
            *p = next.project.clone();
            Ok(())
        })
    }

    fn header(&mut self, ui: &mut Ui) {
        let title = if self.mode == Combine {
            "Собрать в одну таблицу"
        } else {
            "Разделить на классификаторы"
        };
        ui.horizontal(|ui| {
            ui.heading(title);
            ui.add(Label::new(subtle(&self.name)).truncate())
                .on_hover_text(&self.name);
        });
        if self.mode != Combine {
            let previous = self.mode;
            ui.add_enabled_ui(!matches!(self.preview, Preview::Waiting(_)), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.mode, Promote, "Поднять дочерние записи");
                    ui.selectable_value(&mut self.mode, Preserve, "Сохранить верхние записи");
                });
            });
            if previous != self.mode {
                self.preview = Preview::Start;
            }
        }
        ui.label(match self.mode{
            Promote=>"Верхние записи станут классификаторами. Дочерние записи поднимутся на один уровень.",
            Preserve=>"Для каждой верхней записи появится таблица. Сама запись со всеми значениями останется в ней.",
            Combine=>"Вложенные классификаторы станут записями. Их строки и поля войдут в общую таблицу.",
        });
    }
    fn table(ui: &mut Ui, plan: &CatalogTransform, height: f32) {
        let p = palette();
        let combine = plan.mode == Combine;
        ui.horizontal_wrapped(|ui| {
            ui.label(
                bold(format!("Классификаторов — {}", plan.branches.len()), 14.).color(p.accent),
            );
            ui.label(subtle(format!(
                "Записей — {}    ·    Полей — {}",
                plan.records, plan.fields
            )));
        });
        ui.separator();
        let w = ui.available_width();
        let x = w - 243.;
        let y = w - 117.;
        let (head, _) = ui.allocate_exact_size(vec2(w, 21.), Sense::hover());
        let title = if combine {
            "Исходный классификатор"
        } else {
            "Новый классификатор"
        };
        for (start, end, label) in [(6., x, title), (x, y, "№ таблицы"), (y, w - 4., "Записей")]
        {
            label_at(
                ui,
                head.left_center() + vec2(start, 0.),
                head.left() + end - 2.,
                label,
                13.,
                true,
                p.muted,
            );
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            ScrollArea::vertical()
                .id_salt(("transform", combine))
                .max_height(height.min(plan.branches.len().max(3) as f32 * 36.))
                .auto_shrink([false, false])
                .show_rows(ui, 34., plan.branches.len(), |ui, range| {
                    for i in range {
                        let b = &plan.branches[i];
                        let (r, response) =
                            ui.allocate_exact_size(vec2(w - 8., 34.), Sense::hover());
                        let fill = if response.hovered() {
                            p.select
                        } else if i % 2 == 0 {
                            p.base
                        } else {
                            p.paper
                        };
                        ui.painter().rect_filled(r, 4., fill);
                        let at = r.left_center();
                        label_at(
                            ui,
                            at + vec2(6. + (b.depth.min(6) as f32) * 14., 0.),
                            at.x + x - 6.,
                            &b.name,
                            14.,
                            true,
                            p.ink,
                        );
                        label_at(
                            ui,
                            at + vec2(x, 0.),
                            at.x + y - 4.,
                            &format!("#{}", b.qualifier),
                            13.,
                            false,
                            p.muted,
                        );
                        label_at(
                            ui,
                            at + vec2(y, 0.),
                            r.right() - 3.,
                            &b.records.to_string(),
                            14.,
                            false,
                            p.ink,
                        );
                        response.on_hover_text(format!("{}   ·   Узел #{}", b.name, b.node));
                    }
                });
        });
        ui.separator();
        if plan.streams != 0 {
            let text = match (plan.streams, combine) {
                (1, true) => "Одна ссылка в потоке будет указывать на запись. Статус сохранится.".into(),
                (1, false) => "Одна ссылка в потоке будет указывать на целый классификатор. Статус сохранится.".into(),
                (n, true) => format!("Ссылок в потоках на записи станет больше на {n}. Статусы сохранятся."),
                (n, false) => format!("Ссылок в потоках на целые классификаторы станет больше на {n}. Статусы сохранятся."),
            };
            ui.label(RichText::new(text).size(13.).color(p.ocean));
        } else {
            ui.label(subtle(
                "Порядок записей и связи сохранятся. Изменение можно отменить.",
            ));
        }
    }
}

impl Editor {
    pub(in crate::desktop) fn open_catalog_transform(&mut self, q: Id) {
        if let Some(d) = self.result(Draft::new(&self.doc, q)) {
            self.dialog = Some(Dialog::TransformCatalog(Box::new(d)));
        }
    }
    fn finish_catalog_transform(&mut self, d: &Draft) -> Result<()> {
        d.apply(&mut self.doc)?;
        self.tree_filter.clear();
        self.select_data_source(d.q);
        self.catalog_entries();
        self.catalog.groups.unfold(d.q);
        self.sync_catalog();
        self.notify(if d.mode == Combine {
            "Группа собрана в одну таблицу"
        } else {
            "Создана группа классификаторов"
        });
        Ok(())
    }

    pub(in crate::desktop) fn catalog_transform_dialog(
        &mut self,
        ui: &mut Ui,
        d: &mut Draft,
    ) -> bool {
        let size = ui.ctx().screen_rect().size();
        let w = (size.x - 110.).clamp(410., 774.);
        ui.set_width(w);
        ui.spacing_mut().item_spacing = vec2(7., 7.);
        d.header(ui);
        let waiting = matches!(d.preview, Preview::Waiting(_));
        if let Err(e) = d.update(&self.doc, ui.ctx()) {
            d.preview = Preview::Failed(format!("{e:#}"));
        }
        if waiting && !matches!(d.preview, Preview::Waiting(_)) {
            ui.ctx()
                .request_discard("Изменился размер окна проверки классификаторов");
        }
        let ready = matches!(d.preview, Preview::Ready(_));
        match &d.preview {
            Preview::Ready(next) => {
                Draft::table(ui, &next.summary, (size.y - 325.).clamp(72., 405.))
            }
            Preview::Failed(msg) => {
                ui.separator();
                ScrollArea::vertical()
                    .max_height((size.y - 265.).max(60.))
                    .show(ui, |ui| {
                        ui.add(Label::new(RichText::new(msg).color(palette().danger)).wrap());
                    });
            }
            _ => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Проверяем связи и сохранение проекта…");
                });
            }
        }
        ui.separator();
        let mut keep = true;
        ui.horizontal(|ui| {
            let title = if d.mode == Combine {
                "Собрать таблицу"
            } else {
                "Создать группу"
            };
            if ui
                .add_enabled_ui(ready, |ui| primary(ui, title).clicked())
                .inner
                || ready && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter))
            {
                match self.finish_catalog_transform(d) {
                    Ok(()) => keep = false,
                    Err(e) => d.preview = Preview::Failed(format!("{e:#}")),
                }
            }
            if ui.button("Отмена").clicked() {
                keep = false;
            }
        });
        keep
    }

    #[cfg(feature = "screenshot")]
    pub(in crate::desktop) fn test_catalog_transform(&mut self, preserve: bool) {
        self.switch(View::Catalog);
        self.sync_catalog();
        self.open_catalog_transform(self.catalog.q);
        if let Some(Dialog::TransformCatalog(d)) = &mut self.dialog {
            if preserve {
                d.mode = Preserve;
            }
            d.preview = match prepare(self.doc.project().clone(), d.q, d.mode) {
                Ok(result) => Preview::Ready(Box::new(result)),
                Err(e) => Preview::Failed(format!("{e:#}")),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (Editor, Id, Id) {
        let mut p = Project::demo();
        let q = p.add_catalog("Регионы").unwrap();
        let root = p.add_item(q, -1, "Урал").unwrap();
        p.add_item(q, root, "Курган").unwrap();
        p.add_item(q, -1, "Волга").unwrap();
        let mut e = Editor::new(Preferences::default());
        e.doc = Session::new(p, true);
        e.switch(View::Catalog);
        e.select_data_source(q);
        (e, q, root)
    }
    fn finish_preview(e: &Editor, d: &mut Draft) {
        d.update(&e.doc, &Context::default()).unwrap();
        let Preview::Waiting(rx) = &d.preview else {
            panic!()
        };
        let result = rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap()
            .unwrap();
        d.preview = Preview::Ready(Box::new(result));
    }
    #[test]
    fn background_preview_changes_nothing_and_a_single_undo_restores_the_original() {
        let (mut e, q, _) = setup();
        let bytes = e.project().rsf().unwrap();
        let mut d = Draft::new(&e.doc, q).unwrap();
        assert_eq!(d.mode, Promote);
        assert!(d.apply(&mut e.doc).is_err());
        finish_preview(&e, &mut d);
        assert_eq!(bytes, e.project().rsf().unwrap());
        e.finish_catalog_transform(&d).unwrap();
        let split = e.project().rsf().unwrap();
        assert!(e.project().db.is_catalog_group(q));
        assert_eq!(e.catalog.q, q);
        assert!(e.doc.undo());
        assert_eq!(bytes, e.project().rsf().unwrap());
        assert!(e.doc.redo());
        assert_eq!(split, e.project().rsf().unwrap());
        let mut d = Draft::new(&e.doc, q).unwrap();
        assert_eq!(d.mode, Combine);
        finish_preview(&e, &mut d);
        e.finish_catalog_transform(&d).unwrap();
        assert_eq!(e.project().db.items(q).len(), 3);
        assert_eq!(e.catalog.q, q);
        assert!(e.doc.undo());
        assert_eq!(split, e.project().rsf().unwrap());
    }

    #[test]
    fn preview_cannot_overwrite_a_revision_or_apply_the_other_mode() {
        let (mut e, q, _) = setup();
        let mut d = Draft::new(&e.doc, q).unwrap();
        d.mode = Preserve;
        finish_preview(&e, &mut d);
        d.mode = Promote;
        assert!(d.apply(&mut e.doc).is_err());
        d.mode = Preserve;
        e.doc
            .edit("Запись", |p| p.add_item(q, -1, "Кавказ"))
            .unwrap();
        let before = e.project().rsf().unwrap();
        assert!(d.apply(&mut e.doc).is_err());
        assert_eq!(before, e.project().rsf().unwrap());
    }

    #[test]
    fn preserving_roots_is_available_when_the_first_mode_would_hide_data() {
        let (mut e, q, id) = setup();
        e.doc
            .edit("Поле", |p| {
                let field = p.add_column(q, "Номер", "Long", -1)?;
                p.db.set_cell(id, field, "17")?;
                Ok(())
            })
            .unwrap();
        assert!(prepare(e.project().clone(), q, Promote).is_err());
        let mut d = Draft::new(&e.doc, q).unwrap();
        d.mode = Preserve;
        finish_preview(&e, &mut d);
        e.finish_catalog_transform(&d).unwrap();
        assert_eq!(e.project().db.label(id), "Урал");
        assert_ne!(e.project().db.element(id).unwrap().qualifier(), q);
    }
}
