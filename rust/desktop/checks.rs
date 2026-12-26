//! Validation of the active sheet. Keep the results until either the sheet
//! or the actual project changes. Panning and selection are intentionally cheap.
use super::*;
use egui::{Align, Frame, Layout, Margin, ScrollArea, TopBottomPanel};
use tamus::validate::Issue;

#[derive(Default)]
pub(super) struct Sheet {
    pub open: bool,
    key: Option<(Id, u64)>,
    rows: Vec<Issue>,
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
        }
    }

    pub fn badge(&mut self, ui: &mut Ui) {
        let ok = self.rows.is_empty();
        let label = if ok {
            "Ошибок нет".to_owned()
        } else {
            format!("Замечания · {}", self.rows.len())
        };
        let color = if ok { palette().ocean } else { palette().amber };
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
        symbol(p, r.left_center() + vec2(14., 0.), ok, color);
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
                "Открыть проверку листа"
            });
    }
}

impl Editor {
    pub(super) fn sheet_issues(&mut self, ctx: &Context) {
        let mut pick = None;
        let mut all = false;
        TopBottomPanel::bottom("sheet-issues")
            .resizable(true)
            .default_height(147.)
            .height_range(90. ..=(ctx.screen_rect().height() * 0.42).max(100.))
            .frame(
                Frame::NONE
                    .fill(palette().paper)
                    .inner_margin(Margin::symmetric(14, 6))
                    .stroke(Stroke::new(1_f32, palette().line)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(bold("Проверка листа", 14.));
                    let count = self.checks.rows.len();
                    if count > 0 {
                        ui.label(bold(count.to_string(), 13.).color(palette().amber));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("×").on_hover_text("Свернуть").clicked() {
                            self.checks.open = false;
                        }
                        all = ui.link("Проверить весь проект").clicked();
                    });
                });
                ui.separator();
                if self.checks.rows.is_empty() {
                    ui.label(RichText::new("На этом листе ошибок нет").color(palette().ocean));
                    return;
                }
                let d = self.doc.page().unwrap();
                ui.spacing_mut().item_spacing.y = 2.;
                ScrollArea::vertical()
                    .id_salt(("sheet-errors", d.id))
                    .auto_shrink([false, false])
                    .show_rows(ui, 27., self.checks.rows.len(), |ui, range| {
                        for i in range {
                            let issue = &self.checks.rows[i];
                            let selection = target(d, issue);
                            let active = selection.is_some() && self.doc.selected() == selection;
                            let (r, response) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 27.),
                                egui::Sense::click(),
                            );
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
                            symbol(p, r.left_center() + vec2(14., 0.), false, palette().amber);
                            let what = match selection {
                                Some(Selection::Block(_)) => "Блок",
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
                                r.right() - 6.,
                                &issue.message,
                                14.,
                                false,
                                palette().ink,
                            );
                            response.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    true,
                                    &issue.message,
                                )
                            });
                            if response
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(&issue.message)
                                .clicked()
                            {
                                pick = Some((issue.page, selection));
                            }
                        }
                    });
            });
        if all {
            self.switch(View::Issues);
        } else if let Some((page, sel)) = pick {
            self.canvas.select_tool(Tool::Select);
            self.go(page, sel);
            if sel.is_none() {
                self.canvas.fit();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
