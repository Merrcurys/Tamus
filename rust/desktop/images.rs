//! Batch image export is independent of the project's saved/dirty state.
//! The worker gets an immutable snapshot, no shared renderer or OS file dialog.
use super::*;
use crate::desktop::picker::OptionsMenu as _;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc::{self, TryRecvError},
};
use tamus::{
    Model,
    render::batch::{Batch, Format, Size, WIDTHS},
};

struct Job {
    path: PathBuf,
    total: usize,
    completed: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
    result: mpsc::Receiver<Result<()>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
impl Job {
    fn start(batch: Batch, model: Model, path: PathBuf) -> Result<Self> {
        let completed = Arc::new(AtomicUsize::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (send, result) = mpsc::channel();
        let state = Self {
            path: path.clone(),
            total: batch.images().len(),
            completed: completed.clone(),
            cancel: cancel.clone(),
            result,
        };
        std::thread::Builder::new()
            .name("sheet-images".into())
            .spawn(move || {
                let report = batch.write(&model, &path, |i, _| {
                    completed.store(i, Ordering::Relaxed);
                    !cancel.load(Ordering::Relaxed)
                });
                let _ = send.send(report);
            })?;
        Ok(state)
    }
}
pub(super) struct Form {
    revision: u64,
    picker: sheets::Picker,
    format: Format,
    width: u32,
    ramus: bool,
    path: String,
    preview: Option<Result<egui::TextureHandle>>,
    error: String,
    job: Option<Job>,
}
impl Form {
    fn new(doc: &Session, dir: &Path) -> Result<Self> {
        let m = doc.model().context("Выберите модель")?;
        let title = files::filename(&format!("{} — листы", m.name), "zip");
        Ok(Self {
            revision: doc.revision(),
            picker: sheets::Picker::new(m, doc.page_id()),
            format: Format::Png,
            width: 1600,
            ramus: false,
            path: dir.join(title).to_string_lossy().into(),
            preview: None,
            error: String::new(),
            job: None,
        })
    }
    pub(super) fn busy(&self) -> bool {
        self.job.is_some()
    }
    fn output(&self) -> PathBuf {
        PathBuf::from(self.path.trim())
    }
    fn archive(&self) -> bool {
        self.output()
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
    }
    fn set_archive(&mut self, zip: bool) {
        if zip != self.archive() {
            if zip {
                self.path = format!("{}.zip", self.path.trim());
            } else {
                self.path = self.output().with_extension("").to_string_lossy().into();
            }
        }
    }
    fn choose(&mut self) {
        let path = self.output();
        let mut d = rfd::FileDialog::new();
        if let Some(dir) = path.parent() {
            d = d.set_directory(dir);
        }
        let result = if self.archive() {
            d.add_filter("ZIP", &["zip"])
                .set_file_name(path.file_name().unwrap_or_default().to_string_lossy())
                .set_title("Создать новый архив с листами")
                .save_file()
                .map(|mut p| {
                    if !p.extension().is_some_and(|s| s.eq_ignore_ascii_case("zip")) {
                        let mut name = p.into_os_string();
                        name.push(".zip");
                        p = name.into();
                    }
                    p
                })
        } else {
            d.set_title("Выберите, где создать новую папку с листами")
                .pick_folder()
                .map(|p| {
                    p.join(
                        path.file_name()
                            .unwrap_or_else(|| std::ffi::OsStr::new("Диаграммы")),
                    )
                })
        };
        if let Some(path) = result {
            self.path = path.to_string_lossy().into();
            self.error.clear();
        }
    }
    fn start(&mut self, doc: &Session, batch: Batch) -> Result<()> {
        ensure!(!self.busy(), "Экспорт уже запущен");
        ensure!(
            doc.revision() == self.revision,
            "Проект изменился. Откройте экспорт заново"
        );
        let path = self.output();
        ensure!(
            path.file_name().is_some(),
            "Укажите новую папку или имя ZIP"
        );
        ensure!(
            !path.try_exists()?,
            "Имя занято. Выберите новый путь для экспорта"
        );
        let job = Job::start(batch, doc.model().context("Нет модели")?.clone(), path)?;
        self.error.clear();
        self.job = Some(job);
        Ok(())
    }

