use super::*;
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Member,
    Group,
    Reissue,
}
#[derive(Clone, PartialEq, Eq)]
struct Fields {
    name: String,
    role: Role,
    whole: bool,
    groups: BTreeSet<u64>,
    models: BTreeSet<Id>,
    catalogs: BTreeSet<Id>,
    output: String,
}
impl Default for Fields {
    fn default() -> Self {
        Self {
            name: String::new(),
            role: Role::Viewer,
            whole: false,
            groups: BTreeSet::new(),
            models: BTreeSet::new(),
            catalogs: BTreeSet::new(),
            output: String::new(),
        }
    }
}
pub(super) struct Draft {
    kind: Kind,
    id: Option<u64>,
    base: Fields,
    form: Fields,
    filter: String,
}

fn tagged<T: Ord + Copy>(ui: &mut Ui, chosen: &mut BTreeSet<T>, id: T, label: String) {
    let mut on = chosen.contains(&id);
    if ui.checkbox(&mut on, label).changed() {
        if on {
            chosen.insert(id);
        } else {
            chosen.remove(&id);
        }
    }
}
fn list<T: std::fmt::Display>(ids: &BTreeSet<T>) -> String {
    if ids.is_empty() {
        return "нет".into();
    }
    ids.iter()
        .map(|n| format!("№{n}"))
        .collect::<Vec<_>>()
        .join(", ")
}

impl Draft {
    pub(super) fn group(group: Option<&Group>) -> Self {
        let form = group
            .map(|g| Fields {
                name: g.name.clone(),
                models: g.models.iter().map(|m| m.root).collect(),
                catalogs: g.catalogs.iter().copied().collect(),
                ..Default::default()
            })
            .unwrap_or_default();
        Self {
            kind: Kind::Group,
            id: group.map(|g| g.id),
            base: form.clone(),
            form,
            filter: String::new(),
        }
    }
    pub(super) fn member(member: Option<&Member>) -> Self {
        let form = member
            .map(|m| Fields {
                name: m.name.clone(),
                role: m.role,
                whole: m.groups.is_empty() && m.role == Role::Editor,
                groups: m.groups.iter().copied().collect(),
                ..Default::default()
            })
            .unwrap_or_default();
        Self {
            kind: Kind::Member,
            id: member.map(|m| m.id),
            base: form.clone(),
            form,
            filter: String::new(),
        }
    }
    // Never resurrect or overwrite an inactive identity. Missing groups must
    // not silently promote a former group editor to whole-project editor.
    pub(super) fn by_example(member: &Member) -> Self {
        let mut form = Self::member(Some(member));
        form.id = None;
        form.form.whole = false;
        if form.form.groups.is_empty() {
            form.form.role = Role::Viewer;
        }
        form.base = form.form.clone();
        form
    }
    pub(super) fn dirty(&self) -> bool {
        self.form != self.base
    }

    fn files(&mut self, ui: &mut Ui) {
        ui.label(bold("Новый файл ключа", 14.));
        ui.horizontal(|ui| {
            let native = files::native_available();
            ui.add(
                TextEdit::singleline(&mut self.form.output)
                    .desired_width(ui.available_width() - if native { 90. } else { 1. })
                    .hint_text("Полный путь к новому файлу .tamus-key"),
            );
            if native
                && ui.button("Обзор…").clicked()
                && let Some(mut p) = rfd::FileDialog::new()
                    .set_title("Сохранить личный ключ вне каталога сервера")
                    .add_filter("Ключ участника", &["tamus-key"])
                    .set_file_name("member.tamus-key")
                    .save_file()
            {
                if p.extension().is_none() {
                    p.set_extension("tamus-key");
                }
                self.form.output = p.display().to_string();
            }
        });
        ui.label(subtle(
            "Выберите личную папку вне общего проекта. Существующий файл не заменяется.",
        ));
    }

