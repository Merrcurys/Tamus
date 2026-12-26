//! Resolution-independent charts. SVG, pixels and PDF share both the data
//! and the layout, including a zero baseline for negative values.
use super::{Chart, Data, Kind, Placement};
use crate::{
    Database, Point, Rect,
    render::{Svg, measure},
    storage::escape,
};
use anyhow::{Result, ensure};
use std::f64::consts::{FRAC_PI_2, TAU};
use std::fmt::Write as _;
const INK: u32 = 0x192f4f;
const MUTED: u32 = 0x516784;
const COLORS: [&str; 12] = [
    "#265ed1", "#11958d", "#ec9440", "#8e5ccd", "#d44f6b", "#388dbb", "#74a144", "#6d7dc5",
    "#b87542", "#b140a8", "#246658", "#b04933",
];

fn fit(text: &str, width: f64, size: f64, style: i32) -> String {
    let mut t = text
        .lines()
        .next()
        .unwrap_or("")
        .chars()
        .take(256)
        .collect::<String>();
    if measure(&t, size, style) <= width {
        return t;
    }
    while !t.is_empty() && measure(&t, size, style) + size > width {
        t.pop();
    }
    t.push('…');
    t
}
fn number(v: f64) -> String {
    if v == 0. {
        return "0".into();
    }
    if v.abs() >= 1e8 || v.abs() < 1e-4 {
        format!("{v:.2e}")
    } else {
        format!("{v:.6}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .replace('.', ",")
    }
}
fn start(w: f64, h: f64, title: &str) -> Svg {
    let mut s = Svg(
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\" font-family=\"Liberation Sans, Arial, sans-serif\"><title>{}</title>",
            escape(title)
        ),
        Default::default(),
    );
    s.rect(Rect::new(0., 0., w, h), "#ffffff", "none", 0.);
    s
}
fn dot(s: &mut Svg, x: f64, y: f64, i: usize) {
    s.rect(
        Rect::new(x, y - 11., 12., 12.),
        COLORS[i % COLORS.len()],
        "none",
        3.,
    );
}
fn pie(s: &mut Svg, d: &Data, r: Rect) -> Result<()> {
    let values = d
        .values
        .iter()
        .map(|row| row[0].unwrap_or_default())
        .collect::<Vec<_>>();
    ensure!(
        values.iter().all(|v| *v >= 0.),
        "Круговая диаграмма не поддерживает отрицательные значения"
    );
    let sum = values.iter().sum::<f64>();
    ensure!(
        sum > 0. && sum.is_finite(),
        "Для круговой диаграммы нужна положительная сумма"
    );
    let radius = 196.;
    let (x, y) = (252., r.y + r.h / 2.);
    let mut a = -FRAC_PI_2;
    let pos = |a: f64, r: f64| (x + r * a.cos(), y + r * a.sin());
    let top = y - (values.len() as f64 * 30.) / 2. + 2.;
    s.text(
        Point::new(512., top - 18.),
        "start",
        &fit(&d.key, 232., 15., 1),
        15.,
        1,
        MUTED,
    );
    s.text(
        Point::new(920., top - 18.),
        "end",
        &fit(&d.series[0], 162., 15., 1),
        15.,
        1,
        MUTED,
    );
    for (i, (v, name)) in values.iter().zip(&d.categories).enumerate() {
        let color = COLORS[i % COLORS.len()];
        let part = *v / sum;
        let b = a + TAU * part;
        let percent = format!("{:.1} %", part * 100.).replace('.', ",");
        if *v > 0. {
            let (x1, y1) = pos(a, radius);
            let (x2, y2) = pos(b, radius);
            let large = i32::from(part > 0.5);
            write!(s.0,"<g fill=\"{color}\" stroke=\"white\" stroke-width=\"2\"><title>{} · {} ({percent})</title>",escape(name),number(*v)).unwrap();
            if part >= 1. - 1e-10 {
                write!(s.0, "<circle cx=\"{x}\" cy=\"{y}\" r=\"{radius}\"/>").unwrap();
            } else {
                write!(
                    s.0,
                    "<path d=\"M{x} {y}L{x1} {y1}A{radius} {radius} 0 {large} 1 {x2} {y2}Z\"/>"
                )
                .unwrap();
            }
            s.0.push_str("</g>");
            if part > 0.09 {
                let (px, py) = if part > 0.999 {
                    (x, y)
                } else {
                    pos((a + b) / 2., radius * 0.68)
                };
                s.text(
                    Point::new(px, py + 6.),
                    "middle",
                    &percent,
                    17.,
                    1,
                    if i % 12 == 2 { INK } else { 0xffffff },
                );
            }
            a = b;
        }
        let y = top + i as f64 * 30. + 9.;
        dot(s, 512., y, i);
        s.text(
            Point::new(536., y),
            "start",
            &fit(name, 212., 15., 0),
            15.,
            0,
            INK,
        );
        s.text(Point::new(824., y), "end", &percent, 14., 0, MUTED);
        s.text(Point::new(920., y), "end", &number(*v), 15., 1, INK);
    }
    let bottom = top + values.len() as f64 * 30.;
    s.rect(Rect::new(512., bottom, 408., 1.), "#ccd7e5", "none", 0.);
    s.text(
        Point::new(512., bottom + 26.),
        "start",
        "Всего",
        16.,
        1,
        INK,
    );
    s.text(
        Point::new(920., bottom + 26.),
        "end",
        &number(sum),
        16.,
        1,
        INK,
    );
    Ok(())
}

