//! A deliberately passive page model. The same text reader handles HTML
//! from a server and Tamus articles. Only the typed project path can supply
//! an image, as SVG produced by our own renderer with no external resources.
use super::picture::Picture;
use anyhow::{Result, bail, ensure};
use html5gum::{Token, Tokenizer};
use std::{collections::BTreeMap, sync::Arc};

const MAX_ROWS: usize = 160_000;
const ROW_BYTES: usize = 3072;
const MAX_SPANS: usize = 350_000;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    #[default]
    Text,
    Title,
    Heading,
    Muted,
    Code,
    Picture,
}
pub(super) struct Run {
    pub text: String,
    pub href: Option<Arc<str>>,
}
#[derive(Default)]
pub(super) struct Row {
    pub kind: Kind,
    pub runs: Vec<Run>,
    len: usize,
}
impl Row {
    pub fn text(&self) -> String {
        self.runs
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }
}
#[derive(Default)]
pub(super) struct Document {
    pub title: String,
    pub rows: Vec<Row>,
    pub picture: Option<Picture>,
    anchors: BTreeMap<String, usize>,
    bytes: usize,
    runs: usize,
}
impl Document {
    pub fn weight(&self) -> usize {
        self.bytes
            + self.runs * 64
            + self.rows.len() * 48
            + self.anchors.len() * 96
            + self.picture.as_ref().map_or(0, Picture::weight)
    }
    pub fn anchor(&self, fragment: &str) -> Option<usize> {
        if fragment.is_empty() {
            Some(0)
        } else {
            self.anchors
                .get(fragment)
                .copied()
                .map(|n| n.min(self.rows.len().saturating_sub(1)))
        }
    }
    pub fn plain(text: &str) -> Result<Self> {
        let mut p = Parser::default();
        p.row.kind = Kind::Code;
        for line in text.lines() {
            p.push(line)?;
            p.finish()?;
        }
        p.end()
    }
    pub fn html(source: &str, project: bool) -> Result<Self> {
        ensure!(
            source.len() <= 24 * 1024 * 1024,
            "Для чтения раздела требуется больше 24 МиБ. Откройте весь проект в системном браузере"
        );
        let mut p = Parser::default();
        let mut skip: Option<(String, usize)> = None;
        let mut title = false;
        let mut head = false;
        let mut pre = false;
        let mut image = if project {
            source.find("<svg ").and_then(|i| {
                let s = &source[i..];
                let end = s.find("</svg>")? + 6;
                Some(s[..end].to_owned())
            })
        } else {
            None
        };
        for (i, t) in Tokenizer::new(source).enumerate() {
            ensure!(i < 2_000_000, "Страница слишком сложная");
            match t? {
                Token::StartTag(tag) => {
                    let name = std::str::from_utf8(&tag.name)?;
                    if let Some((tag_name, level)) = &mut skip {
                        if name == tag_name && !tag.self_closing {
                            *level += 1;
                        }
                        continue;
                    }
                    if matches!(
                        name,
                        "style"
                            | "script"
                            | "template"
                            | "iframe"
                            | "svg"
                            | "object"
                            | "audio"
                            | "video"
                            | "canvas"
                            | "button"
                            | "select"
                            | "textarea"
                            | "noscript"
                    ) || (project && name == "label")
                    {
                        if name == "svg"
                            && let Some(svg) = image.take()
                        {
                            p.finish()?;
                            p.doc.picture = Some(Picture::from_export(svg)?);
                            p.doc.rows.push(Row {
                                kind: Kind::Picture,
                                ..Default::default()
                            });
                        }
                        if !tag.self_closing {
                            skip = Some((name.into(), 1));
                        }
                        continue;
                    }
                    if name == "head" {
                        head = true;
                        continue;
                    }
                    if name == "body" {
                        head = false;
                        title = false;
                    }
                    if name == "title" {
                        title = true;
                        continue;
                    }
                    if head {
                        continue;
                    }
                    if block(name) {
                        p.finish()?;
                    }
                    if name == "a" {
                        p.href = None;
                    }
                    let mut alt = None;
                    for (key, value) in &tag.attributes {
                        let value = std::str::from_utf8(value)?.trim();
                        if value.is_empty() {
                            continue;
                        }
                        match &key[..] {
                            b"id" | b"name"
                                if value.len() <= 2048 && (&key[..] == b"id" || name == "a") =>
                            {
                                if p.doc.anchors.len() < 50000 {
                                    let mut url = url::Url::parse("https://example.invalid/")?;
                                    url.set_fragment(Some(value));
                                    if let Some(key) = url.fragment() {
                                        p.doc
                                            .anchors
                                            .entry(key.to_owned())
                                            .or_insert(p.doc.rows.len());
                                    }
                                }
                            }
                            b"href"
                                if name == "a"
                                    && value.len() <= 8192
                                    && (!project || value.starts_with('#')) =>
                            {
                                p.href = Some(Arc::from(value));
                            }
                            b"alt" if name == "img" => alt = Some(value),
                            _ => (),
                        }
                    }
                    match name {
                        "pre" => {
                            p.row.kind = Kind::Code;
                            pre = true;
                        }
                        "h1" => p.row.kind = Kind::Title,
                        "h2" | "h3" | "h4" | "h5" | "h6" | "summary" => p.row.kind = Kind::Heading,
                        "dt" => p.row.kind = Kind::Muted,
                        "li" => p.push("• ")?,
                        "a" if project
                            && p.href.is_some()
                            && p.row.runs.last().is_some_and(|s| s.href.is_some()) =>
                        {
                            p.finish()?
                        }
                        "small" if project && p.row.len > 0 => p.push("   ·   ")?,
                        "img" => {
                            if let Some(value) = alt {
                                p.words(value)?;
                            }
                        }
                        "td" | "th" if p.row.len > 0 => p.push("   ·   ")?,
                        _ => (),
                    }
                    if tag.self_closing && name == "a" {
                        p.href = None;
                    }
                }
                Token::EndTag(tag) => {
                    let name = std::str::from_utf8(&tag.name)?;
                    if let Some((tag_name, n)) = &mut skip {
                        if name == tag_name {
                            *n -= 1;
                            if *n == 0 {
                                skip = None;
                            }
                        }
                        continue;
                    }
                    match name {
                        "title" => title = false,
                        "head" => head = false,
                        "a" => p.href = None,
                        "pre" => pre = false,
                        _ => (),
                    }
                    if block(name) {
                        p.finish()?;
                        p.row.kind = Kind::Text;
                    }
                }
                Token::String(text) if skip.is_none() => {
                    let s = std::str::from_utf8(&text)?;
                    if title {
                        if p.doc.title.len() < 1536 {
                            p.doc.title.extend(s.chars().take(360));
                        }
                    } else if !head && pre {
                        for (j, part) in s.split('\n').enumerate() {
                            if j != 0 {
                                p.finish()?;
                            }
                            p.push(part)?;
                        }
                    } else if !head {
                        p.words(s)?;
                    }
                }
                _ => (),
            }
        }
        p.end()
    }
}

