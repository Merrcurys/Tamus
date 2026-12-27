//! Search and navigate the list of matrices, or explicitly review and remove
//! a selection. "Select found" adds results and never drops hidden selections.
use super::*;
use egui::{Button, Label, Modifiers};
use std::collections::BTreeSet;
use tamus::catalog::MatrixInfo;

pub(in crate::desktop) struct Draft {
    revision: u64,
    entries: Vec<MatrixInfo>,
    descriptions: Vec<String>,
    search: Vec<String>,
    focus: Id,
    marked: BTreeSet<Id>,
    confirm: bool,
    query: String,
    error: String,
}

impl Draft {
    fn new(doc: &Session, selected: Id) -> Self {
        let db = &doc.project().db;
        let entries = db.matrix_info();
        let name = |q| db.qualifier(q).map_or("—", |r| r.get("QUALIFIER_NAME"));
        let descriptions = entries
            .iter()
            .map(|m| format!("{}  →  {}", name(m.left), name(m.right)))
            .collect::<Vec<_>>();
        let search = entries
            .iter()
            .zip(&descriptions)
            .map(|(m, d)| format!("#{} {} {d}", m.attribute, m.name).to_lowercase())
            .collect();
        Self {
            revision: doc.revision(),
            entries,
            descriptions,
            search,
            focus: selected,
            marked: BTreeSet::new(),
            confirm: false,
            query: String::new(),
            error: String::new(),
        }
    }
    fn visible(&self) -> Vec<usize> {
        let q = self.query.to_lowercase();
        self.entries
            .iter()
            .enumerate()
            .filter(|(i, m)| {
                if self.confirm {
                    self.marked.contains(&m.attribute)
                } else {
                    q.split_whitespace().all(|v| self.search[*i].contains(v))
                }
            })
            .map(|(i, _)| i)
            .collect()
    }
    fn review(&mut self, doc: &Session) -> anyhow::Result<()> {
        anyhow::ensure!(
            doc.revision() == self.revision,
            "Проект изменился. Откройте список заново."
        );
        doc.project().db.check_matrix_removal(&self.marked)?;
        self.confirm = true;
        self.error.clear();
        Ok(())
    }
    fn apply(&self, doc: &mut Session) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.confirm && doc.revision() == self.revision,
            "Заново проверьте список матриц"
        );
        doc.edit("Удаление матриц", |p| {
            p.db.delete_matrices(&self.marked)
        })
    }
    pub(in crate::desktop) fn guard(&mut self) -> bool {
        std::mem::take(&mut self.confirm)
    }
}

