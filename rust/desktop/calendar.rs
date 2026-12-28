//! Shared day picker. Moving through months only updates the cursor.
//! A click or Enter writes to the calling editor's draft.
use super::*;
use chrono::{Datelike, Days, Local, Months, NaiveDate};
use egui::{Align2, Modifiers, Popup, PopupCloseBehavior, Sense, StrokeKind};
use tamus::dates::{calendar, display};
const MONTHS: [&str; 12] = [
    "Январь",
    "Февраль",
    "Март",
    "Апрель",
    "Май",
    "Июнь",
    "Июль",
    "Август",
    "Сентябрь",
    "Октябрь",
    "Ноябрь",
    "Декабрь",
];
const WEEK: [&str; 7] = ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"];
const W: f32 = 35.;
const GAP: f32 = 3.;
const WIDTH: f32 = (W + GAP) * 7. - GAP;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cursor {
    day: NaiveDate,
    // Preserve the intended day when navigating Jan 31 -> Feb -> Mar.
    preferred: u32,
}
fn supported(day: NaiveDate) -> bool {
    (1..=9999).contains(&day.year())
}
impl Cursor {
    fn new(day: NaiveDate) -> Self {
        Self {
            day,
            preferred: day.day(),
        }
    }
    fn shift(self, n: i32) -> Self {
        let d = if n >= 0 {
            self.day.checked_add_months(Months::new(n as u32))
        } else {
            self.day.checked_sub_months(Months::new(n.unsigned_abs()))
        };
        let Some(d) = d.filter(|d| supported(*d)) else {
            return self;
        };
        let mut day = self.preferred;
        while day > d.day() {
            if let Some(new) = d.with_day(day) {
                return Self { day: new, ..self };
            }
            day -= 1;
        }
        Self { day: d, ..self }
    }
    fn move_by(self, n: i32) -> Self {
        let d = if n >= 0 {
            self.day.checked_add_days(Days::new(n as u64))
        } else {
            self.day
                .checked_sub_days(Days::new(n.unsigned_abs() as u64))
        };
        d.filter(|d| supported(*d)).map_or(self, Self::new)
    }
    fn at(self, i: u32) -> Option<NaiveDate> {
        let start = self.day.with_day(1)?;
        let offset = i.checked_sub(start.weekday().num_days_from_monday())?;
        start.with_day(offset + 1)
    }
    fn keys(&mut self, ui: &Ui) -> bool {
        for (key, n) in [
            (Key::ArrowLeft, -1),
            (Key::ArrowRight, 1),
            (Key::ArrowUp, -7),
            (Key::ArrowDown, 7),
        ] {
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                *self = self.move_by(n);
            }
        }
        for (key, n) in [(Key::PageUp, -1), (Key::PageDown, 1)] {
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, key)) {
                *self = self.shift(12 * n);
            } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                *self = self.shift(n);
            }
        }
        ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
    }
    fn show(
        &mut self,
        ui: &mut Ui,
        selected: Option<NaiveDate>,
        today: NaiveDate,
    ) -> Option<NaiveDate> {
        let mut pick = None;
        ui.set_width(WIDTH);
        ui.spacing_mut().item_spacing = Vec2::splat(GAP);
        let pal = palette();
        if self.keys(ui) {
            pick = Some(self.day);
        }
        ui.horizontal(|ui| {
            let nav = |ui: &mut Ui, state: &mut Self, n: i32, label: &str, hint: &str| {
                let dest = state.shift(n);
                let b = egui::Button::new(label).min_size(vec2(25., 25.));
                if ui
                    .add_enabled(*state != dest, b)
                    .on_hover_text(hint)
                    .clicked()
                {
                    *state = dest;
                }
            };
            nav(ui, self, -12, "«", "На год назад");
            nav(ui, self, -1, "←", "Предыдущий месяц · Page Up");
            let title = format!("{} {}", MONTHS[self.day.month0() as usize], self.day.year());
            ui.add_sized([144., 25.], egui::Label::new(bold(title, 15.)).truncate());
            nav(ui, self, 1, "→", "Следующий месяц · Page Down");
            nav(ui, self, 12, "»", "На год вперёд");
        });
        let (bar, _) = ui.allocate_exact_size(vec2(WIDTH, 21.), Sense::hover());
        for (n, title) in WEEK.iter().enumerate() {
            let x = bar.left() + W / 2. + n as f32 * (W + GAP);
            ui.painter().text(
                pos2(x, bar.center().y),
                Align2::CENTER_CENTER,
                title,
                FontId::proportional(12.),
                if n < 5 { pal.muted } else { pal.ocean },
            );
        }
        ui.separator();
        let (r, _) = ui.allocate_exact_size(vec2(WIDTH, 6. * 28. - GAP), Sense::hover());
        for i in 0..42 {
            let Some(d) = self.at(i) else {
                continue;
            };
            let area = egui::Rect::from_min_size(
                r.min + vec2((i % 7) as f32 * (W + GAP), (i / 7) as f32 * 28.),
                vec2(W, 25.),
            );
            let hit = ui
                .interact(area, ui.id().with(i), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let chosen = selected == Some(d);
            let active = d == self.day;
            let color = if chosen {
                pal.paper
            } else if d == today {
                pal.accent
            } else if i % 7 >= 5 {
                pal.ocean
            } else {
                pal.ink
            };
            if chosen || active || hit.hovered() {
                ui.painter()
                    .rect_filled(area, 5., if chosen { pal.accent } else { pal.select });
            }
            if active && !chosen {
                ui.painter().rect_stroke(
                    area,
                    5.,
                    Stroke::new(1.0_f32, pal.accent),
                    StrokeKind::Inside,
                );
            }
            ui.painter().text(
                area.center(),
                Align2::CENTER_CENTER,
                d.day().to_string(),
                if chosen || today == d {
                    bold_font(14.)
                } else {
                    FontId::proportional(14.)
                },
                color,
            );
            if d == today {
                ui.painter()
                    .circle_filled(pos2(area.center().x, area.bottom() - 3.), 1.3, color);
            }
            if hit.clicked() {
                pick = Some(d);
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Сегодня").clicked() {
                pick = Some(today);
            }
            ui.label(subtle(self.day.format("%d.%m.%Y").to_string()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Закрыть").clicked() {
                    ui.close();
                }
            });
        });
        pick
    }
}

