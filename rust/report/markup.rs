//! Interpret the report's presentation, never its active HTML. The tokenizer
//! decodes character references. Imported tags and attributes are not copied.
use super::{Block, Document, Line, Properties};
use anyhow::{Result, bail, ensure};
use html5gum::{Token, Tokenizer};

#[derive(Default)]
struct Sheet {
    text: String,
    props: Properties,
    blocks: Vec<Block>,
    table: Option<PendingTable>,
    in_cell: bool,
    in_caption: bool,
    header: bool,
    cells: usize,
    pre: bool,
    lists: Vec<Option<u32>>,
    marker: Option<String>,
}
mod table;
use table::PendingTable;
impl Sheet {
    fn flush(&mut self) {
        if self.table.is_some() {
            return;
        }
        let text = self.text.trim();
        if !text.is_empty() {
            let label = match self.marker.take() {
                Some(marker) => format!("{marker} {text}"),
                None => text.to_owned(),
            };
            if self.lists.len() > 1 {
                self.props.set("ListDepth", self.lists.len());
            }
            self.blocks.push(Block::Line(Line {
                marks: Default::default(),
                text: label,
                props: std::mem::take(&mut self.props),
            }));
        }
        self.text.clear();
        self.props = Properties::default();
    }
    fn text(&mut self, s: &str) -> Result<()> {
        if self.table.is_some() && !self.in_cell && !self.in_caption {
            return Ok(());
        }
        if self.pre {
            self.text.push_str(s);
        } else {
            for c in s.chars() {
                if c.is_ascii_whitespace() {
                    if !self.text.is_empty() && !self.text.ends_with([' ', '\n']) {
                        self.text.push(' ');
                    }
                } else {
                    self.text.push(c);
                }
            }
        }
        ensure!(
            self.text.len() <= 256 * 1024,
            "Один абзац отчёта превышает 256 КиБ"
        );
        Ok(())
    }
    fn end_cell(&mut self) -> Result<()> {
        if self.in_cell
            && let Some(t) = &mut self.table
        {
            t.push(&self.text)?;
        }
        self.in_cell = false;
        self.text.clear();
        Ok(())
    }
    fn end_row(&mut self) -> Result<()> {
        self.end_cell()?;
        if let Some(t) = &mut self.table {
            t.end_row(self.header, self.cells)?;
        }
        Ok(())
    }
    fn end_table(&mut self) -> Result<()> {
        self.end_row()?;
        self.header = false;
        self.in_caption = false;
        if let Some(table) = self.table.take()
            && let Some(t) = table.finish(&mut self.cells)?
        {
            self.blocks.push(Block::Table(t));
        }
        Ok(())
    }
    fn tag(&mut self, tag: &str, opening: bool, number: Option<u32>) -> Result<()> {
        if matches!(tag, "ol" | "ul" | "orderedlist" | "itemizedlist") {
            self.flush();
            if opening {
                ensure!(self.lists.len() < 32, "Слишком много уровней списка");
                let ordered = matches!(tag, "ol" | "orderedlist");
                self.lists.push(ordered.then_some(number.unwrap_or(1)));
            } else {
                self.lists.pop();
                self.marker = None;
            }
            return Ok(());
        }
        if matches!(tag, "li" | "listitem") {
            self.flush();
            self.marker = None;
            if opening {
                let marker = if let Some(Some(next)) = self.lists.last_mut() {
                    let value = number.unwrap_or(*next);
                    *next = value.saturating_add(1);
                    format!("{value}.")
                } else {
                    "•".to_string()
                };
                if self.in_cell {
                    if !self.text.trim().is_empty() && !self.text.ends_with('\n') {
                        self.text.push('\n');
                    }
                    self.text
                        .push_str(&"  ".repeat(self.lists.len().saturating_sub(1)));
                    self.text.push_str(&marker);
                    self.text.push(' ');
                } else {
                    self.marker = Some(marker);
                }
            }
            return Ok(());
        }
        if self.table.is_some() {
            match (tag, opening) {
                ("table" | "informaltable", true) => {
                    bail!("Вложенные таблицы пока не поддерживаются")
                }
                ("table" | "informaltable", false) => self.end_table()?,
                ("tr" | "row", start) => {
                    self.end_row()?;
                    self.table.as_mut().unwrap().started = start;
                }
                ("thead" | "tbody" | "tfoot", start) => {
                    self.end_row()?;
                    self.header = start && tag == "thead";
                    let table = self.table.as_mut().unwrap();
                    table.end_group()?;
                    table.body = start && !self.header;
                }
                ("td" | "th" | "entry", start) => {
                    self.end_cell()?;
                    self.in_cell = start;
                }
                ("caption" | "title", start) if !self.in_cell => {
                    if start {
                        self.text.clear();
                    } else if self.in_caption && !self.text.trim().is_empty() {
                        let mut props = Properties::default();
                        props.set("FontType", 1);
                        self.blocks.push(Block::Line(Line {
                            marks: Default::default(),
                            text: self.text.trim().to_owned(),
                            props,
                        }));
                        self.text.clear();
                    }
                    self.in_caption = start;
                }
                ("br", true) | ("p" | "para", false) if self.in_cell => self.text.push('\n'),
                _ => {}
            }
            return Ok(());
        }
        match tag {
            "table" | "informaltable" if opening => {
                self.flush();
                self.table = Some(PendingTable::default());
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "title" | "subtitle" | "caption" => {
                self.flush();
                if opening {
                    self.props.set(
                        "FontSize",
                        match tag {
                            "h1" | "title" => 18,
                            "h2" => 16,
                            _ => 13,
                        },
                    );
                    self.props.set("FontType", 1);
                }
            }
            "pre" | "programlisting" => {
                self.flush();
                self.pre = opening;
            }
            "p" | "div" | "para" | "simpara" | "section" | "chapter" | "blockquote" | "article"
            | "address" | "body" | "hr" => self.flush(),
            "br" if opening => self.text.push('\n'),
            "b" | "strong" | "emphasis" if opening && self.text.trim().is_empty() => {
                self.props.set("FontType", 1)
            }
            "em" | "i" if opening && self.text.trim().is_empty() => self.props.set("FontType", 2),
            _ => {}
        }
        Ok(())
    }
}
pub(super) fn document<'a>(
    title: &str,
    source: &str,
    fragments: impl Iterator<Item = (usize, &'a Document)>,
) -> Result<Document> {
    let mut sheet = Sheet::default();
    let mut skip = String::new();
    let mut total = 0;
    let mut start = 0;
    for (end, fragment) in fragments
        .map(|(at, d)| (at, Some(d)))
        .chain([(source.len(), None)])
    {
        for token in Tokenizer::new(&source[start..end]) {
            total += 1;
            ensure!(
                total <= 1_000_000 && sheet.blocks.len() < 30_000,
                "Слишком сложная разметка отчёта"
            );
            match token? {
                Token::StartTag(tag) if skip.is_empty() => {
                    let name = String::from_utf8_lossy(&tag.name);
                    if matches!(
                        name.as_ref(),
                        "head"
                            | "style"
                            | "script"
                            | "iframe"
                            | "object"
                            | "svg"
                            | "template"
                            | "noscript"
                    ) {
                        if !tag.self_closing {
                            skip = name.into_owned();
                        }
                        continue;
                    }
                    let ordinal = tag.attributes.iter().find_map(|(key, value)| {
                        if matches!(
                            (name.as_ref(), key.as_ref()),
                            ("ol", b"start")
                                | ("li", b"value")
                                | ("orderedlist", b"startingnumber")
                        ) {
                            std::str::from_utf8(value).ok()?.trim().parse::<u32>().ok()
                        } else {
                            None
                        }
                    });
                    sheet.tag(&name, true, ordinal)?;
                    if let Some(table) = &mut sheet.table {
                        table.configure(&name, |key| {
                            tag.attributes
                                .iter()
                                .find(|(k, _)| &k[..] == key.as_bytes())
                                .and_then(|(_, v)| std::str::from_utf8(v).ok())
                        })?;
                    }
                    if tag.self_closing {
                        sheet.tag(&name, false, None)?;
                    }
                }
                Token::EndTag(tag) => {
                    let name = String::from_utf8_lossy(&tag.name);
                    if skip.is_empty() {
                        sheet.tag(&name, false, None)?;
                    } else if name == skip {
                        skip.clear();
                    }
                }
                Token::String(s) if skip.is_empty() => sheet.text(&String::from_utf8_lossy(&s))?,
                _ => {}
            }
        }
        // A report insertion is an already validated sequence of blocks,
        // never reinterpreted as HTML, JavaScript or a path to another file.
        if let Some(fragment) = fragment
            && skip.is_empty()
        {
            ensure!(
                sheet.table.is_none(),
                "Вставьте другой отчёт за пределами таблицы"
            );
            sheet.flush();
            ensure!(
                sheet.blocks.len() + fragment.blocks.len() <= 30_000,
                "Слишком много разделов во вложенных отчётах"
            );
            sheet.blocks.extend_from_slice(&fragment.blocks);
        }
        start = end;
    }
    ensure!(skip.is_empty(), "Не закрыт элемент {skip}");
    if sheet.table.is_some() {
        sheet.end_table()?;
    }
    sheet.flush();
    Ok(Document {
        title: title.to_owned(),
        blocks: sheet.blocks,
    })
}