impl Editor {
    pub(in crate::desktop) fn open_matrices(&mut self, id: Id, review: bool) {
        let mut d = Draft::new(&self.doc, id);
        if review && d.entries.iter().any(|m| m.attribute == id) {
            d.marked.insert(id);
            if let Err(e) = d.review(&self.doc) {
                d.error = format!("{e:#}");
            }
        }
        self.dialog = Some(Dialog::MatrixManager(Box::new(d)));
    }
    pub(in crate::desktop) fn matrix_mode(&mut self, id: Id, pair: bool) {
        self.select_data_source(id);
        self.catalog.mode = if pair {
            ProjectionMode::Pair
        } else {
            ProjectionMode::Grid
        };
    }
    pub(in crate::desktop) fn matrix_context(&mut self, ui: &mut Ui, id: Id) {
        if ui.button("Таблица").clicked() {
            self.matrix_mode(id, false);
            ui.close();
        }
        if ui.button("Два списка").clicked() {
            self.matrix_mode(id, true);
            ui.close();
        }
        if ui.button("Метки…").clicked() {
            self.open_matrix_labels(id);
            ui.close();
        }
        if ui.button("Управление…").clicked() {
            self.open_matrices(id, false);
            ui.close();
        }
        ui.separator();
        if ui
            .button(RichText::new("Удалить матрицу…").color(palette().danger))
            .clicked()
        {
            self.open_matrices(id, true);
            ui.close();
        }
    }
    pub(in crate::desktop) fn matrices_dialog(&mut self, ui: &mut Ui, d: &mut Draft) -> bool {
        let size = ui.ctx().screen_rect().size();
        let width = (size.x - 110.).clamp(430., 855.);
        ui.set_width(width);
        let mut open = None;
        if d.confirm {
            ui.heading("Удалить выбранные матрицы?");
            ui.label("Связи и метки удалятся. Классификаторы и записи останутся. Действие можно отменить.");
        } else {
            ui.heading("Управление матрицами");
            let search = ui.add_sized(
                [width, 26.],
                TextEdit::singleline(&mut d.query)
                    .hint_text("Найти по названию, номеру или классификатору"),
            );
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
                search.request_focus();
            }
        }
        let visible = d.visible();
        if !d.confirm {
            if let Some(first) = visible.first()
                && !visible.iter().any(|&i| d.entries[i].attribute == d.focus)
            {
                d.focus = d.entries[*first].attribute;
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!visible.is_empty(), Button::new("Отметить найденные"))
                    .clicked()
                {
                    d.marked
                        .extend(visible.iter().map(|&i| d.entries[i].attribute));
                    d.error.clear();
                }
                if ui
                    .add_enabled(!d.marked.is_empty(), Button::new("Снять отметки"))
                    .clicked()
                {
                    d.marked.clear();
                    d.error.clear();
                }
                ui.label(subtle(format!(
                    "Найдено {} из {}",
                    visible.len(),
                    d.entries.len()
                )));
            });
        }
        ui.separator();
        if visible.is_empty() {
            ui.label(subtle("Нет матриц с такими условиями."));
        }
        let height = (size.y - 285.).clamp(105., 365.);
        ScrollArea::vertical()
            .id_salt(("matrices", d.confirm))
            .max_height(height)
            .auto_shrink([false, true])
            .show_rows(ui, 46., visible.len(), |ui, range| {
                for n in range {
                    let i = visible[n];
                    let m = &d.entries[i];
                    let id = m.attribute;
                    let active = !d.confirm && id == d.focus;
                    ui.horizontal(|ui| {
                        if !d.confirm {
                            let mut on = d.marked.contains(&id);
                            if ui.checkbox(&mut on, "").changed() {
                                if on {
                                    d.marked.insert(id);
                                } else {
                                    d.marked.remove(&id);
                                }
                                d.error.clear();
                                d.focus = id;
                            }
                        }
                        let (rect, resp) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 45.),
                            egui::Sense::click(),
                        );
                        if active || resp.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                5.,
                                if active {
                                    palette().select
                                } else {
                                    palette().base
                                },
                            );
                        }
                        let col = if active {
                            palette().accent
                        } else {
                            palette().ink
                        };
                        let text = format!("{}  ·  #{id}", m.name);
                        let counts = format!("Связей {}   ·   С меткой {}", m.links, m.tagged);
                        label_at(
                            ui,
                            rect.min + vec2(8., 12.),
                            rect.right() - 202.,
                            &text,
                            14.,
                            true,
                            col,
                        );
                        label_at(
                            ui,
                            rect.min + vec2(8., 33.),
                            rect.right() - 8.,
                            &d.descriptions[i],
                            13.,
                            false,
                            palette().muted,
                        );
                        label_at(
                            ui,
                            pos2(rect.right() - 196., rect.top() + 12.),
                            rect.right() - 4.,
                            &counts,
                            12.5,
                            false,
                            palette().muted,
                        );
                        if !d.confirm && resp.clicked() {
                            d.focus = id;
                        }
                        if !d.confirm && resp.double_clicked() {
                            open = Some(false);
                        }
                        resp.on_hover_text(format!("{text}\n{}\n{counts}", d.descriptions[i]));
                    });
                }
            });
        ui.separator();
        let mut totals = (0, 0);
        for m in d.entries.iter().filter(|m| d.marked.contains(&m.attribute)) {
            totals.0 += m.links;
            totals.1 += m.tagged;
        }
        ui.label(subtle(format!(
            "Отмечено {}   ·   Связей {}   ·   С меткой {}",
            d.marked.len(),
            totals.0,
            totals.1
        )));
        if !d.error.is_empty() {
            ScrollArea::vertical()
                .id_salt("error")
                .max_height(67.)
                .show(ui, |ui| {
                    ui.add(Label::new(RichText::new(&d.error).color(palette().danger)).wrap());
                });
        }
        let mut keep = true;
        ui.horizontal_wrapped(|ui| {
            if d.confirm {
                if ui
                    .button(RichText::new("Удалить матрицы").color(palette().danger))
                    .clicked()
                {
                    match d.apply(&mut self.doc) {
                        Ok(()) => {
                            self.sync_catalog();
                            self.notify(format!("Удалено матриц · {}", d.marked.len()));
                            keep = false;
                        }
                        Err(e) => {
                            d.error = format!("{e:#}");
                            d.confirm = false;
                        }
                    }
                }
                if ui.button("Назад").clicked() {
                    d.confirm = false;
                }
            } else {
                ui.add_enabled_ui(!visible.is_empty(), |ui| {
                    ui.horizontal(|ui| {
                        if primary(ui, "Таблица").clicked() {
                            open = Some(false);
                        }
                        if ui.button("Два списка").clicked() {
                            open = Some(true);
                        }
                        if ui.button("Метки…").clicked() {
                            self.open_matrix_labels(d.focus);
                            keep = false;
                        }
                    });
                });
                if ui
                    .add_enabled(
                        !d.marked.is_empty(),
                        Button::new(RichText::new("Удалить…").color(palette().danger)),
                    )
                    .clicked()
                    && let Err(e) = d.review(&self.doc)
                {
                    d.error = format!("{e:#}");
                }
            }
            if ui.button("Закрыть").clicked() {
                keep = false;
            }
        });
        if let Some(pair) = open {
            self.matrix_mode(d.focus, pair);
            return false;
        }
        keep
    }
    #[cfg(feature = "screenshot")]
    pub(in crate::desktop) fn test_matrices(&mut self, confirm: bool) {
        self.switch(View::Matrix);
        let mut d = Draft::new(&self.doc, self.catalog.projection);
        d.marked
            .extend(d.entries.iter().take(2).map(|v| v.attribute));
        if confirm && let Err(e) = d.review(&self.doc) {
            d.error = format!("{e:#}");
        }
        self.dialog = Some(Dialog::MatrixManager(Box::new(d)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opening_a_matrix_in_two_modes_does_not_change_its_links() {
        let (doc, _, [a, b, _]) = setup();
        let mut ed = Editor::new(Preferences::default());
        ed.doc = doc;
        ed.switch(View::Matrix);
        let before = ed.project().rsf().unwrap();
        let revision = ed.doc.revision();
        for (attr, pair) in [(b, true), (a, false), (a, true), (b, false)] {
            ed.matrix_mode(attr, pair);
            assert_eq!(ed.catalog.projection, attr);
            assert_eq!(
                ed.catalog.mode,
                if pair {
                    ProjectionMode::Pair
                } else {
                    ProjectionMode::Grid
                }
            );
        }
        assert_eq!(ed.doc.revision(), revision);
        assert_eq!(ed.project().rsf().unwrap(), before);
    }
    fn setup() -> (Session, Draft, [Id; 3]) {
        let mut p = Project::demo();
        let a = p.add_catalog("Роли").unwrap();
        let b = p.add_catalog("Документы").unwrap();
        let x = p.add_item(a, -1, "Эксперт").unwrap();
        let y = p.add_item(b, -1, "Счёт").unwrap();
        let ids =
            ["Вход", "Выход", "Исполнители"].map(|s| p.add_column(a, s, "ElementList", b).unwrap());
        p.db.link(ids[0], x, y, Some("Согласование")).unwrap();
        p.db.link(ids[1], x, y, Some("")).unwrap();
        let doc = Session::new(p, true);
        let d = Draft::new(&doc, ids[0]);
        (doc, d, ids)
    }
    #[test]
    fn search_never_hides_a_marked_row_from_confirmation() {
        let (doc, mut d, [a, b, c]) = setup();
        d.marked.extend([a, b]);
        d.query = format!("Документы #{c}");
        assert_eq!(d.visible(), [2]);
        d.review(&doc).unwrap();
        assert_eq!(d.visible(), [0, 1]);
        assert!(d.guard());
        assert_eq!(d.visible(), [2]);
    }
    #[test]
    fn stale_confirmation_cannot_remove_data() {
        let (mut doc, mut d, [a, ..]) = setup();
        d.marked.insert(a);
        d.review(&doc).unwrap();
        doc.edit("Правка", |p| p.add_catalog("Работа")).unwrap();
        assert!(d.apply(&mut doc).is_err());
        assert!(doc.project().db.attribute(a).is_some());
    }
    #[test]
    fn deletion_is_one_undo_step_and_requires_review() {
        let (mut doc, mut d, [a, b, c]) = setup();
        d.marked.extend([a, b]);
        assert!(d.apply(&mut doc).is_err());
        let before = doc.project().rsf().unwrap();
        d.review(&doc).unwrap();
        d.apply(&mut doc).unwrap();
        assert_eq!(doc.project().db.matrix_info()[0].attribute, c);
        assert!(doc.undo());
        assert_eq!(doc.project().rsf().unwrap(), before);
        assert!(doc.redo());
        assert_eq!(doc.project().db.matrix_info().len(), 1);
    }
}
