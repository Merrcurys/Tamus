//! Defaults are part of the local preferences, never RSF metadata.
//! Placing an object takes a copy. Editing an existing object, pasting,
//! opening a template or applying a style keeps that object's own values.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::desktop) struct Brush {
    pub font: model::Font,
    pub ink: u32,
    pub fill: u32,
}
impl Default for Brush {
    fn default() -> Self {
        Self {
            font: Default::default(),
            ink: 0,
            fill: 0xffffff,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(in crate::desktop) struct Tables {
    pub on: bool,
    pub stripes: bool,
    pub ink: u32,
    pub row: [u32; 2],
    pub link: u32,
    pub heading: u32,
    pub marker: u32,
}

impl Tables {
    pub fn standard(dark: bool) -> Self {
        if dark {
            Self {
                on: false,
                stripes: true,
                ink: 0xe7effb,
                row: [0x182230, 0x1d2b3c],
                link: 0x174843,
                heading: 0x203b60,
                marker: 0x85b8ff,
            }
        } else {
            Self {
                on: false,
                stripes: true,
                ink: 0x19293e,
                row: [0xffffff, 0xf2f6fb],
                link: 0xd9f4e9,
                heading: 0xddebff,
                marker: 0x1e5ac5,
            }
        }
    }

    pub fn row(&self, n: usize) -> Option<(Color, Color)> {
        self.on.then(|| {
            let back = rgb(self.row[usize::from(self.stripes && n.is_multiple_of(2))]);
            (back, contrast(back, rgb(self.ink)))
        })
    }

    pub fn connected(&self, header: bool) -> Option<(Color, Color)> {
        self.on.then(|| {
            let back = rgb(if header { self.heading } else { self.link });
            (back, contrast(back, rgb(self.ink)))
        })
    }

    pub fn marker(&self) -> Color {
        if self.on {
            contrast(rgb(self.link), rgb(self.marker))
        } else {
            palette().accent
        }
    }
}

pub(super) fn rgb(value: u32) -> Color {
    let [_, r, g, b] = value.to_be_bytes();
    Color::from_rgb(r, g, b)
}

fn luminance(color: Color) -> f32 {
    let [r, g, b, _] = color.to_array().map(|v| {
        let v = f32::from(v) / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Respect the requested ink when it remains legible on both alternating
/// backgrounds. Black or white is always sufficient for opaque sRGB.
pub(super) fn contrast(bg: Color, ink: Color) -> Color {
    let a = luminance(bg) + 0.05;
    let b = luminance(ink) + 0.05;
    if a.max(b) / a.min(b) >= 4.5 {
        ink
    } else if a / 0.05 > 1.05 / a {
        Color::BLACK
    } else {
        Color::WHITE
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::desktop) struct Options {
    pub reopen: bool,
    pub preview_at_start: bool,
    pub port: u16,
    pub rename_on_double: bool,
    pub smooth: bool,
    pub cache: bool,
    pub secondary: u8,
    pub paper: [u32; 2],
    pub tables: [Tables; 2],
    pub brushes: [Brush; 6],
}

impl Default for Options {
    fn default() -> Self {
        Self {
            reopen: false,
            preview_at_start: false,
            port: 0,
            rename_on_double: false,
            smooth: true,
            cache: true,
            secondary: 2,
            paper: [0xffffeb, 0x1a2738],
            tables: [Tables::standard(false), Tables::standard(true)],
            brushes: Default::default(),
        }
    }
}

pub(super) const NAMES: [&str; 6] = [
    "Процесс",
    "Внешняя сущность",
    "Хранилище",
    "Роль DFDS",
    "Стрелка",
    "Надпись",
];

impl Options {
    pub fn block(&self, kind: Id) -> &Brush {
        &self.brushes[match kind {
            1001 => 1,
            1002 => 2,
            1003 => 3,
            _ => 0,
        }]
    }
    pub fn arrow(&self) -> &Brush {
        &self.brushes[4]
    }
    pub fn note(&self) -> &Brush {
        &self.brushes[5]
    }
    pub fn rows(&self) -> Tables {
        self.tables[usize::from(palette().dark)]
    }

    pub fn new_blocks(&self, p: &mut Project, page: Id, ids: &[Id]) {
        let brush = self.block(3);
        if brush == &Brush::default() {
            return;
        }
        let Some(sheet) = p.page_mut(page) else {
            return;
        };
        let selected = ids.iter().copied().collect::<BTreeSet<_>>();
        for b in &mut sheet.blocks {
            if selected.contains(&b.id) {
                brush.set_block(b);
            }
        }
    }

    pub fn style(&self, dark: bool) -> render::SheetStyle {
        let background = self.paper[usize::from(dark)];
        if self.secondary == 2 && background == if dark { 0x1a2738 } else { 0xffffeb } {
            if dark {
                render::SheetStyle::Dark
            } else {
                render::SheetStyle::Original
            }
        } else {
            render::SheetStyle::Display {
                // The user can choose light paper in a dark UI or vice
                // versa. Base line and text colours on the actual paper.
                dark: luminance(rgb(background)) < 0.175,
                background: background & 0xffffff,
                secondary: self.secondary.clamp(1, 20),
            }
        }
    }
}

impl Brush {
    pub fn set_block(&self, b: &mut tamus::Block) {
        b.fill = self.fill & 0xffffff;
        b.ink = self.ink & 0xffffff;
        b.font.clone_from(&self.font);
    }
    pub fn set_arrow(&self, p: &mut Project, page: Id, id: Id) {
        if let Some(a) = p
            .page_mut(page)
            .and_then(|d| d.arrows.iter_mut().find(|a| a.id == id))
        {
            a.color = self.ink & 0xffffff;
            a.font.clone_from(&self.font);
        }
    }
}
