use super::{Column, Properties};
use crate::{storage::escape, tabular::Grid};
use anyhow::{Result, bail, ensure};
use std::fmt::Write as _;

#[derive(Clone, Debug)]
pub struct Line {
    pub text: String,
    pub props: Properties,
}
/// Zero-based rectangle in the table, starting at its first real row.
/// Covered positions are empty strings in tabular exports.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MergedCell {
    pub row: usize,
    pub column: usize,
    pub rows: usize,
    pub columns: usize,
}

#[derive(Clone, Debug)]
pub struct Table {
    pub props: Properties,
    pub columns: Vec<Column>,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// The first header occupies headers, extra headings start rows.
    /// When zero, headers holds empty column names solely for column sizing.
    pub header_rows: usize,
    pub merged: Vec<MergedCell>,
}

pub(super) struct Cell<'a> {
    pub area: MergedCell,
    pub value: &'a str,
    pub props: &'a Properties,
}

impl Table {
    pub(super) fn records(&self) -> impl Iterator<Item = &Vec<String>> {
        (self.header_rows != 0)
            .then_some(&self.headers)
            .into_iter()
            .chain(self.rows.iter())
    }

    /// The same sequence drives HTML, PDF and the desktop preview. Each
    /// cell is yielded only once, at the top left of its region.
    pub(super) fn visible(&self) -> impl Iterator<Item = (bool, Vec<Cell<'_>>)> {
        let mut spans = self.merged.iter().peekable();
        let mut covered = vec![0; self.columns.len()];
        self.records().enumerate().map(move |(row, values)| {
            let header = row < self.header_rows;
            let mut cells = Vec::new();
            for (column, (value, c)) in values.iter().zip(&self.columns).enumerate() {
                if covered[column] > row {
                    continue;
                }
                let mut area = MergedCell {
                    row,
                    column,
                    columns: 1,
                    rows: 1,
                };
                if let Some(m) = spans.next_if(|m| (m.row, m.column) == (row, column)) {
                    area.columns = m.columns.clamp(1, self.columns.len() - column);
                    area.rows = m
                        .rows
                        .clamp(1, self.rows.len() + usize::from(self.header_rows > 0) - row);
                    covered[column..column + area.columns].fill(row + area.rows);
                }
                let props = if header { &c.title } else { &c.body };
                cells.push(Cell { area, value, props });
            }
            (header, cells)
        })
    }

    fn write_html(&self, out: &mut String) {
        write!(out, "<table style=\"--line:{}px\">", self.props.border()).unwrap();
        let mut previous = None;
        for (header, row) in self.visible() {
            if previous != Some(header) {
                if previous.is_some() {
                    out.push_str("</thead>");
                }
                out.push_str(if header { "<thead>" } else { "<tbody>\n" });
                previous = Some(header);
            }
            out.push_str("<tr>");
            let tag = if header { "th" } else { "td" };
            for cell in row {
                write!(out, "<{tag}").unwrap();
                if header {
                    out.push_str(if cell.area.columns > 1 {
                        " scope=\"colgroup\""
                    } else {
                        " scope=\"col\""
                    });
                }
                if cell.area.columns > 1 {
                    write!(out, " colspan=\"{}\"", cell.area.columns).unwrap();
                }
                if cell.area.rows > 1 {
                    write!(out, " rowspan=\"{}\"", cell.area.rows).unwrap();
                }
                write!(
                    out,
                    " style=\"{}\">{}</{tag}>",
                    cell.props.css(),
                    escape(cell.value)
                )
                .unwrap();
            }
            out.push_str("</tr>");
            if !header {
                out.push('\n');
            }
        }
        match previous {
            Some(false) => out.push_str("</tbody>"),
            Some(true) => out.push_str("</thead>"),
            None => {}
        }
        out.push_str("</table>\n");
    }
}
#[derive(Clone, Debug)]
pub enum Block {
    Line(Line),
    Table(Table),
}
#[derive(Clone, Debug)]
pub struct Document {
    pub title: String,
    pub blocks: Vec<Block>,
}

