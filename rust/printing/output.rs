//! Physical paper can contain a whole diagram, one of its horizontal
//! panels, or two consecutive panels. PDF and both print backends use the
//! very same clip rectangles as the editor preview.
use super::*;
use std::fmt::Write as _;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, clap::ValueEnum)]
pub enum Pagination {
    #[default]
    Whole,
    Split,
    TwoUp,
}
impl Pagination {
    pub const ALL: [Self; 3] = [Self::Whole, Self::Split, Self::TwoUp];
    pub fn title(self) -> &'static str {
        match self {
            Self::Whole => "Целиком",
            Self::Split => "По частям",
            Self::TwoUp => "По две части",
        }
    }
    pub fn description(self) -> &'static str {
        match self {
            Self::Whole => "Одна диаграмма на страницу, включая широкие листы",
            Self::Split => "Каждая часть широкого листа на отдельной странице слева направо",
            Self::TwoUp => "Две части или диаграммы друг под другом на книжной странице",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    pub sheet: Id,
    /// Zero-based index from the left.
    pub index: u32,
    pub count: u32,
    /// Clip in paper coordinates, with the origin at the top left.
    pub placement: Placement,
}
impl Panel {
    pub fn label(self, name: &str) -> String {
        if self.count == 1 {
            name.to_owned()
        } else {
            format!("{} · {}/{}", name, self.index + 1, self.count)
        }
    }
    pub(crate) fn origin(self) -> f32 {
        self.placement.x - self.index as f32 * self.placement.w
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PrintedPage {
    parts: Vec<Panel>,
    color: ColorMode,
}

impl PrintedPage {
    pub fn parts(&self) -> &[Panel] {
        &self.parts
    }
    pub fn mm(&self) -> (f32, f32) {
        self.parts[0].placement.mm()
    }
    pub fn preview(&self, m: &Model) -> Result<String> {
        let Placement { width, height, .. } = self.parts[0].placement;
        let mut svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}"><rect width="100%" height="100%" fill="white"/>"#
        );
        let mut previous = None;
        let mut diagram = String::new();
        for (i, &panel) in self.parts.iter().enumerate() {
            let page = m.pages.get(&panel.sheet).context("Нет листа для печати")?;
            if previous != Some(panel.sheet) {
                diagram = render::display_sheet(m, page, self.color.style())?.0;
                previous = Some(panel.sheet);
            }
            let Placement { x, y, w, h, .. } = panel.placement;
            let scale = w * panel.count as f32 / page.area().w as f32;
            let offset = panel.origin();
            write!(
                svg,
                r##"<defs><clipPath id="frame{i}"><rect x="{x}" y="{y}" width="{w}" height="{h}"/></clipPath></defs><g clip-path="url(#frame{i})"><g transform="translate({offset} {y}) scale({scale})">{diagram}</g></g>"##
            )?;
        }
        svg.push_str("</svg>");
        Ok(svg)
    }
}

impl Options {
    /// Resolve physical pages before starting any print or creating a file.
    /// Two-up uses portrait paper, with a 3 mm gap between the drawings.
    /// On mixed original paper sizes, never put A3 and A4 on the same page:
    /// doing that would change the scale halfway through a long diagram.
    pub fn output(self, m: &Model, ids: &[Id], layout: Pagination) -> Result<Vec<PrintedPage>> {
        ensure!(!ids.is_empty(), "Отметьте хотя бы один лист");
        let mut result: Vec<PrintedPage> = Vec::with_capacity(ids.len());
        let pair = layout == Pagination::TwoUp;
        for &id in ids {
            let d = m.pages.get(&id).context("Нет листа для печати")?;
            let count = if layout == Pagination::Whole {
                1
            } else {
                d.panels()
            };
            let (mut width, mut height) = self.paper.landscape(d);
            if self.paper == Paper::Original {
                width /= count as f32;
            }
            if pair || self.orientation == Orientation::Portrait {
                std::mem::swap(&mut width, &mut height);
            }
            let area = d.area();
            for index in 0..count {
                let w = width * PT_PER_MM;
                let h = height * PT_PER_MM;
                let lower = pair
                    && result.last().is_some_and(|last| {
                        let first = last.parts[0].placement;
                        last.parts.len() == 1 && first.width == w && first.height == h
                    });
                let mut margins = self.margins;
                if pair {
                    margins.validate()?;
                    let split = (height + margins.top - margins.bottom) * 0.5;
                    if lower {
                        margins.top = split + 1.5;
                    } else {
                        margins.bottom = height - split + 1.5;
                    }
                }
                let placement = Placement::fit(
                    w,
                    h,
                    area.w as f32 / count as f32,
                    (area.h + TOP + BOTTOM) as f32,
                    margins,
                )?;
                let part = Panel {
                    sheet: id,
                    index,
                    count,
                    placement,
                };
                if lower {
                    result.last_mut().unwrap().parts.push(part);
                } else {
                    result.push(PrintedPage {
                        parts: vec![part],
                        color: self.color,
                    });
                }
            }
        }
        Ok(result)
    }

    pub fn pdf_with_layout(self, m: &Model, ids: &[Id], layout: Pagination) -> Result<Vec<u8>> {
        let pages = self.output(m, ids, layout)?;
        let nodes = m
            .tree()
            .into_iter()
            .map(|n| (n.id, n))
            .collect::<BTreeMap<_, _>>();
        let mut labels = Vec::with_capacity(pages.len());
        for page in &pages {
            let mut labels_for_page = Vec::with_capacity(page.parts.len());
            for panel in &page.parts {
                let node = nodes.get(&panel.sheet).context("Лист вне дерева модели")?;
                labels_for_page.push(panel.label(&format!("{}  {}", node.code, node.name)));
            }
            labels.push(labels_for_page.join("   /   "));
        }
        render::pdf::diagrams(&pages, &labels, |id| self.diagram(m, id))
    }
}
