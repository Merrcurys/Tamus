use super::*;
use egui::{Align2, Rect as Area, Sense};

fn date_label(r: &Row) -> String {
    let raw = r.get("START_DATE");
    if raw.is_empty() {
        return "Без даты".into();
    }
    dates::instant(raw).map_or_else(
        || raw.to_string(),
        |d| {
            let clock = d.time() != chrono::NaiveTime::MIN;
            d.format(if clock {
                "%d.%m.%Y %H:%M:%S"
            } else {
                "%d.%m.%Y"
            })
            .to_string()
        },
    )
}

struct Mark {
    row: usize,
    x: f32,
    y: f32,
    day: String,
    price: String,
}

pub(super) struct Chart {
    marks: Vec<Mark>,
    high: String,
    low: String,
}

impl Chart {
    pub(super) fn new(history: &PriceHistory) -> Self {
        let mut points = vec![];
        let (mut high, mut low) = (String::new(), String::new());
        for (i, row) in history.rows().iter().enumerate() {
            let Ok(value) = row.get("VALUE").parse::<f64>() else {
                continue;
            };
            if !value.is_finite() {
                continue;
            }
            let Some(stamp) = dates::instant(row.get("START_DATE")) else {
                continue;
            };
            points.push((i, stamp.timestamp_millis(), value));
        }
        let mut marks = Vec::with_capacity(points.len());
        if let (Some(&(_, first, _)), Some(&(_, end, _))) = (points.first(), points.last()) {
            let scale = points.iter().map(|p| p.2.abs()).fold(1_f64, f64::max);
            let lo = points
                .iter()
                .map(|p| p.2 / scale)
                .fold(f64::INFINITY, f64::min);
            let hi = points
                .iter()
                .map(|p| p.2 / scale)
                .fold(f64::NEG_INFINITY, f64::max);
            for (row, day, value) in points {
                let x = if first < end {
                    (day - first) as f32 / (end - first) as f32
                } else {
                    0.5
                };
                let y = if lo < hi {
                    ((value / scale - lo) / (hi - lo)) as f32
                } else {
                    0.5
                };
                let rate = &history.rows()[row];
                if y == 1. || y == 0.5 && hi == lo {
                    high = amount(rate.get("VALUE"));
                }
                if y == 0. {
                    low = amount(rate.get("VALUE"));
                }
                marks.push(Mark {
                    row,
                    x,
                    y,
                    day: date_label(rate),
                    price: amount(rate.get("VALUE")),
                });
            }
        }
        Self { marks, high, low }
    }

    pub(super) fn available(&self) -> bool {
        self.marks.len() > 1 && self.marks[0].x < self.marks.last().unwrap().x
    }

    pub(super) fn show(&self, ui: &mut Ui, height: f32, selected: Option<usize>) -> Option<usize> {
        if !self.available() {
            return None;
        }
        let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        let pal = palette();
        let p = ui.painter();
        p.rect_filled(r, 6., pal.base);
        let axis = 90.;
        let plot = Area::from_min_max(r.min + vec2(axis, 12.), r.max - vec2(12., 24.));
        let labels = p.with_clip_rect(r.intersect(ui.clip_rect()));
        for (price, y) in [
            (
                &self.high,
                if self.low.is_empty() {
                    plot.center().y
                } else {
                    plot.top()
                },
            ),
            (&self.low, plot.bottom()),
        ] {
            if price.is_empty() {
                continue;
            }
            labels.text(
                pos2(plot.left() - 13., y),
                Align2::RIGHT_CENTER,
                price,
                FontId::proportional(11.5),
                pal.muted,
            );
            p.line_segment(
                [pos2(plot.left(), y), pos2(plot.right(), y)],
                Stroke::new(1_f32, pal.line),
            );
        }
        let at = |m: &Mark| {
            pos2(
                plot.left() + plot.width() * m.x,
                plot.bottom() - plot.height() * m.y,
            )
        };
        let hover = hit.hover_pos().map(|pos| {
            let x = (pos.x - plot.left()) / plot.width();
            let next = self.marks.partition_point(|m| m.x <= x);
            if next == 0 {
                0
            } else if next == self.marks.len()
                || x - self.marks[next - 1].x <= self.marks[next].x - x
            {
                next - 1
            } else {
                next
            }
        });
        let mut point = at(&self.marks[0]);
        for (i, m) in self.marks.iter().enumerate() {
            let q = at(m);
            if i > 0 {
                let transition = pos2(q.x, point.y);
                let fill = pal.accent.gamma_multiply(if pal.dark { 0.21 } else { 0.1 });
                p.rect_filled(
                    Area::from_min_max(point, pos2(q.x, plot.bottom())),
                    0.,
                    fill,
                );
                let line = Stroke::new(1.7_f32, pal.accent);
                p.line_segment([point, transition], line);
                p.line_segment([transition, q], line);
                point = q;
            }
        }
        for (i, m) in self.marks.iter().enumerate() {
            let on = selected == Some(m.row) || hover == Some(i);
            if on || self.marks.len() < 105 {
                let q = at(m);
                if on {
                    p.circle_filled(q, 6., pal.paper);
                    p.circle_stroke(q, 5., Stroke::new(2_f32, pal.ocean));
                }
                p.circle_filled(
                    q,
                    if on { 2.5 } else { 3. },
                    if on { pal.ocean } else { pal.accent },
                );
            }
        }
        for (i, label) in [
            (0, Align2::LEFT_CENTER),
            (self.marks.len() - 1, Align2::RIGHT_CENTER),
        ] {
            let m = &self.marks[i];
            p.text(
                pos2(at(m).x, r.bottom() - 11.),
                label,
                &m.day,
                FontId::proportional(11.5),
                pal.muted,
            );
        }
        if let Some(i) = hover {
            let m = &self.marks[i];
            let hit = hit
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("{}   ·   {}", m.day, m.price));
            if hit.clicked() {
                return Some(m.row);
            }
        }
        None
    }
}

