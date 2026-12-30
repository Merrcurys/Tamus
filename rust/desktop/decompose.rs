use super::*;
use crate::desktop::picker::OptionsMenu as _;
mod list;
use tamus::decomposition::{self as plan, Layout};

#[derive(Clone)]
pub(super) struct Form {
    parent: Id,
    pub(super) block: Id,
    pub(super) notation: Notation,
    layout: Layout,
    order: plan::Order,
    focus: Option<usize>,
    paste_until: Option<f64>,
    feedback: Option<(String, bool)>,
    pub(super) destination: tabs::Destination,
    pub count: usize,
    names: Vec<String>,
    fresh: bool,
}
impl Editor {
    pub(super) fn descend(&mut self, block: Id, notation: Notation) {
        self.descend_as(block, notation, tabs::Destination::Here);
    }
    pub(super) fn descend_as(
        &mut self,
        block: Id,
        notation: Notation,
        destination: tabs::Destination,
    ) {
        if self.project().page(block).is_some_and(Page::has_content) {
            self.show_destination(block, destination);
            return;
        }
        let Some(sheet) = self.doc.page() else { return };
        if !sheet.block(block).is_some_and(|b| b.process()) {
            return;
        }
        self.dialog = Some(Dialog::Decompose(Form {
            parent: sheet.id,
            block,
            notation,
            destination,
            count: plan::DEFAULT,
            names: vec![String::new(); plan::MAX],
            fresh: true,
            order: plan::Order::default(),
            focus: None,
            paste_until: None,
            feedback: None,
            layout: if notation == Notation::Idef0 {
                Layout::Stairs
            } else {
                Layout::Grid
            },
        }));
    }
    #[cfg(feature = "screenshot")]
    pub(super) fn test_decompose(&mut self) {
        if let Some(m) = self.doc.model()
            && let Some(n) = m.tree().into_iter().find(|n| {
                m.pages
                    .get(&n.parent)
                    .and_then(|d| d.block(n.id))
                    .is_some_and(|b| b.process())
                    && m.pages.get(&n.id).is_none_or(|d| !d.has_content())
            })
        {
            self.go(n.parent, Some(Selection::Block(n.id)));
            self.activate();
        }
    }
    pub(super) fn decomposition_dialog(&mut self, ui: &mut Ui, f: &mut Form) -> bool {
        let Some(block) = self.project().page(f.parent).and_then(|p| p.block(f.block)) else {
            return false;
        };
        let Some(m) = self.project().model(f.parent) else {
            return false;
        };
        let area = m
            .pages
            .get(&f.block)
            .map(Page::area)
            .unwrap_or_else(|| m.new_sheet(f.block, f.notation).area());
        let w = (ui.ctx().screen_rect().width() - 72.).clamp(625., 837.);
        let h = (ui.ctx().screen_rect().height() - 283.).clamp(197., 322.);
        ui.set_width(w);
        f.receive_names(ui);
        ui.horizontal(|ui| {
            ui.heading("Декомпозиция");
            ui.add(egui::Label::new(RichText::new(&block.name).color(palette().muted)).truncate())
                .on_hover_text(&block.name);
        });
        ui.horizontal(|ui| {
            ui.label("Тип");
            for n in [Notation::Idef0, Notation::Dfd, Notation::Dfds] {
                ui.selectable_value(&mut f.notation, n, n.title());
            }
            ui.add_space(12.);
            ui.label("Расположение");
            for layout in [Layout::Stairs, Layout::Grid] {
                ui.selectable_value(&mut f.layout, layout, layout.title());
            }
            if (f.layout == Layout::Grid && f.count > 2) || f.count > 6 {
                ui.add_space(6.);
                egui::ComboBox::from_id_salt("numbering")
                    .selected_text(f.order.title())
                    .width(124.)
                    .choices(ui, crate::desktop::theme::Glyph::Check, |ui| {
                        for order in [plan::Order::Columns, plan::Order::Rows] {
                            ui.selectable_value(&mut f.order, order, order.title());
                        }
                    })
                    .response
                    .on_hover_text(
                        "Порядок номеров. При импорте IDL Ramus сортирует блоки по столбцам.",
                    );
            }
        });
        ui.horizontal(|ui| {
            ui.label(bold("Блоки", 14.));
            if ui
                .add_enabled(f.count > plan::MIN, egui::Button::new("−"))
                .clicked()
            {
                f.count -= 1;
            }
            ui.add(
                egui::DragValue::new(&mut f.count)
                    .range(plan::MIN..=plan::MAX)
                    .speed(0.18),
            );
            if ui
                .add_enabled(f.count < plan::MAX, egui::Button::new("+"))
                .clicked()
            {
                f.count += 1;
            }
            ui.add_space(9.);
            for n in 2..=6 {
                ui.selectable_value(&mut f.count, n, n.to_string());
            }
            if let Some((note, error)) = &f.feedback {
                let color = if *error {
                    palette().amber
                } else {
                    palette().ocean
                };
                ui.add(egui::Label::new(RichText::new(note).color(color)).truncate())
                    .on_hover_text(note);
            } else if f.notation == Notation::Idef0 {
                ui.label(subtle("Для IDEF0 обычно 3–6 блоков"));
            }
        });
        ui.separator();
        let split = (w * 0.42).max(265.);
        let mut hovered = None;
        let mut editing_name = false;
        let focus = f.focus.take();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(split, h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(split);
                    f.list_button(ui);
                    egui::ScrollArea::vertical()
                        .id_salt("decomposition-names")
                        .auto_shrink([false, false])
                        .max_height(h - 30.)
                        .show(ui, |ui| {
                            for (n, title) in f.names.iter_mut().take(f.count).enumerate() {
                                ui.horizontal(|ui| {
                                    ui.add_sized(
                                        vec2(24., 26.),
                                        egui::Label::new(
                                            bold((n + 1).to_string(), 14.).color(palette().accent),
                                        ),
                                    );
                                    let next = ui.add(
                                        egui::TextEdit::singleline(title)
                                            .id(Form::name_id(f.block, n))
                                            .hint_text(format!("Процесс {}", n + 1))
                                            .desired_width(ui.available_width() - 10.),
                                    );
                                    if next.changed() {
                                        f.feedback = None;
                                    }
                                    if next.gained_focus() || next.changed() {
                                        f.paste_until = None;
                                    }
                                    if focus == Some(n) {
                                        next.request_focus();
                                        next.scroll_to_me(Some(egui::Align::Center));
                                    }
                                    if next.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                                    {
                                        editing_name = true;
                                        if n + 1 < f.count {
                                            f.focus = Some(n + 1);
                                            ui.ctx().request_repaint();
                                        }
                                    }
                                    if next.hovered() || next.has_focus() {
                                        hovered = Some(n);
                                    }
                                });
                            }
                        });
                },
            );
            let (r, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), h), egui::Sense::hover());
            let pen = ui.painter();
            pen.rect_filled(r, 7., palette().board);
            let scale = ((r.width() - 28.) / area.w as f32).min((r.height() - 28.) / area.h as f32);
            let sheet = egui::Rect::from_center_size(
                r.center(),
                vec2(area.w as f32, area.h as f32) * scale,
            );
            pen.rect_filled(
                sheet.translate(vec2(1., 2.)),
                0.,
                Color::from_black_alpha(20),
            );
            pen.rect_filled(sheet, 1., palette().paper);
            if let Ok(rects) = f.layout.boxes_in(area, f.count, f.order) {
                for (i, b) in rects.iter().enumerate() {
                    let r = egui::Rect::from_min_size(
                        sheet.min + vec2(b.x as f32, b.y as f32) * scale,
                        vec2(b.w as f32, b.h as f32) * scale,
                    );
                    let item = ui
                        .interact(r, ui.id().with(("preview-slot", i)), egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(if f.names[i].trim().is_empty() {
                            format!("Назвать процесс {}", i + 1)
                        } else {
                            f.names[i].clone()
                        });
                    if item.clicked() {
                        f.focus = Some(i);
                        ui.ctx().request_repaint();
                    }
                    let active = hovered == Some(i) || item.hovered();
                    let radius = if f.notation != Notation::Dfd { 1. } else { 5. };
                    pen.rect(
                        r,
                        radius,
                        if active {
                            palette().accent
                        } else {
                            palette().select
                        },
                        Stroke::new(1.2_f32, palette().accent),
                        StrokeKind::Inside,
                    );
                    pen.text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        (i + 1).to_string(),
                        bold_font(13.),
                        if active {
                            palette().paper
                        } else {
                            palette().accent
                        },
                    );
                }
            }
        });
        ui.separator();
        let enter = !f.fresh
            && !editing_name
            && ui.input(|i| i.key_pressed(Key::Enter))
            && !ui.ctx().wants_keyboard_input();
        f.fresh = false;
        let mut create = false;
        let mut blank = false;
        let mut cancel = false;
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("decomposition-destination")
                .width(173.)
                .selected_text(f.destination.title())
                .choices(ui, crate::desktop::theme::Glyph::Tree, |ui| {
                    for dest in [
                        tabs::Destination::Here,
                        tabs::Destination::New,
                        tabs::Destination::Inner,
                    ] {
                        ui.selectable_value(&mut f.destination, dest, dest.title());
                    }
                })
                .response
                .on_hover_text("Где открыть дочерний лист");
            if ui
                .button("Из шаблона…")
                .on_hover_text("Выбрать готовый рисунок для этого типа диаграммы")
                .clicked()
            {
                match self.open_templates(Some(f.clone())) {
                    Ok(()) => cancel = true,
                    Err(e) => f.feedback = Some((format!("{e:#}"), true)),
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                create = primary(ui, "Создать").clicked() || enter;
                cancel |= ui.button("Отмена").clicked();
                blank = ui
                    .button("Пустой лист")
                    .on_hover_text("Перенести только граничные стрелки")
                    .clicked();
            });
        });
        if create || blank {
            let result = self.doc.edit("Декомпозиция", |p| {
                if blank {
                    p.decompose(f.parent, f.block, f.notation)
                } else {
                    let ids = p.decompose_ordered(
                        f.parent,
                        f.block,
                        f.notation,
                        f.layout,
                        f.order,
                        &f.names[..f.count],
                    )?;
                    self.prefs.options.new_blocks(p, f.block, &ids);
                    Ok(())
                }
            });
            if self.result(result).is_some() {
                self.show_destination(f.block, f.destination);
            }
            return false;
        }
        !cancel
    }
}
