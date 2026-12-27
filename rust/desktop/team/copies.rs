//! Explicit three-way export when a plugin needs a manual comparison.
//! Freeze the revision numbers in this form before asking for a path.
use super::*;

pub(super) struct Form {
    base: Revision,
    remote: Revision,
    revision: u64,
    path: String,
    pub(super) saved: bool,
}

impl Form {
    pub(super) fn new(base: &Revision, remote: &Revision, revision: u64) -> Self {
        Self {
            base: base.clone(),
            remote: remote.clone(),
            revision,
            path: String::new(),
            saved: false,
        }
    }
    fn save(&self, app: &mut Editor, ctx: &Context) -> Result<()> {
        let path = PathBuf::from(self.path.trim());
        ensure!(
            path.is_absolute()
                && path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("zip")),
            "Нужен полный путь к новому файлу .zip"
        );
        let Some(link) = &app.team.live else {
            anyhow::bail!("Проект отключён")
        };
        ensure!(
            self.base == link.base
                && self.remote == link.info.head
                && self.revision == app.doc.revision(),
            "Проект изменился. Откройте сверку заново."
        );
        let client = link.client.clone();
        let base = self.base.clone();
        let remote = self.remote.clone();
        let draft = app.project().clone();
        let project = app.file.clone();
        app.team.start(ctx, "Сохраняю три копии", true, move || {
            files::check_destination(project.as_deref(), &path)?;
            client.write_review(&base, &draft.rsf()?, &remote, &path)?;
            Ok(Reply::ReviewSaved)
        });
        Ok(())
    }
}
impl Editor {
    pub(super) fn copies_form(&mut self, ui: &mut Ui) -> bool {
        let Some(mut f) = self.team.copies.take() else {
            return true;
        };
        ui.heading("Три копии для ручной сверки");
        ui.add_space(5.);
        egui::Grid::new("review-copies")
            .spacing(vec2(16., 6.))
            .show(ui, |ui| {
                for (file, title) in [
                    ("base.rsf", format!("Исходная версия №{}", f.base.number)),
                    ("local.rsf", "Ваши правки в редакторе".to_owned()),
                    ("remote.rsf", format!("Версия сервера №{}", f.remote.number)),
                ] {
                    ui.monospace(file);
                    ui.label(title);
                    ui.end_row();
                }
            });
        ui.separator();
        let mut back = false;
        if f.saved {
            ui.label(bold("Архив сохранён", 16.).color(palette().ocean));
            ui.add(egui::Label::new(f.path.trim()).wrap());
            ui.label("Распакуйте архив в личную папку и сравните обе копии с base.rsf. В архиве есть инструкция и контрольные суммы файлов.");
            back = primary(ui, "К журналу").clicked();
        } else {
            ui.label("В ZIP попадут три полных проекта со всеми вложениями. Архив не зашифрован. Храните его в личной папке.");
            ui.label(subtle(
                "Черновик останется в редакторе. На сервер ничего не отправится.",
            ));
            ui.horizontal(|ui| {
                let native = files::native_available();
                if ui
                    .add(
                        TextEdit::singleline(&mut f.path)
                            .hint_text("Полный путь к новому архиву .zip")
                            .desired_width(ui.available_width() - if native { 90. } else { 1. }),
                    )
                    .changed()
                {
                    self.team.error = None;
                }
                if native
                    && ui.button("Обзор…").clicked()
                    && let Some(mut path) = rfd::FileDialog::new()
                        .set_title("Сохранить три копии")
                        .add_filter("ZIP", &["zip"])
                        .set_file_name(format!("Tamus-{}-{}.zip", f.base.number, f.remote.number))
                        .save_file()
                {
                    if path.extension().is_none() {
                        path.set_extension("zip");
                    }
                    f.path = path.display().to_string();
                    self.team.error = None;
                }
            });
            ui.horizontal(|ui| {
                back = ui.button("Отмена").clicked();
                if primary(ui, "Сохранить архив").clicked()
                    && let Err(e) = f.save(self, ui.ctx())
                {
                    self.team.error = Some(format!("{e:#}"));
                }
            });
        }
        if back {
            self.team.error = None;
        } else {
            self.team.copies = Some(f);
        }
        true
    }
}