fn block(name: &str) -> bool {
    matches!(
        name,
        "p" | "article"
            | "aside"
            | "header"
            | "main"
            | "footer"
            | "div"
            | "hr"
            | "br"
            | "tr"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "summary"
            | "li"
            | "pre"
            | "blockquote"
            | "dt"
            | "dd"
            | "dl"
            | "table"
            | "section"
            | "nav"
            | "figure"
            | "details"
    )
}

#[derive(Default)]
struct Parser {
    doc: Document,
    row: Row,
    href: Option<Arc<str>>,
    space: bool,
}
impl Parser {
    fn end(mut self) -> Result<Document> {
        self.finish()?;
        ensure!(
            !self.doc.rows.is_empty(),
            "На странице нет доступного текста"
        );
        ensure!(
            self.doc.weight() <= 56 * 1024 * 1024,
            "Документ слишком объёмный"
        );
        Ok(self.doc)
    }
    fn finish(&mut self) -> Result<()> {
        self.space = false;
        if self.row.len == 0 {
            return Ok(());
        }
        ensure!(
            self.doc.rows.len() < MAX_ROWS,
            "Слишком много строк на странице"
        );
        let kind = self.row.kind;
        if kind == Kind::Title && self.doc.title.trim().is_empty() {
            self.doc.title = self.row.text().chars().take(360).collect();
        }
        self.doc.rows.push(std::mem::take(&mut self.row));
        self.row.kind = kind;
        Ok(())
    }
    fn words(&mut self, s: &str) -> Result<()> {
        if s.starts_with(char::is_whitespace) {
            self.space = true;
        }
        for word in s.split_whitespace() {
            if self.space && self.row.len > 0 {
                self.push(" ")?;
            }
            self.push(word)?;
            self.space = true;
        }
        if !s.is_empty() {
            self.space = s.ends_with(char::is_whitespace);
        }
        Ok(())
    }
    fn push(&mut self, mut s: &str) -> Result<()> {
        while !s.is_empty() {
            if self.row.len >= ROW_BYTES - 4 || self.row.runs.len() >= 160 {
                self.finish()?;
            }
            let n = s.floor_char_boundary((ROW_BYTES - self.row.len).min(s.len()));
            if n == 0 {
                bail!("Недопустимый размер строки");
            }
            let (part, rest) = s.split_at(n);
            if self.row.runs.last().is_none_or(|r| r.href != self.href) {
                self.doc.runs += 1;
                ensure!(
                    self.doc.runs <= MAX_SPANS,
                    "Слишком много ссылок на странице"
                );
                self.doc.bytes += self.href.as_deref().map_or(0, str::len);
                self.row.runs.push(Run {
                    text: String::new(),
                    href: self.href.clone(),
                });
            }
            self.row.runs.last_mut().unwrap().text.push_str(part);
            self.row.len += part.len();
            self.doc.bytes += part.len();
            ensure!(
                self.doc.bytes <= 32 * 1024 * 1024,
                "Слишком много текста на странице"
            );
            s = rest;
        }
        Ok(())
    }
}
