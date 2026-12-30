//! Select branches and their destination, then present the complete move
//! as one reversible edit. Until the last step only a draft is changed.
use super::*;
use std::collections::BTreeSet;
use tamus::{
    Database,
    catalog::{FieldAction, ItemMove, MovePolicy},
};

const NEW: Id = -1;
const EDIT: &str = "Перенос между классификаторами";
struct Entry {
    id: Id,
    label: String,
    query: String,
    depth: usize,
}
impl Entry {
    fn new(id: Id, label: String, depth: usize) -> Self {
        let query = label.to_lowercase();
        Self {
            id,
            label,
            query,
            depth,
        }
    }
    fn matches(&self, q: &str) -> bool {
        combine::exact_id(q).map_or_else(|| self.query.contains(q), |id| self.id == id)
    }
}
fn entries(db: &Database, q: Id) -> Vec<Entry> {
    db.item_tree(q)
        .into_iter()
        .map(|(id, depth)| Entry::new(id, format!("{}  ·  #{id}", db.label(id)), depth))
        .collect()
}

#[derive(Default)]
struct Picker {
    options: Vec<Entry>,
    query: String,
    current: Id,
}
impl Picker {
    fn new(options: Vec<Entry>) -> Self {
        Self {
            current: options[0].id,
            options,
            query: String::new(),
        }
    }
    fn title(&self) -> &str {
        self.options
            .iter()
            .find(|r| r.id == self.current)
            .map_or("", |r| r.label.as_str())
    }
    fn show(&mut self, ui: &mut Ui, id: &str) -> bool {
        let previous = self.current;
        let width = ui.available_width();
        ComboBox::from_id_salt(id)
            .width(width)
            .truncate()
            .selected_text(self.title())
            .show_ui(ui, |ui| {
                ui.set_width((width - 18.).max(125.));
                let changed = self.options.len() > 8
                    && ui
                        .add(
                            TextEdit::singleline(&mut self.query)
                                .desired_width(f32::INFINITY)
                                .hint_text("Найти по названию или номеру"),
                        )
                        .changed();
                let q = self.query.trim().to_lowercase();
                let shown = self
                    .options
                    .iter()
                    .filter(|r| r.matches(&q))
                    .collect::<Vec<_>>();
                if shown.is_empty() {
                    ui.label(subtle("Нет совпадений"));
                }
                let mut list = ScrollArea::vertical()
                    .id_salt((id, "list"))
                    .max_height(155.);
                if changed {
                    list = list.vertical_scroll_offset(0.);
                }
                list.show_rows(ui, 25., shown.len(), |ui, range| {
                    for i in range {
                        let row = shown[i];
                        ui.horizontal(|ui| {
                            ui.add_space(row.depth.min(6) as f32 * 12.);
                            if crate::desktop::picker::icon_button(
                                ui,
                                egui::Button::selectable(
                                    row.id == self.current,
                                    (crate::desktop::picker::mark(), &row.label),
                                )
                                .min_size(vec2(ui.available_width(), 25.))
                                .truncate(),
                                Glyph::Folder,
                                row.id == self.current,
                            )
                            .on_hover_text(&row.label)
                            .clicked()
                            {
                                self.current = row.id;
                                self.query.clear();
                                ui.close();
                            }
                        });
                    }
                });
            });
        previous != self.current
    }
}

