//! Timeline for one catalog field. Showing a journal never starts recording.
//! A blank in old Java files may mean that the writer omitted the value.
use super::*;
use tamus::{catalog::CellEvent, formula::Target};

struct Event {
    cell: CellEvent,
    label: String,
}
impl Event {
    fn new(cell: CellEvent) -> Self {
        let label = chrono::DateTime::parse_from_rfc3339(&cell.time).map_or_else(
            |_| "Дата неизвестна".to_owned(),
            |t| {
                t.with_timezone(&chrono::Local)
                    .format("%d.%m.%Y  %H:%M:%S")
                    .to_string()
            },
        );
        Self { cell, label }
    }
    fn text(&self) -> &str {
        self.cell.value.as_deref().unwrap_or("Значение не записано")
    }
    fn matches(&self, query: &str) -> bool {
        query.is_empty() || self.label.contains(query) || self.text().to_lowercase().contains(query)
    }
}
pub(in crate::desktop) struct Draft {
    revision: u64,
    group: Id,
    item: Id,
    attr: Id,
    columns: Vec<(Id, String)>,
    events: Vec<Event>,
    search: String,
    visible: Vec<usize>,
    selected: Option<usize>,
    recording: bool,
    supported: bool,
    formula: bool,
    confirm: bool,
    copied: bool,
    error: String,
}

