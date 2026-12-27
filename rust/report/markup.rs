//! Interpret the report's presentation, never its active HTML. The tokenizer
//! decodes character references. Imported tags and attributes are not copied.
use super::{
    Block, Document, Line, Properties,
    inline::{self, Marks, Tags},
};
use anyhow::{Result, ensure};
use html5gum::{Token, Tokenizer};

#[derive(Default)]
struct Sheet {
    text: String,
    marks: Marks,
    active: Tags,
    flags: u8,
    props: Properties,
    blocks: Vec<Block>,
    parts: Vec<Block>,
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
    fn clear_text(&mut self) {
        self.text.clear();
        self.marks = Marks::default();
    }
    fn clear_styles(&mut self) {
        self.active = Tags::default();
        self.flags = 0;
    }
    // Marks are byte offsets in the normalized string. Remove the same
    // whitespace from the marks, then make room for an optional list label.
    fn trimmed_marks(&self, prefix: usize) -> Marks {
        let text = self.text.trim_start();
        let start = self.text.len() - text.len();
        let mut out = Marks::default();
        out.add_slice(
            prefix,
            inline::slice(self.marks.as_slice(), start, text.trim_end().len()),
        );
        out
    }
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
                marks: self.trimmed_marks(label.len() - text.len()),
                text: label,
                props: std::mem::take(&mut self.props),
            }));
        }
        self.clear_text();
        self.props = Properties::default();
    }
    fn text(&mut self, s: &str) -> Result<()> {
        if self.table.is_some() && !self.in_cell && !self.in_caption {
            return Ok(());
        }
        let offset = self.text.len();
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
        self.marks.add(offset, self.text.len() - offset, self.flags);
        ensure!(
            self.text.len() <= 256 * 1024,
            "Один абзац отчёта превышает 256 КиБ"
        );
        Ok(())
    }
    fn part(&mut self) {
        let text = self.text.trim();
        if !text.is_empty() {
            self.parts.push(Block::Line(Line {
                text: text.to_owned(),
                props: Properties::default(),
                marks: self.trimmed_marks(0),
            }));
        }
        self.clear_text();
    }
    fn add_blocks(&mut self, blocks: Vec<Block>) -> Result<()> {
        ensure!(
            self.in_cell,
            "Поместите вложенную таблицу или отчёт внутрь ячейки"
        );
        self.part();
        ensure!(
            self.parts.len() + blocks.len() <= 30_000,
            "В ячейке слишком много разделов"
        );
        self.parts.extend(blocks);
        Ok(())
    }
    fn end_cell(&mut self) -> Result<()> {
        if !self.parts.is_empty() {
            self.part();
        }
        if self.in_cell {
            let marks = self.trimmed_marks(0);
            if let Some(t) = &mut self.table {
                t.push(&self.text, marks, std::mem::take(&mut self.parts))?;
            }
            // An unclosed tag inside one cell must not style its neighbours.
            self.clear_styles();
        }
        self.in_cell = false;
        self.clear_text();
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
        let name = if tag == "emphasis" { "b" } else { tag };
        if (self.table.is_none() || self.in_cell || self.in_caption)
            && let Some(flags) = self.active.change(name, opening)
        {
            self.flags = flags;
            return Ok(());
        }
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
                        self.clear_text();
                    } else if self.in_caption && !self.text.trim().is_empty() {
                        let mut props = Properties::default();
                        props.set("FontType", 1);
                        self.blocks.push(Block::Line(Line {
                            marks: self.trimmed_marks(0),
                            text: self.text.trim().to_owned(),
                            props,
                        }));
                    }
                    if !start {
                        self.clear_text();
                        self.clear_styles();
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
            _ => {}
        }
        Ok(())
    }
}
// The outer row, merges, list marker and the next cell's span must
// survive while the child is parsed. The cell budget belongs to the whole
// document. Separate frames also keep caption and header state local.
#[derive(Default)]
struct Frames(Vec<(Sheet, bool)>);
impl Frames {
    fn open(&mut self, sheet: &mut Sheet, entry: bool) -> Result<()> {
        ensure!(
            sheet.in_cell,
            "Вложенная таблица должна находиться в ячейке"
        );
        ensure!(self.0.len() < 7, "В отчёте больше восьми уровней таблиц");
        let cells = sheet.cells;
        self.0.push((std::mem::take(sheet), entry));
        sheet.cells = cells;
        sheet.tag("table", true, None)
    }
    fn close(&mut self, sheet: &mut Sheet, entry: bool) -> Result<()> {
        ensure!(sheet.table.is_some(), "Лишний конец таблицы");
        sheet.end_table()?;
        if let Some((mut parent, was_entry)) = self.0.pop() {
            ensure!(
                entry == was_entry,
                "Проверьте границы вложенной таблицы DocBook"
            );
            parent.cells = sheet.cells;
            parent.add_blocks(std::mem::take(&mut sheet.blocks))?;
            if was_entry {
                parent.end_cell()?;
            }
            *sheet = parent;
        } else {
            ensure!(!entry, "Вне таблицы встретился конец entrytbl");
        }
        Ok(())
    }
    fn end(&mut self, sheet: &mut Sheet, name: &str) -> Result<()> {
        match name {
            "table" | "informaltable" | "entrytbl" if sheet.table.is_some() => {
                self.close(sheet, name == "entrytbl")
            }
            _ => sheet.tag(name, false, None),
        }
    }
}

