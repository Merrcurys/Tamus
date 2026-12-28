//! Ramus ChartSource exchange. In Java the preference reader walks every
//! child node, including text, so do not indent the <preferences> subtree.
use crate::{Database, Id, storage::escape};
use anyhow::{Context, Result, bail, ensure};
use roxmltree::{Document, Node, ParsingOptions};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

const PREFIX: &str = "bar-attribute-value-";
const MAX_XML: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pie,
    Bar,
    Horizontal,
}
impl Kind {
    pub const ALL: [Self; 3] = [Self::Bar, Self::Horizontal, Self::Pie];
    pub fn label(self) -> &'static str {
        match self {
            Self::Pie => "Круговая",
            Self::Bar => "Столбчатая",
            Self::Horizontal => "Линейчатая",
        }
    }
    pub fn parse(name: &str) -> Result<Self> {
        match name.to_lowercase().as_str() {
            "pie" => Ok(Self::Pie),
            "bar" => Ok(Self::Bar),
            "horizontal" => Ok(Self::Horizontal),
            _ => bail!("Выберите pie, bar или horizontal"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub qualifier: Id,
    pub elements: Vec<Id>,
    pub attributes: Vec<Id>,
    pub all: bool,
    pub filters: Vec<(Id, String)>,
}
impl Source {
    pub fn new(db: &Database, q: Id) -> Result<Self> {
        db.qualifier(q).context("Нет классификатора")?;
        Ok(Self {
            qualifier: q,
            elements: db.item_tree(q).into_iter().map(|(id, _)| id).collect(),
            attributes: db.columns(q).into_iter().map(|r| r.attr()).collect(),
            all: false,
            filters: vec![],
        })
    }
    pub fn table(db: &Database, parent: Id, table: Id) -> Result<Self> {
        let q = db.table_group(table);
        let mut source = Self::new(db, q)?;
        source.all = true;
        source.elements.clear();
        source.filters = vec![(db.attr("TableElementIdAttribute"), parent.to_string())];
        Ok(source)
    }
    pub fn items(&self, db: &Database) -> Result<Vec<Id>> {
        let group = db
            .qualifier(self.qualifier)
            .context("Источник графика не найден")?;
        if !self.all {
            return Ok(self
                .elements
                .iter()
                .copied()
                .filter(|id| {
                    db.element(*id)
                        .is_some_and(|r| r.qualifier() == self.qualifier)
                })
                .collect());
        }
        if let [(attr, value)] = self.filters.as_slice()
            && *attr == db.attr("TableElementIdAttribute")
            && let Some(s) = group.get("QUALIFIER_NAME").strip_prefix("TableQualifier_")
        {
            return Ok(db.table_rows(value.parse()?, s.parse()?));
        }
        Ok(db
            .item_tree(self.qualifier)
            .into_iter()
            .map(|(id, _)| id)
            .filter(|id| self.filters.iter().all(|(a, v)| db.cell(*id, *a) == *v))
            .collect())
    }
    fn parse(node: Node<'_, '_>) -> Result<Self> {
        let mut s = Self {
            qualifier: number(node, "qualifier-id")?,
            all: node.attribute("elements-load-type") == Some("all"),
            elements: vec![],
            attributes: vec![],
            filters: vec![],
        };
        for group in node.children().filter(|n| n.is_element()) {
            for item in group.children().filter(|n| n.is_element()) {
                ensure!(item.has_tag_name("source"), "Неизвестный вид источника");
                match group.tag_name().name() {
                    "elements" => s.elements.push(number(item, "element-id")?),
                    "attributes" => s.attributes.push(number(item, "attribute-id")?),
                    "filters" => s.filters.push((
                        number(item, "attribute-id")?,
                        item.attribute("filter-value")
                            .context("Отсутствует значение фильтра")?
                            .to_owned(),
                    )),
                    _ => bail!("Неизвестная группа данных графика"),
                }
            }
        }
        Ok(s)
    }
    fn write(&self, out: &mut String) {
        write!(
            out,
            "<qualifier qualifier-id=\"{}\" elements-load-type=\"{}\"><elements>",
            self.qualifier,
            if self.all { "all" } else { "selected" }
        )
        .unwrap();
        for e in &self.elements {
            write!(out, "<source element-id=\"{e}\"/>").unwrap();
        }
        out.push_str("</elements><attributes>");
        for a in &self.attributes {
            write!(out, "<source attribute-id=\"{a}\"/>").unwrap();
        }
        out.push_str("</attributes><filters>");
        for (attr, value) in &self.filters {
            write!(
                out,
                "<source attribute-id=\"{attr}\" filter-value=\"{}\"/>",
                escape(value)
            )
            .unwrap();
        }
        out.push_str("</filters></qualifier>");
    }
}
fn number(node: Node<'_, '_>, name: &str) -> Result<Id> {
    node.attribute(name)
        .and_then(|s| s.parse::<Id>().ok())
        .filter(|n| *n >= 0)
        .with_context(|| format!("Некорректное поле графика «{name}»"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chart {
    pub kind: Kind,
    pub key: Id,
    pub values: Vec<Id>,
    pub x_label: String,
    pub y_label: String,
    pub sources: Vec<Source>,
    extra: BTreeMap<String, String>,
}
// Reading the original can leave unrecognised data untouched. Copying a
// chart to another project rewrites its identifiers, so reject extensions
// that might refer to records or attributes we cannot relocate.
fn transfer_settings(root: Node<'_, '_>) -> Result<()> {
    for node in root.descendants() {
        if node.is_text() {
            ensure!(
                node.text().unwrap_or_default().trim().is_empty(),
                "В настройках графика есть дополнительные данные"
            );
        }
        if !node.is_element() {
            continue;
        }
        ensure!(
            node.tag_name().namespace().is_none(),
            "У графика есть расширения из другого пространства имён"
        );
        let name = node.tag_name().name();
        let parent = node.parent_element().map(|n| n.tag_name().name());
        let keys: &[&str] = match (name, parent) {
            ("chart-source", None) => &["chart-type"],
            ("qualifier", Some("chart-source")) => &["qualifier-id", "elements-load-type"],
            ("preferences", Some("chart-source")) => &[],
            ("property", Some("preferences")) => &["key", "value"],
            ("elements" | "attributes" | "filters", Some("qualifier")) => &[],
            ("source", Some("elements")) => &["element-id"],
            ("source", Some("attributes")) => &["attribute-id"],
            ("source", Some("filters")) => &["attribute-id", "filter-value"],
            _ => bail!("Неизвестный раздел графика «{name}»"),
        };
        for a in node.attributes() {
            ensure!(
                a.namespace().is_none() && keys.contains(&a.name()),
                "Дополнительное свойство графика «{}»",
                a.name()
            );
        }
        if let Some(value) = node.attribute("elements-load-type") {
            ensure!(
                matches!(value, "all" | "selected"),
                "Неизвестный способ отбора записей графика"
            );
        }
        if node.attribute("key") == Some("bar-orientation") {
            let value = node.attribute("value").unwrap_or_default();
            let known = ["bar-orientation-horizontal", "bar-orientation-vertical"];
            ensure!(
                known.contains(&value),
                "Неизвестная ориентация столбцов графика"
            );
        }
    }
    Ok(())
}

impl Chart {
    pub fn new(kind: Kind, source: Source, key: Id, values: Vec<Id>) -> Self {
        Self {
            kind,
            key,
            values,
            sources: vec![source],
            x_label: String::new(),
            y_label: String::new(),
            extra: BTreeMap::new(),
        }
    }
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        Self::parse_xml(bytes, false)
    }
    pub(super) fn parse_xml(bytes: &[u8], transfer: bool) -> Result<Self> {
        ensure!(bytes.len() <= MAX_XML, "Настройки графика превышают 4 МиБ");
        let text = std::str::from_utf8(bytes)?;
        let doc = Document::parse_with_options(
            text,
            ParsingOptions {
                allow_dtd: false,
                nodes_limit: 150_000,
                ..Default::default()
            },
        )?;
        let root = doc.root_element();
        ensure!(
            root.has_tag_name("chart-source"),
            "Ожидался файл настроек графика Ramus"
        );
        if transfer {
            transfer_settings(root)?;
        }
        let mut sources = vec![];
        let mut props = BTreeMap::new();
        for child in root.children().filter(|n| n.is_element()) {
            if child.has_tag_name("qualifier") {
                sources.push(Source::parse(child)?);
            } else if child.has_tag_name("preferences") {
                for pref in child.children().filter(|n| n.is_element()) {
                    let k = pref
                        .attribute("key")
                        .context("Отсутствует название настройки")?;
                    let v = pref
                        .attribute("value")
                        .context("Отсутствует значение настройки")?;
                    ensure!(
                        props.insert(k.to_string(), v.to_string()).is_none(),
                        "Повторная настройка «{k}»"
                    );
                }
            } else {
                bail!("Неизвестный раздел графика")
            }
        }
        let mut kind = Kind::parse(root.attribute("chart-type").unwrap_or_default())?;
        let (key, values) = if kind == Kind::Pie {
            let value = props
                .remove("pie-attribute-value")
                .context("Не выбран показатель")?
                .parse()?;
            ("pie-attribute-key", vec![value])
        } else {
            if props.remove("bar-orientation").as_deref() == Some("bar-orientation-horizontal") {
                kind = Kind::Horizontal;
            }
            let mut keys = props
                .keys()
                .filter(|k| k.starts_with(PREFIX))
                .cloned()
                .collect::<Vec<_>>();
            keys.sort_by_key(|k| k[PREFIX.len()..].parse::<usize>().unwrap_or(usize::MAX));
            // Ramus writes consecutive indices. Its reader accepts arbitrary
            // suffixes. A transfer must not silently rename extension keys.
            if transfer {
                for (i, k) in keys.iter().enumerate() {
                    ensure!(
                        k == &format!("{PREFIX}{i}"),
                        "Нестандартное имя ряда графика «{k}»"
                    );
                }
            }
            (
                "bar-attribute-key",
                keys.iter()
                    .map(|k| props.remove(k).unwrap().parse::<Id>())
                    .collect::<std::result::Result<Vec<_>, _>>()?,
            )
        };
        let key = props.remove(key).context("Не выбрана категория")?.parse()?;
        let x_label = props.remove("bar-category-axis-label").unwrap_or_default();
        let y_label = props.remove("bar-value-axis-label").unwrap_or_default();
        let c = Self {
            kind,
            key,
            values,
            sources,
            x_label,
            y_label,
            extra: props,
        };
        c.check()?;
        ensure!(
            !transfer || c.extra.is_empty(),
            "Неизвестные настройки графика. Скопируйте весь проект через «Сохранить как»."
        );
        Ok(c)
    }
    pub(super) fn check(&self) -> Result<()> {
        ensure!(
            !self.sources.is_empty() && self.sources.len() <= 128,
            "Нужен источник графика"
        );
        ensure!(self.key >= 0, "Выберите категории для графика");
        ensure!(
            (1..=128).contains(&self.values.len()) && self.values.iter().all(|v| *v >= 0),
            "Выберите числовой показатель"
        );
        ensure!(
            self.kind != Kind::Pie || self.values.len() == 1,
            "Для кругового графика нужен один показатель"
        );
        ensure!(
            self.values.iter().collect::<BTreeSet<_>>().len() == self.values.len(),
            "Показатель выбран несколько раз"
        );
        Ok(())
    }
    pub fn xml(&self) -> Result<Vec<u8>> {
        self.check()?;
        let mut props = self.extra.clone();
        let kind = if self.kind == Kind::Pie {
            props.insert("pie-attribute-key".into(), self.key.to_string());
            props.insert("pie-attribute-value".into(), self.values[0].to_string());
            "Pie"
        } else {
            props.insert("bar-attribute-key".into(), self.key.to_string());
            props.insert(
                "bar-orientation".into(),
                if self.kind == Kind::Horizontal {
                    "bar-orientation-horizontal"
                } else {
                    "bar-orientation-vertical"
                }
                .into(),
            );
            props.insert("bar-category-axis-label".into(), self.x_label.clone());
            props.insert("bar-value-axis-label".into(), self.y_label.clone());
            for (i, v) in self.values.iter().enumerate() {
                props.insert(format!("{PREFIX}{i}"), v.to_string());
            }
            "Bar"
        };
        let mut xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><chart-source chart-type=\"{kind}\">"
        );
        for s in &self.sources {
            s.write(&mut xml);
        }
        xml.push_str("<preferences>");
        for (k, v) in props {
            write!(
                xml,
                "<property key=\"{}\" value=\"{}\"/>",
                escape(&k),
                escape(&v)
            )
            .unwrap();
        }
        xml.push_str("</preferences></chart-source>");
        Self::parse(xml.as_bytes())?;
        Ok(xml.into_bytes())
    }
}