    fn progress(&mut self, ui: &mut Ui, app: &mut Editor) -> bool {
        let Some(job) = self.job.as_ref() else {
            return true;
        };
        let done = job.completed.load(Ordering::Relaxed);
        match job.result.try_recv() {
            Ok(Ok(())) => {
                app.notify(format!(
                    "Сохранено изображений · {}   {}",
                    job.total,
                    job.path.display()
                ));
                return false;
            }
            Err(TryRecvError::Empty) => {
                ui.label(
                    egui::RichText::new(format!("Подготовлено {} из {}", done, job.total))
                        .color(palette().muted),
                );
                ui.add(egui::ProgressBar::new(done as f32 / job.total as f32).animate(true));
                ui.add(egui::Label::new(job.path.display().to_string()).truncate())
                    .on_hover_text(job.path.display().to_string());
                if job.cancel.load(Ordering::Relaxed) {
                    ui.label("Отмена после текущего листа…");
                } else if ui
                    .add_enabled(done < job.total, egui::Button::new("Отменить экспорт"))
                    .clicked()
                {
                    job.cancel.store(true, Ordering::Relaxed);
                }
                ui.ctx().request_repaint_after(Duration::from_millis(80));
                return true;
            }
            Err(TryRecvError::Disconnected) => self.error = "Экспорт прерван".into(),
            Ok(Err(e)) => self.error = format!("{e:#}"),
        }
        self.job = None;
        ui.ctx().request_repaint();
        true
    }
    fn size(&self) -> Result<Size> {
        if self.ramus {
            Size::ramus(self.width)
        } else {
            Size::width(self.width)
        }
    }
    fn controls(&mut self, ui: &mut Ui) {
        let previous = (self.format, self.width, self.ramus);
        ui.horizontal_wrapped(|ui| {
            ui.label("Формат");
            for f in Format::ALL {
                ui.selectable_value(&mut self.format, f, f.extension().to_uppercase());
            }
            ui.add_space(8.);
            ui.label("Ширина");
            if ui.checkbox(&mut self.ramus,"Как в Ramus").on_hover_text("Белая бумага и размеры готовых файлов из Java Ramus. Высота зависит от формата.").changed() && self.ramus && !WIDTHS.contains(&self.width) {
                self.width = *WIDTHS.iter().min_by_key(|w| w.abs_diff(self.width)).unwrap();
            }
            if self.ramus{
                egui::ComboBox::from_id_salt("ramus-image-widths")
                    .width(102.)
                    .selected_text(format!("{} пкс",self.width))
                    .choices(ui, crate::desktop::theme::Glyph::Fit, |ui| {
                        for w in WIDTHS {
                            ui.selectable_value(&mut self.width, w, format!("{w} пкс"));
                        }
                    });
            } else {
                ui.add(egui::DragValue::new(&mut self.width).range(128..=8192).suffix(" пкс"));
            }
        });
        if previous != (self.format, self.width, self.ramus) {
            self.preview = None;
            self.error.clear();
        }
        if self.format == Format::Emf {
            ui.label(subtle("Векторная графика. Буквы сохраняются контурами и выглядят одинаково без установки шрифта."));
        }
    }

