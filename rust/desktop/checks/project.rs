//! Collect the project once per edit and only paint the rows in view.
//! The query is local to this view and survives a round trip to a sheet.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Group {
    #[default]
    All,
    Sheet,
    Block,
    Arrow,
}

struct Row {
    group: Group,
    origin: String,
    title: String,
    search: String,
    issue: Issue,
}

impl Row {
    fn summary(&self) -> String {
        format!(
            "{} · {} · {} — {}\n{}",
            self.issue.severity.title(),
            self.origin,
            self.title,
            self.issue.message,
            self.issue.rule.advice()
        )
    }
}

#[derive(Default)]
pub(super) struct Review {
    revision: Option<u64>,
    group: Group,
    query: String,
    rows: Vec<Row>,
    visible: Vec<usize>,
}

impl Review {
    fn refresh(&mut self, doc: &Session) -> bool {
        if self.revision == Some(doc.revision()) {
            return false;
        }
        self.revision = Some(doc.revision());
        self.rows.clear();
        for model in &doc.project().models {
            let nodes: BTreeMap<_, _> = model.tree().into_iter().map(|n| (n.id, n)).collect();
            for issue in model.issues() {
                let page = &model.pages[&issue.page];
                let node = nodes.get(&issue.page);
                let mut origin = model.name.clone();
                if let Some(n) = node {
                    origin = if model.name.trim() == n.name.trim() {
                        format!("{}   {}", n.code, n.name)
                    } else {
                        format!("{}   {}   ·   {}", n.code, n.name, model.name)
                    };
                }
                let (group, title) = if let Some(b) = issue.object.and_then(|id| page.block(id)) {
                    (
                        Group::Block,
                        if !b.name.trim().is_empty()
                            && (node.is_some_and(|n| n.name.trim() == b.name.trim())
                                || issue.message.contains(&format!("«{}»", b.name)))
                        {
                            "Блок".to_owned()
                        } else if b.name.trim().is_empty() {
                            "Блок без названия".to_owned()
                        } else {
                            format!("Блок «{}»", b.name)
                        },
                    )
                } else if let Some(a) = issue.object.and_then(|id| page.arrow(id)) {
                    let name = match issue.end {
                        Some(0) => "Начало стрелки",
                        Some(1) => "Конец стрелки",
                        _ => "Стрелка",
                    };
                    (
                        Group::Arrow,
                        if a.name.trim().is_empty() {
                            format!("{name} без названия")
                        } else {
                            format!("{name} «{}»", a.name)
                        },
                    )
                } else {
                    (Group::Sheet, "Лист".to_owned())
                };
                let search = format!(
                    "{origin} {title} {} {} {}",
                    issue.severity.title(),
                    issue.message,
                    issue.rule.advice()
                )
                .to_lowercase();
                self.rows.push(Row {
                    group,
                    origin,
                    title,
                    search,
                    issue,
                });
            }
        }
        self.rows
            .sort_by_key(|r| r.issue.severity == Severity::Hint);
        self.filter();
        true
    }