pub(in crate::desktop) struct Draft {
    revision: u64,
    source: String,
    items: Vec<Entry>,
    filter: String,
    selected: BTreeSet<Id>,
    target: Picker,
    parent: Picker,
    new_name: String,
    policy: MovePolicy,
    plan: Option<ItemMove>,
    confirmed: bool,
    error: String,
}
impl Draft {
    fn new(p: &Project, revision: u64, item: Id) -> Result<Self> {
        let db = &p.db;
        let q = db.element(item).context("Выберите запись")?.qualifier();
        let source = db
            .qualifier(q)
            .context("Нет классификатора")?
            .get("QUALIFIER_NAME")
            .to_owned();
        let options = p
            .catalog_tree()
            .into_iter()
            .filter(|r| r.qualifier != q && r.children == 0)
            .map(|r| Entry::new(r.qualifier, r.name, 0))
            .chain([Entry::new(NEW, "+  Новый классификатор…".into(), 0)])
            .collect();
        let mut f = Self {
            revision,
            source,
            items: entries(db, q),
            filter: String::new(),
            selected: BTreeSet::from([item]),
            target: Picker::new(options),
            parent: Picker::default(),
            new_name: String::new(),
            policy: MovePolicy::Preserve,
            plan: None,
            confirmed: false,
            error: String::new(),
        };
        f.refresh_parent(db);
        Ok(f)
    }
    fn refresh_parent(&mut self, db: &Database) {
        let mut options = vec![Entry::new(-1, "На верхний уровень".into(), 0)];
        if self.target.current != NEW {
            options.extend(entries(db, self.target.current));
        }
        self.parent = Picker::new(options);
        self.error.clear();
    }
    fn destination(&self) -> &str {
        if self.target.current == NEW {
            self.new_name.trim()
        } else {
            self.target.title()
        }
    }
    fn preview(&mut self, p: &Project) {
        self.confirmed = false;
        self.error.clear();
        let selected = self.selected.iter().copied().collect::<Vec<_>>();
        let mut project;
        let result = if self.target.current == NEW {
            project = p.clone();
            project
                .add_catalog(self.new_name.trim())
                .and_then(|q| project.plan_item_move(&selected, q, -1, self.policy))
        } else {
            p.plan_item_move(
                &selected,
                self.target.current,
                self.parent.current,
                self.policy,
            )
        };
        match result {
            Ok(plan) => self.plan = Some(plan),
            Err(error) => {
                self.plan = None;
                self.error = format!("{error:#}");
            }
        }
    }
    fn pick(&mut self, ui: &mut Ui, db: &Database, height: f32) {
        ui.columns(2, |cols| {
            cols[0].label(subtle("Куда перенести"));
            if self.target.show(&mut cols[0], "move-target") {
                self.refresh_parent(db);
            }
            if self.target.current == NEW {
                cols[1].label(subtle("Название классификатора"));
                if cols[1]
                    .add(
                        TextEdit::singleline(&mut self.new_name)
                            .desired_width(f32::INFINITY)
                            .hint_text("Например, филиалы"),
                    )
                    .changed()
                {
                    self.error.clear();
                }
            } else {
                cols[1].label(subtle("Родитель в новом месте"));
                if self.parent.show(&mut cols[1], "move-parent") {
                    self.error.clear();
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label(subtle("Поля"));
            for (policy, label) in [
                (MovePolicy::Preserve, "Сохранить данные"),
                (MovePolicy::Shared, "Только общие поля"),
            ] {
                if ui.radio_value(&mut self.policy, policy, label).changed() {
                    self.error.clear();
                }
            }
        });
        ui.label(subtle(if self.policy == MovePolicy::Preserve {
            "Недостающие столбцы с данными добавятся в целевой классификатор."
        } else {
            "Значения необщих полей удалятся только после подтверждения."
        }));
        let mut list = ScrollArea::vertical()
            .id_salt("move-records")
            .max_height(height)
            .auto_shrink([false, false]);
        ui.horizontal(|ui| {
            if ui
                .add(
                    TextEdit::singleline(&mut self.filter)
                        .desired_width((ui.available_width() - 282.).max(100.))
                        .hint_text("Название записи или #номер"),
                )
                .changed()
            {
                list = list.clone().vertical_scroll_offset(0.);
            }
            if ui.button("Отметить найденные").clicked() {
                let q = self.filter.trim().to_lowercase();
                self.selected
                    .extend(self.items.iter().filter(|r| r.matches(&q)).map(|r| r.id));
                self.error.clear();
            }
            if ui.button("Снять все").clicked() {
                self.selected.clear();
                self.error.clear();
            }
        });
        let q = self.filter.trim().to_lowercase();
        let mut level = None;
        let mut moved = 0;
        let mut shown = vec![];
        for item in &self.items {
            if level.is_some_and(|depth| item.depth <= depth) {
                level = None;
            }
            let inherited = level.is_some();
            if !inherited && self.selected.contains(&item.id) {
                level = Some(item.depth);
            }
            if level.is_some() {
                moved += 1;
            }
            if item.matches(&q) {
                shown.push((item, inherited));
            }
        }
        ui.label(subtle(format!(
            "Вместе с потомками · {moved} из {}     Фильтр не меняет выбор.",
            self.items.len()
        )));
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 3.;
            if shown.is_empty() {
                ui.set_min_height(height);
                ui.label("Нет совпадений");
                return;
            }
            list.show_rows(ui, 25., shown.len(), |ui, range| {
                for n in range {
                    let (row, inherited) = shown[n];
                    ui.push_id(row.id, |ui| {
                        ui.horizontal(|ui| {
                            ui.add_space(row.depth.min(8) as f32 * 16.);
                            let mut checked = inherited || self.selected.contains(&row.id);
                            let tick = ui.add_enabled(
                                !inherited,
                                egui::Checkbox::without_text(&mut checked),
                            );
                            let space = if inherited { 116. } else { 8. };
                            let (area, response) = ui.allocate_exact_size(
                                vec2((ui.available_width() - space).max(15.), 25.),
                                if inherited {
                                    egui::Sense::hover()
                                } else {
                                    egui::Sense::click()
                                },
                            );
                            if response.hovered() || response.has_focus() {
                                ui.painter().rect_filled(area, 4., palette().select);
                            }
                            label_at(
                                ui,
                                area.left_center() + vec2(4., 0.),
                                area.right() - 5.,
                                &row.label,
                                14.,
                                false,
                                palette().ink,
                            );
                            let click = response.on_hover_text(&row.label).clicked();
                            if inherited {
                                ui.label(subtle("С родителем"));
                            }
                            if (tick.changed() || click) && !inherited {
                                if checked != click {
                                    self.selected.insert(row.id);
                                } else {
                                    self.selected.remove(&row.id);
                                }
                                self.error.clear();
                            }
                        });
                    });
                }
            });
        });
    }
}

