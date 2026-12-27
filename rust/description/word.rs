//! Import the main story of a DOCX into an editable description. Read two
//! explicitly named parts only. Never resolve a relationship, materialize
//! an attachment, evaluate an instruction or launch another application.
use super::*;
use anyhow::Context;
use roxmltree::{Document, Node, ParsingOptions};
use std::{
    collections::BTreeMap,
    io::{Cursor, Read},
};
use zip::ZipArchive;

const TRANSITIONAL: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const STRICT: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";
const HIDDEN: u8 = 16;
const LIMIT: usize = 8 * 1024 * 1024;
type Xml<'a> = Node<'a, 'a>;

fn name<'a>(node: Xml<'a>) -> &'a str {
    let tag = node.tag_name();
    if matches!(tag.namespace(), Some(TRANSITIONAL | STRICT)) {
        tag.name()
    } else {
        ""
    }
}
fn child<'a>(node: Xml<'a>, key: &str) -> Option<Xml<'a>> {
    node.children().find(|n| name(*n) == key)
}
fn attr<'a>(node: Xml<'a>, key: &str) -> Option<&'a str> {
    node.attribute((node.tag_name().namespace()?, key))
}
fn val(node: Xml<'_>) -> Option<&str> {
    attr(node, "val")
}
fn enabled(node: Xml<'_>) -> bool {
    !matches!(val(node), Some("0" | "off" | "false" | "none"))
}

/// A direct 'false' cancels an inherited mark. A missing property keeps it.
#[derive(Clone, Copy, Default)]
struct Marks {
    mask: u8,
    flags: u8,
}
impl Marks {
    fn read(props: Option<Xml<'_>>) -> Self {
        let mut style = Self::default();
        if let Some(props) = props {
            for p in props.children() {
                let flag = match name(p) {
                    "b" => BOLD,
                    "i" => ITALIC,
                    "strike" | "dstrike" => STRIKE,
                    "u" => UNDERLINE,
                    "vanish" | "webHidden" => HIDDEN,
                    _ => continue,
                };
                style.mask |= flag;
                if enabled(p) {
                    style.flags |= flag;
                }
            }
        }
        style
    }
    fn apply(self, to: u8) -> u8 {
        (to & !self.mask) | self.flags
    }
    fn overlay(self, upper: Self) -> Self {
        Self {
            mask: self.mask | upper.mask,
            flags: upper.apply(self.flags),
        }
    }
}

