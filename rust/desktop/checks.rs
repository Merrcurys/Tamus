//! Validation of the active sheet. Keep the results until either the sheet
//! or the actual project changes. Panning and selection are intentionally cheap.
use super::*;
use egui::{Align, Frame, Layout, Margin, ScrollArea, TopBottomPanel};
use tamus::validate::{Issue, Rule, Severity};

mod project;

const MANUAL: &str = "Смысловую корректность диаграммы проверьте вручную.";

fn issue_symbol(p: &egui::Painter, c: Pos2, issue: &Issue) {
    if issue.severity == Severity::Hint {
        let color = palette().accent;
        let pen = Stroke::new(1.5_f32, color);
        p.circle_stroke(c, 7., pen);
        p.line_segment([c, c + vec2(0., 4.)], pen);
        p.circle_filled(c - vec2(0., 3.), 1., color);
    } else {
        symbol(p, c, false, palette().amber);
    }
}

#[derive(Default)]
pub(super) struct Sheet {
    pub open: bool,
    pub reveal_port: Option<(Id, usize)>,
    key: Option<(Id, u64)>,
    rows: Vec<Issue>,
    current: Option<usize>,
    scroll: bool,
    project: project::Review,
}

pub(super) fn target(page: &Page, issue: &Issue) -> Option<Selection> {
    let id = issue.object?;
    if page.block(id).is_some() {
        Some(Selection::Block(id))
    } else {
        page.arrow(id).map(|_| Selection::Arrow(id))
    }
}

fn symbol(p: &egui::Painter, c: Pos2, ok: bool, color: Color) {
    let pen = Stroke::new(1.5_f32, color);
    if ok {
        p.circle_stroke(c, 7., pen);
        p.line(
            vec![c + vec2(-3.6, 0.), c + vec2(-1., 2.6), c + vec2(3.8, -2.6)],
            pen,
        );
    } else {
        p.add(egui::Shape::closed_line(
            vec![c + vec2(0., -7.7), c + vec2(8., 6.), c + vec2(-8., 6.)],
            pen,
        ));
        p.line_segment([c + vec2(0., -2.6), c + vec2(0., 1.1)], pen);
        p.circle_filled(c + vec2(0., 3.4), 0.95, color);
    }
}

impl Sheet {
    pub fn refresh(&mut self, doc: &Session) {
        let key = (doc.page_id(), doc.revision());
        if self.key != Some(key) {
            self.rows = doc.model().map_or_else(Vec::new, |m| m.page_issues(key.0));
            self.key = Some(key);
            self.current = None;
            self.scroll = true;
        }
    }

    pub fn badge(&mut self, ui: &mut Ui) {
        let ok = self.rows.is_empty();
        let hints_only = !ok && self.rows[0].severity == Severity::Hint;
        let (label, color) = if ok {
            ("Ошибок нет".to_owned(), palette().ocean)
        } else if hints_only {
            (format!("Подсказки · {}", self.rows.len()), palette().accent)
        } else {
            (format!("Замечания · {}", self.rows.len()), palette().amber)
        };
        let galley = ui
            .painter()
            .layout_no_wrap(label.clone(), bold_font(13.), color);
        let (r, response) =
            ui.allocate_exact_size(vec2(galley.size().x + 56., 26.), egui::Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
        if response.clicked() {
            self.open = !self.open;
        }
        let p = ui.painter();
        if self.open || response.hovered() {
            p.rect_filled(r, 5., color.gamma_multiply(0.10));
        }
        let center = r.left_center() + vec2(14., 0.);
        if let Some(first) = self.rows.first() {
            issue_symbol(p, center, first);
        } else {
            symbol(p, center, true, color);
        }
        p.galley(
            r.left_center() + vec2(29., -galley.size().y * 0.5),
            galley,
            color,
        );
        let c = r.right_center() - vec2(12., 0.);
        let y = if self.open { -2. } else { 2. };
        p.line(
            vec![c + vec2(-4., y), c - vec2(0., y), c + vec2(4., y)],
            Stroke::new(1.5_f32, color),
        );
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if self.open {
                "Свернуть проверку листа"
            } else {
                "Открыть проверку листа  ·  F8 — следующее замечание\nСмысловую корректность диаграммы проверьте вручную."
            });
    }
}

