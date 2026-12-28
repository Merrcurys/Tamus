//! Model paper, independent page overrides and the two resize choices
//! exposed by ProjectOptionsPanel in Ramus.
use crate::{Model, Page};
use anyhow::{Result, ensure};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Resize {
    /// Apply to pages with a different format as well as inherited ones.
    pub include_custom: bool,
    /// Double/halve drawing coordinates on A4 ⇄ A3 transitions.
    pub drawings: bool,
    /// Scale text separately, including arrow captions and free notes.
    pub fonts: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub changed: usize,
    pub preserved: usize,
    pub compressed: usize,
    pub fonts: usize,
}

pub fn valid(size: &str) -> bool {
    let (base, count) = size.split_once('x').unwrap_or((size, "1"));
    matches!(base, "A3" | "A4")
        && (count == "1" && !size.contains('x')
            || matches!(count, "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "10"))
}

fn ratio(sheet: &Page, size: &str) -> f64 {
    match (sheet.size.starts_with("A3"), size.starts_with("A3")) {
        (false, true) => 2.,
        (true, false) => 0.5,
        _ => 1.,
    }
}

impl Model {
    pub fn set_default_paper(&mut self, size: &str, how: Resize) -> Result<Summary> {
        ensure!(
            valid(size),
            "Выберите A4 или A3 и от 1 до 10 листов по горизонтали"
        );
        let mut summary = Summary::default();
        for sheet in self.pages.values_mut() {
            if sheet.size != self.default_size && !how.include_custom {
                summary.preserved += 1;
                continue;
            }
            if sheet.size == size {
                continue;
            }
            let scale = ratio(sheet, size);
            let factor = if how.drawings { scale } else { 1. };
            if sheet.resize_model_paper(size, factor) {
                summary.compressed += 1;
            }
            if how.fonts && scale != 1. {
                for font in sheet
                    .blocks
                    .iter_mut()
                    .map(|b| &mut b.font)
                    .chain(sheet.arrows.iter_mut().map(|a| {
                        a.invalidate_caption();
                        &mut a.font
                    }))
                    .chain(sheet.notes.iter_mut().map(|n| &mut n.font))
                {
                    if font.size <= 0 {
                        continue;
                    }
                    let next = (f64::from(font.size) * scale).floor().clamp(4., 240.) as i32;
                    if next != font.size {
                        font.size = next;
                        summary.fonts += 1;
                    }
                }
            }
            summary.changed += 1;
        }
        size.clone_into(&mut self.default_size);
        Ok(summary)
    }
}
