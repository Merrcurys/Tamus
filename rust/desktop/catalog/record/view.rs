use super::*;
use egui::{Align, Layout, Rect as Area, Sense};
const HEIGHT: f32 = 54.;

fn excerpt(value: &str, limit: usize) -> &str {
    &value[..value.floor_char_boundary(value.len().min(limit))]
}
fn split(width: f32) -> f32 {
    (width * 0.33).clamp(128., 292.)
}
fn divider(ui: &Ui, r: Area, x: f32) {
    let s = Stroke::new(1.0_f32, palette().line);
    ui.painter()
        .line_segment([r.left_bottom(), r.right_bottom()], s);
    ui.painter()
        .line_segment([pos2(x, r.top()), pos2(x, r.bottom())], s);
}

impl Field {
    fn row(&self, ui: &mut Ui, width: f32, selected: bool) -> Option<Action> {
        let (r, _) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::hover());
        if !ui.is_rect_visible(r) {
            return None;
        }
        let pal = palette();
        let x = r.left() + split(width);
        let mut action = None;
        let mut right = r.right() - 7.;
        let mut extra = |icon: Glyph, help: &str, act: Action| {
            let area = Area::from_center_size(pos2(right - 14., r.center().y), Vec2::splat(28.));
            right -= 34.;
            let button = ui
                .interact(area, ui.id().with(("action", icon as u8)), Sense::click())
                .on_hover_text(help)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if button.clicked() {
                action = Some(act);
            }
            (area, icon, button.hovered())
        };
        let open = self.linked.map(|target| {
            extra(
                Glyph::Links,
                "Открыть связанную запись",
                Action::Link(target),
            )
        });
        let formula = self.formula.as_ref().map(|(target, code)| {
            let kind = if matches!(target, Target::Cell { .. }) {
                "Формула ячейки"
            } else {
                "Формула столбца"
            };
            extra(
                Glyph::Inspect,
                &format!("{kind}\n{}", excerpt(code, 1024)),
                Action::Formula(*target),
            )
        });
        let mut hit = r;
        hit.max.x = right + 2.;
        let body = ui.interact(
            hit,
            ui.id().with("value"),
            if self.edit {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let hovered = body.hovered();
        let bg = if hovered && self.edit {
            pal.select
        } else if selected {
            pal.base
        } else {
            pal.paper
        };
        ui.painter().rect_filled(r, 0., bg);
        divider(ui, r, x);
        if selected {
            ui.painter().rect_filled(
                Area::from_min_size(r.min, vec2(3., r.height() - 1.)),
                0.,
                pal.accent,
            );
        }
        let title = pos2(r.left() + 13., r.top() + 17.);
        label_at(
            ui,
            title,
            x - 8.,
            excerpt(&self.name, 1024),
            14.,
            true,
            pal.ink,
        );
        label_at(
            ui,
            title + vec2(0., 20.),
            x - 8.,
            &self.kind,
            12.,
            false,
            pal.muted,
        );
        let mut left = x + 13.;
        if self.formula.is_some() {
            label_at(
                ui,
                pos2(left, r.center().y),
                left + 16.,
                "ƒ",
                15.,
                true,
                pal.purple,
            );
            left += 18.;
        }
        let value = if self.value.is_empty() {
            if self.linked.is_some() {
                "У связанной записи поле пустое"
            } else if self.edit {
                "Ввести значение…"
            } else {
                "Нет данных"
            }
        } else {
            excerpt(&self.value, 1800)
        };
        let mut lines = value.lines().filter(|s| !s.trim().is_empty());
        let first = lines.next().unwrap_or("—");
        let second = lines.next();
        let color = if self.empty { pal.muted } else { pal.ink };
        let center = r.center().y;
        label_at(
            ui,
            pos2(left, center - if second.is_some() { 10. } else { 0. }),
            right - 5.,
            first,
            14.,
            false,
            color,
        );
        if let Some(second) = second {
            label_at(
                ui,
                pos2(left, center + 10.),
                right - 5.,
                second,
                13.,
                false,
                pal.muted,
            );
        }
        for (area, icon, hot) in [open, formula].into_iter().flatten() {
            if hot {
                ui.painter().rect_filled(area, 5., pal.select);
            }
            glyph(
                ui.painter(),
                area.shrink(5.),
                if hot { pal.accent } else { pal.muted },
                icon,
            );
        }
        if self.edit && body.clicked() {
            action = Some(Action::Cell(self.attr));
        }
        let response = if self.edit {
            body.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            body
        };
        response.context_menu(|ui| {
            if self.edit && ui.button("Изменить значение…").clicked() {
                action = Some(Action::Cell(self.attr));
                ui.close();
            }
            if !self.value.is_empty() && ui.button("Копировать значение").clicked()
            {
                ui.ctx().copy_text(self.value.clone());
                ui.close();
            }
        });
        response.on_hover_ui(|ui| {
            ui.set_max_width(380.);
            ui.label(bold(excerpt(&self.name, 1024), 14.));
            if !self.value.is_empty() {
                ui.label(excerpt(&self.value, 1200));
            }
            if !self.edit {
                ui.label(subtle("Для этого типа доступен только просмотр"));
            }
        });
        action
    }
}
impl Card {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        p: &Project,
        q: Id,
        item: Id,
        items: &[(Id, usize)],
    ) -> Option<Action> {
        let pal = palette();
        let mut action = None;
        let position = items.iter().position(|v| v.0 == item);
        let db = &p.db;
        let data = self.data.as_mut().unwrap();
        let parent = db
            .qualifier(q)
            .map_or("", |r| excerpt(r.get("QUALIFIER_NAME"), 1000));
        let sheet = p
            .models
            .iter()
            .find(|m| m.qualifier == q)
            .and_then(|m| m.pages.values().find(|d| d.block(item).is_some()))
            .map(|s| s.id);
        let small = ui.available_width() < 700.;
        ui.horizontal(|ui| {
            if ui
                .button("←  К таблице")
                .on_hover_text("Вернуться к списку · Esc")
                .clicked()
            {
                action = Some(Action::Close);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut nav = |ui: &mut Ui, dest: Option<usize>, caption: &str, tip: &str| {
                    let target = dest.and_then(|i| items.get(i));
                    if ui
                        .add_enabled(target.is_some(), egui::Button::new(caption))
                        .on_hover_text(tip)
                        .clicked()
                        && let Some((id, _)) = target
                    {
                        action = Some(Action::Record(*id));
                    }
                };
                nav(
                    ui,
                    position.map(|i| i + 1),
                    "Вперёд →",
                    "Следующая запись · Page Down",
                );
                if let Some(i) = position {
                    ui.label(subtle(format!("{} / {}", i + 1, items.len())));
                } else {
                    ui.label(subtle("Вне фильтра"));
                }
                nav(
                    ui,
                    position.and_then(|i| i.checked_sub(1)),
                    "← Назад",
                    "Предыдущая запись · Page Up",
                );
                if !small {
                    ui.add(egui::Label::new(subtle(parent)).truncate());
                }
            });
        });
        ui.add_space(6.);
        if small {
            ui.add(egui::Label::new(subtle(parent)).truncate());
        }
        let title = excerpt(db.label(item), 1500);
        let title = if title.is_empty() {
            "Без названия"
        } else {
            title
        };
        ui.add(egui::Label::new(bold(title, 21.)).truncate())
            .on_hover_text(title);
        ui.horizontal_wrapped(|ui| {
            ui.label(subtle(format!("№ {item}")));
            ui.separator();
            ui.label(subtle(format!(
                "Заполнено {} из {}",
                data.count,
                data.rows.len()
            )));
            let (r, _) =
                ui.allocate_exact_size(vec2(if small { 54. } else { 98. }, 5.), Sense::hover());
            ui.painter().rect_filled(r, 2., pal.line);
            if data.count > 0 {
                let amount = r.width() * data.count as f32 / data.rows.len() as f32;
                ui.painter().rect_filled(
                    Area::from_min_size(r.min, vec2(amount, r.height())),
                    2.,
                    pal.ocean,
                );
            }
            ui.add_space(7.);
            if ui.button("+  Атрибут").clicked() {
                action = Some(Action::Schema);
            }
            if ui
                .button("Связи")
                .on_hover_text("Показать все связи с этим элементом · F4")
                .clicked()
            {
                action = Some(Action::Related);
            }
            if let Some(id) = sheet
                && ui.button("К блоку на схеме").clicked()
            {
                action = Some(Action::Diagram(id));
            }
        });
        ui.add_space(5.);
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            let width = (ui.available_width() - 307.).clamp(130., 330.);
            let input = ui.add(
                TextEdit::singleline(&mut self.place.search)
                    .hint_text("Найти атрибут или значение")
                    .desired_width(width),
            );
            if std::mem::take(&mut self.focus) {
                input.request_focus();
            }
            changed |= input.changed();
            if !self.place.search.is_empty()
                && ui.button("×").on_hover_text("Очистить поиск").clicked()
            {
                self.place.search.clear();
                changed = true;
            }
            ui.separator();
            for (mode, label) in [
                (Filter::All, "Все"),
                (Filter::Empty, "Пустые"),
                (Filter::Filled, "Заполненные"),
            ] {
                changed |= ui
                    .selectable_value(&mut self.place.filter, mode, label)
                    .changed();
            }
        });
        if changed {
            data.filter(&mut self.place);
            self.reveal = true;
        }
        ui.add_space(5.);
        if data.shown.is_empty() {
            ui.add_space(12.);
            ui.label("Подходящих атрибутов нет.");
            if ui.button("Показать все").clicked() {
                self.place = Place::default();
                self.reveal = true;
            }
            return action;
        }
        let width = (ui.available_width() - 14.).max(260.);
        let mut scroll = ScrollArea::vertical()
            .id_salt(("card", q))
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.reveal)
            && let Some(i) = data.position(&self.place)
        {
            let visible = ((ui.available_height() - 31.) / HEIGHT).floor().max(1.) as usize;
            scroll = scroll.vertical_scroll_offset(i.saturating_sub(visible / 2) as f32 * HEIGHT);
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let (r, _) = ui.allocate_exact_size(vec2(width, 31.), Sense::hover());
            ui.painter().rect_filled(r, 0., pal.board);
            let x = r.left() + split(width);
            divider(ui, r, x);
            label_at(
                ui,
                r.left_center() + vec2(13., 0.),
                x - 8.,
                "Атрибут",
                13.,
                true,
                pal.ink,
            );
            label_at(
                ui,
                pos2(x + 13., r.center().y),
                r.right() - 8.,
                "Значение",
                13.,
                true,
                pal.ink,
            );
            scroll.show_rows(ui, HEIGHT, data.shown.len(), |ui, range| {
                ui.shrink_clip_rect(Area::everything_below(r.bottom()));
                for n in range {
                    let field = &data.rows[data.shown[n]];
                    let result = ui
                        .push_id(field.attr, |ui| {
                            field.row(ui, width, self.place.field == Some(field.attr))
                        })
                        .inner;
                    if let Some(a) = result {
                        self.place.field = Some(field.attr);
                        action = Some(a);
                    }
                }
            });
        });
        action
    }
}