impl Draft {
    fn new(doc: &Session, group: Id, item: Id, field: Option<Id>) -> Result<Self> {
        let db = &doc.project().db;
        let mut columns = vec![];
        let enabled = db.recorded_fields(group);
        for col in db.columns(group) {
            let mut label = col.get("ATTRIBUTE_NAME").to_string();
            if enabled.as_ref().is_ok_and(|set| set.contains(&col.attr())) {
                label.push_str("  ·  запись");
            }
            columns.push((col.attr(), label));
        }
        let attr = field
            .or_else(|| {
                columns
                    .iter()
                    .find(|c| enabled.as_ref().is_ok_and(|set| set.contains(&c.0)))
                    .map(|c| c.0)
            })
            .or_else(|| columns.first().map(|c| c.0))
            .context("В таблице нет полей")?;
        ensure!(
            columns.iter().any(|c| c.0 == attr),
            "В таблице нет выбранного поля"
        );
        let mut f = Self {
            revision: doc.revision(),
            group,
            item,
            attr,
            columns,
            events: Vec::new(),
            search: String::new(),
            visible: Vec::new(),
            selected: None,
            recording: false,
            supported: false,
            formula: false,
            confirm: false,
            copied: false,
            error: String::new(),
        };
        f.reload(doc)?;
        Ok(f)
    }
    fn reload(&mut self, doc: &Session) -> Result<()> {
        let p = doc.project();
        let db = &p.db;
        let a = self.attr;
        self.revision = doc.revision();
        self.error.clear();
        self.search.clear();
        self.confirm = false;
        self.copied = false;
        self.recording = false;
        self.supported =
            db.can_record_field(a) && p.catalogs().iter().any(|r| r.qualifier() == self.group);
        match db.recorded_fields(self.group) {
            Ok(set) => self.recording = set.contains(&a),
            Err(e) => {
                self.supported = false;
                self.error = format!("{e:#}");
            }
        }
        self.formula = db
            .formula(Target::Cell {
                element: self.item,
                attribute: a,
            })
            .is_some()
            || db
                .formula(Target::Column {
                    qualifier: self.group,
                    attribute: a,
                })
                .is_some();
        self.events.clear();
        self.filter();
        if self.item >= 0 {
            ensure!(
                db.element(self.item)
                    .is_some_and(|r| r.live() && r.qualifier() == self.group),
                "Запись перемещена в другую таблицу"
            );
            self.events = db
                .cell_history(self.item, a)?
                .into_iter()
                .rev()
                .map(Event::new)
                .collect();
            self.filter();
        }
        Ok(())
    }
    fn filter(&mut self) {
        let key = self.search.trim().to_lowercase();
        self.visible = self
            .events
            .iter()
            .enumerate()
            .filter_map(|(i, e)| e.matches(&key).then_some(i))
            .collect();
        self.selected = self.visible.first().copied();
        self.copied = false;
        self.confirm = false;
    }
    fn current(&self) -> Option<&Event> {
        self.events.get(self.selected?)
    }
    fn restore_value(&self, doc: &Session) -> Option<&str> {
        if self.formula || !self.supported || doc.revision() != self.revision {
            return None;
        }
        let value = self.current()?.cell.raw.as_deref()?;
        (!value.is_empty() && value != doc.project().db.cell(self.item, self.attr)).then_some(value)
    }
    fn restore(&mut self, doc: &mut Session) -> Result<()> {
        let value = self
            .restore_value(doc)
            .context("Нельзя восстановить это значение")?;
        doc.edit(
            "Восстановить значение ячейки",
            |p| {
                p.set_user_cell(self.item, self.attr, value)?;
                ensure!(
                    p.db.cell(self.item, self.attr) == value,
                    "Исходное значение нельзя восстановить без изменения его формата"
                );
                Ok(())
            },
        )?;
        self.reload(doc)
    }
    fn toggle(&mut self, doc: &mut Session) -> Result<()> {
        ensure!(
            doc.revision() == self.revision,
            "Проект изменился. Откройте историю заново."
        );
        ensure!(self.supported, "Для этого поля доступен только просмотр");
        doc.edit_counted("Запись истории поля", |p| {
            Ok(usize::from(p.set_cell_history(
                self.group,
                self.attr,
                !self.recording,
            )?))
        })?;
        *self = Self::new(doc, self.group, self.item, Some(self.attr))?;
        Ok(())
    }
    fn table(&mut self, ui: &mut Ui, height: f32) {
        if self.visible.is_empty() {
            let message = if self.item < 0 {
                "Чтобы посмотреть изменения, выберите строку. Настроить запись можно уже сейчас."
            } else if self.events.is_empty() {
                "Нет записей. После включения здесь появятся следующие изменения ячейки."
            } else {
                "Нет совпадений."
            };
            ui.label(subtle(message));
            return;
        }
        ui.spacing_mut().item_spacing.y = 4.;
        ScrollArea::vertical()
            .id_salt(("history", self.item, self.attr, &self.search))
            .max_height(height)
            .auto_shrink([false, true])
            .show_rows(ui, 26., self.visible.len(), |ui, range| {
                for n in range {
                    let i = self.visible[n];
                    let event = &self.events[i];
                    let active = self.selected == Some(i);
                    let mut clicked = false;
                    ui.horizontal(|ui| {
                        clicked |= ui
                            .add_sized(
                                [173., 26.],
                                egui::Button::selectable(active, &event.label).truncate(),
                            )
                            .on_hover_text(format!("{}  ·  №{}", event.cell.time, event.cell.id))
                            .clicked();
                        let text = if event.cell.value.is_some() {
                            RichText::new(event.text())
                        } else {
                            subtle(event.text()).italics()
                        };
                        clicked |= ui
                            .add_sized(
                                [ui.available_width(), 26.],
                                egui::Button::selectable(active, text).truncate(),
                            )
                            .on_hover_text(event.text().chars().take(1000).collect::<String>())
                            .clicked();
                    });
                    if clicked {
                        self.selected = Some(i);
                        self.confirm = false;
                        self.copied = false;
                    }
                }
            });
    }
}

impl Editor {
    pub(super) fn open_cell_history(&mut self, q: Id, item: Id, field: Option<Id>) {
        if let Some(dialog) = self.result(Draft::new(&self.doc, q, item, field)) {
            self.dialog = Some(Dialog::CellHistory(Box::new(dialog)));
        }
    }

