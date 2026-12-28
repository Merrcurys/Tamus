//! Ramus keeps a shared library of icons. Each hierarchy entry may override
//! the default for its classifier. The three defaults are lists of classifier
//! numbers on the icon elements, not attributes on the classifier itself.
use super::{BTreeSet, Context, Database, Id, Project, Result, Row, check_branch, ensure};
use crate::legacy::{decode_hex, encode_hex};
use image::{DynamicImage, ImageFormat, ImageReader, Limits, RgbaImage};
use std::io::Cursor;

pub const MAX_BYTES: usize = 2 * 1024 * 1024;
const SIZE: u32 = 16;
const GROUP: &str = "IconsQualifier";
const ATTRIBUTE: &str = "IconsAttribute";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Leaf,
    Open,
    Closed,
}
impl Kind {
    pub(crate) fn attribute(self) -> &'static str {
        match self {
            Self::Leaf => "IconsQualifierLeafs",
            Self::Open => "IconsQualifierOpenFolders",
            Self::Closed => "IconsQualifierClosedFolders",
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Defaults {
    pub leaf: Option<Id>,
    pub open: Option<Id>,
    pub closed: Option<Id>,
}
impl Defaults {
    pub fn get(&self, kind: Kind) -> Option<Id> {
        match kind {
            Kind::Leaf => self.leaf,
            Kind::Open => self.open,
            Kind::Closed => self.closed,
        }
    }
}

/// Limit both encoded size and decoded dimensions, including when displaying
/// untrusted projects. Swing uses the natural image size for row icons.
pub fn thumbnail(bytes: &[u8]) -> Result<RgbaImage> {
    ensure!(bytes.len() <= MAX_BYTES, "Файл значка превышает 2 МБ");
    let mut input = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    ensure!(
        matches!(input.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)),
        "Выберите изображение PNG или JPEG"
    );
    let mut limits = Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(16 * 1024 * 1024);
    input.limits(limits);
    let src = input
        .decode()
        .context("Не удалось прочитать значок. Максимальный размер 1024 × 1024")?;
    let small = if src.width().max(src.height()) > SIZE {
        src.resize(SIZE, SIZE, image::imageops::FilterType::Lanczos3)
    } else {
        src
    }
    .into_rgba8();
    if small.dimensions() == (SIZE, SIZE) {
        return Ok(small);
    }
    let mut canvas = RgbaImage::new(SIZE, SIZE);
    image::imageops::replace(
        &mut canvas,
        &small,
        ((SIZE - small.width()) / 2).into(),
        ((SIZE - small.height()) / 2).into(),
    );
    Ok(canvas)
}

fn encoded(bytes: &[u8]) -> Result<String> {
    let mut buf = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(thumbnail(bytes)?).write_to(&mut buf, ImageFormat::Png)?;
    Ok(encode_hex(&buf.into_inner()))
}

impl Database {
    fn valid_icon(&self, id: Id) -> Option<&Row> {
        if id < 0 || self.element(id)?.qualifier() != self.system(GROUP) {
            return None;
        }
        self.value("icons", id, self.attr(ATTRIBUTE))
    }

    pub fn icon_entries(&self) -> impl Iterator<Item = &Row> {
        let q = self.system(GROUP);
        let a = self.attr(ATTRIBUTE);
        self.rows("icons").iter().filter(move |r| {
            q >= 0
                && a >= 0
                && r.live()
                && r.attr() == a
                && self
                    .element(r.element())
                    .is_some_and(|e| e.qualifier() == q)
        })
    }

    pub fn icon_image(&self, id: Id) -> Result<RgbaImage> {
        let source = self.valid_icon(id).context("Значок не найден")?.get("ICON");
        ensure!(source.len() <= MAX_BYTES * 2, "Слишком большой значок");
        thumbnail(&decode_hex(source)?)
    }

    pub fn icon_defaults(&self, q: Id) -> Defaults {
        let get = |kind: Kind| {
            let a = self.attr(kind.attribute());
            self.icon_entries().find_map(|r| {
                self.value("texts", r.element(), a)?
                    .get("VALUE")
                    .split_whitespace()
                    .any(|token| token.parse::<Id>() == Ok(q))
                    .then_some(r.element())
            })
        };
        Defaults {
            leaf: get(Kind::Leaf),
            open: get(Kind::Open),
            closed: get(Kind::Closed),
        }
    }

