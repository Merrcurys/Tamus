//! Physical paper geometry shared by preview, vector PDF and printer output.
//! Margins are measured from the paper edges, in millimetres. Axes in the
//! preview run from the top left. The PDF coordinate flip is done once.
use crate::{
    Id, Model, Page,
    model::{BOTTOM, TOP, TreeNode},
    render,
};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

pub const PT_PER_MM: f32 = 72. / 25.4;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, clap::ValueEnum)]
pub enum Paper {
    #[default]
    Original,
    A5,
    A4,
    A3,
    A2,
    A1,
    A0,
    Letter,
    Legal,
}
impl Paper {
    pub const ALL: [Self; 9] = [
        Self::Original,
        Self::A5,
        Self::A4,
        Self::A3,
        Self::A2,
        Self::A1,
        Self::A0,
        Self::Letter,
        Self::Legal,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::Original => "Как в модели",
            Self::A5 => "A5",
            Self::A4 => "A4",
            Self::A3 => "A3",
            Self::A2 => "A2",
            Self::A1 => "A1",
            Self::A0 => "A0",
            Self::Letter => "Letter",
            Self::Legal => "Legal",
        }
    }
    fn landscape(self, page: &Page) -> (f32, f32) {
        match self {
            Self::Original => {
                let (paper, base) = if page.size.starts_with("A3") {
                    (Self::A3, 1600.)
                } else {
                    (Self::A4, 800.)
                };
                let (w, h) = paper.landscape(page);
                (w * (page.area().w as f32 / base), h)
            }
            Self::A5 => (210., 148.),
            Self::A4 => (297., 210.),
            Self::A3 => (420., 297.),
            Self::A2 => (594., 420.),
            Self::A1 => (841., 594.),
            Self::A0 => (1189., 841.),
            Self::Letter => (279.4, 215.9),
            Self::Legal => (355.6, 215.9),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Default, clap::ValueEnum)]
