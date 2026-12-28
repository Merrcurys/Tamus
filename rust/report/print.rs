//! Portrait A4 layout for reports. Reuse the diagram font and PDF writer,
//! retaining selectable text as well as consistent line breaks on all OSes.
use super::{
    Block, Document, Properties, Table,
    format::{Decoration, Format},
    inline::{self, Wrapped},
};
use crate::{
    Point, Rect,
    render::{self, Svg},
};
use anyhow::{Result, ensure};

mod spans;
const LEFT: f64 = 34.;
const RIGHT: f64 = 561.;
const WIDTH: f64 = RIGHT - LEFT;
const TOP: f64 = 50.;
const BOTTOM: f64 = 802.;
const INK: u32 = 0x20324b;

struct PageSet<'a> {
    title: &'a str,
    pages: Vec<String>,
    svg: Svg,
    y: f64,
    bytes: usize,
}

impl<'a> PageSet<'a> {
    fn new(title: &'a str) -> Self {
        let mut set = Self {
            title,
            pages: vec![],
            svg: Svg::default(),
            y: 0.,
            bytes: 0,
        };
        set.start();
        set
    }
    fn start(&mut self) {
        self.y = TOP;
        self.svg.0 = String::from(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="595" height="842" viewBox="0 0 595 842" font-family="Liberation Sans"><rect width="595" height="842" fill="white"/>"#,
        );
        let short = self.title.chars().take(78).collect::<String>();
        self.svg
            .text(Point::new(LEFT, 26.), "start", &short, 9., 1, 0x2353a0);
        self.svg
            .text(Point::new(RIGHT, 26.), "end", "Tamus", 9., 1, 0x2353a0);
        self.svg
            .rect(Rect::new(LEFT, 34., WIDTH, 0.75), "#bccada", "none", 0.);
    }
    fn finish(&mut self) -> Result<()> {
        self.svg.text(
            Point::new(RIGHT, 824.),
            "end",
            &format!("Страница {}", self.pages.len() + 1),
            9.,
            0,
            0x5b6d84,
        );
        self.svg.0.push_str("</svg>");
        self.bytes += self.svg.0.len();
        ensure!(
            self.pages.len() < 1000 && self.bytes <= 64 * 1024 * 1024,
            "Отчёт слишком велик для печати. Ограничьте выборку"
        );
        self.pages.push(std::mem::take(&mut self.svg.0));
        Ok(())
    }
    fn advance(&mut self) -> Result<()> {
        self.finish()?;
        self.start();
        Ok(())
    }
    fn line(&mut self, x: f64, width: f64, y: f64, text: &Wrapped, format: Format, color: u32) {
        use std::fmt::Write as _;
        let (x, anchor) = match format.align {
            "center" => (x + width / 2., "middle"),
            "right" => (x + width, "end"),
            _ => (x, "start"),
        };
        let decoration = match format.decoration {
            Decoration::None => "none",
            Decoration::Underline => "underline",
            Decoration::Strike => "line-through",
        };
        write!(
            self.svg.0,
            "<g font-family=\"{}\" text-decoration=\"{decoration}\">",
            format.family.name()
        )
        .unwrap();
        let color = format.color.unwrap_or(color);
        if text.marks.is_empty() {
            self.svg.text(
                Point::new(x, y),
                anchor,
                &text.text,
                format.size,
                format.style,
                color,
            );
        } else {
            write!(self.svg.0,"<text x=\"{x}\" y=\"{y}\" text-anchor=\"{anchor}\" font-size=\"{}\" fill=\"#{color:06x}\" xml:space=\"preserve\">",format.size).unwrap();
            text.svg(&mut self.svg.0, format.style);
            self.svg.0.push_str("</text>");
        }
        self.svg.0.push_str("</g>");
    }
    fn background(&mut self, rect: Rect, default: &str, format: Format, border: u8) {
        use std::fmt::Write as _;
        let color = format.background.map(|c| format!("#{c:06x}"));
        let fill = color.as_deref().unwrap_or(default);
        let stroke = if border == 0 { "none" } else { "#bdcbda" };
        write!(self.svg.0,"<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"{}\"/>",rect.x,rect.y,rect.w,rect.h,border as f64 * 0.75).unwrap();
    }
    fn paragraph(
        &mut self,
        text: &str,
        props: &Properties,
        marks: &[u8],
        next_table: bool,
    ) -> Result<()> {
        let format = props.format();
        let size = format.size;
        let indent = props.indent();
        let lines = inline::wrap(text, marks, WIDTH - indent, format);
        let h = lines.len() as f64 * size * 1.25 + 10. + if next_table { 65. } else { 0. };
        if self.y + h > BOTTOM && self.y > TOP && h < BOTTOM - TOP {
            self.advance()?;
        }
        self.y += 4.;
        for line in lines {
            if self.y + size * 1.25 > BOTTOM {
                self.advance()?;
            }
            if format.background.is_some() {
                self.background(
                    Rect::new(LEFT + indent, self.y, WIDTH - indent, size * 1.25),
                    "white",
                    format,
                    0,
                );
            }
            self.line(
                LEFT + indent,
                WIDTH - indent,
                self.y + size,
                &line,
                format,
                INK,
            );
            self.y += size * 1.25;
        }
        self.y += 6.;
        Ok(())
    }

