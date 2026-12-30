use super::*;

impl Display {
    pub(in crate::desktop::catalog) fn heading(
        &self,
        ui: &mut Ui,
        db: &Database,
        slot: Slot,
        col: usize,
        width: f32,
    ) -> bool {
        let Slot::Section { index, closed } = slot else {
            return false;
        };
        let GroupRow::Header {
            field,
            depth,
            label,
            reference,
            count,
            ..
        } = &self.model.rows[index]
        else {
            return false;
        };
        let (r, hit) = ui.allocate_exact_size(vec2(width, 30.), egui::Sense::click());
        let pal = palette();
        let base = if depth % 2 == 0 { pal.select } else { pal.mint };
        let fg = if depth % 2 == 0 {
            pal.accent
        } else {
            pal.ocean
        };
        let p = ui.painter();
        p.rect_filled(r, 0., if hit.hovered() { pal.board } else { base });
        p.line_segment(
            [r.left_bottom(), r.right_bottom()],
            Stroke::new(1_f32, pal.line),
        );
        if col == 0 {
            let c = r.center();
            let a = if closed {
                [vec2(-2., -5.), vec2(3., 0.), vec2(-2., 5.)]
            } else {
                [vec2(-5., -2.), vec2(0., 3.), vec2(5., -2.)]
            };
            for pair in a.windows(2) {
                p.line_segment([c + pair[0], c + pair[1]], Stroke::new(1.7_f32, fg));
            }
        }
        let name = db
            .attribute(*field)
            .map_or("Поле", |a| a.get("ATTRIBUTE_NAME"));
        let value = if label.is_empty() {
            "Без значения"
        } else {
            label
        };
        let suffix = reference.map_or_else(String::new, |id| format!("  ·  #{id}"));
        let hit = if col == 1 {
            let left = r.left_center() + vec2(9. + (*depth).min(9) as f32 * 12., 0.);
            let s = format!("{name}  ·  {value}{suffix}");
            let digits = count.to_string();
            let w = digits.len() as f32 * 8. + 20.;
            let n = egui::Rect::from_center_size(
                r.right_center() - vec2(8. + w / 2., 0.),
                vec2(w, 20.),
            );
            p.rect_filled(n, 6., pal.paper);
            p.text(
                n.center(),
                egui::Align2::CENTER_CENTER,
                digits,
                bold_font(12.),
                fg,
            );
            label_at(ui, left, n.left() - 6., &s, 13.5, true, fg);
            hit.on_hover_text(format!("{s}\nЗаписей в группе  ·  {count}"))
        } else {
            hit
        };
        hit.on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    }
}
impl Panel {
    pub(in crate::desktop::catalog) fn summary(
        &mut self,
        ui: &mut Ui,
        db: &Database,
        q: Id,
        display: Option<&Display>,
    ) -> bool {
        let Some(s) = self.entries.get_mut(&q) else {
            return false;
        };
        let error = s.disk.as_ref().err().cloned().or_else(|| {
            if s.current.current().is_some() {
                self.cache
                    .as_ref()
                    .filter(|c| c.q == q)
                    .and_then(|c| c.model.as_ref().err())
                    .cloned()
            } else {
                None
            }
        });
        if let Some(reason) = error {
            ui.add(
                egui::Label::new(
                    RichText::new(format!("Настройки таблицы   ·   {reason}"))
                        .color(palette().danger),
                )
                .truncate(),
            )
            .on_hover_text(reason);
        }
        let Some(active) = s.current.current() else {
            return false;
        };
        let mut edit = false;
        let mut reset = false;
        let title = active.title(db);
        let compact = ui.available_width() < 715.;
        ui.horizontal_wrapped(|ui| {
            ui.label(bold("Группы", 13.).color(palette().accent));
            let old = s.current.active;
            ComboBox::from_id_salt(("classifier-group-choice", q))
                .width(if compact {
                    (ui.available_width() - 354.).clamp(100., 179.)
                } else {
                    (ui.available_width() * 0.32).clamp(132., 310.)
                })
                .truncate()
                .selected_text(&title)
                .choices(ui, crate::desktop::theme::Glyph::Tree, |ui| {
                    for (i, h) in s.current.views.iter().enumerate() {
                        ui.selectable_value(&mut s.current.active, Some(i), h.title(db));
                    }
                })
                .response
                .on_hover_text(title);
            if old != s.current.active {
                reset = true;
            }
            if ui.button("Настроить…").clicked() {
                edit = true;
            }
            if ui
                .button("К дереву")
                .on_hover_text("Показать базовую иерархию")
                .clicked()
            {
                s.current.active = None;
                reset = true;
            }
            if let Some(d) = display {
                let stats = if compact {
                    format!(
                        "Групп {}  ·  {} из {}",
                        d.model.groups,
                        d.unique.len(),
                        d.model.records
                    )
                } else {
                    format!(
                        "Групп {}   ·   Видно {} из {}",
                        d.model.groups,
                        d.unique.len(),
                        d.model.records
                    )
                };
                ui.add(egui::Label::new(subtle(stats)).truncate())
                .on_hover_text(
                    "Каждая запись учтена один раз, даже если встречается в нескольких группах.",
                );
            }
        });
        if reset {
            self.cache = None;
            ui.ctx().request_repaint();
        }
        edit
    }
}
