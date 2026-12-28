//! Standard Ramus report. The spelling of Quary, ColumntWidth and printFor
//! is part of the interchange format. Old templates may carry type hints.
use crate::{Id, storage::escape};
use anyhow::{Context, Result, bail, ensure};
use roxmltree::{Document, Node, ParsingOptions};
use std::collections::BTreeMap;
use std::fmt::Write as _;

const MAX_TEMPLATE: usize = 2 * 1024 * 1024;
fn document(bytes: &[u8]) -> Result<Document<'_>> {
    ensure!(bytes.len() <= MAX_TEMPLATE, "Файл отчёта превышает 2 МиБ");
    let text = std::str::from_utf8(bytes).context("Ожидался отчёт в кодировке UTF-8")?;
    Ok(Document::parse_with_options(
        text,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 100000,
            ..Default::default()
        },
    )?)
}

fn attribute_text(node: Node<'_, '_>) -> String {
    node.children()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .collect()
}

#[derive(Clone, Debug, Default)]
pub struct Properties {
    pub(super) resolved: std::sync::OnceLock<Box<super::format::Format>>,
    values: BTreeMap<String, String>,
    types: BTreeMap<String, String>,
}
// Reading the computed style must not turn a template into a draft.
impl PartialEq for Properties {
    fn eq(&self, other: &Self) -> bool {
        self.values == other.values && self.types == other.types
    }
}
impl Eq for Properties {}
impl Properties {
    pub fn get(&self, key: &str) -> &str {
        self.values.get(key).map_or("", String::as_str)
    }
    pub fn set(&mut self, key: &str, value: impl ToString) {
        self.resolved.take();
        let value = value.to_string();
        if value.is_empty() {
            self.values.remove(key);
            self.types.remove(key);
        } else {
            self.values.insert(key.to_owned(), value);
        }
    }
    pub fn text(text: impl ToString) -> Self {
        let mut p = Self::default();
        p.set("Text", text);
        p
    }
    pub fn yes(&self, key: &str) -> bool {
        matches!(self.get(key), "true" | "1" | "TRUE")
    }
    pub fn size(&self) -> f64 {
        self.format().size
    }
    pub fn style(&self) -> i32 {
        self.format().style
    }
    fn parse(node: Node<'_, '_>, allowed: &[&str]) -> Result<Self> {
        let mut props = Self::default();
        for entry in node.children().filter(|n| n.is_element()) {
            let kind = entry.tag_name().name();
            if kind != "attribute" {
                ensure!(
                    allowed.contains(&kind),
                    "Неподдерживаемый элемент отчёта «{kind}»"
                );
                continue;
            }
            ensure!(
                !entry.children().any(|n| n.is_element()),
                "В атрибуте допустим только текст"
            );
            let key = entry
                .attribute("name")
                .context("Отсутствует имя атрибута")?;
            ensure!(
                !key.is_empty() && key.len() <= 256 && !props.values.contains_key(key),
                "Отсутствующий или повторный атрибут «{key}»"
            );
            let value = attribute_text(entry);
            props.values.insert(key.to_owned(), value);
            if let Some(t) = entry.attribute("type") {
                props.types.insert(key.to_owned(), t.to_owned());
            }
        }
        Ok(props)
    }
    pub(super) fn weight(&self) -> usize {
        self.values
            .iter()
            .chain(&self.types)
            .map(|(k, v)| k.len() + v.len() + 48)
            .sum::<usize>()
            + 64
    }
    fn write(&self, out: &mut String) {
        for (k, v) in &self.values {
            write!(out, "<attribute name=\"{}\"", escape(k)).unwrap();
            if let Some(t) = self.types.get(k) {
                write!(out, " type=\"{}\"", escape(t)).unwrap();
            }
            write!(out, ">{}</attribute>", escape(v)).unwrap();
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Column {
    pub title: Properties,
    pub body: Properties,
}

impl Column {
    pub fn new(title: impl ToString, body: impl ToString) -> Self {
        let mut title = Properties::text(title);
        title.set("FontType", 1);
        title.set("TextAlign", "left");
        Self {
            title,
            body: Properties::text(body),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Section {
    Label(Properties),
    Table {
        props: Properties,
        columns: Vec<Column>,
    },
}

impl Section {
    pub fn label(text: impl ToString) -> Self {
        Self::Label(Properties::text(text))
    }
    pub fn table(query: &str, columns: Vec<Column>) -> Self {
        let mut props = Properties::default();
        props.set("Quary", query);
        props.set("Border", 1);
        Self::Table { props, columns }
    }
    pub fn props(&self) -> &Properties {
        match self {
            Self::Label(p) | Self::Table { props: p, .. } => p,
        }
    }
    pub fn props_mut(&mut self) -> &mut Properties {
        match self {
            Self::Label(p) | Self::Table { props: p, .. } => p,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Template {
    pub props: Properties,
    pub sections: Vec<Section>,
}

impl Template {
    pub fn new(qualifier: Id, model: &str) -> Self {
        let mut t = Self::default();
        if qualifier >= 0 {
            t.props.set("BaseRow", qualifier);
        }
        t.props.set("ReportFunction", model);
        t
    }
    pub fn qualifier(&self) -> Option<Id> {
        self.props.get("BaseRow").parse().ok().filter(|&n| n >= 0)
    }
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let doc = document(bytes)?;
        let root = doc.root_element();
        ensure!(
            root.has_tag_name("Report"),
            "Ожидался XML стандартного отчёта Ramus версии 1"
        );
        let props = Properties::parse(root, &["Table", "Label"])?;
        let mut sections = Vec::new();
        for node in root.children().filter(|n| n.is_element()) {
            match node.tag_name().name() {
                "attribute" => continue,
                "Label" => sections.push(Section::Label(Properties::parse(node, &[])?)),
                "Table" => {
                    let props = Properties::parse(node, &["TitleElement", "BodyElement"])?;
                    let parts = |key: &str| {
                        node.children()
                            .filter(|n| n.has_tag_name(key))
                            .map(|n| Properties::parse(n, &[]))
                            .collect::<Result<Vec<_>>>()
                    };
                    let titles = parts("TitleElement")?;
                    let bodies = parts("BodyElement")?;
                    ensure!(
                        titles.len() == bodies.len() && (1..=128).contains(&titles.len()),
                        "Проверьте число заголовков и ячеек в таблице отчёта"
                    );
                    let columns = titles
                        .into_iter()
                        .zip(bodies)
                        .map(|(title, body)| Column { title, body })
                        .collect();
                    sections.push(Section::Table { props, columns });
                }
                n => bail!("Неизвестный раздел «{n}»"),
            }
            ensure!(sections.len() <= 512, "Слишком много разделов отчёта");
        }
        Ok(Self { props, sections })
    }
    // Retarget an existing XML report without serialising the whole template.
    // Java, plugins and Tamus can write equivalent properties in different
    // orders. Only replace text inside changed properties. Everything else,
    // including comments, optional attributes and whitespace, stays verbatim.
    pub(super) fn with_bindings(&self, source: &[u8]) -> Result<Vec<u8>> {
        let doc = document(source)?;
        let text = doc.input_text();
        let root = doc.root_element();
        let mut parts = vec![(root, &self.props)];
        let nodes = root
            .children()
            .filter(|n| n.is_element() && !n.has_tag_name("attribute"));
        for (node, section) in nodes.zip(&self.sections) {
            parts.push((node, section.props()));
            if let Section::Table { columns, .. } = section {
                parts.extend(
                    node.children()
                        .filter(|n| n.has_tag_name("TitleElement"))
                        .zip(columns.iter().map(|c| &c.title)),
                );
                parts.extend(
                    node.children()
                        .filter(|n| n.has_tag_name("BodyElement"))
                        .zip(columns.iter().map(|c| &c.body)),
                );
            }
        }

        let mut edits = Vec::new();
        for (node, props) in parts {
            for attr in node.children().filter(|n| n.has_tag_name("attribute")) {
                let key = attr.attribute("name").context("Отсутствует имя атрибута")?;
                let value = props.get(key);
                if attribute_text(attr) == value {
                    continue;
                }
                // Text and adjacent CDATA may be represented by one node
                // whose range covers just its first chunk. Use the start of
                // its next sibling (or the closing tag) as the upper bound.
                let range = attr.range();
                let end = range.start + text[range].rfind("</").context("Пустая ссылка отчёта")?;
                for (i, child) in attr.children().filter(|n| n.is_text()).enumerate() {
                    let limit = child.next_sibling().map_or(end, |n| n.range().start);
                    let span = child.range().start..limit;
                    let raw = &text[span.clone()];
                    let replacement = if i != 0 {
                        String::new()
                    } else if raw.starts_with("<![CDATA[")
                        && raw.ends_with("]]>")
                        && !value.contains("]]>")
                        && !value.contains('\r')
                    {
                        format!("<![CDATA[{value}]]>")
                    } else {
                        escape(value)
                    };
                    edits.push((span, replacement));
                }
            }
        }
        edits.sort_unstable_by_key(|(span, _)| span.start);
        let mut output = String::new();
        let mut pos = 0;
        for (span, value) in edits {
            output.push_str(&text[pos..span.start]);
            output.push_str(&value);
            ensure!(output.len() <= MAX_TEMPLATE, "Шаблон превышает 2 МиБ");
            pos = span.end;
        }
        output.push_str(&text[pos..]);
        ensure!(
            Self::parse(output.as_bytes())? == *self,
            "Не удалось обновить ссылки без изменения структуры отчёта"
        );
        Ok(output.into_bytes())
    }

    pub fn xml(&self) -> Result<Vec<u8>> {
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?><Report>");
        self.props.write(&mut out);
        for section in &self.sections {
            match section {
                Section::Label(properties) => {
                    out.push_str("<Label>");
                    properties.write(&mut out);
                    out.push_str("</Label>");
                }
                Section::Table { props, columns } => {
                    out.push_str("<Table>");
                    let mut props = props.clone();
                    if !props.get("ColumnCount").is_empty() {
                        props.set("ColumnCount", columns.len());
                    }
                    props.write(&mut out);
                    for column in columns {
                        out.push_str("<TitleElement>");
                        column.title.write(&mut out);
                        out.push_str("</TitleElement>");
                    }
                    for column in columns {
                        out.push_str("<BodyElement>");
                        column.body.write(&mut out);
                        out.push_str("</BodyElement>");
                    }
                    out.push_str("</Table>");
                }
            }
            ensure!(out.len() <= MAX_TEMPLATE, "Шаблон превышает 2 МиБ");
        }
        out.push_str("</Report>");
        Self::parse(out.as_bytes())?;
        Ok(out.into_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn updating_bindings_rejects_an_unrelated_structure_change() {
        let mut template = Template::new(1, "Цех");
        template.sections.push(Section::label("Сводка"));
        let original = template.xml().unwrap();
        template.sections.push(Section::label("Вторая строка"));
        let error = template.with_bindings(&original).unwrap_err();
        assert!(error.to_string().contains("структуры отчёта"));
    }
}
