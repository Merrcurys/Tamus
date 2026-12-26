//! Model tree actions shared between the main and context menus.
use super::*;
use tamus::organize::ModelEntry;

pub(super) enum Form {
    Folder { parent: Id, name: String },
    Rename { key: Id, name: String },
    Move { key: Id, parent: Id },
    Remove { key: Id },
}
pub(super) enum Command {
    Form(Form),
    Add(Id),
    Shift(Id, Id, usize),
    Attributes(Id),
    Properties(Id),
}

pub(super) fn folder_picker(ui: &mut Ui, project: &Project, parent: &mut Id, omit: Option<Id>) {
    let mut list = vec![(-1, "Корень проекта".to_string())];
    let mut skip = usize::MAX;
    for e in project.model_tree() {
        if e.depth > skip {
            continue;
        }
        skip = usize::MAX;
        if Some(e.key) == omit {
            skip = e.depth;
            continue;
        }
        if e.qualifier.is_none() {
            list.push((
                e.key,
                format!("{}{}", "  ".repeat(1 + e.depth.min(14)), e.name),
            ));
        }
    }
    if list.len() > 1 || omit.is_some() {
        ui.label(subtle("Папка"));
        catalog::combo(ui, "model-parent", parent, &list, ui.available_width());
    }
}

pub(super) fn item_menu(
    ui: &mut Ui,
    p: &Project,
    e: &ModelEntry,
    tree: &[ModelEntry],
    command: &mut Option<Command>,
) {
    let key = e.key;
    let mut run = |ui: &mut Ui, label: &str, c: Command| {
        if ui.button(label).clicked() {
            *command = Some(c);
            ui.close();
        }
    };
    if e.qualifier.is_some() {
        run(ui, "Свойства модели", Command::Properties(key));
        run(ui, "Таблица блоков", Command::Attributes(key));
    } else {
        run(ui, "Добавить модель…", Command::Add(key));
        run(
            ui,
            "Новая папка…",
            Command::Form(Form::Folder {
                parent: key,
                name: String::new(),
            }),
        );
    }
    ui.separator();
    run(
        ui,
        "Переименовать…",
        Command::Form(Form::Rename {
            key,
            name: e.name.clone(),
        }),
    );
    run(
        ui,
        "Переместить…",
        Command::Form(Form::Move {
            key,
            parent: e.parent,
        }),
    );
    let siblings = tree
        .iter()
        .filter(|n| n.parent == e.parent)
        .map(|n| n.key)
        .collect::<Vec<_>>();
    if let Some(i) = siblings.iter().position(|k| *k == key) {
        if i > 0 {
            run(ui, "Выше", Command::Shift(key, e.parent, i - 1));
        }
        if i + 1 < siblings.len() {
            run(ui, "Ниже", Command::Shift(key, e.parent, i + 1));
        }
    }
    ui.separator();
    let check = p.check_model_removal(key);
    if ui
        .add_enabled(
            check.is_ok(),
            egui::Button::new(if e.qualifier.is_none() {
                "Удалить папку…"
            } else {
                "Удалить модель…"
            }),
        )
        .on_disabled_hover_text(check.err().map_or_else(String::new, |e| e.to_string()))
        .clicked()
    {
        *command = Some(Command::Form(Form::Remove { key }));
        ui.close();
    }
}