#[derive(Default)]
struct Styles {
    default: u8,
    normal: String,
    named: BTreeMap<String, Marks>,
}
impl Styles {
    fn parse(source: &str) -> Result<Self> {
        let xml = parse(source, 100_000)?;
        let root = xml.root_element();
        ensure!(name(root) == "styles", "Неизвестный формат стилей Word");
        let defaults = child(root, "docDefaults")
            .and_then(|a| child(a, "rPrDefault"))
            .and_then(|a| child(a, "rPr"));
        let mut out = Self {
            default: Marks::read(defaults).flags,
            ..Default::default()
        };
        let mut raw = BTreeMap::new();
        for n in root.children().filter(|n| name(*n) == "style") {
            if !matches!(attr(n, "type"), Some("paragraph" | "character")) {
                continue;
            }
            let Some(id) = attr(n, "styleId") else {
                continue;
            };
            ensure!(
                id.len() <= 1024 && raw.len() < 4096,
                "В документе слишком много стилей"
            );
            if attr(n, "type") == Some("paragraph")
                && matches!(attr(n, "default"), Some("true" | "1" | "on"))
            {
                out.normal = id.to_owned();
            }
            let parent = child(n, "basedOn").and_then(val);
            raw.insert(id, (parent, Marks::read(child(n, "rPr"))));
        }
        for (&key, &(mut base, mut own)) in &raw {
            let mut steps = 0;
            while let Some((parent, lower)) = base.and_then(|id| raw.get(id)) {
                ensure!(steps < 64, "Неразрешимая цепочка стилей Word");
                own = lower.overlay(own);
                base = *parent;
                steps += 1;
            }
            out.named.insert(key.to_owned(), own);
        }
        Ok(out)
    }
    fn apply(&self, style: Option<&str>, inherited: u8) -> u8 {
        style
            .and_then(|s| self.named.get(s))
            .map_or(inherited, |m| m.apply(inherited))
    }
}
#[derive(Default)]
struct Reader {
    page: Description,
    styles: Styles,
    started: bool,
}
impl Reader {
    fn append(&mut self, text: &str, flags: u8) -> Result<()> {
        ensure!(
            self.page.text.len() + text.len() <= LIMIT,
            "Слишком большой текст описания"
        );
        self.page.text.push_str(text);
        self.page
            .marks
            .extend(std::iter::repeat_n(flags & ALL, text.len()));
        Ok(())
    }
    fn break_line(&mut self) -> Result<()> {
        if self.started {
            self.append("\n", 0)?;
        }
        self.started = true;
        Ok(())
    }
    fn run(&mut self, n: Xml<'_>, base: u8) -> Result<()> {
        let props = child(n, "rPr");
        let key = props.and_then(|p| child(p, "rStyle")).and_then(val);
        let style = Marks::read(props).apply(self.styles.apply(key, base));
        if style & HIDDEN != 0 {
            return Ok(());
        }
        for part in n.children() {
            match name(part) {
                "t" => self.append(part.text().unwrap_or(""), style)?,
                "br" | "cr" => self.append("\n", style)?,
                "tab" | "ptab" => self.append("\t", style)?,
                "noBreakHyphen" => self.append("\u{2011}", style)?,
                "softHyphen" => self.append("\u{00ad}", style)?,
                _ => {}
            }
        }
        Ok(())
    }
    fn walk(&mut self, node: Xml<'_>, base: u8, depth: usize) -> Result<()> {
        ensure!(depth < 48, "Слишком глубокая вложенность в документе Word");
        for n in node.children() {
            match name(n) {
                "p" => {
                    self.break_line()?;
                    let key = child(n, "pPr")
                        .and_then(|p| child(p, "pStyle"))
                        .and_then(val)
                        .unwrap_or(&self.styles.normal);
                    let marks = self.styles.apply(Some(key), self.styles.default);
                    self.walk(n, marks, depth + 1)?;
                }
                "r" => self.run(n, base)?,
                "tr" => {
                    self.break_line()?;
                    for (i, cell) in n.children().filter(|c| name(*c) == "tc").enumerate() {
                        if i != 0 {
                            self.append("\t", 0)?;
                        }
                        self.started = false;
                        self.walk(cell, base, depth + 1)?;
                    }
                    self.started = true;
                }
                "tbl" | "ins" | "moveTo" | "hyperlink" | "fldSimple" | "sdt" | "sdtContent"
                | "smartTag" | "customXml" => self.walk(n, base, depth + 1)?,
                _ => {}
            }
        }
        Ok(())
    }
}

fn parse(source: &str, nodes_limit: u32) -> Result<Document<'_>> {
    Document::parse_with_options(
        source,
        ParsingOptions {
            nodes_limit,
            allow_dtd: false,
            ..Default::default()
        },
    )
    .context("Повреждён документ Word")
}

fn part(zip: &mut ZipArchive<Cursor<&[u8]>>, key: &str) -> Result<String> {
    let f = zip
        .by_name(key)
        .with_context(|| format!("В файле DOCX нет доступной части {key}"))?;
    ensure!(
        f.size() <= LIMIT as u64,
        "Слишком большая часть документа Word"
    );
    let mut bytes = Vec::new();
    f.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= LIMIT, "Слишком большая часть документа Word");
    let text = decode(&bytes)?;
    ensure!(text.len() <= LIMIT, "Слишком большая часть документа Word");
    Ok(text)
}

impl Description {
    /// Keep direct emphasis and common named styles. Tables become
    /// tab-delimited text. Page furniture and deleted runs stay out.
    pub fn from_docx(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= LIMIT, "Файл DOCX больше 8 МиБ");
        let mut zip = ZipArchive::new(Cursor::new(bytes)).context("Не удалось открыть DOCX")?;
        ensure!(zip.len() <= 4096, "Слишком много частей документа Word");
        let main = part(&mut zip, "word/document.xml")?;
        let xml = parse(&main, 240_000)?;
        let root = xml.root_element();
        ensure!(name(root) == "document", "Ожидался текстовый документ Word");
        let body = child(root, "body").context("В документе Word нет основного текста")?;
        let mut reader = Reader::default();
        if zip.index_for_name("word/styles.xml").is_some() {
            reader.styles = Styles::parse(&part(&mut zip, "word/styles.xml")?)?;
        }
        reader.walk(body, reader.styles.default, 0)?;
        ensure!(
            !reader.page.text().trim().is_empty(),
            "В документе Word нет видимого текста"
        );
        Ok(reader.page)
    }
}