    fn filter(&mut self) {
        let query = self.query.to_lowercase();
        let words = query.split_whitespace().collect::<Vec<_>>();
        self.visible = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                (self.group == Group::All || self.group == r.group)
                    && words.iter().all(|word| r.search.contains(word))
            })
            .map(|(i, _)| i)
            .collect();
    }

    fn copy(&self) -> String {
        self.visible
            .iter()
            .map(|&i| self.rows[i].summary())
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

impl Editor {
    pub(in crate::desktop) fn project_issues(&mut self, ui: &mut Ui) {
        let review = &mut self.checks.project;
        let mut reset = review.refresh(&self.doc);
        let mut copy = false;
        let mut issue = None;
        ui.horizontal(|ui| {
            ui.heading("Проверка моделей");
            ui.label(subtle(format!(
                "{} из {}",
                review.visible.len(),
                review.rows.len()
            )));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                copy = ui
                    .add_enabled(
                        !review.visible.is_empty(),
                        egui::Button::new("Скопировать список"),
                    )
                    .on_hover_text("Скопировать замечания и рекомендации с учётом фильтра")
                    .clicked();
            });
        });
        if review.rows.is_empty() {
            ui.add_space(12.);
            ui.label(bold("В проекте нет замечаний", 16.).color(palette().ocean));
            ui.label(subtle(MANUAL));
            return;
        }
        ui.add_space(8.);
        let mut change = false;
        ui.horizontal_wrapped(|ui| {
            change |= ui
                .add(
                    egui::TextEdit::singleline(&mut review.query)
                        .desired_width((ui.available_width() * 0.43).clamp(148., 470.))
                        .hint_text("Лист, объект или текст замечания"),
                )
                .changed();
            if !review.query.is_empty() && ui.button("×").on_hover_text("Очистить фильтр").clicked()
            {
                review.query.clear();
                change = true;
            }
            for (g, label) in [
                (Group::All, "Все"),
                (Group::Sheet, "Листы"),
                (Group::Block, "Блоки"),
                (Group::Arrow, "Стрелки"),
            ] {
                change |= ui.selectable_value(&mut review.group, g, label).changed();
            }
        });
        if change {
            review.filter();
            reset = true;
        }
        ui.add_space(5.);
        ui.separator();
        if review.visible.is_empty() {
            ui.label("По заданным условиям ничего не найдено");
        }
        let mut scroll = ScrollArea::vertical().id_salt("project review");
        if reset {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show_rows(ui, 76., review.visible.len(), |ui, range| {
            for i in range {
                let row = &review.rows[review.visible[i]];
                let (r, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 76.), egui::Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, row.summary())
                });
                let p = ui.painter();
                p.rect_filled(
                    r,
                    6.,
                    if response.hovered() {
                        palette().select
                    } else {
                        palette().paper
                    },
                );
                issue_symbol(p, r.left_center() + vec2(18., 0.), &row.issue);
                let start = r.left_top() + vec2(38., 0.);
                let right = r.right() - 12.;
                label_at(
                    ui,
                    start + vec2(0., 15.),
                    right,
                    &format!(
                        "{}   ·   {}   ·   {}",
                        row.issue.severity.title(),
                        row.origin,
                        row.title
                    ),
                    13.,
                    false,
                    palette().muted,
                );
                label_at(
                    ui,
                    start + vec2(0., 38.),
                    right,
                    &row.issue.message,
                    15.,
                    true,
                    palette().ink,
                );
                label_at(
                    ui,
                    start + vec2(0., 60.),
                    right,
                    row.issue.rule.advice(),
                    13.,
                    false,
                    palette().muted,
                );
                if response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(row.summary())
                    .clicked()
                {
                    issue = Some(row.issue.clone());
                }
            }
        });
        if copy {
            ui.ctx().copy_text(review.copy());
            self.notify("Замечания и рекомендации скопированы");
        }
        if let Some(issue) = issue {
            self.jump_issue(issue, false);
            self.checks.scroll = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters_and_copies_only_visible_results_rebuilding_after_an_edit_or_undo() {
        let mut doc = Session::new(Project::demo(), true);
        let page = doc.page_id();
        let mut review = Review::default();
        assert!(review.refresh(&doc));
        let initial = review.rows.len();
        doc.edit("Проверка", |p| {
            let d = p.page_mut(page).unwrap();
            d.blocks[0].name.clear();
            d.arrows[0].name.clear();
            Ok(())
        })
        .unwrap();
        assert!(review.refresh(&doc));
        assert!(!review.refresh(&doc));
        assert!(review.rows.len() >= initial + 2);
        review.query = "A-0".into();
        review.group = Group::Arrow;
        review.filter();
        assert_eq!(review.visible.len(), 1);
        let copy = review.copy();
        assert!(copy.contains("Не задано имя потока") && copy.contains(Rule::FlowName.advice()));
        assert!(!copy.contains("название блока"));
        review.group = Group::Block;
        review.query = "НАЗВАНИЕ  блока".into();
        review.filter();
        assert_eq!(review.visible.len(), 1);
        assert!(review.copy().contains("Не задано название блока"));
        assert!(doc.undo());
        assert!(review.refresh(&doc));
        assert!(review.visible.is_empty());
        assert_eq!(review.rows.len(), initial);
    }
}