    fn target(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let mut archive = self.archive();
            if ui.checkbox(&mut archive, "ZIP").changed() {
                self.set_archive(archive);
            }
            let native = files::native_available();
            let reserve = if native { 104. } else { 0. };
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.path)
                        .desired_width(ui.available_width() - reserve)
                        .hint_text("Новая папка или новый архив .zip"),
                )
                .changed()
            {
                self.error.clear();
            }
            if native && ui.button("Выбрать…").clicked() {
                self.choose();
            }
        });
    }
}
impl Editor {
    pub(super) fn open_images(&mut self) {
        let dir = self
            .file
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_owned)
            .or_else(|| {
                directories::UserDirs::new()
                    .map(|u| u.document_dir().unwrap_or(u.home_dir()).to_owned())
            })
            .unwrap_or_default();
        if let Some(f) = self.result(Form::new(&self.doc, &dir)) {
            self.canvas.stop();
            self.dialog = Some(Dialog::Images(Box::new(f)));
        }
    }
    pub(super) fn images_dialog(&mut self, ui: &mut Ui, f: &mut Form) -> bool {
        let screen = ui.ctx().screen_rect();
        let width = (screen.width() - 85.).clamp(570., 930.);
        let height = (screen.height() - 315. - if f.format == Format::Emf { 34. } else { 0. })
            .clamp(120., 470.);
        ui.set_width(if f.busy() { width.min(540.) } else { width });
        ui.heading("Листы в изображения");
        if f.busy() {
            return f.progress(ui, self);
        }
        let Some(model) = self.doc.model() else {
            return false;
        };
        f.controls(ui);
        ui.separator();
        let split = (width * 0.4).max(261.);
        let mut batch = None;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(split, height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(split);
                    if f.picker.show(ui, height).is_some() {
                        f.preview = None;
                    }
                },
            );
            let id = f.picker.sheets[f.picker.active].id;
            let plan = f
                .size()
                .and_then(|size| Batch::with_size(model, &f.picker.marked, f.format, size));
            ui.vertical(|ui| {
                let size = f.size();
                sheets::preview(ui, height - 32., &mut f.preview, || {
                    size?.scene(model, id, f.format)
                });
                match &plan {
                    Ok(p) => {
                        if let Some(file) = p.images().iter().find(|r| r.id == id) {
                            ui.add(
                                egui::Label::new(subtle(format!(
                                    "{}    ·    {} × {}",
                                    file.filename, f.width, file.height
                                )))
                                .truncate(),
                            );
                        } else {
                            ui.label(subtle("Этот лист не отмечен"));
                        }
                    }
                    Err(e) => {
                        ui.colored_label(palette().amber, e.to_string());
                    }
                }
            });
            batch = plan.ok();
        });
        ui.separator();
        f.target(ui);
        if !f.error.is_empty() {
            ui.add(egui::Label::new(RichText::new(&f.error).color(palette().danger)).truncate())
                .on_hover_text(&f.error);
        } else {
            ui.label(subtle(if f.archive() {
                "Новый архив ZIP. Существующие файлы останутся на месте."
            } else {
                "Укажите имя новой папки. Порядок листов соответствует дереву."
            }));
        }
        let mut keep = true;
        ui.horizontal(|ui| {
            if ui.button("Закрыть").clicked() {
                keep = false;
            }
            ui.label(format!(
                "Выбрано {} из {}",
                f.picker.marked.len(),
                f.picker.sheets.len()
            ));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled_ui(batch.is_some() && !f.path.trim().is_empty(), |ui| {
                        primary(ui, "Экспортировать")
                    })
                    .inner
                    .clicked()
                    && let Some(plan) = batch
                    && let Err(e) = f.start(&self.doc, plan)
                {
                    f.error = format!("{e:#}");
                }
            });
        });
        keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn background_image_export_does_not_save_or_replace_the_document() {
        let root = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        app.open_images();
        let Some(Dialog::Images(mut form)) = app.dialog.take() else {
            panic!("Нет окна экспорта");
        };
        form.path = root.path().join("Модель 2.4").to_string_lossy().into();
        form.set_archive(true);
        assert!(form.archive() && form.path.ends_with("Модель 2.4.zip"));
        form.set_archive(false);
        assert!(form.path.ends_with("Модель 2.4"));
        let model = app.doc.model().unwrap();
        let batch = Batch::new(model, &form.picker.marked, Format::Svg, 1151).unwrap();
        let before = app.doc.revision();
        form.start(&app.doc, batch.clone()).unwrap();
        assert!(form.busy() && form.start(&app.doc, batch.clone()).is_err());
        let job = form.job.take().unwrap();
        job.result
            .recv_timeout(Duration::from_secs(30))
            .unwrap()
            .unwrap();
        assert_eq!(job.path.read_dir().unwrap().count(), 2);
        assert!(form.start(&app.doc, batch.clone()).is_err());
        assert_eq!(before, app.doc.revision());
        assert!(!app.doc.dirty() && !app.doc.undo());
        form.set_archive(true);
        app.doc
            .edit("Название", |p| {
                p.models[0].name = "Смена".to_string();
                Ok(())
            })
            .unwrap();
        assert!(form.start(&app.doc, batch).is_err());
        assert!(!form.output().exists() && app.doc.dirty());
    }
}