    fn permissions(&mut self, ui: &mut Ui, snap: &Administration) {
        let f = &mut self.form;
        ui.horizontal(|ui| {
            ui.label("Роль");
            for role in [Role::Viewer, Role::Editor] {
                ui.radio_value(&mut f.role, role, role.label());
            }
        });
        if f.role == Role::Viewer {
            ui.label(subtle(
                "Можно читать весь проект и журнал. Публикация изменений запрещена.",
            ));
        } else {
            ui.label(subtle("Чтение всего проекта. Разрешить изменение"));
            ui.horizontal_wrapped(|ui| {
                ui.radio_value(&mut f.whole, false, "Только в группах");
                ui.radio_value(&mut f.whole, true, "Весь проект");
            });
        }
        if f.role == Role::Editor && f.whole {
            ui.label("Редактор получит доступ к изменению всех моделей и общих данных.");
        } else if snap.groups.is_empty() {
            if f.role == Role::Editor {
                ui.label("Сначала создайте группу или выберите «Весь проект».");
            }
        } else {
            if f.role == Role::Viewer {
                ui.label(subtle(
                    "Группы участника. Права на запись появятся только после изменения роли.",
                ));
            }
            self.selection(ui, snap)
        }
    }

    fn selection(&mut self, ui: &mut Ui, snap: &Administration) {
        let f = &mut self.form;
        let group = self.kind == Kind::Group;
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.filter)
                    .desired_width(234.)
                    .hint_text("Найти по названию или номеру"),
            );
            if group {
                ui.label(subtle(format!(
                    "Моделей {}  ·  Классификаторов {}",
                    f.models.len(),
                    f.catalogs.len()
                )));
            } else {
                ui.label(subtle(format!("Отмечено групп  ·  {}", f.groups.len())));
            }
        });
        let filter = self.filter.trim().to_lowercase();
        let height = (ui.ctx().screen_rect().height()
            - if group {
                390.
            } else if self.id.is_some() {
                435.
            } else {
                505.
            })
        .clamp(72., 250.);
        ScrollArea::vertical()
            .id_salt(("choose-rights", group))
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let mut shown = 0usize;
                if group {
                    for (m, name) in &snap.models {
                        let text = format!("Модель  ·  {}  ·  №{}", name, m.root);
                        if text.to_lowercase().contains(&filter) {
                            tagged(ui, &mut f.models, m.root, text);
                            shown += 1;
                        }
                    }
                    for (id, name) in &snap.catalogs {
                        let text = format!("Классификатор  ·  {name}  ·  №{id}");
                        if text.to_lowercase().contains(&filter) {
                            tagged(ui, &mut f.catalogs, *id, text);
                            shown += 1;
                        }
                    }
                } else {
                    for g in &snap.groups {
                        let text = format!(
                            "№{}  ·  {}  ·  моделей {}, классификаторов {}",
                            g.id,
                            g.name,
                            g.models.len(),
                            g.catalogs.len()
                        );
                        if text.to_lowercase().contains(&filter) {
                            tagged(ui, &mut f.groups, g.id, text);
                            shown += 1;
                        }
                    }
                }
                if shown == 0 {
                    ui.label(subtle("Совпадений нет"));
                }
            });
    }
    fn count(&self, snap: &Administration) -> usize {
        self.id.map_or(0, |id| {
            snap.members
                .iter()
                .filter(|m| m.active && m.groups.contains(&id))
                .count()
        })
    }
    fn prepare(&self, snap: &Administration) -> Result<Question> {
        let f = &self.form;
        let name = f.name.trim();
        ensure!(
            !name.is_empty() && name.chars().count() <= 96,
            "Укажите имя до 96 символов"
        );
        let output = || -> Result<PathBuf> {
            let path = PathBuf::from(f.output.trim());
            ensure!(
                path.is_absolute() && path.extension().is_some_and(|s| s == "tamus-key"),
                "Укажите полный путь к новому файлу .tamus-key"
            );
            Ok(path)
        };
        let mut description = String::new();
        let (title, edit) = if self.kind == Kind::Group {
            ensure!(
                !f.models.is_empty() || !f.catalogs.is_empty(),
                "Отметьте хотя бы одну модель или классификатор"
            );
            description.push_str(&format!(
                "Модели  ·  {}\nКлассификаторы  ·  {}\nИзменения затронут участников  ·  {}",
                list(&f.models),
                list(&f.catalogs),
                self.count(snap)
            ));
            (
                format!("Сохранить группу «{name}»?"),
                AccessEdit::Group {
                    id: self.id,
                    name: name.into(),
                    models: f.models.iter().copied().collect(),
                    catalogs: f.catalogs.iter().copied().collect(),
                },
            )
        } else if self.kind == Kind::Reissue {
            description.push_str(&format!("Старый ключ сразу перестанет действовать. Роль и права сохранятся.\nНовый ключ  ·  {}",output()?.display()));
            (
                format!("Заменить ключ участника «{name}»?"),
                AccessEdit::Reissue {
                    member: self.id.context("Выберите участника")?,
                    output: output()?,
                },
            )
        } else {
            let role = f.role;
            let scope = if (role == Role::Viewer && f.groups.is_empty())
                || (role == Role::Editor && f.whole)
            {
                AccessScope::WholeProject
            } else {
                ensure!(
                    !f.groups.is_empty(),
                    "Выберите группы или явно разрешите правку всего проекта"
                );
                AccessScope::Groups(f.groups.iter().copied().collect())
            };
            description.push_str(match role {
                Role::Viewer => "Только чтение. Весь проект виден участнику.",
                Role::Editor if f.whole => "Редактирование всего проекта, включая общие данные.",
                Role::Editor => {
                    "Чтение всего проекта. Изменения разрешены только в выбранных группах."
                }
            });
            if matches!(scope, AccessScope::Groups(_)) {
                let names = snap
                    .groups
                    .iter()
                    .filter(|g| f.groups.contains(&g.id))
                    .map(|g| format!("{}  ·  №{}", g.name, g.id))
                    .collect::<Vec<_>>()
                    .join(", ");
                description.push_str(&format!("\nГруппы  ·  {names}"));
            }
            if let Some(member) = self.id {
                description.push_str(
                    "\nПрава действуют со следующего запроса. Подписи прошлых версий сохранятся.",
                );
                (
                    format!("Изменить доступ «{}» (№{member})?", self.base.name),
                    AccessEdit::Update {
                        member,
                        name: name.into(),
                        role,
                        scope,
                    },
                )
            } else {
                description.push_str(&format!("\nКлюч  ·  {}", output()?.display()));
                (
                    format!("Выдать доступ участнику «{name}»?"),
                    AccessEdit::Add {
                        name: name.into(),
                        role,
                        scope,
                        output: output()?,
                    },
                )
            }
        };
        if self.id.is_some() && self.base.name.trim() != name {
            description.push_str(&format!("\nНовое имя  ·  {name}"))
        }
        Ok(Question::Apply {
            title,
            description,
            edit,
        })
    }
    pub(super) fn ui(
        &mut self,
        ui: &mut Ui,
        snap: &Administration,
        leave: &mut bool,
    ) -> Option<Question> {
        let group = self.kind == Kind::Group;
        let mut question = None;
        if self.kind == Kind::Reissue {
            ui.heading(format!("Новый ключ  ·  {}", self.base.name));
            self.files(ui);
        } else {
            ui.horizontal(|ui| {
                ui.label(if group {
                    "Название группы"
                } else {
                    "Имя участника"
                });
                ui.add(
                    TextEdit::singleline(&mut self.form.name)
                        .desired_width(f32::INFINITY)
                        .char_limit(96),
                );
            });
            if group {
                ui.label(subtle("Группа разрешает редакторам менять диаграммы и значения в существующих записях. Читать можно весь проект."));
                self.selection(ui, snap)
            } else {
                self.permissions(ui, snap);
                if self.id.is_none() {
                    self.files(ui);
                }
            }
        }
        let check = self.prepare(snap);
        if let Err(e) = &check {
            ui.label(subtle(format!("{e}")));
        }
        ui.separator();
        let dirty = self.dirty();
        ui.horizontal_wrapped(|ui|{
            ui.add_enabled_ui(dirty&&check.is_ok(),|ui|{
                if primary(ui,"Проверить изменения…").clicked(){question=check.ok()}
            });
            if let Some(id)=self.id{
                match self.kind{
                    Kind::Group=>{
                        let can_remove=!dirty&&self.count(snap)==0;
                        if ui.add_enabled(can_remove,egui::Button::new("Удалить группу…"))
                        .on_disabled_hover_text("Сначала переназначьте активных участников и завершите правку").clicked(){
                            question=Some(Question::Apply{
                                title:format!("Удалить группу «{}»?",self.base.name),
                                description:"В группе нет активных участников. Её номер больше не будет использоваться. Для работы со списком после удаления нужен сервер Tamus с поддержкой журнала версии 5.".into(),
                                edit:AccessEdit::RemoveGroup(id)
                            });
                        }
                    }
                    Kind::Member=>{
                        if ui.add_enabled(!dirty,egui::Button::new("Заменить ключ…")).clicked(){self.kind=Kind::Reissue;}
                        if ui.add_enabled(!dirty,egui::Button::new("Отозвать…")).clicked(){
                            question=Some(Question::Apply{
                                title:format!("Отозвать доступ «{}» (№{id})?",self.base.name),
                                description:"Ключ перестанет действовать. Авторство прежних версий останется. Загруженные ранее копии проекта сохранятся у участника.".into(),
                                edit:AccessEdit::Revoke(id),
                            });
                        }
                    }
                    Kind::Reissue=>{}
                }
            }
            if ui.button("Назад").clicked(){*leave=true;}
        });
        question
    }
}