    pub(in crate::desktop) fn cell_history_dialog(&mut self, ui: &mut Ui, d: &mut Draft) -> bool {
        let size = ui.ctx().screen_rect().size();
        let width = (size.x - 66.).clamp(345., 680.);
        ui.set_width(width);
        let db = &self.project().db;
        let name = db
            .qualifier(d.group)
            .map_or("", |r| r.get("QUALIFIER_NAME"));
        let title = if d.item < 0 {
            name.to_owned()
        } else {
            format!("{name}  /  {}", db.label(d.item))
        };
        ui.horizontal(|ui| {
            ui.heading("История ячейки");
            ui.add(egui::Label::new(subtle(&title)).truncate())
                .on_hover_text(&title);
        });
        let mut a = d.attr;
        let mut toggle = false;
        ui.horizontal_wrapped(|ui| {
            let label = d.columns.iter().find(|c| c.0 == a).map_or("", |c| &c.1);
            ComboBox::from_id_salt("history-field")
                .width((width - 205.).clamp(135., 360.))
                .truncate()
                .selected_text(label)
                .choices(ui, crate::desktop::theme::Glyph::Inspect, |ui| {
                    for (id, name) in &d.columns {
                        ui.selectable_value(&mut a, *id, name);
                    }
                });
            let caption = if !d.supported {
                "Только просмотр"
            } else if d.recording {
                "Остановить запись"
            } else {
                "Включить запись"
            };
            toggle = ui
                .add_enabled(d.supported, egui::Button::new(caption))
                .on_hover_text(
                    "Для всех строк этого поля. При отключении старые значения остаются в RSF.",
                )
                .clicked();
        });
        if a != d.attr {
            d.attr = a;
            if let Err(e) = d.reload(&self.doc) {
                d.error = format!("{e:#}");
            }
        } else if toggle && let Err(e) = d.toggle(&mut self.doc) {
            d.error = format!("{e:#}");
        }
        let db = &self.project().db;
        let now = if d.item >= 0 {
            db.display_cell(d.item, d.attr)
        } else {
            String::new()
        };
        ui.horizontal(|ui| {
            ui.label(subtle("Сейчас"));
            let t = if now.is_empty() { "—" } else { &now };
            ui.add(egui::Label::new(RichText::new(t).strong()).truncate())
                .on_hover_text(t);
        });
        if d.supported {
            ui.label(subtle(if d.recording {
                "Новые значения этого поля сохраняются для всех строк в файле проекта."
            } else {
                "Запись выключена для всего поля. Ранее сохранённые значения остаются в проекте."
            }));
        } else {
            ui.label(subtle("Доступен просмотр значений, сохранённых в Ramus."));
        }
        if !d.events.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(
                        TextEdit::singleline(&mut d.search)
                            .hint_text("Найти дату или значение")
                            .desired_width((width - 260.).max(130.)),
                    )
                    .changed()
                {
                    d.filter();
                }
                ui.label(subtle(format!(
                    "{} из {}  ·  сначала новые",
                    d.visible.len(),
                    d.events.len()
                )));
            });
        }
        ui.separator();
        ui.scope(|ui| d.table(ui, (size.y - 368.).clamp(72., 355.)));
        if !d.error.is_empty() {
            ui.add(egui::Label::new(RichText::new(&d.error).color(palette().danger)).truncate())
                .on_hover_text(&d.error);
        } else if d.formula {
            ui.label(subtle(
                "Значение вычисляет формула. Для изменения откройте её редактор.",
            ));
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if d.confirm {
                ui.label("Заменить текущее значение?");
                if primary(ui, "Восстановить").clicked() {
                    if let Err(e) = d.restore(&mut self.doc) {
                        d.error = format!("{e:#}");
                    }
                    d.confirm = false;
                }
                if ui.button("Назад").clicked() {
                    d.confirm = false;
                }
            } else {
                let can_copy = d.current().is_some_and(|e| e.cell.value.is_some());
                if ui
                    .add_enabled(
                        can_copy,
                        egui::Button::new(if d.copied {
                            "Скопировано"
                        } else {
                            "Копировать значение"
                        }),
                    )
                    .clicked()
                    && let Some(event) = d.current()
                {
                    ui.ctx().copy_text(event.text().to_owned());
                    d.copied = true;
                }
                if ui
                    .add_enabled(
                        d.restore_value(&self.doc).is_some(),
                        egui::Button::new("Восстановить…"),
                    )
                    .clicked()
                {
                    d.confirm = true;
                }
            }
            !ui.button("Закрыть").clicked()
        })
        .inner
    }
    #[cfg(feature = "screenshot")]
    pub(in crate::desktop) fn test_cell_history(&mut self, confirm: bool) {
        self.switch(View::Catalog);
        let p = self.project();
        let Some((q, field)) = p.catalogs().into_iter().find_map(|r| {
            let q = r.qualifier();
            p.db.recorded_fields(q)
                .ok()?
                .first()
                .copied()
                .map(|a| (q, a))
        }) else {
            return;
        };
        let item =
            p.db.items(q)
                .into_iter()
                .max_by_key(|r| p.db.cell_history(r.element(), field).map_or(0, |v| v.len()))
                .map_or(-1, |r| r.element());
        self.select_data_source(q);
        self.catalog.item = item;
        self.open_cell_history(q, item, Some(field));
        if confirm && let Some(Dialog::CellHistory(f)) = &mut self.dialog {
            f.selected = f.visible.last().copied();
            f.confirm = f.restore_value(&self.doc).is_some();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pair() -> (Session, Id, Id, Id) {
        let mut p = Project::demo();
        let q = p.add_catalog("Этапы").unwrap();
        let a = p.add_column(q, "Тариф", "Long", -1).unwrap();
        let row = p.add_item(q, -1, "Дополнение").unwrap();
        (Session::new(p, true), q, row, a)
    }
    #[test]
    fn history_picker_finds_earlier_values_and_restores_as_a_new_undoable_change() {
        let (mut doc, q, row, a) = pair();
        let mut f = Draft::new(&doc, q, row, Some(a)).unwrap();
        assert!(!doc.dirty() && !f.recording);
        f.toggle(&mut doc).unwrap();
        for v in ["1301", "2707", ""] {
            doc.edit("Тариф", |p| p.set_user_cell(row, a, v)).unwrap();
        }
        f.reload(&doc).unwrap();
        assert!(f.restore_value(&doc).is_none());
        f.search = "1301".into();
        f.filter();
        assert_eq!(f.restore_value(&doc), Some("1301"));
        doc.mark_saved();
        assert!(!doc.dirty());
        f.restore(&mut doc).unwrap();
        assert_eq!(doc.project().db.cell(row, a), "1301");
        assert_eq!(f.events.len(), 4);
        assert!(f.restore_value(&doc).is_none());
        assert!(doc.undo());
        assert!(!doc.dirty());
        assert_eq!(doc.project().db.cell_history(row, a).unwrap().len(), 3);
        assert_eq!(doc.project().db.cell(row, a), "");
        assert!(f.restore(&mut doc).is_err());
        assert!(f.toggle(&mut doc).is_err());
    }
    #[test]
    fn history_does_not_replace_a_formula_or_save_a_preview() {
        let (mut doc, q, row, a) = pair();
        let mut f = Draft::new(&doc, q, row, Some(a)).unwrap();
        f.toggle(&mut doc).unwrap();
        doc.edit("Сумма", |p| p.set_user_cell(row, a, "13"))
            .unwrap();
        doc.edit("Формула", |p| {
            p.set_formula(
                Target::Cell {
                    element: row,
                    attribute: a,
                },
                "4+7",
                true,
            )?;
            Ok(())
        })
        .unwrap();
        f.reload(&doc).unwrap();
        assert!(f.formula);
        f.selected = f.visible.last().copied();
        assert!(f.restore_value(&doc).is_none());
        assert!(f.restore(&mut doc).is_err());
        assert_eq!(doc.project().db.cell(row, a), "11");
    }
}