fn history_row(ui: &mut Ui, width: f32, values: [&str; 3], header: bool, selected: bool) -> bool {
    let (r, hit) = ui.allocate_exact_size(
        vec2(width, 30.),
        if header {
            Sense::hover()
        } else {
            Sense::click()
        },
    );
    let pal = palette();
    let fill = if header {
        pal.board
    } else if selected {
        pal.select
    } else if hit.hovered() {
        pal.base
    } else {
        pal.paper
    };
    let p = ui.painter();
    p.rect_filled(r, if header { 4. } else { 0. }, fill);
    if !header {
        p.line_segment(
            [r.left_bottom(), r.right_bottom()],
            Stroke::new(1_f32, pal.line),
        );
    }
    let offsets = [0., 0.38, 0.68, 1.];
    for (i, &value) in values.iter().enumerate() {
        let left = r.left() + width * offsets[i] + 10.;
        let right = r.left() + width * offsets[i + 1] - 10.;
        let painter = p.with_clip_rect(
            Area::from_min_max(pos2(left, r.top()), pos2(right, r.bottom()))
                .intersect(ui.clip_rect()),
        );
        let (anchor, align) = if i == 0 {
            (left, Align2::LEFT_CENTER)
        } else {
            (right, Align2::RIGHT_CENTER)
        };
        let font = if header || i == 1 {
            bold_font(13.)
        } else {
            FontId::proportional(13.5)
        };
        let color = if header {
            pal.ink
        } else if i == 2 && value.starts_with('+') {
            pal.ocean
        } else if i == 2 && value.starts_with('−') {
            pal.amber
        } else if selected {
            pal.accent
        } else if value == "—" {
            pal.muted
        } else {
            pal.ink
        };
        painter.text(pos2(anchor, r.center().y), align, value, font, color);
    }
    !header
        && hit
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(values.join("   ·   "))
            .clicked()
}

impl Draft {
    pub(super) fn history_table(&mut self, ui: &mut Ui, height: f32) {
        let size = self.history.rows().len();
        let width = ui.available_width() - 22.;
        history_row(ui, width, ["Действует с", "Цена", "Изменение"], true, false);
        if size == 0 {
            ui.label(subtle("История пока пуста. Укажите дату и первую цену."));
            return;
        }
        let mut click = None;
        let mut scroll = ScrollArea::vertical()
            .id_salt(("prices", self.id, self.attr))
            .max_height(height)
            .auto_shrink([false, true]);
        if std::mem::take(&mut self.scroll)
            && let Some(i) = self.selected
        {
            scroll =
                scroll.vertical_scroll_offset(((size - i - 1) as f32 * 30. - height * 0.4).max(0.));
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            scroll.show_rows(ui, 30., size, |ui, range| {
                for n in range {
                    let i = size - 1 - n;
                    let row = &self.history.rows()[i];
                    let raw = row.get("VALUE");
                    let selected = self.selected == Some(i);
                    let value = if raw.trim().is_empty() {
                        "—".into()
                    } else {
                        amount(raw)
                    };
                    let delta = self.history.delta(i).map_or_else(
                        || "—".into(),
                        |d| {
                            let text = amount(&d);
                            if d == "0" || d.starts_with('-') {
                                text
                            } else {
                                format!("+{text}")
                            }
                        },
                    );
                    if history_row(
                        ui,
                        width,
                        [&date_label(row), &value, &delta],
                        false,
                        selected,
                    ) {
                        click = Some(i);
                    }
                }
            });
        });
        if let Some(i) = click {
            self.choose(Some(i));
            self.scroll = false;
        }
    }
}