struct Axis {
    min: f64,
    max: f64,
    step: f64,
}
impl Axis {
    fn new(d: &Data) -> Result<Self> {
        let (lo, hi) = d
            .values
            .iter()
            .flatten()
            .flatten()
            .fold((0_f64, 0_f64), |(lo, hi), &v| (lo.min(v), hi.max(v)));
        let range = hi - lo;
        if range == 0. {
            return Ok(Self {
                min: 0.,
                max: 1.,
                step: 0.2,
            });
        }
        let unit = 10f64.powf((range / 5.).log10().floor());
        ensure!(
            unit.is_normal() && range.is_finite(),
            "Диапазон значений слишком велик или мал"
        );
        let factor = [1., 2., 2.5, 5., 10.]
            .into_iter()
            .find(|f| unit * f >= range / 5.)
            .unwrap_or(10.);
        let step = unit * factor;
        let min = (lo / step).floor() * step;
        let max = (hi / step).ceil() * step;
        ensure!(
            (max - min).is_finite() && max > min,
            "Слишком большой диапазон значений"
        );
        Ok(Self { min, max, step })
    }
    fn t(&self, n: f64) -> f64 {
        (n - self.min) / (self.max - self.min)
    }
}

fn bars(s: &mut Svg, c: &Chart, d: &Data, w: f64, h: f64) -> Result<()> {
    let horizontal = c.kind == Kind::Horizontal;
    let n = d.categories.len();
    let m = d.series.len();
    let legend_width = 184.;
    let per = ((w - 60.) / legend_width).floor().max(1.) as usize;
    for (i, name) in d.series.iter().enumerate() {
        let x = 34. + (i % per) as f64 * legend_width;
        let y = 88. + (i / per) as f64 * 26.;
        dot(s, x, y, i);
        s.text(
            Point::new(x + 19., y),
            "start",
            &fit(name, legend_width - 25., 15., 0),
            15.,
            0,
            INK,
        );
    }
    let y0 = 136. + (m.div_ceil(per) - 1) as f64 * 26.;
    let x0 = if horizontal { 204. } else { 105. };
    let (x1, y1) = (w - 48., h - 87.);
    let axis = Axis::new(d)?;
    let pos = |v: f64| {
        if horizontal {
            x0 + (x1 - x0) * axis.t(v)
        } else {
            y1 - (y1 - y0) * axis.t(v)
        }
    };
    let zero = pos(0.);
    for i in 0..=(((axis.max - axis.min) / axis.step).round() as usize).min(20) {
        let t = axis.min + i as f64 * axis.step;
        let t = if t.abs() < axis.step * 1e-8 { 0. } else { t };
        let pos = pos(t);
        let color = if t == 0. { "#8da0ba" } else { "#dce4ef" };
        if horizontal {
            s.rect(Rect::new(pos, y0, 1., y1 - y0), color, "none", 0.);
            s.text(
                Point::new(pos, y1 + 26.),
                "middle",
                &number(t),
                14.,
                0,
                MUTED,
            );
        } else {
            s.rect(Rect::new(x0, pos, x1 - x0, 1.), color, "none", 0.);
            s.text(
                Point::new(x0 - 12., pos + 5.),
                "end",
                &number(t),
                14.,
                0,
                MUTED,
            );
        }
    }
    let band = if horizontal { y1 - y0 } else { x1 - x0 } / n as f64;
    let width = (band * 0.72 / m as f64).min(76.);
    let thick = (width - 3.).max(1.);
    for (i, cat) in d.categories.iter().enumerate() {
        let middle = if horizontal { y0 } else { x0 } + band * (i as f64 + 0.5);
        if horizontal {
            s.text(
                Point::new(x0 - 12., middle + 5.),
                "end",
                &fit(cat, x0 - 46., 15., 0),
                15.,
                0,
                INK,
            );
        } else {
            s.text(
                Point::new(middle, y1 + 26.),
                "middle",
                &fit(cat, band - 6., 15., 0),
                15.,
                0,
                INK,
            );
        }
        for (j, &value) in d.values[i].iter().enumerate() {
            let Some(v) = value else { continue };
            let center = middle + (j as f64 + 0.5 - m as f64 * 0.5) * width;
            let start = center - thick / 2.;
            let end = pos(v);
            let len = (end - zero).abs();
            let rect = if horizontal {
                Rect::new(zero.min(end), start, len, thick)
            } else {
                Rect::new(start, zero.min(end), thick, len)
            };
            write!(
                s.0,
                "<g><title>{} · {} · {}</title>",
                escape(cat),
                escape(&d.series[j]),
                number(v)
            )
            .unwrap();
            if v != 0. {
                s.rect(rect, COLORS[j % 12], "none", 2.5);
            }
            let label = number(v);
            let length = measure(&label, 14., 1);
            if horizontal && thick >= 16. {
                let inside = len > length + 20.;
                let left = (v < 0.) != inside;
                let x = if left { end - 7. } else { end + 7. };
                if (left && x - length > x0 - 6.) || (!left && x + length < w - 4.) {
                    s.text(
                        Point::new(x, center + 5.),
                        if left { "end" } else { "start" },
                        &label,
                        14.,
                        1,
                        if inside && j % 12 != 2 { 0xffffff } else { INK },
                    );
                }
            } else if !horizontal && length + 4. <= width {
                let above = v >= 0. || end + 18. >= y1;
                let y = if above { end - 7. } else { end + 16. };
                s.text(
                    Point::new(center, y),
                    "middle",
                    &label,
                    14.,
                    1,
                    if v < 0. && above && j % 12 != 2 {
                        0xffffff
                    } else {
                        INK
                    },
                );
            }
            s.0.push_str("</g>");
        }
    }
    let (left, bottom) = if horizontal {
        (&c.x_label, &c.y_label)
    } else {
        (&c.y_label, &c.x_label)
    };
    s.text(
        Point::new(34., y0 - 23.),
        "start",
        &fit(left, w - 80., 14., 1),
        14.,
        1,
        MUTED,
    );
    s.text(
        Point::new((x0 + x1) / 2., h - 22.),
        "middle",
        &fit(bottom, x1 - x0, 14., 1),
        14.,
        1,
        MUTED,
    );
    Ok(())
}
pub(super) fn svg(title: &str, c: &Chart, d: &Data) -> Result<String> {
    let n = d.categories.len() as f64;
    let m = d.series.len() as f64;
    let (w, h) = match c.kind {
        Kind::Pie => (960., 600_f64.max(30. * n + 175.)),
        Kind::Bar => (
            (n * (m * 26.).max(88.) + 155.).max(960.),
            600. + ((m / 4.).ceil() - 1.) * 26.,
        ),
        Kind::Horizontal => (
            960.,
            (n * (m * 34.).max(52.) + 230.).max(600.) + ((m / 4.).ceil() - 1.) * 26.,
        ),
    };
    ensure!(
        w <= 12000. && h <= 12000. && w * h <= 12_000_000.,
        "На графике слишком много данных. Сократите выборку или выгрузите Excel"
    );
    let mut s = start(w, h, title);
    s.text(
        Point::new(34., 46.),
        "start",
        &fit(title, w - 68., 25., 1),
        25.,
        1,
        INK,
    );
    match c.kind {
        Kind::Pie => pie(&mut s, d, Rect::new(0., 72., w, h - 100.))?,
        _ => bars(&mut s, c, d, w, h)?,
    }
    s.0.push_str("</svg>");
    Ok(s.0)
}

