//! Ramus line styles. An ordinary Java BasicStroke stores its dash and cap
//! settings. WayStroke and ArrowedStroke repeat polygons along every segment.
use crate::{Point, Row};
use std::fmt::Write as _;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Basic,
    Way,
    Arrowed,
    Other(String),
}
impl Kind {
    pub fn title(&self) -> &str {
        match self {
            Self::Basic => "Линия",
            Self::Way => "Шевроны",
            Self::Arrowed => "Треугольники",
            Self::Other(name) => name,
        }
    }
    pub fn repeated(&self) -> bool {
        matches!(self, Self::Way | Self::Arrowed)
    }
    fn key(&self) -> &str {
        match self {
            Self::Basic => "basic",
            Self::Way => "way",
            Self::Arrowed => "arrowed",
            Self::Other(name) => name,
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub kind: Kind,
    pub variant: i32,
    pub cap: i32,
    pub join: i32,
    pub miter: f64,
    pub phase: f64,
}
impl Default for Stroke {
    fn default() -> Self {
        Self {
            kind: Kind::Basic,
            variant: 0,
            cap: 2,
            join: 0,
            miter: 10.,
            phase: 0.,
        }
    }
}
impl Stroke {
    pub(crate) fn read(row: &Row) -> Self {
        let kind = match row.get("STROKE_KIND") {
            "way" => Kind::Way,
            "arrowed" => Kind::Arrowed,
            "basic" | "" => Kind::Basic,
            key => Kind::Other(key.to_owned()),
        };
        let miter = row.num("STROKE_MITER_LIMIT");
        Self {
            kind,
            variant: row.get("STROKE_TYPE").parse().unwrap_or_default(),
            cap: row.get("STROKE_END_CAP").parse().unwrap_or(2),
            join: row.get("STROKE_LINE_JOIN").parse().unwrap_or_default(),
            miter: if miter >= 1. { miter } else { 10. },
            phase: row.num("STROKE_DASH_PHASE").max(0.),
        }
    }
    pub(crate) fn save(&self, r: &mut Row) {
        r.set("STROKE_KIND", self.kind.key());
        r.set("STROKE_TYPE", self.variant);
        r.set("STROKE_DASH_PHASE", self.phase);
        r.set("STROKE_END_CAP", self.cap);
        r.set("STROKE_LINE_JOIN", self.join);
        r.set("STROKE_MITER_LIMIT", self.miter);
    }
    pub fn half_width(&self, width: f64) -> f64 {
        if self.kind.repeated() {
            3. / self.factor()
        } else {
            width * 0.5
        }
    }
    fn factor(&self) -> f64 {
        match self.variant {
            0 => 1.,
            1 => 2.,
            _ => 3.,
        }
    }
    pub(crate) fn attributes(&self) -> String {
        let cap = match self.cap {
            0 => "butt",
            1 => "round",
            _ => "square",
        };
        let join = match self.join {
            1 => "round",
            2 => "bevel",
            _ => "miter",
        };
        format!(
            " stroke-linecap=\"{cap}\" stroke-linejoin=\"{join}\" stroke-miterlimit=\"{}\" stroke-dashoffset=\"{}\"",
            self.miter.clamp(1., 1e5),
            self.phase.clamp(0., 1e6)
        )
    }
    /// Generate a filled path in local coordinates for every straight part.
    /// The pitch is rescaled so both ends remain exactly on the route.
    pub(crate) fn pattern(&self, svg: &mut String, points: &[Point], color: u32) {
        let half = 3. / self.factor();
        let chevron = self.kind == Kind::Way;
        let pitch = if chevron {
            2. * half
        } else {
            8. / self.factor()
        };
        write!(
            svg,
            "<g data-stroke=\"{}\" fill=\"#{:06x}\" stroke=\"none\">",
            self.kind.key(),
            color
        )
        .unwrap();
        // Keep output bounded when an imported point lies far outside a sheet.
        let mut budget = 16_384;
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let len = a.distance(b);
            if !len.is_finite() || len < 0.001 {
                continue;
            }
            let delta = (b - a) * (1. / len);
            let count = (((len / pitch).floor() as usize).saturating_add(1))
                .min(4096)
                .min(budget);
            if count == 0 {
                write!(
                    svg,
                    "<path d=\"M{} {}L{} {}\" stroke=\"#{color:06x}\"/>",
                    a.x, a.y, b.x, b.y
                )
                .unwrap();
                continue;
            }
            budget -= count;
            let unit = len / count as f64;
            write!(
                svg,
                "<path transform=\"matrix({:.8} {:.8} {:.8} {:.8} {:.4} {:.4})\" d=\"",
                delta.x * unit,
                delta.y * unit,
                -delta.y * half,
                delta.x * half,
                a.x,
                a.y
            )
            .unwrap();
            for i in 0..count {
                let x = i + 1;
                if chevron {
                    write!(svg, "M{i} -1h.5L{x} 0l-.5 1h-.5l.5 -1Z").unwrap();
                } else {
                    write!(svg, "M{i} -1L{x} 0L{i} 1Z").unwrap();
                }
            }
            svg.push_str("\"/>");
        }
        svg.push_str("</g>");
    }
}