pub(super) fn document<'a>(
    title: &str,
    source: &str,
    fragments: impl Iterator<Item = (usize, &'a Document)>,
) -> Result<Document> {
    let mut sheet = Sheet::default();
    let mut frames = Frames::default();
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
                    let attr = |key: &str| {
                        tag.attributes
                            .iter()
                            .find(|(k, _)| &k[..] == key.as_bytes())
                            .and_then(|(_, v)| std::str::from_utf8(v).ok())
                    };
                    if name == "entrytbl" {
                        ensure!(
                            sheet.table.is_some(),
                            "entrytbl требует родительскую таблицу"
                        );
                        sheet.tag("entry", true, None)?;
                        sheet.table.as_mut().unwrap().configure("entry", attr)?;
                        frames.open(&mut sheet, true)?;
                        sheet.table.as_mut().unwrap().configure("tgroup", attr)?;
                    } else if matches!(name.as_ref(), "table" | "informaltable")
                        && sheet.table.is_some()
                    {
                        frames.open(&mut sheet, false)?;
                    } else {
                        sheet.tag(&name, true, ordinal)?;
                        if let Some(table) = &mut sheet.table {
                            table.configure(&name, attr)?;
                        }
                    }
                    if tag.self_closing {
                        frames.end(&mut sheet, &name)?;
                    }
                }
                Token::EndTag(tag) => {
                    let name = String::from_utf8_lossy(&tag.name);
                    if skip.is_empty() {
                        frames.end(&mut sheet, &name)?;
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
            if sheet.table.is_some() {
                sheet.add_blocks(fragment.blocks.clone())?;
            } else {
                sheet.flush();
                ensure!(
                    sheet.blocks.len() + fragment.blocks.len() <= 30_000,
                    "Слишком много разделов во вложенных отчётах"
                );
                sheet.blocks.extend_from_slice(&fragment.blocks);
            }
        }
        start = end;
    }
    ensure!(frames.0.is_empty(), "Не закрыта вложенная таблица");
    ensure!(skip.is_empty(), "Не закрыт элемент {skip}");
    if sheet.table.is_some() {
        sheet.end_table()?;
    }
    sheet.flush();
    let document = Document {
        title: title.to_owned(),
        blocks: sheet.blocks,
    };
    document.check_complexity()?;
    Ok(document)
}
