//! Native editing for Core.HTMLText. The source remains a separate value:
//! a read-only preview must never reserialize the original HTML page.
use crate::report::inline;
use anyhow::{Result, ensure};
use std::ops::Range;

mod parse;
mod word;
pub use inline::{BOLD, ITALIC, STRIKE, UNDERLINE};

const ALL: u8 = BOLD | ITALIC | STRIKE | UNDERLINE;
const START: &str = r#"<html><head><meta charset="utf-8"></head><body style="white-space:pre-wrap"><p style="margin:0">"#;
const END: &str = "</p></body></html>";

/// Byte-indexed styles. Text replacement and selections use Unicode scalar
/// offsets like the desktop editor. Never split a UTF-8 character.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Description {
    text: String,
    marks: Vec<u8>,
    extra: bool,
}
impl Description {
    pub fn parse(source: &str) -> Result<Self> {
        parse::parse(source)
    }
    pub fn plain(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            marks: vec![0; text.len()],
            extra: false,
        }
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn into_text(self) -> String {
        self.text
    }
    pub fn needs_conversion(&self) -> bool {
        self.extra
    }
    pub fn runs(&self) -> impl Iterator<Item = (u8, &str)> {
        inline::runs(&self.text, &self.marks)
    }
    /// Generate fresh passive elements and escaped text only. Source
    /// attributes and resource addresses are never copied into this output.
    pub fn fragment(&self) -> String {
        inline::html(&self.text, &self.marks)
            .replace("&apos;", "&#39;")
            .replace('\n', "<br>")
    }
    pub fn html(&self) -> String {
        if self.text.is_empty() {
            String::new()
        } else {
            format!("{START}{}{END}", self.fragment())
        }
    }
    fn byte(&self, at: usize) -> usize {
        self.text
            .char_indices()
            .nth(at)
            .map_or(self.text.len(), |(i, _)| i)
    }
    fn bytes(&self, range: Range<usize>) -> Range<usize> {
        let start = self.byte(range.start);
        start..self.byte(range.end).max(start)
    }
    pub fn style_at(&self, at: usize) -> u8 {
        let i = self.byte(at);
        let before = &self.text[..i];
        if i == 0 || before.ends_with('\n') {
            self.marks.get(i).copied().unwrap_or_default()
        } else {
            self.marks[i - 1]
        }
    }
    pub fn common_style(&self, range: Range<usize>) -> u8 {
        if range.is_empty() {
            return self.style_at(range.start);
        }
        self.marks[self.bytes(range)]
            .iter()
            .copied()
            .reduce(|a, b| a & b)
            .unwrap_or_default()
    }
    /// Passing zero clears emphasis. Otherwise a shared mark is removed
    /// from the whole selection or added to every selected character.
    pub fn toggle(&mut self, range: Range<usize>, bits: u8) {
        let flags = bits & ALL;
        let remove = self.common_style(range.clone()) & flags == flags;
        let bytes = self.bytes(range);
        for b in &mut self.marks[bytes] {
            if flags == 0 {
                *b = 0;
            } else if remove {
                *b &= !flags;
            } else {
                *b |= flags;
            }
        }
    }
    pub fn replace(&mut self, range: Range<usize>, text: &str, style: u8) {
        let bytes = self.bytes(range);
        self.text.replace_range(bytes.clone(), text);
        self.marks
            .splice(bytes, std::iter::repeat_n(style & ALL, text.len()));
    }
}

/// Read-only display never falls back to showing active source code.
pub fn visible(source: &str) -> String {
    match Description::parse(source) {
        Ok(d) => d.into_text(),
        Err(_) => "Описание слишком велико для предпросмотра".into(),
    }
}

pub fn decode(bytes: &[u8]) -> Result<String> {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return Ok(s.trim_start_matches('\u{feff}').to_owned());
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_ascii_lowercase();
    let (encoding, skip) = if let Some((codec, skip)) = encoding_rs::Encoding::for_bom(bytes) {
        (codec, skip)
    } else {
        let name = head
            .split_once("charset")
            .and_then(|(_, tail)| tail.trim_start().strip_prefix('='))
            .map(|s| {
                s.trim_start_matches(|c: char| c.is_ascii_whitespace() || matches!(c, '"' | '\''))
                    .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_')))
                    .next()
                    .unwrap_or("")
            });
        ensure!(
            matches!(name, Some("windows-1251" | "cp1251" | "windows1251")),
            "Не удалось определить кодировку описания. Используйте HTML в UTF-8."
        );
        (encoding_rs::WINDOWS_1251, 0)
    };
    let (s, error) = encoding.decode_without_bom_handling(&bytes[skip..]);
    ensure!(
        !error,
        "Ошибки в кодировке описания. Используйте HTML в UTF-8."
    );
    let mut decoded = s.into_owned();
    // When this draft is modified it will be written as UTF-8. Keep
    // the declaration of a transcoded HTML page consistent with its bytes.
    // The original archive is untouched when only previewing it.
    if let Some(range) = declared_charset(&decoded) {
        decoded.replace_range(range, "utf-8");
    }
    Ok(decoded)
}

fn declared_charset(text: &str) -> Option<Range<usize>> {
    let head = text[..text.floor_char_boundary(text.len().min(4096))].to_ascii_lowercase();
    let mut cursor = 0;
    while let Some(pos) = head[cursor..].find("<meta") {
        let start = cursor + pos + 5;
        let end = start + head[start..].find('>')?;
        cursor = end + 1;
        let tag = &head[start..end];
        let Some((_, tail)) = tag.split_once("charset") else {
            continue;
        };
        let Some(value) = tail.trim_start().strip_prefix('=') else {
            continue;
        };
        let value =
            value.trim_start_matches(|c: char| c.is_ascii_whitespace() || matches!(c, '"' | '\''));
        let name = value
            .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_')))
            .next()?;
        if matches!(
            name,
            "cp1251" | "windows1251" | "windows-1251" | "utf-16" | "utf-16le" | "utf-16be"
        ) {
            let offset = end - value.len();
            return Some(offset..offset + name.len());
        }
    }
    None
}

pub(crate) fn address(path: &str) -> Option<(crate::Id, crate::Id)> {
    let (id, attr) = path
        .strip_prefix("elements/")?
        .strip_suffix("/Core/index.html")?
        .split_once('/')?;
    Some((id.parse().ok()?, attr.parse().ok()?))
}