    pub fn item_icon(&self, id: Id) -> Option<Id> {
        let icon = self
            .value("hierarchicals", id, self.attr("HierarchicalAttribute"))?
            .id("ICON_ID");
        (icon >= 0).then_some(icon)
    }
}

impl Project {
    /// Normalize before deduplication. Reusing an icon must not change its
    /// existing uses. Swing's library identifies entries by name.
    pub fn add_icon(&mut self, name: &str, bytes: &[u8]) -> Result<Id> {
        let name = name.trim();
        ensure!(
            !name.is_empty()
                && name.chars().count() <= 128
                && !name
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '/' | '\\')),
            "Укажите имя значка до 128 символов без пути"
        );
        let data = encoded(bytes)?;
        let mut names = BTreeSet::new();
        for r in self.db.icon_entries() {
            if r.get("ICON").eq_ignore_ascii_case(&data) {
                return Ok(r.element());
            }
            names.insert(r.get("NAME"));
        }
        let mut label = name.to_owned();
        let mut n = 1;
        while names.contains(label.as_str()) {
            n += 1;
            label = format!("{name} ({n})");
        }
        let mut next = self.clone();
        let mut q = next.db.system(GROUP);
        let mut a = next.db.attr(ATTRIBUTE);
        if q < 0 || a < 0 {
            next.db.expand_schema()?;
            q = next.db.system(GROUP);
            a = next.db.attr(ATTRIBUTE);
        }
        ensure!(
            q >= 0 && a >= 0 && next.db.kind(a) == "Icon",
            "Нет хранилища значков"
        );
        let id = next.allocate();
        next.db.push(
            "elements",
            row! {"ELEMENT_ID":id,"ELEMENT_NAME":"","QUALIFIER_ID":q},
        );
        next.db
            .put_value("icons", id, a, row! {"ICON":data,"NAME":label});
        *self = next;
        Ok(id)
    }

    fn check_icon_target(&self, q: Id, icon: Option<Id>) -> Result<()> {
        ensure!(
            self.catalogs().iter().any(|r| r.qualifier() == q)
                || (q >= 0 && q == self.db.report_group()),
            "Выберите классификатор или дерево отчётов"
        );
        if let Some(id) = icon {
            let r = self.db.valid_icon(id).context("Значок не найден")?;
            check_branch(r, "icons")?;
            self.db.icon_image(id)?;
        }
        Ok(())
    }

    /// Apply to exactly the selected rows. Neither parents nor children
    /// implicitly inherit a per-row override.
    pub fn set_item_icons(&mut self, q: Id, ids: &[Id], icon: Option<Id>) -> Result<()> {
        self.check_icon_target(q, icon)?;
        ensure!(!ids.is_empty(), "Выберите записи");
        let a = self.db.attr("HierarchicalAttribute");
        ensure!(a >= 0, "Нет поля иерархии");
        for &id in ids {
            let item = self
                .db
                .element(id)
                .filter(|r| r.qualifier() == q)
                .context("Выберите записи одного классификатора")?;
            check_branch(item, "elements")?;
            if let Some(r) = self.db.value("hierarchicals", id, a) {
                check_branch(r, "hierarchicals")?;
            }
        }
        let value = icon.unwrap_or(-1);
        for &id in ids {
            if let Some(r) = self.db.value("hierarchicals", id, a) {
                if r.id("ICON_ID") != value {
                    self.db
                        .put_value("hierarchicals", id, a, row! {"ICON_ID":value});
                }
            } else if icon.is_some() {
                self.db.put_value(
                    "hierarchicals",
                    id,
                    a,
                    row! {"ICON_ID":value,
                    "PARENT_ELEMENT_ID":-1, "PREVIOUS_ELEMENT_ID":-1},
                );
            }
        }
        Ok(())
    }

    /// Update just one default, retaining every other classifier in its
    /// membership list. Ramus writes a trailing space for each identifier.
    pub fn set_default_icon(&mut self, q: Id, kind: Kind, icon: Option<Id>) -> Result<()> {
        self.check_icon_target(q, icon)?;
        let a = self.db.attr(kind.attribute());
        ensure!(
            a >= 0 && self.db.kind(a) == "Text",
            "В проекте нет поля для значков классификатора"
        );
        let mut changes = Vec::new();
        for r in self.db.icon_entries() {
            let id = r.element();
            let cell = self.db.value("texts", id, a);
            let tokens = cell.map_or("", |v| v.get("VALUE")).split_whitespace();
            let mut numbers = Vec::new();
            let mut count = 0;
            for token in tokens {
                let number = token
                    .parse::<Id>()
                    .context("Проверьте список классификаторов у значка")?;
                if number == q {
                    count += 1;
                } else {
                    numbers.push(number);
                }
            }
            let chosen = icon == Some(id);
            if count == usize::from(chosen) {
                continue;
            }
            if let Some(cell) = cell {
                check_branch(cell, "texts")?;
            }
            if chosen {
                numbers.push(q);
            }
            let value: String = numbers.iter().map(|n| format!("{n} ")).collect();
            changes.push((id, value));
        }
        for (id, value) in changes {
            self.db.put_value("texts", id, a, row! {"VALUE":value});
        }
        Ok(())
    }
}