impl Draft {
    fn review(&mut self, ui: &mut Ui, height: f32) {
        let Some(plan) = &self.plan else { return };
        let path = format!(
            "{}  →  {}   /   {}",
            self.source,
            self.destination(),
            self.parent.title()
        );
        ui.add(egui::Label::new(bold(&path, 15.)).truncate())
            .on_hover_text(&path);
        ui.label(subtle(format!(
            "Записей · {}     Блоков · {}     Потоков · {}     Вложений · {}",
            plan.items().len(),
            plan.blocks,
            plan.streams,
            plan.files
        )));
        if plan.automatic > 0 {
            ui.label(subtle(format!(
                "Автоматических формул в целевой таблице · {}",
                plan.automatic
            )));
        }
        let mut fields = plan
            .fields()
            .iter()
            .filter(|f| {
                f.count > 0 || matches!(f.action, FieldAction::Attach | FieldAction::Map(_))
            })
            .collect::<Vec<_>>();
        fields.sort_by_key(|f| match f.action {
            FieldAction::Discard => 0,
            FieldAction::Map(_) => 1,
            FieldAction::Attach => 2,
            FieldAction::Shared => 3,
        });
        ui.separator();
        let colors = palette();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            ScrollArea::vertical()
                .id_salt("move-fields")
                .max_height(height)
                .show_rows(ui, 32., fields.len(), |ui, range| {
                    for n in range {
                        let field = fields[n];
                        let (area, response) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 32.),
                            egui::Sense::hover(),
                        );
                        let (action, color) = match field.action {
                            FieldAction::Attach => ("Добавить столбец", colors.accent),
                            FieldAction::Shared => ("Общее поле", colors.muted),
                            FieldAction::Discard => ("Удалить значения", colors.danger),
                            FieldAction::Map(_) => ("Сопоставить", colors.ocean),
                        };
                        let kind = KINDS
                            .iter()
                            .find(|r| r.0 == field.kind)
                            .map_or("Название", |r| r.1);
                        let split = area.left() + 0.44 * area.width();
                        let right = area.right() - 168.;
                        let last = area.right() - 8.;
                        if n % 2 == 0 {
                            ui.painter().rect_filled(area, 4., colors.base);
                        }
                        let label = format!("{}  ·  {}", field.name, field.count);
                        let y = area.center().y;
                        label_at(
                            ui,
                            area.left_center() + vec2(8., 0.),
                            split - 5.,
                            &label,
                            14.,
                            false,
                            colors.ink,
                        );
                        label_at(
                            ui,
                            pos2(split, y),
                            right - 3.,
                            kind,
                            13.,
                            false,
                            colors.muted,
                        );
                        label_at(ui, pos2(right, y), last, action, 13., true, color);
                        let hint = match field.action {
                            FieldAction::Attach => {
                                "Тот же атрибут появится в целевом классификаторе.".to_owned()
                            }
                            FieldAction::Map(id) => {
                                format!("Значения перейдут в совместимый столбец #{id}.")
                            }
                            FieldAction::Discard => {
                                "В целевом классификаторе нет этого атрибута.".to_owned()
                            }
                            FieldAction::Shared => {
                                "В обоих классификаторах используется один атрибут.".to_owned()
                            }
                        };
                        response.on_hover_text(format!(
                            "{}  ·  #{}  ·  {kind}\n{hint}",
                            field.name, field.id
                        ));
                    }
                });
        });
        if plan.discarded() > 0 {
            ui.colored_label(colors.danger,format!("Значений к удалению · {}. Их можно сохранить, изменив режим на предыдущем шаге.",plan.discarded()));
            ui.checkbox(
                &mut self.confirmed,
                "Удалить перечисленные значения при переносе",
            );
        } else {
            ui.label(subtle(
                "Все заполненные поля сохранятся. Перенос можно отменить одним действием.",
            ));
        }
    }
}