#[cfg(any(test, feature = "screenshot"))]
fn example(folder: &Path, p: &Project) -> Repository {
    let server = Repository::init_compact(folder, "Работа с заказами", &p.rsf().unwrap()).unwrap();
    let catalogs = p
        .catalogs()
        .first()
        .map(|q| q.qualifier())
        .into_iter()
        .collect::<Vec<_>>();
    let g = server
        .set_group_scope(None, "Согласование", &[p.models[0].root], &catalogs)
        .unwrap();
    server
        .set_group(None, "Обработка заявок", &[p.models[0].root])
        .unwrap();
    server
        .grant_in("Анна Соколова", Role::Editor, &[g.id])
        .unwrap();
    server.grant("Олег Громов", Role::Viewer).unwrap();
    server.grant("Ирина Иванова", Role::Editor).unwrap();
    server
}
#[cfg(feature = "screenshot")]
impl Editor {
    pub(in crate::desktop) fn test_admin(&mut self, view: &str) {
        // Use an isolated, temporary store. No persistent key or access.
        let temp = tempfile::tempdir().unwrap();
        let server = example(&temp.path().join("Заказы.tamus-server"), self.project());
        let data = Arc::new(ViewData::fetch(server).unwrap());
        let mut d = Desk {
            data: Some(data.clone()),
            ..Default::default()
        };
        match view {
            "admin-member" => d.start(Draft::member(data.snapshot.members.first())),
            "admin-group" => d.start(Draft::group(data.snapshot.groups.first())),
            "admin-key" => d.start(Draft::member(None)),
            "admin-confirm" => {
                let mut user = Draft::member(data.snapshot.members.get(1));
                user.form.role = Role::Editor;
                user.form.groups.insert(1);
                d.question = Some(user.prepare(&data.snapshot).unwrap());
                d.draft = Some(user);
            }
            _ => {}
        }
        self.dialog = Some(Dialog::Admin(Box::new(d)))
    }
}
#[cfg(test)]
#[path = "tests.rs"]
mod tests;