    fn cells(
        &mut self,
        row: &WrappedRow,
        begin: usize,
        lines: usize,
        header: bool,
        shade: bool,
        border: u8,
    ) {
        let mut x = LEFT;
        let height = row.height(lines);
        for col in &row.columns {
            let fill = if header {
                "#e6eefb"
            } else if shade {
                "#f4f7fb"
            } else {
                "white"
            };
            self.background(
                Rect::new(x, self.y, col.width, height),
                fill,
                col.format,
                border,
            );
            let mut y = self.y + 4. + col.format.size;
            for text in col.text.iter().skip(begin).take(lines) {
                self.line(
                    x + 5.,
                    col.width - 10.,
                    y,
                    text,
                    col.format,
                    if header { 0x153967 } else { INK },
                );
                y += row.line_height;
            }
            x += col.width;
        }
        self.y += height;
    }

    fn table(&mut self, t: &Table) -> Result<()> {
        let widths = t.widths();
        if t.header_rows != 1 || !t.merged.is_empty() || t.rows.is_empty() {
            return spans::table(self, t, &widths);
        }
        let header = WrappedRow::new(t, 0, &t.headers, &widths);
        let hh = header.height(header.lines);
        let border = t.props.border();
        ensure!(
            hh < BOTTOM - TOP - 90.,
            "Заголовок таблицы не помещается на странице"
        );
        let mut needs_heading = true;
        for (i, values) in t.rows.iter().enumerate() {
            let row = WrappedRow::new(t, i + 1, values, &widths);
            let mut start = 0;
            while start < row.lines {
                let remaining = row.lines - start;
                let height = row.height(remaining);
                let top = if needs_heading { hh } else { 0. };
                if self.y + top + height > BOTTOM
                    && self.y > TOP
                    && (height + hh <= BOTTOM - TOP || self.y + top + row.height(1) > BOTTOM)
                {
                    self.advance()?;
                    needs_heading = true;
                }
                if needs_heading {
                    self.cells(&header, 0, header.lines, true, false, border);
                    needs_heading = false;
                }
                let fits = ((BOTTOM - self.y - 8.) / row.line_height).floor() as usize;
                ensure!(fits > 0, "В таблице не осталось места для строки");
                let lines = remaining.min(fits);
                self.cells(&row, start, lines, false, i % 2 == 1, border);
                start += lines;
                if start < row.lines {
                    self.advance()?;
                    needs_heading = true;
                }
            }
        }
        self.y += 10.;
        Ok(())
    }
}

struct WrappedCell {
    width: f64,
    format: Format,
    text: Vec<Wrapped>,
}
struct WrappedRow {
    columns: Vec<WrappedCell>,
    lines: usize,
    line_height: f64,
}
impl WrappedRow {
    fn new(table: &Table, index: usize, values: &[String], widths: &[f64]) -> Self {
        let mut row = Self {
            columns: vec![],
            lines: 1,
            line_height: 0.,
        };
        for (i, ((text, col), &width)) in values.iter().zip(&table.columns).zip(widths).enumerate()
        {
            let format = if index == 0 {
                col.title.format()
            } else {
                col.body.format()
            };
            let text = inline::wrap(text, table.emphasis(index, i), width - 10., format);
            row.line_height = row.line_height.max(format.size * 1.23);
            row.lines = row.lines.max(text.len());
            row.columns.push(WrappedCell {
                width,
                text,
                format,
            });
        }
        row
    }
    fn height(&self, lines: usize) -> f64 {
        self.line_height * lines as f64 + 8.
    }
}
impl Table {
    pub(super) fn widths(&self) -> Vec<f64> {
        let cols = self
            .columns
            .iter()
            .map(|c| c.title.width_percent())
            .collect::<Vec<_>>();
        let count = cols.iter().filter(|v| v.is_none()).count().max(1);
        let missing = (100. - cols.iter().flatten().sum::<f64>()).max(10.) / count as f64;
        let mut shares = cols
            .into_iter()
            .map(|v| v.unwrap_or(missing))
            .collect::<Vec<_>>();
        let total: f64 = shares.iter().sum();
        let minimum = if shares.len() <= 16 {
            30.
        } else {
            WIDTH * 0.8 / shares.len() as f64
        };
        let space = WIDTH - minimum * shares.len() as f64;
        for s in &mut shares {
            *s = minimum + space * *s / total;
        }
        shares
    }
}
impl Document {
    pub fn pages(&self) -> Result<Vec<String>> {
        if let Some(flat) = self.rectangular()? {
            return flat.pages();
        }
        let mut out = PageSet::new(&self.title);
        ensure!(!self.blocks.is_empty(), "Отчёт не содержит данных");
        for (i, block) in self.blocks.iter().enumerate() {
            match block {
                Block::Line(line) => out.paragraph(
                    &line.text,
                    &line.props,
                    line.marks.as_slice(),
                    matches!(self.blocks.get(i + 1), Some(Block::Table(_))),
                )?,
                Block::Table(t) => {
                    ensure!(
                        !t.columns.is_empty() && t.columns.len() <= 16,
                        "Для печати оставьте в таблице от 1 до 16 столбцов"
                    );
                    out.table(t)?;
                }
            }
        }
        out.finish()?;
        Ok(out.pages)
    }
    pub fn pdf(&self) -> Result<Vec<u8>> {
        let mut pages = self.pages()?;
        render::pdf_pages(pages.len(), |i| {
            Ok((std::mem::take(&mut pages[i]), 595.28, 841.89))
        })
    }
}
