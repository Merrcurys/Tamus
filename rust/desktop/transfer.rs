use super::*;
use crate::desktop::picker::OptionsMenu as _;
use tamus::transfer::{Options, Summary};

struct Source {
    project: Project,
    path: PathBuf,
    under: Option<Id>,
}

pub(super) struct Form {
    source: Option<Source>,
    id: Id,
    options: Options,
    // Compute once per choice. Confirming inserts exactly the previewed
    // project in a single undo step, without rereading the external file.
    preview: Result<(Project, Summary)>,
    revision: u64,
}

impl Form {
    fn build(
        p: &Project,
        source: Option<&Source>,
        id: Id,
        options: Options,
    ) -> Result<(Project, Summary)> {
        if let Some(src) = source {
            let mut out = p.clone();
            let stats = out.import_model(&src.project, id, src.under, options)?;
            Ok((out, stats))
        } else {
            p.copy_branch(id, options)
        }
    }

    fn new(doc: &Session, source: Option<Source>, id: Id) -> Self {
        let options = Options::default();
        let preview = Self::build(doc.project(), source.as_ref(), id, options);
        Self {
            source,
            id,
            options,
            preview,
            revision: doc.revision(),
        }
    }
}

fn describe(p: &Project, id: Id) -> String {
    p.models
        .iter()
        .find_map(|m| m.tree().into_iter().find(|n| n.id == id))
        .map_or_else(|| format!("№{id}"), |n| format!("{} · {}", n.code, n.name))
}

impl Editor {
    pub(super) fn copy_dialog(&mut self, id: Id) {
        self.dialog = Some(Dialog::Transfer(Box::new(Form::new(&self.doc, None, id))));
    }
    pub(super) fn import_dialog(&mut self, path: PathBuf, under: Option<Id>) -> bool {
        let result = Project::open(&path).and_then(|project| {
            let id = project.models.first().context("В файле нет моделей")?.root;
            Ok((
                Source {
                    project,
                    path,
                    under,
                },
                id,
            ))
        });
        let Some((source, id)) = self.result(result) else {
            return false;
        };
        self.dialog = Some(Dialog::Transfer(Box::new(Form::new(
            &self.doc,
            Some(source),
            id,
        ))));
        true
    }

    fn accept_transfer(&mut self, form: &Form, manual: bool) {
        if form.revision != self.doc.revision() {
            self.dialog = Some(Dialog::Error(
                "Проект изменился. Откройте окно переноса ещё раз.".into(),
            ));
            return;
        }
        let Ok((project, stats)) = &form.preview else {
            return;
        };
        if form.source.is_some() {
            if self
                .edit("Вставка из файла", |p| {
                    *p = project.clone();
                    Ok(())
                })
                .is_some()
            {
                self.go(stats.root, None);
                self.notify(format!(
                    "Вставлено блоков · {}   Стрелок · {}",
                    stats.blocks, stats.arrows
                ));
            }
        } else {
            let task = FileTask::Branch(form.id, form.options);
            if manual {
                self.path_dialog(task);
            } else {
                self.file_task(task);
            }
        }
    }