impl Properties {
    pub(crate) fn width_percent(&self) -> Option<f64> {
        self.get("ColumntWidth")
            .trim()
            .strip_suffix('%')?
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|n| (0.1..=100.).contains(n))
    }
    pub(crate) fn align(&self) -> &'static str {
        match self.get("TextAlign") {
            "right" => "right",
            "center" => "center",
            _ => "left",
        }
    }
    pub(crate) fn border(&self) -> u8 {
        self.get("Border").parse::<u8>().unwrap_or(0).min(10)
    }
    pub(super) fn indent(&self) -> f64 {
        self.get("ListDepth")
            .parse::<usize>()
            .unwrap_or(1)
            .saturating_sub(1)
            .min(16) as f64
            * 14.
    }
    fn css(&self) -> String {
        let mut style = format!("font-size:{}pt;text-align:{};", self.size(), self.align());
        if self.indent() > 0. {
            write!(style, "margin-left:{}pt;", self.indent()).unwrap();
        }
        if self.style() & 1 != 0 {
            style.push_str("font-weight:700;")
        }
        if self.style() & 2 != 0 {
            style.push_str("font-style:italic;")
        }
        if let Some(width) = self.width_percent() {
            write!(style, "width:{width}%;").unwrap();
        }
        // Only a small, unambiguous subset of presentation CSS. In
        // particular no resource fetches, external styles or script URLs.
        for rule in self.get("Style").split(';') {
            let Some((key, value)) = rule.split_once(':') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            let valid = match key {
                "color" | "background-color" => value.strip_prefix('#').is_some_and(|x| {
                    matches!(x.len(), 3 | 6) && x.bytes().all(|c| c.is_ascii_hexdigit())
                }),
                "text-align" => matches!(value, "left" | "right" | "center" | "justify"),
                "font-weight" => matches!(value, "normal" | "bold" | "400" | "700"),
                "font-style" => matches!(value, "normal" | "italic"),
                "text-decoration" => matches!(value, "none" | "underline" | "line-through"),
                _ => false,
            };
            if valid {
                write!(style, "{key}:{value};").unwrap();
            }
        }
        style
    }
}
impl Document {
    pub fn html(&self) -> String {
        let mut html = format!(
            "<!doctype html><html lang=\"ru\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\"><title>{}</title>",
            escape(&self.title)
        );
        html.push_str("<style>body{font:11pt/1.45 'Liberation Sans',Arial,sans-serif;max-width:980px;color:#192f4c;margin:3rem auto;padding:0 24px}p,th,td{white-space:pre-wrap;overflow-wrap:anywhere}p{margin:1em 0 .45em;break-after:avoid}table{width:100%;border-collapse:collapse;page-break-inside:auto;margin:0 0 15px}tr{break-inside:avoid}th,td{padding:6px 9px;vertical-align:top;border:var(--line) solid #bccada}th{background:#e8eff9;color:#142f57}tbody tr:nth-child(even){background:#f5f8fc} @media print{body{margin:0;padding:0}@page{size:A4;margin:16mm}}</style></head><body>\n");
        self.write_html(&mut html);
        html.push_str("</body></html>");
        html
    }
    pub(crate) fn write_html(&self, html: &mut String) {
        for block in &self.blocks {
            match block {
                Block::Line(line) => writeln!(
                    html,
                    "<p style=\"{}\">{}</p>",
                    line.props.css(),
                    escape(&line.text)
                )
                .unwrap(),
                Block::Table(t) => t.write_html(html),
            }
        }
    }
    pub fn grid(&self) -> Result<Grid> {
        let width = self
            .blocks
            .iter()
            .map(|b| {
                if let Block::Table(t) = b {
                    t.headers.len()
                } else {
                    1
                }
            })
            .max()
            .unwrap_or(1);
        let mut rows: Vec<Vec<String>> = vec![];
        for block in &self.blocks {
            match block {
                Block::Line(line) => rows.push(vec![line.text.clone()]),
                Block::Table(t) => {
                    rows.extend(t.records().cloned());
                }
            }
        }
        ensure!(
            rows.len().saturating_mul(width) <= 1_000_000,
            "Слишком много ячеек для экспорта в таблицу"
        );
        let mut headers = vec![self.title.clone()];
        for row in std::iter::once(&mut headers).chain(&mut rows) {
            row.resize(width, String::new());
        }
        Ok(Grid {
            title: self.title.clone(),
            headers,
            rows,
            kinds: vec!["Text".into(); width],
        })
    }
    pub fn export(&self, ext: &str) -> Result<Vec<u8>> {
        match ext {
            "html" | "htm" => Ok(self.html().into_bytes()),
            "csv" | "tsv" => self.grid()?.bytes(ext),
            "xlsx" => {
                let mut ranges = Vec::new();
                let mut offset = 0;
                for block in &self.blocks {
                    match block {
                        Block::Line(_) => offset += 1,
                        Block::Table(t) => {
                            for m in &t.merged {
                                ensure!(
                                    m.rows > 0
                                        && m.columns > 0
                                        && m.row.saturating_add(m.rows)
                                            <= t.rows.len() + usize::from(t.header_rows > 0)
                                        && m.column.saturating_add(m.columns) <= t.columns.len(),
                                    "Некорректная область объединения"
                                );
                                ranges.push([
                                    offset + m.row,
                                    m.column,
                                    offset + m.row + m.rows - 1,
                                    m.column + m.columns - 1,
                                ]);
                            }
                            offset += t.records().count();
                        }
                    }
                }
                self.grid()?.report_xlsx(&ranges)
            }
            "pdf" => self.pdf(),
            _ => bail!("Выберите .html, .pdf, .xlsx, .csv или .tsv"),
        }
    }
}
