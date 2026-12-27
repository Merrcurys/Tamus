//! Classifier preferences follow the identity of the selected classifier.
//! Metadata of the classifier itself is edited separately from its records.
use super::*;
use tamus::formula::{self, Target};
mod list;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Library,
    Names,
    Icons,
    History(Id),
    Formula(Target),
    Field(Id),
}
pub(in crate::desktop) struct Draft {
    q: Id,
    revision: u64,
    title: String,
    group: bool,
    order: Vec<Id>,
    original: Vec<Id>,
    selected: Option<usize>,
    list: list::List,
    show_list: bool,
    discard: bool,
    error: String,
}
impl Draft {
    fn new(doc: &Session, q: Id, show_list: bool) -> Result<Self> {
        let p = doc.project();
        let db = &p.db;
        let title = p
            .catalogs()
            .into_iter()
            .find(|r| r.qualifier() == q)
            .context("Выберите пользовательский классификатор")?
            .get("QUALIFIER_NAME")
            .to_owned();
        let order = db
            .columns(q)
            .into_iter()
            .map(|r| r.attr())
            .collect::<Vec<_>>();
        let group = db.is_catalog_group(q);
        Ok(Self {
            q,
            revision: doc.revision(),
            title,
            group,
            selected: (!order.is_empty()).then_some(0),
            original: order.clone(),
            order,
            list: list::List::new(p, q),
            show_list: show_list || group,
            discard: false,
            error: String::new(),
        })
    }
    fn changed(&self) -> bool {
        self.original != self.order || self.list.changed()
    }
    pub(in crate::desktop) fn guard(&mut self) -> bool {
        self.discard = self.changed() && !self.discard;
        self.changed()
    }
    fn save(&self, doc: &mut Session) -> Result<usize> {
        ensure!(
            self.revision == doc.revision(),
            "Проект изменился. Откройте настройки заново."
        );
        doc.edit_counted("Свойства классификатора", |p| {
            let mut n = 0;
            if self.original != self.order {
                p.db.set_column_order(self.q, &self.order)?;
                n += 1;
            }
            if self.list.changed() && self.list.apply(p)? {
                n += 1;
            }
            Ok(n)
        })
    }