pub(super) fn set(db: &Database, positions: &[Placement]) -> Result<String> {
    ensure!(
        !positions.is_empty() && positions.len() <= 128,
        "Для вывода выберите от 1 до 128 графиков"
    );
    let x0 = positions.iter().map(|p| p.rect.x).fold(0., f64::min);
    let y0 = positions.iter().map(|p| p.rect.y).fold(0., f64::min);
    let w = positions.iter().map(|p| p.rect.max().x).fold(0., f64::max) - x0;
    let h = positions.iter().map(|p| p.rect.max().y).fold(0., f64::max) - y0;
    let scale = (2400. / w.max(h)).min(1.0_f64.max(1240. / w.max(h)));
    let (w, h) = (scale * w + 20., scale * h + 20.);
    let mut s = start(w, h, "");
    s.rect(Rect::new(0., 0., w, h), "#eaf0f8", "none", 0.);
    for p in positions {
        db.check_chart_kind(p.chart, super::CHARTS)?;
        let c = db.chart(p.chart)?;
        let scene = svg(db.chart_name(p.chart), &c, &c.data(db)?)?;
        let (w, h) = (p.rect.w * scale, p.rect.h * scale);
        let (x, y) = ((p.rect.x - x0) * scale + 10., (p.rect.y - y0) * scale + 10.);
        s.rect(Rect::new(x, y, w, h), "#ffffff", "none", 5.);
        let from = scene.find("viewBox").unwrap();
        write!(
            s.0,
            "<svg x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" {}",
            &scene[from..]
        )
        .unwrap();
        ensure!(s.0.len() < 32 * 1024 * 1024, "Набор графиков слишком велик");
    }
    s.0.push_str("</svg>");
    Ok(s.0)
}
