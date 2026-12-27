//! Assemble the column list locally. Only the completed attribute and its
//! Ramus qualifier enter the document history.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use tamus::Database;

struct Column {
    name: String,
    kind: &'static str,
    detail: String,
    terms: String,
}
pub(in crate::desktop) struct Draft {
    columns: BTreeMap<Id, Column>,
    available: Vec<Id>,
    initial: Vec<Id>,
    pub(super) selected: Vec<Id>,
    search: String,
    only_selected: bool,
    discard: bool,
    pub(super) error: String,
}

impl Draft {
    pub(super) fn new(db: &Database, q: Id) -> Self {
        let here = db
            .columns(q)
            .into_iter()
            .map(|r| r.attr())
            .collect::<BTreeSet<_>>();
        let mut sources = BTreeMap::<Id, Vec<String>>::new();
        for r in db.rows("qualifiers_attributes") {
            if r.live()
                && !r.flag("ATTRIBUTE_SYSTEM")
                && let Some(src) = db.qualifier(r.qualifier())
                && !src.flag("QUALIFIER_SYSTEM")
            {
                sources
                    .entry(r.attr())
                    .or_default()
                    .push(src.get("QUALIFIER_NAME").into());
            }
        }
        let mut columns = BTreeMap::new();
        let mut first = None;
        for r in db.table_fields() {
            let id = r.attr();
            let name = r.get("ATTRIBUTE_NAME").to_string();
            let kind = KINDS
                .iter()
                .find(|k| k.0 == db.kind(id))
                .map_or("Поле", |k| k.1);
            let mut detail = format!("{name} · {kind} · #{id}");
            if let Some(list) = sources.get(&id) {
                detail.push_str(&format!("\n{}", list.join(", ")));
            }
            if first.is_none()
                && db.kind(id) == "Text"
                && matches!(name.as_str(), "Name" | "Название")
            {
                first = Some(id);
            }
            columns.insert(
                id,
                Column {
                    terms: detail.to_lowercase(),
                    name,
                    kind,
                    detail,
                },
            );
        }
        let mut available = columns.keys().copied().collect::<Vec<_>>();
        available.sort_by_cached_key(|id| {
            (
                first != Some(*id),
                !here.contains(id),
                columns[id].name.to_lowercase(),
                *id,
            )
        });
        let initial = first.into_iter().collect::<Vec<_>>();
        Self {
            columns,
            available,
            selected: initial.clone(),
            initial,
            search: String::new(),
            only_selected: false,
            discard: false,
            error: String::new(),
        }
    }

    pub(super) fn use_default(&self) -> bool {
        self.columns.is_empty()
    }
    pub(super) fn guard(&mut self) -> bool {
        self.discard = self.selected != self.initial;
        self.discard
    }

    pub(super) fn confirm(&mut self, ui: &mut Ui) -> Option<bool> {
        if !self.discard {
            return None;
        }
        ui.heading("Закрыть без создания таблицы?");
        ui.label("Выбранные столбцы и их порядок не сохранятся.");
        let mut keep = true;
        ui.horizontal(|ui| {
            if primary(ui, "Продолжить выбор").clicked() {
                self.discard = false;
            }
            if ui.button("Закрыть без сохранения").clicked() {
                keep = false;
            }
        });
        Some(keep)
    }