    fn columns(&mut self, ui: &mut Ui, db: &tamus::Database, height: f32) -> Option<Action> {
        let mut action = None;
        let enabled = !self.changed();
        let name = db
            .qualifier(self.q)
            .map_or(-1, |r| r.id("ATTRIBUTE_FOR_NAME"));
        let field_name = |a| db.attribute(a).map_or("", |r| r.get("ATTRIBUTE_NAME"));
        let history = db.recorded_fields(self.q).unwrap_or_default();
        let formulas = db.formula_targets();
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(enabled, |ui| {
                for (title, pick) in [
                    ("Набор полей…", Action::Library),
                    ("Названия записей…", Action::Names),
                    ("Значки…", Action::Icons),
                ] {
                    if ui.button(title).clicked() {
                        action = Some(pick)
                    }
                }
            });
            ui.add(egui::Label::new(subtle(format!("Имя · {}", field_name(name)))).truncate());
        });
        ui.separator();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 4.;
            ScrollArea::vertical()
                .id_salt(("catalog-properties", self.q))
                .auto_shrink([false, true])
                .max_height(height)
                .show_rows(ui, 26., self.order.len(), |ui, range| {
                    for i in range {
                        let a = self.order[i];
                        let mut label = format!("{}    {}", i + 1, field_name(a));
                        if a == name {
                            label.push_str("   ·   имя");
                        }
                        let formula = formulas.contains(&Target::Column {
                            qualifier: self.q,
                            attribute: a,
                        });
                        let note = match (formula, history.contains(&a)) {
                            (true, true) => "ƒ  ·  запись",
                            (true, false) => "ƒ",
                            (false, true) => "запись",
                            _ => "",
                        };
                        let selected = self.selected == Some(i);
                        ui.horizontal(|ui| {
                            let w = ui.available_width();
                            for (title, k) in [
                                (label, 0.5),
                                (library::type_label(db, a), 0.25),
                                (note.to_owned(), 0.18),
                            ] {
                                if ui
                                    .add_sized(
                                        [w * k, 26.],
                                        egui::Button::selectable(selected, &title).truncate(),
                                    )
                                    .on_hover_text(&title)
                                    .clicked()
                                {
                                    self.selected = Some(i);
                                }
                            }
                        });
                    }
                });
        });
        ui.separator();
        if let Some(i) = self.selected {
            let a = self.order[i];
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(i > 0, egui::Button::new("Выше")).clicked() {
                    self.order.swap(i - 1, i);
                    self.selected = Some(i - 1);
                }
                if ui
                    .add_enabled(i + 1 < self.order.len(), egui::Button::new("Ниже"))
                    .clicked()
                {
                    self.order.swap(i + 1, i);
                    self.selected = Some(i + 1);
                }
                ui.add_enabled_ui(!self.changed(), |ui| {
                    if ui.button("Поле…").clicked() {
                        action = Some(Action::Field(a));
                    }
                    if db.kind(a) == "Table" {
                        ui.menu_button("Формулы строк", |ui| {
                            for col in db.columns(db.table_group(a)) {
                                if formula::supports(db.kind(col.attr()))
                                    && ui.button(col.get("ATTRIBUTE_NAME")).clicked()
                                {
                                    action = Some(Action::Formula(Target::Table {
                                        qualifier: self.q,
                                        table: a,
                                        attribute: col.attr(),
                                    }));
                                    ui.close();
                                }
                            }
                        });
                    } else if formula::supports(db.kind(a)) && ui.button("Формула…").clicked()
                    {
                        action = Some(Action::Formula(Target::Column {
                            qualifier: self.q,
                            attribute: a,
                        }));
                    }
                    if ui.button("История…").clicked() {
                        action = Some(Action::History(a));
                    }
                });
            });
            let desc = db
                .formula(Target::Column {
                    qualifier: self.q,
                    attribute: a,
                })
                .map_or_else(
                    || {
                        format!(
                            "Поле «{}»  ·  {}",
                            field_name(a),
                            if history.contains(&a) {
                                "история включена"
                            } else {
                                "нет записи истории"
                            }
                        )
                    },
                    |r| {
                        format!(
                            "{}  ·  {}",
                            if r.automatic {
                                "Автопересчёт"
                            } else {
                                "Вручную"
                            },
                            r.source
                        )
                    },
                );
            ui.add(egui::Label::new(subtle(&desc)).truncate())
                .on_hover_text(desc);
        }
        action
    }
}
impl Editor {
    pub(in crate::desktop) fn open_catalog_options(&mut self, list: bool) {
        if let Some(d) = self.result(Draft::new(&self.doc, self.catalog.q, list)) {
            self.dialog = Some(Dialog::CatalogOptions(Box::new(d)));
        }
    }
    fn catalog_action(&mut self, q: Id, action: Action) {
        let db = &self.project().db;
        match action {
            Action::Library => self.open_attribute_library(),
            Action::Names => self.open_catalog_names(q),
            Action::Icons => self.start_icons(q, -1),
            Action::Formula(t) => self.start_formula(t),
            Action::History(a) => {
                let item = self.catalog.item;
                let id = if db.element(item).is_some_and(|r| r.qualifier() == q) {
                    item
                } else {
                    -1
                };
                self.open_cell_history(q, id, Some(a));
            }
            Action::Field(a) => {
                if let Some(col) = db.attribute(a) {
                    self.dialog = Some(Dialog::Data(Form::Attribute {
                        attr: a,
                        name: col.get("ATTRIBUTE_NAME").to_owned(),
                        q,
                        caption: db.reference_setting(a).map(|p| p.1),
                        chart: db.table_chart_id(a),
                        variants: variants::Draft::read(db, a),
                        currency: currency::Draft::read(db, a),
                        rank: db
                            .columns(q)
                            .iter()
                            .position(|r| r.attr() == a)
                            .unwrap_or_default()
                            + 1,
                    }));
                }
            }
        }
    }
    pub(in crate::desktop) fn catalog_options_dialog(
        &mut self,
        ui: &mut Ui,
        f: &mut Draft,
    ) -> bool {
        let size = ui.ctx().screen_rect().size();
        ui.set_width((size.x - 76.).clamp(374., 715.));
        ui.horizontal(|ui| {
            ui.heading("Свойства классификатора");
            ui.add(egui::Label::new(subtle(&f.title)).truncate())
                .on_hover_text(&f.title);
        });
        if f.discard {
            ui.label("Закрыть без сохранения изменений?");
            return ui
                .horizontal(|ui| {
                    if primary(ui, "Вернуться").clicked() {
                        f.discard = false;
                    }
                    !ui.button("Отменить изменения").clicked()
                })
                .inner;
        }
        ui.horizontal(|ui| {
            if !f.group {
                ui.selectable_value(&mut f.show_list, false, "Поля записей");
            }
            ui.selectable_value(&mut f.show_list, true, "Поля списка классификаторов");
        });
        let height = (size.y - 382.).clamp(85., 345.);
        if f.show_list {
            f.list.show(ui, height);
        } else if let Some(action) = f.columns(ui, &self.project().db, height)
            && !f.changed()
        {
            self.catalog_action(f.q, action);
            return false;
        }
        if !f.error.is_empty() {
            ui.add(egui::Label::new(RichText::new(&f.error).color(palette().danger)).truncate())
                .on_hover_text(&f.error);
        } else if f.changed() {
            ui.label(subtle(
                "Сохраните изменения перед переходом к другим настройкам.",
            ));
        }
        ui.separator();
        ui.horizontal(|ui| {
            if f.changed() && primary(ui, "Сохранить").clicked() {
                match f.save(&mut self.doc) {
                    Ok(_) => {
                        self.notify("Свойства обновлены");
                        return false;
                    }
                    Err(e) => f.error = format!("{e:#}"),
                }
            }
            !ui.button("Закрыть").clicked() || f.guard()
        })
        .inner
    }
    #[cfg(feature = "screenshot")]
    pub(in crate::desktop) fn test_catalog_options(&mut self, list: bool) {
        self.switch(View::Catalog);
        let Some(q) = self
            .project()
            .catalogs()
            .into_iter()
            .max_by_key(|r| self.project().db.columns(r.qualifier()).len())
            .map(|r| r.qualifier())
        else {
            return;
        };
        self.select_data_source(q);
        self.open_catalog_options(list);
    }
}