impl Editor {
    pub(super) fn open_model_table(&mut self, root: Id, item: Id) {
        let Some(q) = self.project().model(root).map(|m| m.qualifier) else {
            return;
        };
        self.switch(View::Catalog);
        self.select_data_source(q);
        self.catalog.item = item;
        self.catalog.reveal_item = item >= 0;
    }
    pub(super) fn tree_command(&mut self, c: Command) {
        match c {
            Command::Form(f) => self.dialog = Some(Dialog::Organize(f)),
            Command::Add(parent) => {
                self.dialog = Some(Dialog::Model {
                    create: false,
                    name: String::new(),
                    notation: Notation::Idef0,
                    parent,
                })
            }
            Command::Shift(key, parent, index) => {
                self.edit("Порядок моделей", |p| {
                    p.move_model_entry(key, parent, index)
                });
            }
            Command::Attributes(root) => self.open_model_table(root, -1),
            Command::Properties(root) => {
                self.go(root, None);
                self.open_properties();
            }
        }
    }
    pub(super) fn organize_dialog(&mut self, ui: &mut Ui, f: &mut Form) -> bool {
        let mut enter = false;
        let mut valid = true;
        let action = match f {
            Form::Folder { .. } | Form::Rename { .. } => {
                let create = matches!(f, Form::Folder { .. });
                ui.heading(if create {
                    "Новая папка моделей"
                } else {
                    "Переименовать"
                });
                if let Form::Folder { parent, .. } = f {
                    folder_picker(ui, self.project(), parent, None);
                }
                let (name, key) = match f {
                    Form::Folder { name, .. } => (name, -1),
                    Form::Rename { key, name } => (name, *key),
                    _ => unreachable!(),
                };
                ui.label(subtle("Название"));
                let field = ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
                if !field.has_focus() && !ui.ctx().wants_keyboard_input() {
                    field.request_focus();
                }
                enter = ui.input(|i| i.key_pressed(Key::Enter));
                valid = !name.trim().is_empty();
                if self
                    .project()
                    .model_tree()
                    .iter()
                    .any(|e| e.key != key && e.name == name.trim())
                {
                    valid = false;
                    ui.colored_label(palette().danger, "Это название уже есть в дереве");
                }
                if create {
                    "Создать"
                } else {
                    "Сохранить"
                }
            }
            Form::Move { key, parent } => {
                ui.heading("Переместить");
                if let Some(e) = self.project().model_tree().iter().find(|e| e.key == *key) {
                    ui.label(&e.name);
                }
                folder_picker(ui, self.project(), parent, Some(*key));
                ui.label(subtle("Объект займёт последнее место в выбранной папке."));
                "Переместить"
            }
            Form::Remove { key } => {
                let Some(e) = self
                    .project()
                    .model_tree()
                    .into_iter()
                    .find(|e| e.key == *key)
                else {
                    return false;
                };
                ui.heading(if e.qualifier.is_some() {
                    "Удалить модель?"
                } else {
                    "Удалить папку?"
                });
                ui.label(format!(
                    "«{}» исчезнет из проекта. Действие можно отменить.",
                    e.name
                ));
                if self.project().page(*key).is_some_and(Page::has_content) {
                    ui.colored_label(
                        palette().danger,
                        "Стрелки и надписи контекстной диаграммы тоже будут удалены.",
                    );
                }
                "Удалить"
            }
        };
        let mut keep = true;
        ui.horizontal(|ui| {
            let confirm = if matches!(f, Form::Remove { .. }) {
                ui.button(RichText::new(action).color(palette().danger))
                    .clicked()
            } else {
                ui.add_enabled_ui(valid, |ui| primary(ui, action).clicked())
                    .inner
            };
            if valid && (enter || confirm) {
                match f {
                    Form::Folder { parent, name } => {
                        if let Some(id) = self.edit("Папка моделей", |p| {
                            p.add_model_folder(*parent, name)
                        }) {
                            self.reveal_folder(id);
                        }
                    }
                    Form::Rename { key, name } => {
                        self.edit("Название в дереве", |p| {
                            p.rename_model_entry(*key, name)
                        });
                    }
                    Form::Move { key, parent } => {
                        if self
                            .edit("Перемещение в папку", |p| {
                                p.move_model_entry(*key, *parent, usize::MAX)
                            })
                            .is_some()
                        {
                            self.reveal_folder(*key);
                        }
                    }
                    Form::Remove { key } => {
                        let was = self.doc.page_id();
                        if self
                            .edit("Удаление из дерева", |p| {
                                p.delete_model_entry(*key)
                            })
                            .is_some()
                        {
                            if self.doc.page().is_none() {
                                if self.project().model_tree().is_empty() {
                                    self.switch(View::Catalog);
                                }
                            } else if was != self.doc.page_id() {
                                self.canvas.fit();
                                self.reveal(self.doc.page_id());
                            }
                            self.sync_catalog();
                        }
                    }
                }
                keep = false;
            }
            if ui.button("Отмена").clicked() {
                keep = false;
            }
        });
        keep
    }
    pub(super) fn reveal_folder(&mut self, key: Id) {
        let tree = self.project().model_tree();
        let mut parent = key;
        for _ in 0..tree.len() {
            let Some(entry) = tree.iter().find(|e| e.key == parent) else {
                break;
            };
            parent = entry.parent;
            if parent < 0 {
                break;
            }
            self.folded.remove(&parent);
        }
    }
}