    fn mark_all(&mut self, on: bool) {
        if on {
            let present = self.selected.iter().copied().collect::<BTreeSet<_>>();
            self.selected.extend(
                self.available
                    .iter()
                    .copied()
                    .filter(|id| !present.contains(id)),
            );
        } else {
            self.selected.clear();
        }
        self.error.clear();
    }
    fn sort_columns(&mut self) {
        self.selected.sort_by_cached_key(|id| {
            (
                self.initial.first() != Some(id),
                tamus::catalog::name_key(&self.columns[id].name),
            )
        });
    }
    fn list(&self) -> Vec<Id> {
        if self.only_selected {
            return self.selected.clone();
        }
        let terms = self.search.to_lowercase();
        self.available
            .iter()
            .copied()
            .filter(|id| {
                terms
                    .split_whitespace()
                    .all(|word| self.columns[id].terms.contains(word))
            })
            .collect()
    }
    fn validate(&self) -> Option<String> {
        if self.selected.is_empty() {
            return Some("Выберите хотя бы один столбец.".into());
        }
        let mut names = BTreeSet::new();
        for id in &self.selected {
            let col = &self.columns[id];
            if !names.insert(&col.name) {
                return Some(format!(
                    "Название «{}» повторяется. Оставьте один из столбцов.",
                    col.name
                ));
            }
        }
        None
    }
    pub(super) fn show(&mut self, ui: &mut Ui) -> bool {
        ui.separator();
        if self.columns.is_empty() {
            ui.label("Сначала будет создано поле «Название». Остальные столбцы можно добавить внутри таблицы.");
            return true;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(bold("Столбцы таблицы", 14.));
            ui.selectable_value(&mut self.only_selected, false, "Все");
            ui.selectable_value(
                &mut self.only_selected,
                true,
                format!("Выбранные · {}", self.selected.len()),
            );
            if self.only_selected {
                if ui
                    .small_button("По названию")
                    .on_hover_text("Упорядочить отмеченные столбцы по алфавиту")
                    .clicked()
                {
                    self.sort_columns();
                }
            } else if ui
                .small_button("Выбрать все")
                .on_hover_text("Добавить все доступные поля, в том числе скрытые фильтром")
                .clicked()
            {
                self.mark_all(true);
            }
            if ui.small_button("Снять все").clicked() {
                self.mark_all(false);
            }
        });
        if self.only_selected {
            ui.label(subtle(
                "Стрелки меняют порядок столбцов. Снимите отметку, чтобы убрать столбец.",
            ));
        } else {
            ui.add(
                TextEdit::singleline(&mut self.search)
                    .hint_text("Найти атрибут по имени, типу, классификатору или номеру")
                    .desired_width(f32::INFINITY),
            );
        }
        let visible = self.list();
        let order = self
            .selected
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, i))
            .collect::<BTreeMap<_, _>>();
        // Size against all choices, not the current filter. Searching and
        // selecting rows should not move the controls under the pointer.
        let height = 27.;
        let full = self.available.len().clamp(3, 8) as f32 * (height + ui.spacing().item_spacing.y);
        let limit = (ui.ctx().screen_rect().height() - 372.).clamp(92., full);
        let mut toggle = None;
        let mut shift = None;
        ScrollArea::vertical()
            .id_salt(("new-table", self.only_selected))
            .max_height(limit)
            .auto_shrink([false, false])
            .show_rows(ui, height, visible.len(), |ui, range| {
                if visible.is_empty() {
                    ui.label(subtle(if self.only_selected {
                        "Отметьте столбцы в списке «Все»."
                    } else {
                        "Ничего не найдено."
                    }));
                }
                for i in range {
                    let id = visible[i];
                    let col = &self.columns[&id];
                    let index = order.get(&id).copied();
                    ui.push_id(id, |ui| {
                        ui.horizontal(|ui| {
                            ui.set_height(height);
                            let mut check = index.is_some();
                            let mut clicked = ui.checkbox(&mut check, "").changed();
                            let rank = index.map_or_else(String::new, |n| (n + 1).to_string());
                            ui.add_sized(
                                [25., height],
                                egui::Label::new(bold(rank, 13.).color(palette().accent))
                                    .truncate(),
                            );
                            let width = (ui.available_width() - 208.).max(60.);
                            clicked |= ui
                                .add_sized(
                                    [width, height],
                                    egui::Button::selectable(index.is_some(), &col.name).truncate(),
                                )
                                .on_hover_text(&col.detail)
                                .clicked();
                            if clicked {
                                toggle = Some(id);
                            }
                            ui.add_sized(
                                [124., height],
                                egui::Label::new(subtle(format!("{} · #{}", col.kind, id)))
                                    .truncate(),
                            )
                            .on_hover_text(&col.detail);
                            if let Some(n) = index {
                                for (next, label, tip) in [
                                    (n.checked_sub(1), "↑", "На позицию левее"),
                                    (
                                        (n + 1 < self.selected.len()).then_some(n + 1),
                                        "↓",
                                        "На позицию правее",
                                    ),
                                ] {
                                    if ui
                                        .add_enabled(
                                            next.is_some(),
                                            egui::Button::new(label).min_size(vec2(24., 24.)),
                                        )
                                        .on_hover_text(tip)
                                        .clicked()
                                        && let Some(to) = next
                                    {
                                        shift = Some((n, to));
                                    }
                                }
                            }
                        });
                    });
                }
            });
        if let Some(id) = toggle {
            self.error.clear();
            if let Some(&n) = order.get(&id) {
                self.selected.remove(n);
            } else {
                self.selected.push(id);
            }
        }
        if let Some((from, to)) = shift {
            self.selected.swap(from, to);
        }
        let error = self.validate();
        if let Some(message) = error
            .as_deref()
            .or_else(|| (!self.error.is_empty()).then_some(self.error.as_str()))
        {
            ui.colored_label(palette().danger, message);
        } else {
            ui.label(subtle(
                "Номера задают порядок столбцов. Значения строк заполняются отдельно.",
            ));
        }
        error.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_for_shared_attributes_and_reject_duplicate_titles() {
        let mut p = Project::demo();
        let q = p.add_catalog("Каталог услуг").unwrap();
        let b = p.add_catalog("Отгрузки").unwrap();
        let rate = p.add_column(q, "Тариф", "Price", -1).unwrap();
        let amount = p.add_column(q, "Количество", "Long", -1).unwrap();
        let other = p.add_column(b, "Количество", "Double", -1).unwrap();
        let table = p.add_column(b, "Таблица", "Table", -1).unwrap();
        let mut draft = Draft::new(&p.db, q);
        assert_eq!(draft.selected.len(), 1);
        assert!(!draft.list().contains(&table));
        draft.search = "ОТГРУЗКИ кол".into();
        assert_eq!(draft.list(), [other]);
        draft.search = format!("цена #{rate}");
        assert_eq!(draft.list(), [rate]);
        draft.mark_all(false);
        assert!(draft.selected.is_empty() && draft.validate().is_some());
        draft.selected = vec![rate, amount];
        draft.mark_all(true);
        draft.mark_all(true);
        assert_eq!(draft.selected.len(), draft.available.len());
        assert_eq!(&draft.selected[..2], &[rate, amount]);
        assert!(draft.validate().unwrap().contains("Количество"));
        draft.sort_columns();
        assert_eq!(draft.selected.first(), draft.initial.first());
        assert!(
            draft.selected.iter().position(|v| *v == amount)
                < draft.selected.iter().position(|v| *v == rate)
        );
        draft.selected = vec![other, rate, amount];
        assert!(draft.validate().unwrap().contains("Количество"));
        draft.selected.remove(0);
        draft.only_selected = true;
        assert_eq!(draft.list(), [rate, amount]);
        assert!(draft.guard() && draft.validate().is_none());
    }
    #[test]
    fn single_commit_adds_only_selected_columns_in_chosen_order() {
        let mut p = Project::demo();
        let q = p.add_catalog("Услуги").unwrap();
        let rate = p.add_column(q, "Тариф", "Price", -1).unwrap();
        let amount = p.add_column(q, "Количество", "Long", -1).unwrap();
        let mut app = Editor::new(Preferences::default());
        let original = p.rsf().unwrap();
        app.doc = Session::new(p, true);
        app.new_column(q, KINDS.iter().position(|v| v.0 == "Table").unwrap());
        let Some(Dialog::Data(mut form)) = app.dialog.take() else {
            panic!()
        };
        if let Form::Column { table, name, .. } = &mut form {
            *name = "Состав".into();
            let mut fields = Draft::new(&app.project().db, q);
            fields.selected = vec![amount, rate];
            *table = Some(Box::new(fields));
        }
        assert!(form.guard());
        assert_eq!(app.project().rsf().unwrap(), original);
        app.apply_data(&form);
        let db = &app.project().db;
        let a = db.columns(q).last().unwrap().attr();
        let group = db.table_group(a);
        assert_eq!(
            db.columns(group)
                .into_iter()
                .map(|r| r.attr())
                .collect::<Vec<_>>(),
            [amount, rate]
        );
        assert!(app.doc.undo());
        assert_eq!(app.project().rsf().unwrap(), original);
        assert!(app.doc.redo());
        assert_eq!(app.project().db.table_group(a), group);
    }
}
