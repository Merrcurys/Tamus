//! Initial layout of a decomposition. The preview calls the same routine
//! as the editor. Existing child sheets must never be repopulated.
use crate::{Block, Id, Notation, Page, Point, Project, Rect};
use anyhow::{Context, Result, ensure};

pub const MIN: usize = 2;
pub const MAX: usize = 20;
pub const DEFAULT: usize = 4;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub enum Layout {
    #[default]
    Stairs,
    Grid,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub enum Order {
    /// Ramus sorts on the left coordinate, then the top coordinate,
    /// whenever an IDL import assigns rectangles to the new functions.
    #[default]
    Columns,
    Rows,
}
impl Order {
    pub fn title(self) -> &'static str {
        match self {
            Self::Columns => "По столбцам",
            Self::Rows => "По строкам",
        }
    }
}
impl Layout {
    pub fn title(self) -> &'static str {
        match self {
            Self::Stairs => "Ступени",
            Self::Grid => "Сетка",
        }
    }
    /// Reserve an empty band for the incoming and outgoing boundary stubs.
    /// Long staircases wrap so all twenty blocks remain individually legible.
    pub fn boxes(self, area: Rect, count: usize) -> Result<Vec<Rect>> {
        self.boxes_in(area, count, Order::default())
    }
    pub fn boxes_in(self, area: Rect, count: usize, order: Order) -> Result<Vec<Rect>> {
        ensure!(
            (MIN..=MAX).contains(&count),
            "Выберите от {MIN} до {MAX} блоков"
        );
        let inner = area.expand(-80.);
        ensure!(
            inner.w >= 320. && inner.h >= 180.,
            "Недостаточный размер диаграммы"
        );
        if self == Self::Stairs && count <= 6 {
            let steps = (count - 1) as f64;
            let w = (inner.w / (count as f64) - 12.).clamp(72., 144.);
            let h = (w * 5. / 9.).min(80.);
            return Ok((0..count)
                .map(|i| {
                    let t = i as f64 / steps;
                    Rect::new(
                        inner.x + (inner.w - w) * t,
                        inner.y + (inner.h - h) * t,
                        w,
                        h,
                    )
                })
                .collect());
        }
        let cols = match count {
            2..=4 => 2,
            5..=9 => 3,
            10..=16 => 4,
            _ => 5,
        };
        let rows = count.div_ceil(cols);
        let cw = inner.w / cols as f64;
        let ch = inner.h / rows as f64;
        let step = if self == Self::Stairs { ch * 0.23 } else { 0. };
        let w = (cw - 22.).min(144.);
        let h = (ch - 16. - step).min(w * 5. / 9.).min(80.);
        let mut boxes = (0..count)
            .map(|i| {
                let (r, c) = (i / cols, i % cols);
                let columns = (count - r * cols).min(cols);
                let dx = c as f64 - (columns - 1) as f64 / 2.;
                let x = inner.center().x + cw * dx;
                let y = inner.y + (r as f64 + 0.5) * ch + step * dx / (cols - 1) as f64;
                Rect::at(Point::new(x, y), w, h)
            })
            .collect::<Vec<_>>();
        if order == Order::Columns {
            boxes.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        }
        Ok(boxes)
    }
}
impl Project {
    /// Empty labels are numbered. Validate the entire plan before assigning
    /// IDs or pairing boundary arrows on the parent diagram.
    pub fn decompose_blocks(
        &mut self,
        parent: Id,
        id: Id,
        notation: Notation,
        layout: Layout,
        names: &[String],
    ) -> Result<Vec<Id>> {
        self.decompose_ordered(parent, id, notation, layout, Order::default(), names)
    }
    pub fn decompose_ordered(
        &mut self,
        parent: Id,
        id: Id,
        notation: Notation,
        layout: Layout,
        order: Order,
        names: &[String],
    ) -> Result<Vec<Id>> {
        ensure!(
            self.page(parent)
                .and_then(|p| p.block(id))
                .is_some_and(Block::process),
            "Выберите процесс на родительской диаграмме"
        );
        ensure!(
            self.page(id).is_none_or(|p| !p.has_content()),
            "У блока уже есть декомпозиция"
        );
        let m = self.model(parent).context("Нет родительской модели")?;
        let area = m
            .pages
            .get(&id)
            .map(Page::area)
            .unwrap_or_else(|| m.new_sheet(id, notation).area());
        let positions = layout.boxes_in(area, names.len(), order)?;
        self.decompose(parent, id, notation)?;
        let mut blocks = Vec::with_capacity(names.len());
        for (i, (pos, name)) in positions.into_iter().zip(names).enumerate() {
            let name = if name.trim().is_empty() {
                format!("Процесс {}", i + 1)
            } else {
                name.trim().to_owned()
            };
            let mut b = Block::new(self.allocate(), name, pos.center());
            b.rect = pos;
            blocks.push(b);
        }
        let created = blocks.iter().map(|b| b.id).collect();
        self.page_mut(id)
            .context("Нет листа для декомпозиции")?
            .blocks = blocks;
        Ok(created)
    }
}
