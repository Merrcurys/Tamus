//! Pick nested records and a distinct owner. The selection is explicit
//! even when the underlying catalog table is filtered.
use super::*;
use egui::{Button, Label};
use std::collections::BTreeSet;
use tamus::catalog::TableOperation::{self, Copy, Move};

struct Entry {
    id: Id,
    name: String,
    search: String,
}
fn normalized(s: &str) -> String {
    s.trim().to_lowercase().replace('ё', "е")
}
impl Entry {
    fn new(id: Id, text: String) -> Self {
        let name = format!("#{id}   {text}");
        let search = normalized(&name);
        Self { id, name, search }
    }
}
pub(in crate::desktop) struct Draft {
    rev: u64,
    source: Id,
    attr: Id,
    name: String,
    rows: Vec<Entry>,
    owners: Vec<Entry>,
    selected: BTreeSet<Id>,
    target: Option<Id>,
    filter: String,
    owner_filter: String,
    action: TableOperation,
    error: String,
}
impl Draft {
    fn new(doc: &Session, source: Id, attr: Id, focus: Id) -> Result<Self> {
        let db = &doc.project().db;
        let q = db
            .element(source)
            .context("Нет исходной записи")?
            .qualifier();
        let fields = db
            .columns(db.table_group(attr))
            .into_iter()
            .take(4)
            .map(|v| v.attr())
            .collect::<Vec<_>>();
        let mut rows = Vec::new();
        let mut selected = BTreeSet::new();
        for (i, id) in db.table_rows(source, attr).into_iter().enumerate() {
            let values = fields
                .iter()
                .map(|a| {
                    db.display_cell(id, *a)
                        .chars()
                        .take(72)
                        .collect::<String>()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("  ·  ");
            let text = if values.is_empty() {
                format!("Строка {}", i + 1)
            } else {
                values
            };
            rows.push(Entry::new(id, text));
            if focus == id {
                selected.insert(id);
            }
        }
        ensure!(!rows.is_empty(), "В таблице ещё нет строк");
        let owners = db
            .item_tree(q)
            .into_iter()
            .filter(|(id, _)| *id != source)
            .map(|(id, level)| {
                Entry::new(
                    id,
                    format!("{}{}", "  ".repeat(level.min(10)), db.label(id)),
                )
            })
            .collect::<Vec<_>>();
        ensure!(
            !owners.is_empty(),
            "Сначала добавьте вторую запись в тот же классификатор"
        );
        let name = format!(
            "{}   /   {}",
            db.label(source),
            db.attribute(attr)
                .context("Нет таблицы")?
                .get("ATTRIBUTE_NAME")
        );
        Ok(Self {
            rev: doc.revision(),
            source,
            attr,
            name,
            rows,
            owners,
            selected,
            target: None,
            filter: String::new(),
            owner_filter: String::new(),
            action: Copy,
            error: String::new(),
        })
    }
    fn apply(&self, doc: &mut Session) -> Result<Vec<Id>> {
        ensure!(
            self.rev == doc.revision(),
            "Проект изменился. Откройте список заново."
        );
        let to = self.target.context("Выберите получателя")?;
        let rows = self.selected.iter().copied().collect::<Vec<_>>();
        let label = if self.action == Copy {
            "Копирование строк"
        } else {
            "Перенос строк"
        };
        doc.edit(label, |p| {
            p.transfer_table_rows(self.source, self.attr, &rows, to, self.action)
        })
    }
    fn items(&mut self, ui: &mut Ui, height: f32) {
        ui.label(bold(
            format!("Строки  ·  {} из {}", self.selected.len(), self.rows.len()),
            14.,
        ));
        ui.add(
            TextEdit::singleline(&mut self.filter)
                .hint_text("Номер или значение")
                .desired_width(f32::INFINITY),
        );
        let query = normalized(&self.filter);
        let visible = self
            .rows
            .iter()
            .filter(|r| r.search.contains(&query))
            .collect::<Vec<_>>();
        ui.horizontal_wrapped(|ui| {
            if ui
                .small_button(if query.is_empty() {
                    "Выбрать все"
                } else {
                    "Выбрать найденные"
                })
                .clicked()
            {
                self.selected.extend(visible.iter().map(|r| r.id));
            }
            if ui.small_button("Снять все").clicked() {
                self.selected.clear();
            }
        });
        let marked = visible
            .iter()
            .filter(|r| self.selected.contains(&r.id))
            .count();
        let hidden = self.selected.len() - marked;
        if hidden > 0 {
            ui.label(
                RichText::new(format!("Вне фильтра отмечено {hidden}")).color(palette().accent),
            );
        }
        ScrollArea::vertical()
            .id_salt("table-transfer-rows")
            .max_height(height)
            .auto_shrink([false, true])
            .show_rows(ui, 25., visible.len(), |ui, range| {
                for n in range {
                    let row = visible[n];
                    let mut active = self.selected.contains(&row.id);
                    ui.horizontal(|ui| {
                        let mark = ui.checkbox(&mut active, "");
                        let name = ui
                            .add(Label::new(&row.name).truncate().sense(egui::Sense::click()))
                            .on_hover_text(&row.name);
                        if name.clicked() {
                            active = !active;
                        }
                        if mark.changed() || name.clicked() {
                            if active {
                                self.selected.insert(row.id);
                            } else {
                                self.selected.remove(&row.id);
                            }
                        }
                    });
                }
            });
    }
    fn owners(&mut self, ui: &mut Ui, height: f32) {
        ui.label(bold("Куда", 14.));
        if ui
            .add(
                TextEdit::singleline(&mut self.owner_filter)
                    .hint_text("Название записи или номер")
                    .desired_width(f32::INFINITY),
            )
            .changed()
        {
            self.target = None;
        }
        let query = normalized(&self.owner_filter);
        let visible = self
            .owners
            .iter()
            .filter(|r| r.search.contains(&query))
            .collect::<Vec<_>>();
        ui.label(subtle(format!("Найдено записей · {}", visible.len())));
        ScrollArea::vertical()
            .id_salt("table-transfer-owners")
            .max_height(height)
            .auto_shrink([false, true])
            .show_rows(ui, 25., visible.len(), |ui, range| {
                for n in range {
                    let row = visible[n];
                    if ui
                        .add(Button::selectable(self.target == Some(row.id), &row.name).truncate())
                        .on_hover_text(&row.name)
                        .clicked()
                    {
                        self.target = Some(row.id);
                    }
                }
            });
    }
}
impl Editor {
    pub(super) fn open_table_transfer(&mut self, source: Id, attr: Id, focus: Id) {
        if let Some(d) = self.result(Draft::new(&self.doc, source, attr, focus)) {
            self.dialog = Some(Dialog::TableRows(Box::new(d)));
        }
    }
    pub(in crate::desktop) fn table_rows_dialog(&mut self, ui: &mut Ui, d: &mut Draft) -> bool {
        let screen = ui.ctx().screen_rect().size();
        ui.set_width((screen.x - 90.).clamp(498., 820.));
        ui.heading("Строки вложенной таблицы");
        ui.add(Label::new(subtle(&d.name)).truncate())
            .on_hover_text(&d.name);
        ui.horizontal(|ui| {
            ui.selectable_value(&mut d.action, Copy, "Копировать");
            ui.selectable_value(&mut d.action, Move, "Перенести");
        });
        ui.separator();
        let height = (screen.y - 403.).clamp(90., 346.);
        ui.columns(2, |parts| {
            d.items(&mut parts[0], height);
            d.owners(&mut parts[1], height);
        });
        ui.separator();
        if let Some(id) = d.target {
            let target = format!("Получатель · #{id}   {}", self.project().db.label(id));
            ui.add(Label::new(bold(&target, 14.)).truncate())
                .on_hover_text(target);
        }
        if !d.error.is_empty() {
            ui.add(Label::new(RichText::new(&d.error).color(palette().danger)).truncate())
                .on_hover_text(&d.error);
        } else {
            ui.label(subtle(if d.action == Copy {
                "Исходные строки сохранятся. Вложения получат отдельные копии."
            } else {
                "Строки перейдут к другой записи. Вернуть их можно через «Правка → Отменить»."
            }));
        }
        let mut keep = true;
        ui.horizontal(|ui| {
            let verb = if d.action == Copy {
                "Копировать"
            } else {
                "Перенести"
            };
            let caption = format!("{verb} · {}", d.selected.len());
            if ui
                .add_enabled_ui(d.target.is_some() && !d.selected.is_empty(), |ui| {
                    primary(ui, &caption)
                })
                .inner
                .clicked()
            {
                match d.apply(&mut self.doc) {
                    Ok(keys) => {
                        self.notify(format!("Готово · строк {}", keys.len()));
                        if d.action == Move {
                            self.catalog.item = -1;
                        }
                        keep = false;
                    }
                    Err(e) => d.error = format!("{e:#}"),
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
    pub(in crate::desktop) fn test_table_transfer(&mut self) {
        let Some((source, table)) = self.project().catalogs().into_iter().find_map(|q| {
            let db = &self.project().db;
            let fields = db.columns(q.qualifier());
            fields.iter().find_map(|f| {
                let a = f.attr();
                if db.kind(a) != "Table" {
                    return None;
                }
                db.items(q.qualifier())
                    .into_iter()
                    .find(|r| !db.table_rows(r.element(), a).is_empty())
                    .map(|r| (r.element(), a))
            })
        }) else {
            return;
        };
        self.switch(View::Catalog);
        self.catalog.q = self.project().db.element(source).unwrap().qualifier();
        self.catalog.nested = Some((source, table));
        self.open_table_transfer(source, table, -1);
        if let Some(Dialog::TableRows(d)) = &mut self.dialog {
            d.target = d.owners.first().map(|r| r.id);
            d.selected.extend(d.rows.iter().take(2).map(|r| r.id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_table_picker_checks_owner_selection_and_revision_before_writing() {
        let mut p = Project::demo();
        let q = p.add_catalog("Договоры").unwrap();
        let a = p.add_item(q, -1, "Расчёт").unwrap();
        let b = p.add_item(q, -1, "Расчёт 2").unwrap();
        let group = p.add_column(q, "Таблица", "Table", -1).unwrap();
        let row = p.add_table_row(a, group).unwrap();
        let mut session = Session::new(p, true);
        let mut d = Draft::new(&session, a, group, row).unwrap();
        assert_eq!(d.selected, BTreeSet::from([row]));
        assert_eq!(d.owners.len(), 1);
        assert!(d.apply(&mut session).is_err());
        assert!(!session.dirty());
        d.target = Some(b);
        d.action = Move;
        assert_eq!(d.apply(&mut session).unwrap(), [row]);
        assert_eq!(session.project().db.table_rows(b, group), [row]);
        assert!(session.undo());
        assert_eq!(session.project().db.table_rows(a, group), [row]);
        // Undo restores both the document and its revision. An independent
        // change after that is the stale draft case, even with valid row IDs.
        assert_eq!(session.revision(), d.rev);
        session
            .edit("Новая запись", |p| p.add_item(q, -1, "Расчёт 3"))
            .unwrap();
        let err = d.apply(&mut session).unwrap_err();
        assert!(err.to_string().contains("Проект изменился"));
        assert_eq!(session.project().db.table_rows(a, group), [row]);
        let d = Draft::new(&session, a, group, b).unwrap();
        assert!(d.selected.is_empty());
    }
}
