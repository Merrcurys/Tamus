//! DFDS process headings, optional deadlines and extended instructions.
use super::{Block, Model, Point, SheetStyle, Svg};
use std::fmt::Write as _;

struct Section {
    rows: Vec<String>,
    size: f64,
    centered: bool,
}
impl Section {
    fn height(&self) -> f64 {
        self.size * 1.25 * self.rows.len() as f64
    }
}
impl Svg {
    pub(super) fn dfds_contents(&mut self, m: &Model, b: &Block) {
        let bounds = b.rect.expand(-3.);
        if !bounds.valid() {
            return;
        }
        let width = (bounds.w - 3.).max(1.);
        let style = b.font.style;
        let heading = m.dfds_text(b, &b.name);
        let term = m.term(b.id);
        let deadline = if term.is_empty() {
            String::new()
        } else {
            format!("Сроки  {term}")
        };
        let detail = m.dfds_text(b, &b.long_name);
        let mut size = f64::from(b.font.size.clamp(4, 240));
        let sections = loop {
            let mut rows = vec![];
            for (i, text) in [heading.as_ref(), deadline.as_str(), detail.as_ref()]
                .into_iter()
                .enumerate()
            {
                if text.trim().is_empty() {
                    continue;
                }
                let font = if i == 0 {
                    size
                } else {
                    let minus = match self.1 {
                        SheetStyle::Display { secondary, .. } => f64::from(secondary),
                        _ => 2.,
                    };
                    (size - minus).max(5.).min(size)
                };
                rows.push(Section {
                    rows: b.font.family().wrap(text, width, font, style),
                    size: font,
                    centered: i == 0,
                });
            }
            let height = rows.iter().map(Section::height).sum::<f64>()
                + rows.len().saturating_sub(1) as f64 * 4.;
            if height <= bounds.h || size <= 7. {
                break rows;
            }
            size = (size * 0.86).max(7.);
        };
        let mut y = bounds.y;
        for (i, section) in sections.iter().enumerate() {
            let size = section.size;
            if i > 0 {
                if y + 4. + size > bounds.max().y {
                    break;
                }
                write!(
                    self.0,
                    "<path d=\"M{} {}H{}\" stroke-dasharray=\"1 2\"/>",
                    b.rect.x,
                    y + 1.,
                    b.rect.max().x
                )
                .unwrap();
                y += 4.;
            }
            let (x, anchor) = if section.centered {
                (bounds.center().x, "middle")
            } else {
                (bounds.x, "start")
            };
            for (row, line) in section.rows.iter().enumerate() {
                if y + size > bounds.max().y {
                    return;
                }
                let pos = Point::new(x, y + size * 0.94);
                let more = row + 1 < section.rows.len() || i + 1 < sections.len();
                if more && y + size * 2.25 > bounds.max().y {
                    let mut line = line.clone();
                    while !line.is_empty()
                        && b.font.family().measure(&line, size, style) + size > width
                    {
                        line.pop();
                    }
                    line.push('…');
                    self.text(pos, anchor, &line, size, style, b.ink);
                    return;
                }
                self.text(pos, anchor, line, size, style, b.ink);
                y += size * 1.25;
            }
        }
    }
}
