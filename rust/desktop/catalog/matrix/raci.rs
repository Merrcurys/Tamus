//! Optional read-only review of a RACI matrix. Other label vocabularies
//! are valid outside this check. Never rewrite a link or the block's owner.
use super::*;
use egui::{Label, Modifiers};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Roles {
    accountable: Vec<Id>,
    responsible: Vec<Id>,
    unrecognized: Vec<Id>,
    assigned: BTreeSet<Id>,
}
impl Roles {
    fn add(&mut self, role: Id, label: &str) {
        self.assigned.insert(role);
        let mut flags = 0u8;
        for token in label
            .split(|c: char| c.is_whitespace() || "/,;+".contains(c))
            .filter(|s| !s.is_empty())
        {
            let x = match token.to_ascii_uppercase().as_str() {
                "R" => 1,
                "A" => 2,
                "RA" | "AR" => 3,
                "C" => 4,
                "I" => 8,
                _ => {
                    self.unrecognized.push(role);
                    return;
                }
            };
            flags |= x;
        }
        if flags == 0 {
            self.unrecognized.push(role);
        }
        if flags & 1 != 0 {
            self.responsible.push(role);
        }
        if flags & 2 != 0 {
            self.accountable.push(role);
        }
    }
    fn issue(&self) -> String {
        let mut parts = Vec::new();
        if self.responsible.is_empty() {
            parts.push("Нет R".to_string());
        }
        match self.accountable.len() {
            0 => parts.push("Нет A".into()),
            1 => {}
            n => parts.push(format!("Назначено A · {n}")),
        }
        if !self.unrecognized.is_empty() {
            parts.push(format!("Проверить метки · {}", self.unrecognized.len()));
        }
        parts.join("   ·   ")
    }
}
struct Line {
    pair: (Id, Id),
    label: String,
    roles: String,
    issue: String,
    search: String,
}
pub(in crate::desktop) struct Review {
    attribute: Id,
    revision: u64,
    name: String,
    rows: Vec<Line>,
    flagged: usize,
    only_issues: bool,
    query: String,
}
fn names(db: &tamus::Database, ids: &[Id]) -> String {
    if ids.is_empty() {
        return "—".into();
    }
    let mut list = ids
        .iter()
        .take(6)
        .map(|id| db.label(*id))
        .collect::<Vec<_>>()
        .join(", ");
    if ids.len() > 6 {
        list.push_str(&format!(" и ещё {}", ids.len() - 6));
    }
    list
}
impl Review {
    fn new(doc: &Session, attribute: Id) -> Option<Self> {
        let db = &doc.project().db;
        let m = db
            .matrix_info()
            .into_iter()
            .find(|m| m.attribute == attribute)?;
        let columns = db.item_tree(m.right);
        let first = columns.first()?.0;
        let valid = columns.iter().map(|v| v.0).collect::<BTreeSet<_>>();
        let mut by_row = BTreeMap::<Id, Roles>::new();
        for r in db
            .rows("element_lists")
            .iter()
            .filter(|r| r.live() && r.attr() == attribute)
        {
            let (x, y) = (r.id("ELEMENT1_ID"), r.id("ELEMENT2_ID"));
            let row = by_row.entry(x).or_default();
            if valid.contains(&y) {
                row.add(y, r.get("CONNECTION_TYPE"));
            } else {
                row.unrecognized.push(y);
            }
        }
        let mut rows = Vec::new();
        for (x, _) in db.item_tree(m.left) {
            let r = by_row.remove(&x).unwrap_or_default();
            let issue = r.issue();
            let roles = format!(
                "R · {}     A · {}",
                names(db, &r.responsible),
                names(db, &r.accountable)
            );
            let label = format!("{}  ·  #{x}", db.label(x));
            let search = format!("{label} {roles} {issue}").to_lowercase();
            let preferred = r
                .unrecognized
                .iter()
                .find(|v| valid.contains(*v))
                .or_else(|| r.accountable.get(1))
                .copied();
            let col = preferred
                .or_else(|| {
                    if issue.is_empty() {
                        r.responsible.first().copied()
                    } else {
                        columns
                            .iter()
                            .find(|v| !r.assigned.contains(&v.0))
                            .map(|v| v.0)
                    }
                })
                .unwrap_or(first);
            rows.push(Line {
                pair: (x, col),
                label,
                roles,
                issue,
                search,
            });
        }
        let flagged = rows.iter().filter(|r| !r.issue.is_empty()).count();
        Some(Self {
            attribute,
            revision: doc.revision(),
            name: m.name,
            rows,
            flagged,
            only_issues: flagged > 0,
            query: String::new(),
        })
    }
    fn visible(&self) -> Vec<&Line> {
        let query = self.query.to_lowercase();
        self.rows
            .iter()
            .filter(|r| !self.only_issues || !r.issue.is_empty())
            .filter(|r| query.split_whitespace().all(|word| r.search.contains(word)))
            .collect()
    }
}
impl Editor {
    pub(in crate::desktop::catalog) fn raci_button(&mut self, ui: &mut Ui, a: Id, compact: bool) {
        let db = &self.doc.project().db;
        let enabled = db.attribute(a).is_some_and(|r| {
            r.get("ATTRIBUTE_NAME")
                .to_ascii_uppercase()
                .contains("RACI")
        }) || {
            let labels = db.matrix_labels(a);
            ["R", "A", "C", "I"]
                .iter()
                .all(|key| labels.iter().any(|s| s.eq_ignore_ascii_case(key)))
        };
        if enabled
            && ui
                .button(if compact {
                    "RACI"
                } else {
                    "Проверка RACI…"
                })
                .on_hover_text("Найти строки без исполнителя или с несколькими ответственными")
                .clicked()
        {
            self.open_raci(a);
        }
    }
    pub(in crate::desktop) fn open_raci(&mut self, a: Id) {
        if let Some(review) = Review::new(&self.doc, a) {
            self.dialog = Some(Dialog::Raci(Box::new(review)));
        } else {
            self.notify("Добавьте записи в классификатор ролей");
        }
    }
    fn focus_assignment(&mut self, d: &Review, pair: (Id, Id)) {
        if self.doc.revision() != d.revision {
            self.notify("Матрица изменилась. Откройте проверку заново.");
            return;
        }
        self.matrix_mode(d.attribute, false);
        self.catalog.grid = Cursor {
            attribute: Some(d.attribute),
            pair: Some(self.catalog.axes(d.attribute).orient(pair)),
            reveal: true,
            ..Default::default()
        };
    }
    pub(in crate::desktop) fn raci_dialog(&mut self, ui: &mut Ui, d: &mut Review) -> bool {
        let size = ui.ctx().screen_rect().size();
        let width = (size.x - 90.).clamp(430., 835.);
        ui.set_width(width);
        ui.horizontal(|ui| {
            ui.heading("Проверка RACI");
            ui.add(Label::new(subtle(&d.name)).truncate());
        });
        ui.label("Для каждой строки нужен хотя бы один исполнитель (R) и один ответственный за результат (A).");
        ui.label(subtle(
            "C и I необязательны. Совмещение ролей можно обозначить R/A. Щелчок откроет строку.",
        ));
        let input = ui.add_sized(
            [width, 26.],
            TextEdit::singleline(&mut d.query).hint_text("Найти задачу, роль или номер записи"),
        );
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            input.request_focus();
        }
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled(
                d.flagged > 0,
                egui::Checkbox::new(&mut d.only_issues, "Только замечания"),
            );
            ui.label(subtle(format!(
                "Строк · {}     С замечаниями · {}",
                d.rows.len(),
                d.flagged
            )));
        });
        let lines = d.visible();
        if lines.is_empty() {
            ui.label(subtle("Нет строк для показа."));
        }
        let mut selected = None;
        ScrollArea::vertical()
            .id_salt("raci")
            .max_height((size.y - 290.).clamp(100., 390.))
            .auto_shrink([false, true])
            .show_rows(ui, 49., lines.len(), |ui, range| {
                for n in range {
                    let line = lines[n];
                    let (r, s) = ui
                        .allocate_exact_size(vec2(ui.available_width(), 49.), egui::Sense::click());
                    let issue = if line.issue.is_empty() {
                        "Назначено"
                    } else {
                        &line.issue
                    };
                    let color = if line.issue.is_empty() {
                        palette().muted
                    } else {
                        palette().danger
                    };
                    if s.hovered() {
                        ui.painter().rect_filled(r, 5., palette().select);
                    }
                    let w = ui
                        .painter()
                        .layout_no_wrap(issue.to_owned(), egui::FontId::proportional(13.), color)
                        .size()
                        .x
                        .min(r.width() * 0.55);
                    let name_cut = label_at(
                        ui,
                        r.min + vec2(7., 13.),
                        r.right() - w - 16.,
                        &line.label,
                        14.,
                        true,
                        palette().ink,
                    );
                    let issue_cut = label_at(
                        ui,
                        pos2(r.right() - w - 8., r.top() + 13.),
                        r.right() - 5.,
                        issue,
                        13.,
                        false,
                        color,
                    );
                    let roles_cut = label_at(
                        ui,
                        r.min + vec2(7., 35.),
                        r.right() - 8.,
                        &line.roles,
                        13.,
                        false,
                        palette().muted,
                    );
                    if s.clicked() {
                        selected = Some(line.pair);
                    }
                    let response = s.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if name_cut || issue_cut || roles_cut {
                        response.on_hover_text(format!("{}\n{}\n{issue}", line.label, line.roles));
                    }
                }
            });
        if let Some(pair) = selected {
            self.focus_assignment(d, pair);
            return false;
        }
        ui.separator();
        !ui.button("Закрыть").clicked()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> (Editor, Id) {
        let p = tamus::templates::Example::Team.build().unwrap();
        let a = p.db.matrix_info()[0].attribute;
        let mut ed = Editor::new(Preferences::default());
        ed.doc = Session::new(p, true);
        ed.switch(View::Matrix);
        ed.select_data_source(a);
        (ed, a)
    }
    #[test]
    fn example_is_covered_and_manual_review_does_not_assign_block_owners() {
        let (mut ed, a) = sample();
        let before = ed.project().rsf().unwrap();
        let mut d = Review::new(&ed.doc, a).unwrap();
        assert_eq!(d.rows.len(), 4);
        assert_eq!(d.flagged, 0);
        assert!(!d.only_issues);
        d.query = "ТЕСТИРОВЩИК проверить".into();
        let list = d.visible();
        assert_eq!(list.len(), 1);
        let pair = list[0].pair;
        ed.focus_assignment(&d, pair);
        assert_eq!(ed.catalog.grid.pair, Some(pair));
        assert_eq!(before, ed.project().rsf().unwrap());
    }
    #[test]
    fn missing_responsible_and_multiple_approvers_or_unknown_labels_are_traceable() {
        let (mut ed, a) = sample();
        let m = ed.project().db.matrix_info().remove(0);
        let x = ed.project().db.item_tree(m.left)[0].0;
        let roles = ed.project().db.item_tree(m.right);
        ed.doc
            .edit("Назначения", |p| {
                p.db.set_matrix_cells(
                    a,
                    &[
                        ((x, roles[1].0), Some("A".into())),
                        ((x, roles[3].0), Some("Куратор".into())),
                    ]
                    .into(),
                )
            })
            .unwrap();
        let d = Review::new(&ed.doc, a).unwrap();
        assert!(d.only_issues);
        assert_eq!(d.visible().len(), 1);
        let r = d.visible()[0];
        assert_eq!(r.pair, (x, roles[3].0));
        assert!(
            r.issue.contains("Нет R")
                && r.issue.contains("Назначено A")
                && r.issue.contains("Проверить метки")
        );
        assert!(ed.doc.undo());
        let previous = ed.catalog.grid.pair;
        ed.focus_assignment(&d, r.pair);
        assert_eq!(ed.catalog.grid.pair, previous);
        assert_eq!(Review::new(&ed.doc, a).unwrap().flagged, 0);
    }
    #[test]
    fn combined_assignments_do_not_inflate_counts_or_match_words() {
        let mut r = Roles::default();
        r.add(1, "a / r");
        r.add(2, "r+i ; C");
        assert!(r.issue().is_empty());
        assert_eq!(r.responsible, [1, 2]);
        assert_eq!(r.accountable, [1]);
        r.add(3, "Risk");
        r.add(4, "A, Вход");
        r.add(5, "");
        assert_eq!(r.unrecognized, [3, 4, 5]);
        assert_eq!(r.accountable, [1]);
        assert_eq!(Roles::default().issue(), "Нет R   ·   Нет A");
    }
}
