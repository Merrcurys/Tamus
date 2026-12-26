use super::{Column, Properties};
use crate::{storage::escape, tabular::Grid};
use anyhow::{Result, bail, ensure};
use std::fmt::Write as _;

#[derive(Clone, Debug)]
pub struct Line {
    pub text: String,
    pub props: Properties,
}
#[derive(Clone, Debug)]
pub struct Table {
    pub props: Properties,
    pub columns: Vec<Column>,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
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
    fn css(&self) -> String {
        let mut style = format!("font-size:{}pt;text-align:{};", self.size(), self.align());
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
                Block::Table(t) => {
                    html.push_str("<table");
                    write!(html, " style=\"--line:{}px\"><thead><tr>", t.props.border()).unwrap();
                    for (title, c) in t.headers.iter().zip(&t.columns) {
                        write!(
                            html,
                            "<th scope=\"col\" style=\"{}\">{}</th>",
                            c.title.css(),
                            escape(title)
                        )
                        .unwrap();
                    }
                    html.push_str("</tr></thead><tbody>\n");
                    for row in &t.rows {
                        html.push_str("<tr>");
                        for (value, col) in row.iter().zip(&t.columns) {
                            write!(
                                html,
                                "<td style=\"{}\">{}</td>",
                                col.body.css(),
                                escape(value)
                            )
                            .unwrap();
                        }
                        html.push_str("</tr>\n");
                    }
                    html.push_str("</tbody></table>\n");
                }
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
                    rows.push(t.headers.clone());
                    rows.extend(t.rows.iter().cloned());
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
            "xlsx" | "csv" | "tsv" => self.grid()?.bytes(ext),
            "pdf" => self.pdf(),
            _ => bail!("Выберите .html, .pdf, .xlsx, .csv или .tsv"),
        }
    }
}