pub enum Orientation {
    #[default]
    Landscape,
    Portrait,
}
impl Orientation {
    pub fn title(self) -> &'static str {
        match self {
            Self::Landscape => "Альбомная",
            Self::Portrait => "Книжная",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum ColorMode {
    #[default]
    Color,
    Monochrome,
    Original,
}
impl ColorMode {
    pub const ALL: [Self; 3] = [Self::Color, Self::Monochrome, Self::Original];
    pub fn title(self) -> &'static str {
        match self {
            Self::Color => "Цветная",
            Self::Monochrome => "Чёрно-белая",
            Self::Original => "С фоном",
        }
    }
    fn style(self) -> render::SheetStyle {
        match self {
            Self::Color => render::SheetStyle::Paper,
            Self::Monochrome => render::SheetStyle::Monochrome,
            Self::Original => render::SheetStyle::Original,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Margins {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}
impl Margins {
    pub const fn uniform(mm: f32) -> Self {
        Self {
            left: mm,
            right: mm,
            top: mm,
            bottom: mm,
        }
    }
}
impl Default for Margins {
    fn default() -> Self {
        Self::uniform(12. / PT_PER_MM)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Options {
    pub paper: Paper,
    pub orientation: Orientation,
    pub color: ColorMode,
    pub margins: Margins,
}

/// Sheet size and the fitted diagram rectangle in PDF points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub width: f32,
    pub height: f32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Placement {
    pub(crate) fn fit(width: f32, height: f32, sw: f32, sh: f32, margins: Margins) -> Result<Self> {
        let Margins {
            left,
            right,
            top,
            bottom,
        } = margins;
        ensure!(
            [left, right, top, bottom]
                .iter()
                .all(|n| n.is_finite() && *n >= 0.),
            "Поля должны быть неотрицательными числами"
        );
        ensure!(
            [width, height, sw, sh]
                .iter()
                .all(|n| n.is_finite() && *n > 0.),
            "Некорректный размер листа"
        );
        let dw = width - PT_PER_MM * (left + right);
        let dh = height - PT_PER_MM * (top + bottom);
        ensure!(
            dw >= PT_PER_MM && dh >= PT_PER_MM,
            "Заданные поля не оставляют места для схемы"
        );
        let scale = (dw / sw).min(dh / sh);
        let (w, h) = (scale * sw, scale * sh);
        Ok(Self {
            width,
            height,
            x: left * PT_PER_MM + (dw - w) / 2.,
            y: top * PT_PER_MM + (dh - h) / 2.,
            w,
            h,
        })
    }
    pub fn mm(self) -> (f32, f32) {
        (self.width / PT_PER_MM, self.height / PT_PER_MM)
    }
}
impl Options {
    pub fn placement(self, page: &Page) -> Result<Placement> {
        let (mut w, mut h) = self.paper.landscape(page);
        if self.orientation == Orientation::Portrait {
            std::mem::swap(&mut w, &mut h);
        }
        let area = page.area();
        Placement::fit(
            w * PT_PER_MM,
            h * PT_PER_MM,
            area.w as f32,
            (area.h + TOP + BOTTOM) as f32,
            self.margins,
        )
    }
    fn diagram(self, m: &Model, id: Id) -> Result<String> {
        let page = m.pages.get(&id).context("Нет листа для печати")?;
        Ok(render::display_sheet(m, page, self.color.style())?.0)
    }
    pub fn preview(self, m: &Model, id: Id) -> Result<String> {
        let page = m.pages.get(&id).context("Нет листа для печати")?;
        let Placement {
            width,
            height,
            x,
            y,
            w,
            ..
        } = self.placement(page)?;
        let scale = w / page.area().w as f32;
        let diagram = self.diagram(m, id)?;
        Ok(format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}"><rect width="100%" height="100%" fill="white"/><g transform="translate({x} {y}) scale({scale})">{diagram}</g></svg>"#
        ))
    }
    pub fn pdf(self, m: &Model, ids: &[Id]) -> Result<Vec<u8>> {
        ensure!(!ids.is_empty(), "Отметьте хотя бы один лист");
        let nodes = m
            .tree()
            .into_iter()
            .map(|n| (n.id, n))
            .collect::<BTreeMap<_, _>>();
        let mut labels = Vec::with_capacity(ids.len());
        let mut layouts = Vec::with_capacity(ids.len());
        for &id in ids {
            let node = nodes.get(&id).context("Лист вне дерева модели")?;
            labels.push(format!("{}  {}", node.code, node.name));
            layouts.push(self.placement(m.pages.get(&id).context("Нет листа для печати")?)?);
        }
        render::pdf_document(ids.len(), &labels, |i| {
            Ok((
                self.diagram(m, ids[i])?,
                layouts[i].width,
                layouts[i].height,
                self.margins,
            ))
        })
    }
}

/// All printable sheets in model order. A block which has never been
/// decomposed does not introduce an empty page in printed output.
pub fn sheets(m: &Model) -> Vec<TreeNode> {
    m.tree()
        .into_iter()
        .filter(|n| n.id == m.root || m.pages.get(&n.id).is_some_and(Page::has_content))
        .collect()
}

pub fn branch(sheets: &[TreeNode], root: Id) -> BTreeSet<Id> {
    let Some(i) = sheets.iter().position(|n| n.id == root) else {
        return BTreeSet::new();
    };
    let depth = sheets[i].depth;
    std::iter::once(root)
        .chain(
            sheets[i + 1..]
                .iter()
                .take_while(|n| n.depth > depth)
                .map(|n| n.id),
        )
        .collect()
}

pub fn select(m: &Model, codes: &[String], under: Option<&str>) -> Result<Vec<Id>> {
    ensure!(
        under.is_none() || codes.is_empty(),
        "Выберите список листов или одну ветку"
    );
    let tree = m.tree();
    let printable =
        |n: &TreeNode| n.id == m.root || m.pages.get(&n.id).is_some_and(Page::has_content);
    let pages = tree
        .iter()
        .filter(|n| printable(n))
        .cloned()
        .collect::<Vec<_>>();
    let resolve = |code: &str| -> Result<Id> {
        Ok(TreeNode::by_code(&tree, code)?
            .filter(|n| printable(n))
            .with_context(|| format!("Нет заполненного листа «{code}»"))?
            .id)
    };
    let selected = if let Some(code) = under {
        branch(&pages, resolve(code)?)
    } else if codes.is_empty() {
        pages.iter().map(|n| n.id).collect()
    } else {
        codes
            .iter()
            .map(|s| resolve(s))
            .collect::<Result<BTreeSet<_>>>()?
    };
    Ok(pages
        .iter()
        .filter(|n| selected.contains(&n.id))
        .map(|n| n.id)
        .collect())
}
