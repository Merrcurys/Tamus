//! Resolve template properties once per paragraph or column. The original
//! strings stay in the template, including values we cannot render. Only
//! known local fonts, colors and named properties enter the output.
use super::Properties;
use crate::render::Family;
use std::fmt::Write as _;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Decoration {
    #[default]
    None,
    Underline,
    Strike,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Format {
    pub family: Family,
    pub size: f64,
    pub style: i32,
    pub align: &'static str,
    pub color: Option<u32>,
    pub background: Option<u32>,
    pub decoration: Decoration,
}

fn family(value: &str) -> Option<Family> {
    for font in value.split(',') {
        let font = font.trim().trim_matches(['\'', '"']);
        match font.to_ascii_lowercase().as_str() {
            "times new roman" | "times" | "liberation serif" | "georgia" | "serif" | "cambria" => {
                return Some(Family::Serif);
            }
            "courier" | "courier new" | "monospaced" | "monospace" | "liberation mono"
            | "consolas" | "menlo" => return Some(Family::Mono),
            "arial" | "liberation sans" | "helvetica" | "tahoma" | "verdana" | "calibri"
            | "sans-serif" | "sansserif" => return Some(Family::Sans),
            _ => {}
        }
    }
    None
}

fn alignment(value: &str) -> Option<&'static str> {
    match value {
        "center" => Some("center"),
        "right" => Some("right"),
        "left" => Some("left"),
        "justify" => Some("justify"),
        _ => None,
    }
}

fn color(value: &str) -> Option<u32> {
    let hex = value.strip_prefix('#')?;
    if !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        3 => {
            let value = u32::from_str_radix(hex, 16).ok()?;
            Some(((value & 0xf00) << 8 | (value & 0xf0) << 4 | value & 0xf) * 17)
        }
        6 => u32::from_str_radix(hex, 16).ok(),
        _ => None,
    }
}
pub(super) fn size(value: &str) -> Option<f64> {
    let value = value.trim();
    let n = if let Some(px) = value.strip_suffix("px") {
        px.parse::<f64>().ok()? * 0.75
    } else {
        value.trim_end_matches("pt").parse().ok()?
    };
    n.is_finite().then(|| n.clamp(6., 48.))
}

impl Properties {
    pub(super) fn format(&self) -> Format {
        **self.resolved.get_or_init(|| Box::new(self.resolve()))
    }

    fn resolve(&self) -> Format {
        let mut f = Format {
            family: Family::Sans,
            size: 11.,
            style: 0,
            align: "left",
            color: None,
            background: None,
            decoration: Decoration::None,
        };
        for rule in self.get("Style").split(';') {
            let Some((key, value)) = rule.split_once(':') else {
                continue;
            };
            let value = value.trim();
            match key.trim().to_ascii_lowercase().as_str() {
                "font-family" => f.family = family(value).unwrap_or(f.family),
                "font-size" => f.size = size(value).unwrap_or(f.size),
                "font-weight" => match value {
                    "normal" | "400" => f.style &= !1,
                    "bold" | "700" => f.style |= 1,
                    _ => {}
                },
                "font-style" => match value {
                    "normal" => f.style &= !2,
                    "italic" => f.style |= 2,
                    _ => {}
                },
                "text-align" => f.align = alignment(value).unwrap_or(f.align),
                "text-decoration" => match value {
                    "underline" => f.decoration = Decoration::Underline,
                    "line-through" => f.decoration = Decoration::Strike,
                    "none" => f.decoration = Decoration::None,
                    _ => {}
                },
                "color" => f.color = color(value).or(f.color),
                "background-color" => f.background = color(value).or(f.background),
                _ => {}
            }
        }
        // Ramus writes dedicated attributes after the CSS of the template.
        if let Some(value) = family(self.get("Font")) {
            f.family = value;
        }
        if let Some(value) = size(self.get("FontSize")) {
            f.size = value;
        }
        if let Some(value) = alignment(self.get("TextAlign")) {
            f.align = value;
        }
        f.style |= self.get("FontType").parse::<i32>().unwrap_or(0) & 3;
        f
    }
    pub(super) fn css(&self) -> String {
        let f = self.format();
        let fallback = match f.family {
            Family::Sans => "Arial,sans-serif",
            Family::Serif => "'Times New Roman',serif",
            Family::Mono => "'Courier New',monospace",
        };
        let mut style = format!(
            "font-size:{}pt;text-align:{};font-family:'{}',{};",
            f.size,
            f.align,
            f.family.name(),
            fallback
        );
        if self.indent() > 0. {
            write!(style, "margin-left:{}pt;", self.indent()).unwrap();
        }
        if f.style & 1 != 0 {
            style.push_str("font-weight:700;");
        }
        if f.style & 2 != 0 {
            style.push_str("font-style:italic;");
        }
        if let Some(width) = self.width_percent() {
            write!(style, "width:{width}%;").unwrap();
        }
        if let Some(color) = f.color {
            write!(style, "color:#{color:06x};").unwrap();
        }
        if let Some(bg) = f.background {
            write!(style, "background-color:#{bg:06x};").unwrap();
        }
        match f.decoration {
            Decoration::None => {}
            Decoration::Underline => style.push_str("text-decoration:underline;"),
            Decoration::Strike => style.push_str("text-decoration:line-through;"),
        }
        style
    }
}
