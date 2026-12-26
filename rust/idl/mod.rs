//! IDEF0 Diagram Language, Ramus dialect of IDL 1.2.8.
//! IDL describes graphics and connections. It is not a project archive.
mod parse;
mod read;
mod write;

use crate::{
    Arrow, Block, End, Id, Model, Notation, Page, Point, Project, Rect, Side, model::Font,
};
use anyhow::{Context, Result, bail, ensure};
use chrono::NaiveDate;
use std::collections::{BTreeMap, BTreeSet};

const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_SHAPES: usize = 100_000;
const MAX_POINTS: usize = 1_000_000;
const MAX_TEXT: usize = 65536;
const WIDTH: f64 = 820.;
const HEIGHT: f64 = 440.;
const X_ADD: f64 = 0.01;
const Y_ADD: f64 = 0.015;
const STATUS: [&str; 5] = ["WORKING", "DRAFT", "RECOMENDED", "PUBLICATION", "OTHER"];
const COLORS: [u32; 16] = [
    0xff0000, 0x00ff00, 0x0000ff, 0x00ffff, 0xff00ff, 0xffff00, 0xffffff, 0x000000, 0xffafaf,
    0xafffaf, 0xafafff, 0x40afaf, 0xffafff, 0xffffaf, 0x404040, 0xafafaf,
];

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    #[default]
    Utf8,
    Windows1251,
    Windows1252,
}
impl Encoding {
    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Windows1251 => "Windows-1251",
            Self::Windows1252 => "Windows-1252",
        }
    }
    fn codec(self) -> &'static encoding_rs::Encoding {
        match self {
            Self::Utf8 => encoding_rs::UTF_8,
            Self::Windows1251 => encoding_rs::WINDOWS_1251,
            Self::Windows1252 => encoding_rs::WINDOWS_1252,
        }
    }
    fn encode(self, text: &str) -> Result<Vec<u8>> {
        let (bytes, _, error) = self.codec().encode(text);
        ensure!(
            !error,
            "В {} нельзя записать часть символов. Выберите UTF-8",
            self.label()
        );
        ensure!(bytes.len() <= MAX_BYTES, "Результат больше 32 МиБ");
        Ok(bytes.into_owned())
    }
    fn decode(bytes: &[u8], encoding: Option<Self>) -> Result<std::borrow::Cow<'_, str>> {
        ensure!(bytes.len() <= MAX_BYTES, "Файл IDL больше 32 МиБ");
        let (codec, skip) = if let Some(tag) = encoding_rs::Encoding::for_bom(bytes) {
            tag
        } else if let Some(enc) = encoding {
            (enc.codec(), 0)
        } else if std::str::from_utf8(bytes).is_ok() {
            (encoding_rs::UTF_8, 0)
        } else {
            (encoding_rs::WINDOWS_1251, 0)
        };
        let (s, error) = codec.decode_without_bom_handling(&bytes[skip..]);
        ensure!(!error, "Ошибки при чтении IDL в {}", codec.name());
        ensure!(!s.contains('\0'), "Обнаружен двоичный файл");
        Ok(s)
    }
}
pub(crate) fn looks_like(bytes: &[u8]) -> bool {
    let bytes = bytes
        .strip_prefix(&[0xef, 0xbb, 0xbf])
        .unwrap_or(bytes)
        .trim_ascii_start();
    bytes
        .get(..3)
        .is_some_and(|s| s.eq_ignore_ascii_case(b"kit"))
        && bytes
            .get(3)
            .is_some_and(|c| *c == b';' || c.is_ascii_whitespace())
}

impl Project {
    /// Explicit encodings are for unmarked files. A Unicode BOM is authoritative.
    pub fn from_idl(data: &[u8], encoding: Option<Encoding>) -> Result<Project> {
        let s = Encoding::decode(data, encoding)?;
        let models = parse::kit(&s)?;
        let mut p = Project::empty();
        for m in models {
            read::model(&mut p, m)?;
        }
        Ok(p)
    }
}
impl Model {
    pub fn idl(&self, encoding: Encoding) -> Result<Vec<u8>> {
        self.ensure_consistent()?;
        encoding.encode(&write::model(self)?)
    }
}