impl Editor {
    pub(super) fn start_relocate(&mut self, item: Id) {
        if let Some(f) = self.result(Draft::new(self.project(), self.doc.revision(), item)) {
            self.dialog = Some(Dialog::RelocateItems(Box::new(f)));
        }
    }
    fn finish_relocate(&mut self, f: &mut Draft) -> bool {
        if f.revision != self.doc.revision() {
            f.error = "Проект изменился. Откройте перенос заново.".into();
            return false;
        }
        let Some(plan) = &f.plan else {
            return false;
        };
        let result = self.doc.edit(EDIT, |p| {
            if f.target.current == NEW {
                let id = p.add_catalog(f.new_name.trim())?;
                anyhow::ensure!(id == plan.to(), "Номер нового классификатора изменился.");
            }
            plan.apply(p, f.confirmed)
        });
        match result {
            Err(error) => {
                f.error = format!("{error:#}");
                false
            }
            Ok(()) => {
                self.select_data_source(plan.to());
                self.catalog.item = plan.roots()[0];
                self.catalog.reveal_item = true;
                self.notify(format!(
                    "Перенесено записей · {}   →   {}",
                    plan.items().len(),
                    f.destination()
                ));
                true
            }
        }
    }
    pub(in crate::desktop) fn relocate_dialog(&mut self, ui: &mut Ui, f: &mut Draft) -> bool {
        let screen = ui.ctx().screen_rect();
        let width = (screen.width() - 96.).clamp(465., 699.);
        ui.set_width(width);
        let err = if f.error.is_empty() { 0. } else { 76. };
        let review = f.plan.is_some();
        if review {
            ui.heading("Проверка переноса");
            f.review(ui, (screen.height() - 300. - err).clamp(72., 332.));
        } else {
            ui.heading("Перенос записей");
            ui.add(
                egui::Label::new(subtle(format!(
                    "Из классификатора «{}» вместе с дочерними записями",
                    f.source
                )))
                .truncate(),
            );
            f.pick(
                ui,
                &self.project().db,
                (screen.height() - 350. - err).clamp(64., 288.),
            );
        }
        if !f.error.is_empty() {
            ScrollArea::vertical()
                .id_salt("move-error")
                .max_height(57.)
                .show(ui, |ui| {
                    ui.colored_label(palette().danger, &f.error);
                });
        }
        ui.separator();
        let mut keep = true;
        ui.horizontal(|ui| {
            if let Some(plan) = &f.plan {
                let ready = plan.discarded() == 0 || f.confirmed;
                if ui
                    .add_enabled_ui(ready, |ui| primary(ui, "Перенести"))
                    .inner
                    .clicked()
                {
                    keep = !self.finish_relocate(f);
                }
                if ui.button("Назад").clicked() {
                    f.plan = None;
                    f.error.clear();
                    f.confirmed = false;
                }
            } else {
                let ready = !f.selected.is_empty() && !f.destination().is_empty();
                if ui
                    .add_enabled_ui(ready, |ui| primary(ui, "Проверить"))
                    .inner
                    .clicked()
                {
                    f.preview(self.project());
                }
            }
            if ui.button("Отмена").clicked() {
                keep = false;
            }
        });
        keep
    }
}
#[cfg(feature = "screenshot")]
impl Editor {
    pub(in crate::desktop) fn test_relocate(&mut self, step: &str) {
        self.switch(View::Catalog);
        let id = self.project().db.item_tree(self.catalog.q)[1].0;
        self.catalog.item = id;
        self.start_relocate(id);
        if let Some(Dialog::RelocateItems(f)) = &mut self.dialog
            && step != "relocate"
        {
            if step == "relocate-shared" {
                f.policy = MovePolicy::Shared;
            }
            f.preview(self.doc.project());
            assert!(f.plan.is_some(), "{}", f.error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tamus::editing::Session;
    fn setup(existing: bool) -> (Editor, Draft, Id, Id, Id) {
        let mut p = Project::demo();
        let q = p.add_catalog("Регионы").unwrap();
        if existing {
            p.add_catalog("Склады").unwrap();
        }
        let row = p.add_item(q, -1, "Урал").unwrap();
        let child = p.add_item(q, row, "Порт").unwrap();
        let code = p.add_column(q, "Индекс", "Text", -1).unwrap();
        p.db.set_cell(row, code, "0123").unwrap();
        let mut editor = Editor::new(Preferences::default());
        editor.doc = Session::new(p, true);
        editor.switch(View::Catalog);
        editor.select_data_source(q);
        editor.catalog.item = row;
        editor.start_relocate(row);
        let Some(Dialog::RelocateItems(draft)) = editor.dialog.take() else {
            panic!("Не найдено окно переноса")
        };
        (editor, *draft, row, child, code)
    }
    #[test]
    fn creating_the_destination_and_moving_a_branch_is_one_reversible_edit() {
        let (mut editor, mut draft, a, child, code) = setup(false);
        let old = editor.catalog.q;
        let before = editor.project().rsf().unwrap();
        assert_eq!(draft.target.current, NEW);
        draft.new_name = "Регионы".into();
        draft.preview(editor.project());
        assert!(draft.plan.is_none() && !draft.error.is_empty());
        draft.new_name = "Архив".into();
        draft.preview(editor.project());
        let target = draft.plan.as_ref().unwrap().to();
        assert_eq!(editor.project().rsf().unwrap(), before);
        assert!(editor.finish_relocate(&mut draft));
        let done = editor.project().rsf().unwrap();
        assert_eq!(editor.catalog.q, target);
        assert_eq!(editor.catalog.item, a);
        assert_eq!(editor.project().db.parent(child), a);
        assert_eq!(editor.project().db.cell(a, code), "0123");
        editor.history(false);
        assert_eq!(editor.project().rsf().unwrap(), before);
        assert!(editor.doc.can_undo().is_none());
        assert_eq!((editor.catalog.q, editor.catalog.item), (old, a));
        assert!(editor.catalog.reveal_item);
        editor.history(true);
        assert_eq!(editor.project().rsf().unwrap(), done);
        assert_eq!((editor.catalog.q, editor.catalog.item), (target, a));
    }

    #[test]
    fn shared_fields_require_confirmation_again_after_going_back() {
        let (mut editor, mut draft, a, _, code) = setup(true);
        draft.policy = MovePolicy::Shared;
        draft.preview(editor.project());
        assert!(!editor.finish_relocate(&mut draft));
        assert_eq!(editor.project().db.cell(a, code), "0123");
        assert!(!editor.doc.dirty());
        draft.confirmed = true;
        draft.preview(editor.project());
        assert!(!draft.confirmed);
        draft.confirmed = true;
        assert!(editor.finish_relocate(&mut draft));
        assert_eq!(editor.project().db.cell(a, code), "");
        editor.history(false);
        assert_eq!(editor.project().db.cell(a, code), "0123");
    }
    #[test]
    fn revision_guard_does_not_create_an_empty_target_or_remove_newer_values() {
        let (mut editor, mut draft, a, _, code) = setup(false);
        draft.new_name = "Архив".into();
        draft.preview(editor.project());
        editor
            .doc
            .edit("Почта", |p| p.db.set_cell(a, code, "0009"))
            .unwrap();
        assert!(!editor.finish_relocate(&mut draft));
        assert!(!draft.error.is_empty());
        assert_eq!(editor.project().catalogs().len(), 1);
        assert_eq!(editor.project().db.cell(a, code), "0009");
    }
}
