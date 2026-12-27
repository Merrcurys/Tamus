//! Snapshot the visual fields of one object, never its identity or data.
//! The sample can be reused after navigation or a change to the source.
use crate::{Arrow, Page, Rect, editing::Selection, line::Stroke, model::Font};
use anyhow::{Context, Result, ensure};

#[derive(Clone, Debug)]
struct Line {
    width: f64,
    dash: String,
    stroke: Stroke,
}

#[derive(Clone, Debug)]
pub struct Brush {
    font: Font,
    ink: u32,
    fill: Option<u32>,
    size: Option<(f64, f64)>,
    line: Option<Line>,
}

impl Brush {
    pub(super) fn from_arrow(a: &Arrow) -> Self {
        Self {
            font: a.font.clone(),
            ink: a.color,
            fill: None,
            size: None,
            line: Some(Line {
                width: a.width,
                dash: a.dash.clone(),
                stroke: a.stroke.clone(),
            }),
        }
    }
    pub fn sample(page: &Page, object: Selection) -> Result<Self> {
        Ok(match object {
            Selection::Block(id) => {
                let b = page.block(id).context("Нет блока для образца")?;
                Self {
                    font: b.font.clone(),
                    ink: b.ink,
                    fill: Some(b.fill),
                    size: Some((b.rect.w, b.rect.h)),
                    line: None,
                }
            }
            Selection::Note(i) => {
                let n = page.notes.get(i).context("Нет надписи для образца")?;
                Self {
                    font: n.font.clone(),
                    ink: n.color,
                    fill: None,
                    size: Some((n.rect.w, n.rect.h)),
                    line: None,
                }
            }
            Selection::Arrow(id) => {
                Self::from_arrow(page.arrow(id).context("Нет стрелки для образца")?)
            }
        })
    }

    pub(super) fn apply_line(&self, target: &mut Arrow) -> bool {
        let mut changed = target.color != self.ink || target.font != self.font;
        if target.font != self.font {
            target.invalidate_caption();
            target.font.clone_from(&self.font);
        }
        target.color = self.ink;
        if let Some(line) = &self.line {
            changed |= target.width != line.width
                || target.dash != line.dash
                || target.stroke != line.stroke;
            target.width = line.width;
            target.dash.clone_from(&line.dash);
            target.stroke.clone_from(&line.stroke);
        }
        changed
    }

    fn bounds(&self, original: Rect, area: Rect, size: bool) -> Result<Rect> {
        if size && let Some((w, h)) = self.size {
            let rect = Rect::new(original.x, original.y, w, h);
            if rect != original {
                ensure!(
                    rect.valid() && rect.inside(area) == rect,
                    "Объект выйдет за поля. Нажмите с Shift, чтобы сохранить размер."
                );
            }
            return Ok(rect);
        }
        Ok(original)
    }

    /// The anchor stays at the upper left. Check the entire geometry change
    /// before touching any field, then re-route connected lines as for a drag.
    pub fn paint(&self, page: &mut Page, object: Selection, size: bool) -> Result<bool> {
        match object {
            Selection::Block(id) => {
                let index = page
                    .blocks
                    .iter()
                    .position(|b| b.id == id)
                    .context("Нет выбранного блока")?;
                let b = &page.blocks[index];
                let rect = self.bounds(b.rect, page.block_area(), size)?;
                let resizing = rect != b.rect;
                if resizing {
                    for other in page.blocks.iter().filter(|v| v.id != id) {
                        ensure!(
                            !rect.overlaps(other.rect) || b.rect.overlaps(other.rect),
                            "Блок перекроет «{}». Нажмите с Shift, чтобы сохранить размер.",
                            other.name
                        );
                    }
                }
                let b = &mut page.blocks[index];
                let fill = self.fill.unwrap_or(b.fill);
                let changed =
                    resizing || b.font != self.font || b.ink != self.ink || b.fill != fill;
                b.font.clone_from(&self.font);
                b.ink = self.ink;
                b.fill = fill;
                if resizing {
                    page.place_blocks([(id, rect)].into(), None);
                }
                Ok(changed)
            }
            Selection::Note(i) => {
                let area = page.area();
                let n = page.notes.get_mut(i).context("Нет выбранной надписи")?;
                let rect = self.bounds(n.rect, area, size)?;
                let changed = rect != n.rect || n.font != self.font || n.color != self.ink;
                n.rect = rect;
                n.font.clone_from(&self.font);
                n.color = self.ink;
                Ok(changed)
            }
            Selection::Arrow(id) => {
                let arrow = page
                    .arrows
                    .iter_mut()
                    .find(|a| a.id == id)
                    .context("Нет выбранной стрелки")?;
                Ok(self.apply_line(arrow))
            }
        }
    }
}
