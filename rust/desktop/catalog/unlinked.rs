//! The selection is seeded from visible tree rows. It is not the classifier's
//! search filter. Selecting or copying text is always a read-only operation.
use super::*;
use std::collections::BTreeSet;
use tamus::catalog::CatalogUsage;

pub(in crate::desktop) struct Draft {
    revision: u64,
    qualifier: Id,
    candidates: Vec<(Id, String)>,
    selected: BTreeSet<Id>,
    query: String,
    unread: usize,
    confirm: bool,
    copied: bool,
    error: String,
}
impl Draft {
    pub(super) fn select_unlinked(doc: &Session, q: Id, visible: &[(Id, usize)]) -> Self {
        let p = doc.project();
        let db = &p.db;
        let usage = CatalogUsage::new(p);
        let mut selected = BTreeSet::new();
        let members = db
            .items(q)
            .into_iter()
            .map(|r| r.element())
            .collect::<BTreeSet<_>>();
        let mut candidates = Vec::new();
        for &(id, _) in visible {
            if members.contains(&id) && usage.get(id).unlinked() && selected.insert(id) {
                candidates.push((id, format!("#{id}   {}", db.label(id))));
            }
        }
        Self {
            revision: doc.revision(),
            qualifier: q,
            candidates,
            selected,
            query: String::new(),
            unread: usage.unread,
            confirm: false,
            copied: false,
            error: String::new(),
        }
    }
    fn text(&self) -> String {
        self.candidates
            .iter()
            .filter(|(id, _)| self.selected.contains(id))
            .map(|(_, text)| text.replace(['\n', '\r', '\t'], " "))
            .collect::<Vec<_>>()
            .join("\n")
    }
    fn list(&self) -> Vec<usize> {
        let key = self.query.trim().to_lowercase();
        self.candidates
            .iter()
            .enumerate()
            .filter(|(_, (id, label))| {
                if self.confirm {
                    self.selected.contains(id)
                } else {
                    key.is_empty() || label.to_lowercase().contains(&key)
                }
            })
            .map(|(i, _)| i)
            .collect()
    }
    fn remove(&self, doc: &mut Session) -> Result<usize> {
        ensure!(
            self.confirm && self.unread == 0 && self.revision == doc.revision(),
            "Выбор устарел. Проверьте записи заново."
        );
        ensure!(
            self.candidates
                .iter()
                .filter(|(id, _)| self.selected.contains(id))
                .count()
                == self.selected.len(),
            "Изменился состав записей"
        );
        let ids = self.selected.iter().copied().collect::<Vec<_>>();
        doc.edit("Удаление записей без связей", |p| {
            p.delete_unlinked(self.qualifier, &ids)
        })
    }
    fn show(&mut self, ui: &mut Ui) {
        let size = ui.ctx().screen_rect().size();
        ui.set_width((size.x - 110.).clamp(484., 684.));
        if self.confirm {
            ui.heading(format!(
                "Удалить записи без связей · {}?",
                self.selected.len()
            ));
            ui.label("Текст, числа, даты и описания этих записей тоже будут удалены. Все строки можно вернуть одной отменой.");
        } else {
            ui.heading("Записи без связей");
            ui.label(subtle("Выбраны видимые записи без дочерних строк, файлов и известных связей. У них могут быть заполнены поля."));
            ui.add(
                TextEdit::singleline(&mut self.query)
                    .hint_text("Номер или название")
                    .desired_width(f32::INFINITY),
            );
        }
        let visible = self.list();
        if !self.confirm {
            ui.horizontal_wrapped(|ui| {
                ui.label(bold(
                    format!(
                        "Выбрано {} из {}",
                        self.selected.len(),
                        self.candidates.len()
                    ),
                    14.,
                ));
                if ui.button("Выделить все").clicked() {
                    self.selected = self.candidates.iter().map(|(id, _)| *id).collect();
                    self.copied = false;
                }
                if ui.button("Снять все").clicked() {
                    self.selected.clear();
                    self.copied = false;
                }
                if !self.query.trim().is_empty() && ui.button("Только найденные").clicked()
                {
                    self.selected = visible.iter().map(|&i| self.candidates[i].0).collect();
                    self.copied = false;
                }
            });
        }
        ui.separator();
        if visible.is_empty() {
            ui.label(if self.candidates.is_empty() {
                "Нет подходящих записей в показанной части таблицы."
            } else {
                "Совпадений нет."
            });
        } else {
            ScrollArea::vertical()
                .id_salt(("unlinked", self.confirm))
                .auto_shrink([false, true])
                .max_height((size.y - 349.).clamp(95., 374.))
                .show_rows(ui, 25., visible.len(), |ui, range| {
                    for i in range {
                        let (id, label) = &self.candidates[visible[i]];
                        let mut on = self.selected.contains(id);
                        ui.horizontal(|ui| {
                            if self.confirm {
                                ui.add(egui::Label::new(label).truncate())
                                    .on_hover_text(label);
                            } else {
                                let changed = ui.checkbox(&mut on, "").changed();
                                let clicked = ui
                                    .add(egui::Button::selectable(on, label).truncate())
                                    .on_hover_text(label)
                                    .clicked();
                                if changed || clicked {
                                    if clicked {
                                        on = !on;
                                    }
                                    if on {
                                        self.selected.insert(*id);
                                    } else {
                                        self.selected.remove(id);
                                    }
                                    self.copied = false;
                                }
                            }
                        });
                    }
                });
        }
        if self.unread > 0 {
            ui.colored_label(
                palette().amber,
                format!(
                    "Не проверено формул и графиков · {}. Групповое удаление недоступно.",
                    self.unread
                ),
            );
        }
        if !self.error.is_empty() {
            ui.add(egui::Label::new(RichText::new(&self.error).color(palette().danger)).truncate())
                .on_hover_text(&self.error);
        }
        ui.separator();
    }
}
impl Editor {
    pub(in crate::desktop) fn unlinked_dialog(&mut self, ui: &mut Ui, f: &mut Draft) -> bool {
        f.show(ui);
        ui.horizontal(|ui| {
            if f.confirm {
                if primary(ui, "Назад").clicked() {
                    f.confirm = false;
                }
                if ui
                    .button(RichText::new("Удалить выбранные").color(palette().danger))
                    .clicked()
                {
                    match f.remove(&mut self.doc) {
                        Ok(count) => {
                            if f.selected.contains(&self.catalog.item) {
                                self.catalog.item = -1;
                            }
                            self.notify(format!("Удалено записей · {count}"));
                            return false;
                        }
                        Err(e) => {
                            f.error = format!("{e:#}");
                            f.confirm = false;
                        }
                    }
                }
            } else {
                let enabled = !f.selected.is_empty();
                if ui
                    .add_enabled(
                        enabled,
                        egui::Button::new(if f.copied {
                            "Скопировано"
                        } else {
                            "Копировать список"
                        }),
                    )
                    .clicked()
                {
                    ui.ctx().copy_text(f.text());
                    f.copied = true;
                }
                if ui
                    .add_enabled(
                        enabled && f.unread == 0,
                        egui::Button::new(format!("Удалить…  ·  {}", f.selected.len())),
                    )
                    .clicked()
                {
                    f.confirm = true;
                }
            }
            !ui.button("Закрыть").clicked()
        })
        .inner
    }
    #[cfg(feature = "screenshot")]
    pub(in crate::desktop) fn test_unlinked(&mut self) {
        self.switch(View::Catalog);
        let Some(q) = self
            .project()
            .catalogs()
            .into_iter()
            .next()
            .map(|r| r.qualifier())
        else {
            return;
        };
        self.select_data_source(q);
        let rows = self.project().db.item_tree(q);
        self.dialog = Some(Dialog::Unlinked(Box::new(Draft::select_unlinked(
            &self.doc, q, &rows,
        ))));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn select_unconnected_marks_only_visible_unlinked_leaves_and_rechecks_before_removing() {
        let mut p = Project::demo();
        let q = p.add_catalog("Этапы").unwrap();
        let a = p.add_item(q, -1, "Первый").unwrap();
        let b = p.add_item(q, -1, "Второй").unwrap();
        let linked = p.add_item(q, -1, "Связанный").unwrap();
        let other = p.add_item(q, -1, "Скрытый").unwrap();
        let child = p.add_item(q, a, "Вложенный").unwrap();
        p.models[0]
            .pages
            .values_mut()
            .find(|d| !d.blocks.is_empty())
            .unwrap()
            .blocks[0]
            .owner = linked;
        let mut doc = Session::new(p, true);
        let rows = [(a, 0), (child, 1), (linked, 0), (b, 0), (b, 0)];
        let mut f = Draft::select_unlinked(&doc, q, &rows);
        assert_eq!(f.selected, BTreeSet::from([child, b]));
        assert_eq!(f.text(), format!("#{child}   Вложенный\n#{b}   Второй"));
        f.query = "ВТО".into();
        assert_eq!(f.list(), [1]);
        assert!(f.remove(&mut doc).is_err());
        assert!(!doc.dirty());
        f.confirm = true;
        assert_eq!(f.list(), [0, 1]);
        assert_eq!(f.remove(&mut doc).unwrap(), 2);
        for id in [other, linked, a] {
            assert!(doc.project().db.element(id).is_some());
        }
        assert!(doc.undo());
        assert!(doc.project().db.element(b).is_some());
        doc.edit("Добавление", |p| p.add_item(q, b, "Подэтап"))
            .unwrap();
        assert!(f.remove(&mut doc).is_err());
        assert!(doc.project().db.element(child).is_some());
    }
}