    pub(super) fn transfer_dialog(&mut self, ui: &mut Ui, form: &mut Form) -> bool {
        ui.set_width(448.);
        let importing = form.source.is_some();
        let before = (form.id, form.options);
        if let Some(src) = &form.source {
            ui.heading("Вставить из файла");
            ui.add(
                egui::Label::new(src.path.file_name().unwrap_or_default().to_string_lossy())
                    .truncate(),
            )
            .on_hover_text(src.path.display().to_string());
            let title = |m: &model::Model| format!("{}  ·  №{}", m.name, m.root);
            egui::ComboBox::from_id_salt("transfer-model")
                .width(ui.available_width())
                .selected_text(
                    src.project
                        .models
                        .iter()
                        .find(|m| m.root == form.id)
                        .map(title)
                        .unwrap_or_default(),
                )
                .choices(ui, crate::desktop::theme::Glyph::Tree, |ui| {
                    for m in &src.project.models {
                        ui.selectable_value(&mut form.id, m.root, title(m));
                    }
                });
            ui.label(src.under.map_or_else(
                || "Добавить как отдельную модель".to_string(),
                |id| format!("Вложить в {}", describe(self.project(), id)),
            ));
        } else {
            ui.heading("Копировать в файл");
            ui.label(describe(self.project(), form.id));
            ui.label("В отдельный проект войдут диаграммы выбранной ветки и связанные данные. Отчёты и графики останутся в исходном проекте.");
        }
        ui.separator();
        ui.checkbox(
            &mut form.options.all_catalogs,
            "Добавить все пользовательские классификаторы",
        );
        ui.checkbox(&mut form.options.omit_files, "Пропустить вложения");
        if importing {
            ui.checkbox(&mut form.options.reuse,"Объединить одноимённые классификаторы")
                .on_hover_text("Сопоставить строки по полному пути. Значения совпавших строк сохранятся из текущего проекта.");
        }
        if before != (form.id, form.options) || form.revision != self.doc.revision() {
            form.preview = Form::build(self.project(), form.source.as_ref(), form.id, form.options);
            form.revision = self.doc.revision();
        }
        ui.separator();
        match &form.preview {
            Ok((_, s)) => {
                ui.label(bold(
                    format!(
                        "Листов {}   ·   блоков {}   ·   стрелок {}",
                        s.sheets, s.blocks, s.arrows
                    ),
                    15.,
                ));
                ui.label(format!(
                    "Элементов {}   ·   формул {}   ·   файлов {}",
                    s.items, s.formulas, s.files
                ));
                if s.reused > 0 {
                    ui.label(format!(
                        "Существующие элементы сохранят свои значения · {}",
                        s.reused
                    ));
                }
                if s.pairs > 0 || s.stubs > 0 {
                    ui.label(format!(
                        "Связано стрелок {}   ·   свободных концов {}",
                        s.pairs, s.stubs
                    ));
                }
                if s.external > 0 {
                    ui.colored_label(
                        palette().danger,
                        format!("Внешние ссылки без цели будут сняты · {}", s.external),
                    );
                }
                if !importing && s.files > 0 {
                    ui.colored_label(palette().danger, "В копию попадут прикреплённые файлы.");
                }
            }
            Err(e) => {
                ui.colored_label(palette().danger, format!("{e:#}"));
            }
        }
        let mut keep = true;
        ui.horizontal(|ui| {
            if ui
                .add_enabled_ui(form.preview.is_ok(), |ui| {
                    primary(
                        ui,
                        if importing {
                            "Вставить"
                        } else {
                            "Сохранить RSF…"
                        },
                    )
                })
                .inner
                .clicked()
            {
                self.accept_transfer(form, ui.input(|i| i.modifiers.shift));
                keep = false;
            }
            if ui.button("Отмена").clicked() {
                keep = false;
            }
        });
        keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_preview_has_no_side_effects_and_accept_is_undoable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Другая модель.rsf");
        std::fs::write(&path, Project::demo().rsf().unwrap()).unwrap();
        let mut editor = Editor::new(Preferences::default());
        editor.request(Request::Demo);
        let rev = editor.doc.revision();
        assert!(editor.import_dialog(path.clone(), None));
        editor.dialog = None;
        assert_eq!(rev, editor.doc.revision());
        assert_eq!(editor.project().models.len(), 1);
        assert!(editor.import_dialog(path, None));
        let Some(Dialog::Transfer(form)) = editor.dialog.take() else {
            panic!()
        };
        let root = form.preview.as_ref().unwrap().1.root;
        editor.accept_transfer(&form, false);
        assert_eq!(editor.doc.page_id(), root);
        assert_eq!(editor.project().models.len(), 2);
        assert!(editor.doc.undo());
        assert_eq!(editor.project().models.len(), 1);
    }
}
