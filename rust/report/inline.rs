//! Inline emphasis is recognized only in literal text of the report
//! template. A substituted catalog value is never parsed as a tag. Byte
//! offsets allow us to split variable-width UTF-8 fields after sorting.
use super::format::{Decoration, Format};
use crate::storage::escape;
use std::fmt::Write as _;

pub const BOLD: u8 = 1;
pub const ITALIC: u8 = 2;
pub const UNDERLINE: u8 = 4;
pub const STRIKE: u8 = 8;

pub(super) enum Tag {
    Break,
    Set(u8),
}

#[derive(Default)]
pub(super) struct Tags {
    depth: [usize; 4],
}
impl Tags {
    pub fn parse(&mut self, input: &mut std::str::Chars<'_>) -> Option<Tag> {
        let rest = input.as_str();
        let n = rest.as_bytes().iter().take(12).position(|c| *c == b'>')?;
        let raw = rest[..n].trim().to_ascii_lowercase();
        let end = raw.starts_with('/');
        let tag = match raw.strip_prefix('/').unwrap_or(&raw) {
            "br" | "br/" | "br /" if !end => Tag::Break,
            name => {
                let i = match name {
                    "strong" | "b" => 0,
                    "em" | "i" => 1,
                    "u" => 2,
                    "s" | "strike" | "del" => 3,
                    _ => return None,
                };
                if end {
                    self.depth[i] = self.depth[i].checked_sub(1)?;
                } else {
                    self.depth[i] += 1;
                }
                let mut flags = 0;
                for (i, n) in self.depth.iter().enumerate() {
                    if *n > 0 {
                        flags |= 1 << i;
                    }
                }
                Tag::Set(flags)
            }
        };
        *input = rest[n + 1..].chars();
        Some(tag)
    }
}

/// Plain text takes no additional storage. A styled field consumes one
/// extra byte per UTF-8 byte, bounded by the generated report byte limit.
#[derive(Debug, Default, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Marks(Vec<u8>);
impl Marks {
    pub fn add(&mut self, offset: usize, count: usize, flags: u8) {
        if count > 0 && flags != 0 {
            self.0.resize(offset, 0);
            self.0.resize(offset + count, flags);
        }
    }
    pub fn add_slice(&mut self, offset: usize, source: &[u8]) {
        if !source.is_empty() {
            self.0.resize(offset, 0);
            self.0.extend_from_slice(source);
        }
    }
    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

pub fn slice(marks: &[u8], start: usize, len: usize) -> &[u8] {
    marks
        .get(start..(start + len).min(marks.len()))
        .unwrap_or_default()
}

pub(crate) fn runs<'a>(text: &'a str, marks: &'a [u8]) -> impl Iterator<Item = (u8, &'a str)> {
    let mut offset = 0;
    std::iter::from_fn(move || {
        if offset == text.len() {
            return None;
        }
        let start = offset;
        let flag = marks.get(start).copied().unwrap_or_default();
        if start >= marks.len() {
            offset = text.len();
        } else {
            for c in text[start..].chars() {
                if marks.get(offset).copied().unwrap_or_default() != flag {
                    break;
                }
                offset += c.len_utf8();
            }
        }
        Some((flag, &text[start..offset]))
    })
}

pub(crate) fn html(text: &str, marks: &[u8]) -> String {
    if marks.is_empty() {
        return escape(text);
    }
    let mut body = String::new();
    let tags = [(BOLD, "b"), (ITALIC, "i"), (UNDERLINE, "u"), (STRIKE, "s")];
    for (flags, s) in runs(text, marks) {
        for (f, name) in tags {
            if flags & f != 0 {
                write!(body, "<{name}>").unwrap();
            }
        }
        body.push_str(&escape(s));
        for (f, name) in tags.into_iter().rev() {
            if flags & f != 0 {
                write!(body, "</{name}>").unwrap();
            }
        }
    }
    body
}

#[derive(Default)]
pub(super) struct Wrapped {
    pub text: String,
    pub marks: Marks,
}
impl Wrapped {
    fn append(&mut self, s: &str, flags: &[u8]) {
        self.marks.add_slice(self.text.len(), flags);
        self.text.push_str(s);
    }
    pub fn svg(&self, out: &mut String, style: i32) {
        for (extra, text) in runs(&self.text, self.marks.as_slice()) {
            let style = style | i32::from(extra);
            let weight = if style & 1 != 0 { "bold" } else { "normal" };
            let slant = if style & 2 != 0 { "italic" } else { "normal" };
            let decoration = match decoration(extra, Decoration::None) {
                Decoration::Underline => " text-decoration=\"underline\"",
                Decoration::Strike => " text-decoration=\"line-through\"",
                Decoration::None => "",
            };
            write!(
                out,
                "<tspan font-weight=\"{weight}\" font-style=\"{slant}\"{decoration}>{}</tspan>",
                escape(text)
            )
            .unwrap();
        }
    }
}

pub(super) fn decoration(flags: u8, default: Decoration) -> Decoration {
    if flags & UNDERLINE != 0 {
        Decoration::Underline
    } else if flags & STRIKE != 0 {
        Decoration::Strike
    } else {
        default
    }
}

pub(super) fn wrap(text: &str, marks: &[u8], width: f64, format: Format) -> Vec<Wrapped> {
    if marks.is_empty() {
        return format
            .family
            .wrap(text, width, format.size, format.style)
            .into_iter()
            .map(|text| Wrapped {
                text,
                ..Default::default()
            })
            .collect();
    }
    let measure = |s: &str, offset: usize| {
        runs(s, slice(marks, offset, s.len()))
            .map(|(flags, part)| {
                format
                    .family
                    .measure(part, format.size, format.style | i32::from(flags))
            })
            .sum::<f64>()
    };
    let mut lines = vec![];
    for line in text.lines() {
        let mut current = Wrapped::default();
        let mut x = 0.;
        for word in line.split_whitespace() {
            let offset = word.as_ptr() as usize - text.as_ptr() as usize;
            let w = measure(word, offset);
            let space = measure(" ", offset.saturating_sub(1));
            if !current.text.is_empty() && x + w + space > width {
                lines.push(std::mem::take(&mut current));
                x = 0.;
            }
            if !current.text.is_empty() {
                current.append(" ", slice(marks, offset.saturating_sub(1), 1));
                x += space;
            }
            if w <= width {
                current.append(word, slice(marks, offset, word.len()));
                x += w;
            } else {
                for (start, c) in word.char_indices() {
                    let character = &word[start..start + c.len_utf8()];
                    let advance = measure(character, offset + start);
                    if !current.text.is_empty() && x + advance > width {
                        lines.push(std::mem::take(&mut current));
                        x = 0.;
                    }
                    current.append(character, slice(marks, offset + start, character.len()));
                    x += advance;
                }
            }
        }
        lines.push(current);
    }
    lines
}