fn action(rule: Rule) -> Option<&'static str> {
    match rule {
        Rule::BlockName | Rule::FlowName => Some("Задать имя"),
        Rule::ActionName
        | Rule::FlowForm
        | Rule::ObjectName
        | Rule::GenericLabel
        | Rule::DuplicateAction => Some("Изменить имя"),
        Rule::HiddenLabel | Rule::BrokenLine | Rule::NotationObject => Some("Свойства"),
        Rule::MissingControl | Rule::MissingOutput | Rule::DfdOutput | Rule::ReviewInput => {
            Some("Провести стрелку")
        }
        Rule::DfdNoProcess | Rule::EmptyPage => Some("Добавить блок"),
        Rule::MissingContinuation => Some("Сопоставить…"),
        Rule::SideMismatch => Some("Связи с листами"),
        Rule::BlockOutside => Some("Вернуть на лист"),
        Rule::Diagonal | Rule::BlockCrossing => Some("Перестроить"),
        _ => None,
    }
}

fn tip(issue: &Issue) -> String {
    let extra = match issue.end {
        Some(0) => " · начало стрелки",
        Some(1) => " · конец стрелки",
        _ => "",
    };
    format!(
        "{} · {}{}\n{}",
        issue.severity.title(),
        issue.message,
        extra,
        issue.rule.advice()
    )
}

impl Editor {
    pub(super) fn step_issue(&mut self, backwards: bool) {
        self.checks.open = true;
        self.checks.refresh(&self.doc);
        let count = self.checks.rows.len();
        if count == 0 {
            return;
        }
        let i = match (self.checks.current, backwards) {
            (Some(i), true) => (i + count - 1) % count,
            (Some(i), false) => (i + 1) % count,
            (None, true) => count - 1,
            (None, false) => 0,
        };
        self.jump_issue(self.checks.rows[i].clone(), false);
        self.checks.scroll = true;
    }

    fn jump_issue(&mut self, issue: Issue, assist: bool) {
        let Some(page) = self.project().page(issue.page) else {
            return;
        };
        let selection = target(page, &issue);
        let location = issue.location(page);
        self.flow = None;
        self.checks.reveal_port = None;
        self.go(issue.page, selection);
        self.checks.open = true;
        self.checks.refresh(&self.doc);
        self.checks.current = self.checks.rows.iter().position(|row| row == &issue);
        match (selection, location) {
            (Some(object), Some(spot)) => self.canvas.locate_at(object, spot),
            (None, _) => self.canvas.fit(),
            _ => {}
        }
        if !assist {
            return;
        }
        match issue.rule {
            Rule::HiddenLabel | Rule::BrokenLine | Rule::NotationObject => self.open_properties(),
            Rule::BlockName
            | Rule::FlowName
            | Rule::ActionName
            | Rule::FlowForm
            | Rule::ObjectName
            | Rule::GenericLabel
            | Rule::DuplicateAction => {
                self.open_properties();
                self.focus_name = true;
            }
            Rule::MissingControl | Rule::MissingOutput | Rule::ReviewInput | Rule::DfdOutput => {
                if let Some(Selection::Block(id)) = selection {
                    let side = match issue.rule {
                        Rule::MissingControl => Side::Top,
                        Rule::ReviewInput => Side::Left,
                        _ => Side::Right,
                    };
                    self.canvas.begin_arrow(End::Block(id, side, 0.5));
                    self.notify("Укажите другой конец стрелки  ·  Esc — отменить");
                }
            }
            Rule::DfdNoProcess | Rule::EmptyPage => {
                self.canvas.select_tool(Tool::Block(3));
                self.notify("Укажите место для блока  ·  Esc — отменить");
            }
            Rule::MissingContinuation => {
                if let Some((id, end)) = issue.object.zip(issue.end) {
                    self.open_pair(tamus::hierarchy::Port::new(issue.page, id, end));
                }
            }
            Rule::SideMismatch => {
                self.open_properties();
                self.checks.reveal_port = issue.object.zip(issue.end);
            }
            rule if rule.can_repair() => {
                let Some(_) = self.edit("Исправление на листе", |p| {
                    p.model_mut(issue.page).context("Нет листа")?.repair(&issue)
                }) else {
                    return;
                };
                self.checks.refresh(&self.doc);
                if let Some(object) = selection {
                    self.canvas.locate(object);
                }
                self.notify("Исправлено  ·  Ctrl+Z — отменить");
            }
            _ => {}
        }
    }