fn icon(ui: &mut Ui) -> egui::Response {
    let b = ui
        .add_sized([27., 25.], egui::Button::new(""))
        .on_hover_text("Выбрать дату · Alt+↓");
    let p = ui.painter();
    let r = egui::Rect::from_center_size(b.rect.center() + vec2(0., 1.), vec2(14., 13.));
    let s = Stroke::new(
        1.4_f32,
        if ui.is_enabled() {
            palette().ink
        } else {
            palette().muted
        },
    );
    p.rect_stroke(r, 2., s, StrokeKind::Middle);
    p.line_segment(
        [r.left_top() + vec2(0., 4.), r.right_top() + vec2(0., 4.)],
        s,
    );
    for x in [-3.6, 3.6] {
        p.line_segment(
            [r.center_top() + vec2(x, -2.), r.center_top() + vec2(x, 1.8)],
            s,
        );
    }
    p.rect_filled(
        egui::Rect::from_min_size(r.left_top() + vec2(3., 6.5), vec2(3., 3.)),
        0.5,
        s.color,
    );
    b
}

pub(super) fn button(ui: &mut Ui, field: &egui::Response, text: &mut String) -> bool {
    let b = icon(ui);
    let id = field.id.with("calendar-popup");
    let key = field.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowDown));
    if key {
        Popup::open_id(ui.ctx(), id);
    }
    let mut popup = Popup::from_toggle_button_response(&b)
        .id(id)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .align(egui::RectAlign::BOTTOM_END)
        .width(WIDTH + 14.);
    if key {
        popup = popup.open_memory(None);
    }
    if !popup.is_open() && !b.clicked() {
        return false;
    }
    let selected = calendar(text).filter(|d| supported(*d));
    let today = Local::now().date_naive();
    let state = id.with("cursor");
    if key || b.clicked() {
        field.surrender_focus();
        ui.ctx()
            .data_mut(|d| d.insert_temp(state, Cursor::new(selected.unwrap_or(today))));
    }
    let mut current = ui
        .ctx()
        .data(|d| d.get_temp::<Cursor>(state))
        .unwrap_or(Cursor::new(selected.unwrap_or(today)));
    let mut result = None;
    popup.show(|ui| {
        if let Some(d) = current.show(ui, selected, today) {
            result = Some(d);
            ui.close();
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(state, current));
    if let Some(d) = result
        && selected != Some(d)
    {
        *text = display(&d.to_string());
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(s: &str) -> Cursor {
        Cursor::new(calendar(s).unwrap())
    }
    #[test]
    fn cursor_restores_preferred_day_even_after_short_months() {
        let start = at("31.01.2024");
        let leap = start.shift(1);
        assert_eq!(leap.day, at("29.02.2024").day);
        assert_eq!(leap.shift(1), at("31.03.2024"));
        assert_eq!(leap.shift(-1), start);
        let nonleap = leap.shift(12);
        assert_eq!(nonleap.day, at("28.02.2025").day);
        assert_eq!(nonleap.shift(-12), leap);
        assert_eq!(leap.move_by(-1).shift(1), at("28.03.2024"));
        assert_eq!(leap.move_by(7), at("07.03.2024"));
    }
    #[test]
    fn month_starts_on_monday_and_navigates_only_within_serializable_years() {
        let jan = at("15.01.2024");
        let sep = at("01.09.2024");
        assert_eq!(jan.at(0), calendar("01.01.2024"));
        assert_eq!(jan.at(31), None);
        assert_eq!(sep.at(5), None);
        assert_eq!(sep.at(6), Some(sep.day));
        assert_eq!(sep.at(35), calendar("30.09.2024"));
        assert_eq!(sep.at(36), None);
        for (s, n) in [("01.01.0001", -1), ("31.12.9999", 1)] {
            let at = at(s);
            assert_eq!(at.shift(n), at);
            assert_eq!(at.move_by(n), at);
        }
    }
}