    pub(super) fn sheet_issues(&mut self, ctx: &Context) {
        let mut pick = None;
        let mut step = None;
        let mut all = false;
        TopBottomPanel::bottom("sheet-issues")
            .show_separator_line(false)
            .resizable(true)
            .default_height(147.)
            .height_range(90. ..=(ctx.screen_rect().height() * 0.42).max(100.))
            .frame(
                Frame::NONE
                    .corner_radius(16.)
                    .outer_margin(Margin::symmetric(9, 4))
                    .fill(palette().paper)
                    .inner_margin(Margin::symmetric(14, 6))
                    .stroke(Stroke::new(1_f32, palette().line)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let profile = match self.doc.page().map(|p| p.notation) {
                        Some(Notation::Idef0) => {
                            "IDEF0 · Р 50.1.028-2001 и ISO/IEC/IEEE 31320-1:2012"
                        }
                        Some(Notation::Dfd) => {
                            "DFD Гейна — Сарсона · ГОСТ 19.701-90 и ГОСТ 34332.5-2021"
                        }
                        _ => "DFDS · связи ролей и потоков",
                    };
                    ui.label(bold("Проверка листа", 14.))
                        .on_hover_text(format!("{profile}\n{MANUAL}"));
                    let count = self.checks.rows.len();
                    if count > 0 {
                        let errors = self
                            .checks
                            .rows
                            .partition_point(|i| i.severity == Severity::Error);
                        if errors > 0 {
                            ui.label(
                                bold(format!("Ошибки · {errors}"), 13.).color(palette().amber),
                            );
                        }
                        if count > errors {
                            ui.label(
                                bold(format!("Подсказки · {}", count - errors), 13.)
                                    .color(palette().accent),
                            );
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("×").on_hover_text("Свернуть").clicked() {
                            self.checks.open = false;
                        }
                        all = ui.link("Проверить весь проект").clicked();
                        if count > 0 {
                            ui.separator();
                            if ui
                                .button("↓")
                                .on_hover_text("Следующее замечание  ·  F8")
                                .clicked()
                            {
                                step = Some(false);
                            }
                            if ui
                                .button("↑")
                                .on_hover_text("Предыдущее замечание  ·  Shift+F8")
                                .clicked()
                            {
                                step = Some(true);
                            }
                        }
                    });
                });
                ui.separator();
                if self.checks.rows.is_empty() {
                    ui.label(RichText::new("На этом листе ошибок нет").color(palette().ocean));
                    ui.label(subtle(MANUAL));
                    return;
                }
                let d = self.doc.page().unwrap();
                ui.spacing_mut().item_spacing.y = 2.;
                let mut list = ScrollArea::vertical()
                    .id_salt(("sheet-errors", d.id))
                    .auto_shrink([false, false]);
                if self.checks.scroll {
                    let index = self.checks.current.unwrap_or_default();
                    list = list.vertical_scroll_offset(index.saturating_sub(1) as f32 * 29.);
                    self.checks.scroll = false;
                }
                list.show_rows(ui, 27., self.checks.rows.len(), |ui, range| {
                    for i in range {
                        let issue = &self.checks.rows[i];
                        let selection = target(d, issue);
                        let active =
                            self.checks.current == Some(i) && self.doc.selected() == selection;
                        let (r, _) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 27.),
                            egui::Sense::hover(),
                        );
                        let mut click = r;
                        let button = action(issue.rule);
                        if button.is_some() {
                            click.max.x -= 155.;
                        }
                        let response =
                            ui.interact(click, ui.id().with(("issue", i)), egui::Sense::click());
                        let p = ui.painter();
                        if active || response.hovered() {
                            p.rect_filled(
                                r,
                                4.,
                                if active {
                                    palette().select
                                } else {
                                    palette().base
                                },
                            );
                        }
                        issue_symbol(p, r.left_center() + vec2(14., 0.), issue);
                        let what = match selection {
                            Some(Selection::Block(_)) => "Блок",
                            Some(Selection::Arrow(_)) if issue.end == Some(0) => "Начало",
                            Some(Selection::Arrow(_)) if issue.end == Some(1) => "Конец",
                            Some(Selection::Arrow(_)) => "Стрелка",
                            _ => "Лист",
                        };
                        label_at(
                            ui,
                            r.left_center() + vec2(34., 0.),
                            r.left() + 102.,
                            what,
                            13.,
                            false,
                            palette().muted,
                        );
                        label_at(
                            ui,
                            r.left_center() + vec2(110., 0.),
                            click.right() - 6.,
                            &issue.message,
                            14.,
                            false,
                            palette().ink,
                        );
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip(issue))
                        });
                        if response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(tip(issue))
                            .clicked()
                        {
                            pick = Some((issue.clone(), false));
                        }
                        if let Some(label) = button {
                            let area = egui::Rect::from_min_max(
                                pos2(click.right() + 3., r.top() + 1.),
                                r.right_bottom() - vec2(4., 1.),
                            );
                            if ui
                                .put(
                                    area,
                                    egui::Button::new(
                                        RichText::new(label).size(13.).color(palette().accent),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text(issue.rule.advice())
                                .clicked()
                            {
                                pick = Some((issue.clone(), true));
                            }
                        }
                    }
                });
            });
        if all {
            self.switch(View::Issues);
        } else if let Some(backwards) = step {
            self.step_issue(backwards);
        } else if let Some((issue, assist)) = pick {
            self.jump_issue(issue, assist);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn russian_naming_hints_refresh_in_the_panel() {
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        for name in [
            "Новый процесс",
            "Диспетчеризация",
            "Проверяет заявку",
            "Оператор",
            "Отчётность",
        ] {
            app.edit_page("Название", |d| d.blocks[0].name = name.into());
            app.checks.refresh(&app.doc);
            assert!(
                app.checks
                    .rows
                    .iter()
                    .any(|r| r.rule == Rule::ActionName && r.severity == Severity::Hint),
                "{name}"
            );
        }
        app.edit_page("Название", |d| {
            d.blocks[0].name = "Проверить заявку".into()
        });
        app.checks.refresh(&app.doc);
        assert!(app.checks.rows.is_empty());
    }
    #[test]
    fn updates_after_edit_undo_page_change_and_reopen() {
        let mut editor = Editor::new(Preferences::default());
        editor.request(Request::Demo);
        editor.checks.refresh(&editor.doc);
        assert!(editor.checks.rows.is_empty(), "{:?}", editor.checks.rows);
        let block = editor.doc.page().unwrap().blocks[0].id;
        let arrow = editor.doc.page().unwrap().arrows[0].id;
        editor.edit_page("Очистить заголовки", |d| {
            d.blocks[0].name.clear();
            d.arrows[0].name.clear();
        });
        editor.checks.refresh(&editor.doc);
        let targets = editor
            .checks
            .rows
            .iter()
            .map(|issue| target(editor.doc.page().unwrap(), issue))
            .collect::<Vec<_>>();
        assert_eq!(
            targets,
            vec![Some(Selection::Block(block)), Some(Selection::Arrow(arrow))]
        );
        assert!(editor.doc.undo());
        editor.checks.refresh(&editor.doc);
        assert!(editor.checks.rows.is_empty());
        editor.request(Request::New("Лист".into(), Notation::Idef0));
        editor.checks.refresh(&editor.doc);
        assert_eq!(editor.checks.rows.len(), 1);
        assert!(editor.checks.rows[0].object.is_none());
        editor.doc.mark_saved();
        editor.request(Request::Demo);
        editor.checks.refresh(&editor.doc);
        assert!(editor.checks.rows.is_empty());
    }
}
