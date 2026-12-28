//! Ramus storage. Keep untouched streams byte-for-byte, including unknown
//! plugins. Snapshots share large tables and blobs until the first edit.
use crate::Id;
use anyhow::{Context, Result, bail, ensure};
use roxmltree::{Document, Node, ParsingOptions};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::sync::{Arc, LazyLock, OnceLock};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

pub const MAX_BYTES: u64 = 128 * 1024 * 1024;
pub(crate) const MAX_ENTRIES: usize = 8192;
pub(crate) const MAX_NODES: u32 = 2_500_000;
const NODE_LIMIT: &str =
    "Слишком много данных для повторного открытия RSF. Разделите таблицу на несколько проектов.";
pub const LIVE: Id = 2147483647;
pub(crate) static BASE: LazyLock<Database> = LazyLock::new(|| {
    Database::decode(include_bytes!("../src/base.rsf")).expect("invalid bundled Ramus schema")
});

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Row(Arc<BTreeMap<String, String>>);

macro_rules! row {
    ($($name:literal : $val:expr),* $(,)?) => {{
        let mut row = $crate::Row::default();
        $(row.set($name, $val);)*
        row
    }};
}

impl Row {
    pub fn get(&self, field: &str) -> &str {
        self.0.get(field).map(String::as_str).unwrap_or_default()
    }

    pub fn contains(&self, field: &str) -> bool {
        self.0.contains_key(field)
    }

    pub fn id(&self, field: &str) -> Id {
        self.get(field).parse().unwrap_or(-1)
    }

    pub fn num(&self, field: &str) -> f64 {
        self.get(field)
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .unwrap_or_default()
    }

    pub fn flag(&self, field: &str) -> bool {
        self.get(field) == "1" || self.get(field).eq_ignore_ascii_case("true")
    }

    pub fn element(&self) -> Id {
        self.id("ELEMENT_ID")
    }
    pub fn attr(&self) -> Id {
        self.id("ATTRIBUTE_ID")
    }
    pub fn qualifier(&self) -> Id {
        self.id("QUALIFIER_ID")
    }
    pub fn live(&self) -> bool {
        matches!(self.id("REMOVED_BRANCH_ID"), -1 | LIVE)
    }

    pub fn set(&mut self, field: &str, value: impl ToString) {
        let s = value.to_string();
        if self.0.get(field) != Some(&s) {
            Arc::make_mut(&mut self.0).insert(field.to_string(), s);
        }
    }

    pub fn clear(&mut self, field: &str) {
        Arc::make_mut(&mut self.0).remove(field);
    }

    pub fn fields(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    pub(crate) fn merge(&mut self, update: &Row) {
        for (k, v) in update.fields() {
            self.set(k, v);
        }
    }
}

// Tables in older projects are not sorted. Index the usual lookup on first
// use without changing row order. Undo snapshots share both data and index.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum By {
    Element,
    Qualifier,
    Attribute,
    Cell,
}
type RowKey = (Id, Id);
impl By {
    fn fields(fields: &[&str]) -> Option<Self> {
        match fields {
            ["ELEMENT_ID"] => Some(Self::Element),
            ["QUALIFIER_ID"] => Some(Self::Qualifier),
            ["ATTRIBUTE_ID"] => Some(Self::Attribute),
            ["ELEMENT_ID", "ATTRIBUTE_ID"] => Some(Self::Cell),
            _ => None,
        }
    }
    fn key(self, r: &Row) -> Option<RowKey> {
        // value() historically returns the first matching row, including
        // repeated records. Identity lookups only consider live objects.
        match self {
            Self::Cell => Some((r.element(), r.attr())),
            _ if !r.live() => None,
            Self::Element => Some((r.element(), 0)),
            Self::Qualifier => Some((r.qualifier(), 0)),
            Self::Attribute => Some((r.attr(), 0)),
        }
    }
}
#[derive(Clone, Debug)]
struct Positions {
    by: By,
    first: HashMap<RowKey, usize>,
    repeated: HashMap<RowKey, Vec<usize>>,
}
impl Positions {
    fn build(by: By, rows: &[Row]) -> Self {
        let mut map = Self {
            by,
            first: HashMap::with_capacity(rows.len()),
            repeated: HashMap::new(),
        };
        for (i, r) in rows.iter().enumerate() {
            map.record(i, r);
        }
        map
    }
    fn record(&mut self, i: usize, r: &Row) {
        let Some(key) = self.by.key(r) else { return };
        let first = *self.first.entry(key).or_insert(i);
        if first != i && self.by == By::Cell {
            self.repeated.entry(key).or_default().push(i);
        }
    }
}

#[derive(Clone, Debug)]
pub struct Table {
    pub path: String,
    header: Arc<str>,
    header_nodes: u32,
    source_nodes: u32,
    pub fields: Arc<Vec<String>>,
    /// Type names indexed by XML field id. An untyped legacy field stays distinct.
    types: Arc<Vec<String>>,
    rows: Arc<Vec<Row>>,
    index: OnceLock<Arc<Positions>>,
    dirty: bool,
}

impl Table {
    fn parse(path: &str, xml: &str, nodes: &mut u32) -> Result<Option<Self>> {
        let doc = Document::parse_with_options(
            xml,
            ParsingOptions {
                nodes_limit: *nodes,
                ..Default::default()
            },
        )?;
        let source_nodes = doc.descendants().count() as u32;
        *nodes = nodes
            .checked_sub(source_nodes)
            .context("Слишком много узлов XML в проекте")?;
        let root = doc.root_element();
        if !root.has_tag_name("table") {
            return Ok(None);
        }
        let fields_node = child(root, "fields")?;
        let data = child(root, "data")?;
        let mut columns = BTreeMap::new();
        let mut types = BTreeMap::new();
        for field in fields_node.children().filter(|n| n.has_tag_name("field")) {
            let id: usize = field
                .attribute("id")
                .context("Нет номера столбца")?
                .parse()?;
            let key = field
                .attribute("name")
                .context("Нет имени столбца")?
                .to_ascii_uppercase();
            let kind = field.attribute("type").unwrap_or_default();
            types.insert(id, kind.to_ascii_uppercase());
            ensure!(
                columns.insert(id, key).is_none(),
                "Повторяется номер столбца {id}"
            );
        }
        let fields: Vec<_> = (0..columns.len())
            .map(|i| columns.remove(&i).context("Пропуск в номерах столбцов"))
            .collect::<Result<_>>()?;
        ensure!(
            fields.iter().collect::<BTreeSet<_>>().len() == fields.len(),
            "Повтор столбца"
        );
        let mut rows = vec![];
        for item in data.children().filter(Node::is_element) {
            ensure!(item.has_tag_name("row"), "Неизвестный тег в таблице");
            let mut r = Row::default();
            for cell in item.children().filter(Node::is_element) {
                ensure!(cell.has_tag_name("f"), "Неизвестное поле");
                let field: usize = cell.attribute("id").context("Нет номера поля")?.parse()?;
                let key = fields.get(field).context("Номер столбца вне диапазона")?;
                // TableToXML omits SQL NULL. A present, empty field is an
                // empty string / blob and must survive another save.
                ensure!(!r.contains(key), "Дважды указано поле {key}");
                ensure!(
                    !cell.children().any(|c| c.is_element()),
                    "Вложенный тег в поле {key}"
                );
                r.set(
                    key,
                    cell.children()
                        .filter(Node::is_text)
                        .filter_map(|n| n.text())
                        .collect::<String>(),
                );
            }
            rows.push(r);
        }
        Ok(Some(Self {
            path: path.to_owned(),
            header: Arc::from(&xml[..data.range().start]),
            header_nodes: doc.descendants().take_while(|node| *node != data).count() as u32,
            source_nodes,
            fields: Arc::new(fields),
            types: Arc::new(types.into_values().collect()),
            rows: Arc::new(rows),
            index: OnceLock::new(),
            dirty: false,
        }))
    }

    pub(crate) fn same_layout(&self, other: &Table) -> bool {
        self.path == other.path && self.fields == other.fields && self.types == other.types
    }

    pub(crate) fn timestamps(&self) -> impl Iterator<Item = &String> {
        self.fields
            .iter()
            .zip(self.types.iter())
            .filter_map(|(name, ty)| (ty == "TIMESTAMP").then_some(name))
    }

    // The complete XML may carry extra attributes or children that do not
    // survive projection onto Row. Use the same bytes as the RSF writer.
    pub(crate) fn snapshot<'a>(&self, db: &'a Database) -> Result<Cow<'a, [u8]>> {
        if !self.dirty
            && let Some(data) = db.file(&self.path)
        {
            return Ok(Cow::Borrowed(data));
        }
        let mut budget = MAX_NODES;
        Ok(Cow::Owned(self.xml(&mut budget)?))
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    fn position(&self, by: By, key: RowKey) -> Option<usize> {
        if self.rows.len() >= 32 {
            let index = self
                .index
                .get_or_init(|| Arc::new(Positions::build(by, &self.rows)));
            if index.by == by {
                return index.first.get(&key).copied();
            }
        }
        self.rows.iter().position(|row| by.key(row) == Some(key))
    }
    fn find(&self, by: By, key: RowKey) -> Option<&Row> {
        self.position(by, key).and_then(|i| self.rows.get(i))
    }
    fn append(&mut self, row: Row) {
        self.dirty = true;
        if let Some(index) = self.index.get_mut() {
            Arc::make_mut(index).record(self.rows.len(), &row);
        }
        Arc::make_mut(&mut self.rows).push(row);
    }
    fn merge_existing(&mut self, fields: &[&str], row: &Row) -> bool {
        let matches = |r: &Row| r.live() && fields.iter().all(|k| r.get(k) == row.get(k));
        let pos = if let Some((by, key)) =
            By::fields(fields).and_then(|by| by.key(row).map(|key| (by, key)))
        {
            // An absent key is a fast append. Historical or noncanonical keys
            // still use the original exact-string and branch matching rules.
            let Some(i) = self.position(by, key) else {
                return false;
            };
            if matches(&self.rows[i]) {
                Some(i)
            } else {
                self.rows.iter().position(matches)
            }
        } else {
            self.rows.iter().position(matches)
        };
        let Some(i) = pos else {
            return false;
        };
        let r = &mut Arc::make_mut(&mut self.rows)[i];
        let index = self.index.get().map(|idx| idx.by);
        let before = index.and_then(|by| by.key(r));
        r.merge(row);
        self.dirty = true;
        if before != index.and_then(|by| by.key(r)) {
            self.index.take();
        }
        true
    }
    fn edit(&mut self) -> &mut Vec<Row> {
        self.index.take();
        self.dirty = true;
        Arc::make_mut(&mut self.rows)
    }

    fn xml(&self, budget: &mut u32) -> Result<Vec<u8>> {
        let mut out = self.header.to_string();
        let mut used = u64::from(self.header_nodes) + 1;
        ensure!(used <= u64::from(*budget), NODE_LIMIT);
        out.push_str("<data>");
        for r in self.rows.iter() {
            used += 1;
            out.push_str("<row>");
            for (id, key) in self.fields.iter().enumerate() {
                if !r.contains(key) {
                    continue;
                }
                let v = r.get(key);
                used += if v.is_empty() { 1 } else { 2 };
                if v.is_empty() {
                    write!(out, "<f id=\"{id}\"/>")?;
                } else {
                    ensure!(
                        v.chars().all(xml_char),
                        "Недопустимый символ в {} / {key}",
                        self.path
                    );
                    write!(out, "<f id=\"{id}\">{}</f>", escape(v))?;
                }
            }
            ensure!(used <= u64::from(*budget), NODE_LIMIT);
            ensure!(
                out.len() as u64 <= MAX_BYTES,
                "Превышен допустимый размер RSF"
            );
            out.push_str("</row>");
        }
        *budget -= used as u32;
        out.push_str("</data></table>");
        Ok(out.into_bytes())
    }
}

fn child<'a, 'b>(node: Node<'a, 'b>, name: &str) -> Result<Node<'a, 'b>> {
    node.children()
        .find(|c| c.has_tag_name(name))
        .with_context(|| format!("Нет узла {name}"))
}

pub(crate) fn xml_char(c: char) -> bool {
    matches!(c, '\t'|'\n'|'\r'|' '..='\u{d7ff}'|'\u{e000}'..='\u{fffd}'|'\u{10000}'..)
}

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
        .replace('\r', "&#13;")
}

type Properties = BTreeMap<String, String>;
pub(crate) fn properties(xml: &str) -> Result<Properties> {
    // Ramus writes java.util.Properties with an external DTD. Never fetch it.
    let start = xml.find("<properties").context("Нет элемента properties")?;
    let doc = Document::parse_with_options(
        &xml[start..],
        ParsingOptions {
            nodes_limit: 65536,
            ..Default::default()
        },
    )?;
    let mut keys = BTreeMap::new();
    for e in doc
        .root_element()
        .children()
        .filter(|n| n.has_tag_name("entry"))
    {
        let k = e.attribute("key").context("Не задан ключ настройки")?;
        keys.insert(k.to_owned(), e.text().unwrap_or_default().to_owned());
    }
    Ok(keys)
}

pub(crate) fn properties_xml(props: &Properties) -> Vec<u8> {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n<!DOCTYPE properties SYSTEM \"http://java.sun.com/dtd/properties.dtd\">\n<properties>\n",
    );
    for (key, value) in props {
        writeln!(
            xml,
            "<entry key=\"{}\">{}</entry>",
            escape(key),
            escape(value)
        )
        .unwrap();
    }
    xml.push_str("</properties>\n");
    xml.into_bytes()
}

pub fn safe_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 4096
        && !path.contains(['\\', ':', '\0'])
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

#[derive(Clone, Debug, Default)]
pub struct Database {
    pub(crate) tables: BTreeMap<String, Table>,
    pub(crate) streams: BTreeMap<String, Arc<[u8]>>,
    pub(crate) sequences: Properties,
    pub(crate) metadata: Properties,
}

impl Database {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() as u64 <= MAX_BYTES, "Архив RSF слишком большой");
        let mut zip = ZipArchive::new(Cursor::new(bytes)).context("Ожидался файл Ramus (.rsf)")?;
        ensure!(zip.len() <= MAX_ENTRIES, "Слишком много файлов в RSF");
        let mut remaining = MAX_BYTES;
        let mut nodes = MAX_NODES;
        let mut db = Self::default();
        for i in 0..zip.len() {
            let mut f = zip.by_index(i)?;
            if f.is_dir() {
                continue;
            }
            let path = f.name().to_owned();
            ensure!(
                safe_path(&path) && !f.is_symlink(),
                "Небезопасный путь в RSF: {path}"
            );
            ensure!(!db.streams.contains_key(&path), "Повторный файл {path}");
            ensure!(f.size() <= remaining, "Слишком большой объём данных RSF");
            let mut buf = Vec::new();
            (&mut f).take(remaining + 1).read_to_end(&mut buf)?;
            ensure!(buf.len() as u64 == f.size(), "Некорректная длина {path}");
            remaining -= buf.len() as u64;
            if path.starts_with("data/") && path.ends_with(".xml") {
                let xml = std::str::from_utf8(&buf)
                    .with_context(|| format!("Ожидался UTF-8 в {path}"))?;
                match path.as_str() {
                    "data/sequences.xml" => db.sequences = properties(xml)?,
                    "data/application_metadata.xml" => db.metadata = properties(xml)?,
                    _ => {
                        if let Some(table) = Table::parse(&path, xml, &mut nodes)
                            .with_context(|| format!("Ошибка в {path}"))?
                        {
                            let name = path.rsplit('/').next().unwrap().trim_end_matches(".xml");
                            let key = name.strip_prefix("attribute_").unwrap_or(name);
                            ensure!(
                                db.tables.insert(key.to_owned(), table).is_none(),
                                "Повторяется таблица {key}"
                            );
                        }
                    }
                }
            }
            db.streams.insert(path, buf.into());
        }
        for (table, col) in [
            ("elements", "ELEMENT_ID"),
            ("qualifiers", "QUALIFIER_ID"),
            ("attributes", "ATTRIBUTE_ID"),
        ] {
            let t = db
                .tables
                .get(table)
                .with_context(|| format!("В файле нет таблицы {table}"))?;
            let mut ids = BTreeSet::new();
            for row in t.rows().iter().filter(|r| r.live()) {
                let id = row.id(col);
                ensure!(
                    (0..i64::MAX).contains(&id) && ids.insert(id),
                    "Некорректный или повторный {col} в {table}: {id}"
                );
            }
        }
        Ok(db)
    }

    // A Java import may leave the cached ELEMENT_NAME column empty or NULL
    // while storing the real name in the qualifier's naming attribute.
    // Hydrate only missing cache entries. Keep the original table bytes
    // until the user actually edits the elements table.
    pub(crate) fn hydrate_names(&mut self) {
        let missing = self
            .rows("elements")
            .iter()
            .filter(|r| r.live() && r.get("ELEMENT_NAME").is_empty())
            .map(|r| (r.element(), r.qualifier()))
            .collect::<BTreeMap<_, _>>();
        if missing.is_empty() {
            return;
        }
        let attrs = self
            .rows("qualifiers")
            .iter()
            .filter(|r| r.live() && r.id("ATTRIBUTE_FOR_NAME") >= 0)
            .map(|r| (r.qualifier(), r.id("ATTRIBUTE_FOR_NAME")))
            .collect::<BTreeMap<_, _>>();
        let names = [("texts", "VALUE"), ("dfds_names", "SHORT_NAME")]
            .into_iter()
            .flat_map(|(table, field)| self.rows(table).iter().map(move |r| (r, field)))
            .filter(|&(r, field)| {
                r.live()
                    && !r.get(field).is_empty()
                    && missing
                        .get(&r.element())
                        .and_then(|q| attrs.get(q))
                        .is_some_and(|&a| a == r.attr())
            })
            .map(|(r, field)| (r.element(), r.get(field).to_owned()))
            .collect::<BTreeMap<_, _>>();
        if !names.is_empty()
            && let Some(table) = self.tables.get_mut("elements")
        {
            for row in Arc::make_mut(&mut table.rows)
                .iter_mut()
                .filter(|r| r.live())
            {
                if let Some(name) = names.get(&row.element()) {
                    row.set("ELEMENT_NAME", name);
                }
            }
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        self.encode_with_node_limit(MAX_NODES)
    }
    // Never produce an RSF that the same build cannot reopen. Account for
    // both the original XML in unchanged streams and newly serialized nodes.
    fn encode_with_node_limit(&self, mut budget: u32) -> Result<Vec<u8>> {
        let mut entries = self.streams.clone();
        let mut known = BTreeSet::from(["data/sequences.xml", "data/application_metadata.xml"]);
        for table in self.tables.values() {
            known.insert(table.path.as_str());
            if table.dirty || !entries.contains_key(&table.path) {
                entries.insert(table.path.clone(), table.xml(&mut budget)?.into());
            } else {
                budget = budget.checked_sub(table.source_nodes).context(NODE_LIMIT)?;
            }
        }
        for (path, data) in &entries {
            if path.starts_with("data/") && path.ends_with(".xml") && !known.contains(path.as_str())
            {
                let doc = Document::parse_with_options(
                    std::str::from_utf8(data)?,
                    ParsingOptions {
                        nodes_limit: budget,
                        ..Default::default()
                    },
                )?;
                budget = budget
                    .checked_sub(doc.descendants().count() as u32)
                    .context(NODE_LIMIT)?;
            }
        }
        for (path, props) in [
            ("data/sequences.xml", &self.sequences),
            ("data/application_metadata.xml", &self.metadata),
        ] {
            if !props.is_empty()
                && !entries.get(path).is_some_and(|b| {
                    properties(std::str::from_utf8(b).unwrap_or("")).is_ok_and(|v| v == *props)
                })
            {
                entries.insert(path.into(), properties_xml(props).into());
            }
        }
        ensure!(
            entries.len() <= MAX_ENTRIES
                && entries.values().map(|v| v.len() as u64).sum::<u64>() <= MAX_BYTES,
            "Превышен допустимый размер RSF"
        );
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (path, data) in entries {
            ensure!(safe_path(&path), "Некорректный путь: {path}");
            zip.start_file(
                path,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
            )?;
            zip.write_all(&data)?;
        }
        let result = zip.finish()?.into_inner();
        ensure!(
            result.len() as u64 <= MAX_BYTES,
            "Архив RSF слишком большой"
        );
        Ok(result)
    }

    pub fn rows(&self, key: &str) -> &[Row] {
        self.tables.get(key).map(Table::rows).unwrap_or_default()
    }

    pub fn table_names(&self) -> impl Iterator<Item = &str> {
        self.tables.keys().map(String::as_str)
    }

    pub fn files(&self) -> impl Iterator<Item = (&str, &[u8])> {
        self.streams
            .iter()
            .filter(|(k, _)| !k.starts_with("data/"))
            .map(|(k, v)| (k.as_str(), v.as_ref()))
    }

    pub fn file(&self, name: &str) -> Option<&[u8]> {
        self.streams
            .get(name.trim_start_matches('/'))
            .map(Arc::as_ref)
    }

    pub fn put_file(&mut self, path: &str, data: Vec<u8>) -> Result<()> {
        let name = path.trim_start_matches('/');
        ensure!(
            safe_path(name) && !name.starts_with("data/"),
            "Недопустимый путь потока"
        );
        ensure!(data.len() as u64 <= MAX_BYTES, "Слишком большое вложение");
        self.streams.insert(name.into(), data.into());
        let id = format!("/{name}");
        self.upsert("streams", &["STREAM_ID"], row! {"STREAM_ID":id});
        Ok(())
    }

    pub fn remove_file(&mut self, path: &str) -> Result<()> {
        let name = path.trim_start_matches('/');
        ensure!(
            safe_path(name) && !name.starts_with("data/"),
            "Недопустимый путь потока"
        );
        self.streams.remove(name);
        self.edit("streams")
            .retain(|r| r.get("STREAM_ID").trim_start_matches('/') != name);
        Ok(())
    }

    // Only called with internal schema constants. Missing tables occur in
    // older archives; initialise their layout from the bundled Java database.
    pub(crate) fn edit(&mut self, key: &str) -> &mut Vec<Row> {
        self.table_mut(key).edit()
    }
    fn table_mut(&mut self, key: &str) -> &mut Table {
        if !self.tables.contains_key(key) {
            let mut t = BASE.tables[key].clone();
            t.rows = Arc::default();
            t.index.take();
            self.tables.insert(key.to_owned(), t);
        }
        self.tables.get_mut(key).unwrap()
    }

    pub(crate) fn push(&mut self, key: &str, mut row: Row) {
        // Newly inserted rows must compare equal before and after the
        // first save. In Ramus streams have a creation branch, while
        // e.g. texts have a value branch. Do not invent extra columns.
        let table = self.table_mut(key);
        for col in ["CREATED_BRANCH_ID", "VALUE_BRANCH_ID", "REMOVED_BRANCH_ID"] {
            if !row.contains(col) && table.fields.iter().any(|field| field == col) {
                row.set(col, if col == "REMOVED_BRANCH_ID" { LIVE } else { 0 });
            }
        }
        table.append(row);
    }

    pub(crate) fn upsert(&mut self, key: &str, fields: &[&str], row: Row) {
        if !self.table_mut(key).merge_existing(fields, &row) {
            self.push(key, row);
        }
    }

    pub(crate) fn next(&self, key: &str, field: &str) -> Id {
        self.rows(key)
            .iter()
            .map(|r| r.id(field))
            .max()
            .unwrap_or(0)
            .max(0)
            .saturating_add(1)
    }

    pub fn next_element(&self) -> Id {
        // Old projects sometimes retain an attachment or report for an
        // element no longer present in the table. Reusing its number would
        // associate someone else's file with the newly created object.
        let stored = self
            .streams
            .keys()
            .map(String::as_str)
            .chain(self.rows("streams").iter().map(|r| r.get("STREAM_ID")))
            .filter_map(|s| {
                s.trim_start_matches('/')
                    .strip_prefix("elements/")?
                    .split_once('/')?
                    .0
                    .parse::<Id>()
                    .ok()
            })
            .max()
            .unwrap_or(0);
        self.next("elements", "ELEMENT_ID")
            .max(stored.saturating_add(1))
    }

    pub fn element(&self, id: Id) -> Option<&Row> {
        self.tables.get("elements")?.find(By::Element, (id, 0))
    }

    pub fn qualifier(&self, id: Id) -> Option<&Row> {
        self.tables.get("qualifiers")?.find(By::Qualifier, (id, 0))
    }

    pub fn attribute(&self, id: Id) -> Option<&Row> {
        self.tables.get("attributes")?.find(By::Attribute, (id, 0))
    }

    pub fn attr(&self, name: &str) -> Id {
        self.rows("attributes")
            .iter()
            .find(|r| r.live() && r.flag("ATTRIBUTE_SYSTEM") && r.get("ATTRIBUTE_NAME") == name)
            .map_or(-1, Row::attr)
    }

    pub fn system(&self, name: &str) -> Id {
        self.rows("qualifiers")
            .iter()
            .find(|r| r.live() && r.flag("QUALIFIER_SYSTEM") && r.get("QUALIFIER_NAME") == name)
            .map_or(-1, Row::qualifier)
    }

    pub fn value(&self, table: &str, element: Id, attribute: Id) -> Option<&Row> {
        self.tables.get(table)?.find(By::Cell, (element, attribute))
    }

    // A one-to-many attribute can have several records per cell. Use the
    // normal lookup index and save additional positions only for repeats.
    pub(crate) fn cell_rows(&self, table: &str, element: Id, attribute: Id) -> Vec<&Row> {
        let Some(table) = self.tables.get(table) else {
            return Vec::new();
        };
        let key = (element, attribute);
        let Some(first) = table.position(By::Cell, key) else {
            return Vec::new();
        };
        if let Some(idx) = table.index.get()
            && idx.by == By::Cell
        {
            return std::iter::once(first)
                .chain(idx.repeated.get(&key).into_iter().flatten().copied())
                .map(|n| &table.rows[n])
                .collect();
        }
        table.rows[first..]
            .iter()
            .filter(|r| By::Cell.key(r) == Some(key))
            .collect()
    }

    pub fn sequence(&mut self, name: &str) -> Result<Id> {
        let id = self
            .sequences
            .get(name)
            .and_then(|v| v.parse::<Id>().ok())
            .unwrap_or(1)
            .max(1);
        let next = id
            .checked_add(1)
            .context("Исчерпан диапазон идентификаторов")?;
        self.sequences.insert(name.to_owned(), next.to_string());
        Ok(id)
    }
}

pub fn read_file(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .with_context(|| format!("Не удалось открыть {}", path.display()))?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        bail!("Файл слишком большой")
    }
    Ok(bytes)
}

/// Application data and local histories may contain private attachments.
pub(crate) fn private_directory_builder() -> std::fs::DirBuilder {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        builder
    }
    #[cfg(not(unix))]
    std::fs::DirBuilder::new()
}

/// Write beside the target so a failed save never truncates the previous copy.
pub fn write_file(path: &Path, bytes: &[u8]) -> Result<()> {
    publish_file(path, bytes, true)
}

/// Atomically create a new output and never replace an existing file, even
/// when two exporters choose the same name concurrently.
pub fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    publish_file(path, bytes, false)
}
/// Stage and sync in the target directory. The caller may publish by
/// persisting, or cancel the operation by simply dropping the returned file.
pub fn stage_file(path: &Path, bytes: &[u8]) -> Result<tempfile::NamedTempFile> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    Ok(tmp)
}
fn publish_file(path: &Path, bytes: &[u8], replace: bool) -> Result<()> {
    let tmp = stage_file(path, bytes)?;
    if replace {
        tmp.persist(path)
            .with_context(|| format!("Не удалось сохранить {}", path.display()))?;
    } else {
        tmp.persist_noclobber(path)
            .with_context(|| format!("Укажите новый путь для файла {}", path.display()))?;
    }
    Ok(())
}

impl Database {
    pub(crate) fn expand_schema(&mut self) -> Result<()> {
        // Old RSF files have the same relational keys but fewer columns.
        // Match columns by name. Never discard unknown extensions on upgrade.
        for (name, template) in &BASE.tables {
            if let Some(old) = self.tables.get_mut(name) {
                if template.fields.iter().all(|f| old.fields.contains(f)) {
                    continue;
                }
                ensure!(
                    old.fields.iter().all(|f| template.fields.contains(f)),
                    "Для таблицы {name} нужен неизвестный модуль Ramus"
                );
                old.fields = template.fields.clone();
                old.types = template.types.clone();
                old.header = template.header.clone();
                old.header_nodes = template.header_nodes;
                let fields = old.fields.clone();
                for row in old.edit() {
                    for key in [
                        "VALUE_BRANCH_ID",
                        "CREATED_BRANCH_ID",
                        "REMOVED_BRANCH_ID",
                        "TUNNEL_SOFT",
                    ] {
                        if fields.iter().any(|k| k == key) && !row.contains(key) {
                            row.set(key, if key == "REMOVED_BRANCH_ID" { LIVE } else { 0 });
                        }
                    }
                }
            } else {
                self.edit(name);
            }
        }
        let mut attrs = BTreeMap::new();
        for r in BASE.rows("attributes") {
            let name = r.get("ATTRIBUTE_NAME");
            let mut id = self.attr(name);
            if id < 0 {
                id = self.next("attributes", "ATTRIBUTE_ID");
                let mut row = r.clone();
                row.set("ATTRIBUTE_ID", id);
                self.push("attributes", row);
            }
            attrs.insert(r.attr(), id);
        }
        let mut groups = BTreeMap::new();
        for r in BASE
            .rows("qualifiers")
            .iter()
            .filter(|r| r.flag("QUALIFIER_SYSTEM"))
        {
            let name = r.get("QUALIFIER_NAME");
            let mut id = self.system(name);
            if id < 0 {
                id = self.next("qualifiers", "QUALIFIER_ID");
                let mut row = r.clone();
                row.set("QUALIFIER_ID", id);
                if let Some(&attr) = attrs.get(&r.id("ATTRIBUTE_FOR_NAME")) {
                    row.set("ATTRIBUTE_FOR_NAME", attr);
                }
                self.push("qualifiers", row);
            }
            groups.insert(r.qualifier(), id);
        }
        for r in BASE.rows("qualifiers_attributes") {
            if let Some(&qid) = groups.get(&r.qualifier()) {
                self.associate(qid, attrs[&r.attr()], r.flag("ATTRIBUTE_SYSTEM"));
            }
        }
        // Keep plugin-specific persistent IDs. Only add definitions missing
        // from the original schema, matching their owning table by name.
        for template in BASE.rows("persistents") {
            let name = template.get("TABLE_NAME");
            let pid = if let Some(row) = self
                .rows("persistents")
                .iter()
                .find(|r| r.get("TABLE_NAME") == name)
            {
                row.id("PERSISTENT_ID")
            } else {
                let id = self.next("persistents", "PERSISTENT_ID");
                let mut p = template.clone();
                p.set("PERSISTENT_ID", id);
                self.push("persistents", p);
                id
            };
            for field in BASE
                .rows("persistent_fields")
                .iter()
                .filter(|r| r.id("PERSISTENT_ID") == template.id("PERSISTENT_ID"))
            {
                if self.rows("persistent_fields").iter().any(|r| {
                    r.id("PERSISTENT_ID") == pid && r.get("FIELD_NAME") == field.get("FIELD_NAME")
                }) {
                    continue;
                }
                let mut new = field.clone();
                new.set("PERSISTENT_ID", pid);
                new.set(
                    "PERSISTENT_FIELD_ID",
                    self.next("persistent_fields", "PERSISTENT_FIELD_ID"),
                );
                self.push("persistent_fields", new);
            }
        }
        Ok(())
    }

    pub(crate) fn associate(&mut self, q: Id, attr: Id, system: bool) {
        if self
            .rows("qualifiers_attributes")
            .iter()
            .any(|r| r.qualifier() == q && r.attr() == attr)
        {
            return;
        }
        let pos = self
            .rows("qualifiers_attributes")
            .iter()
            .filter(|r| r.qualifier() == q && r.flag("ATTRIBUTE_SYSTEM") == system)
            .map(|r| r.id("ATTRIBUTE_POSITION"))
            .max()
            .unwrap_or(-1)
            + 1;
        self.push(
            "qualifiers_attributes",
            row! {"QUALIFIER_ID":q,"ATTRIBUTE_ID":attr,
            "ATTRIBUTE_SYSTEM":if system{"TRUE"}else{"FALSE"},"ATTRIBUTE_POSITION":pos},
        );
    }

    pub(crate) fn attach_function_attrs(&mut self, q: Id) {
        for row in BASE
            .rows("qualifiers_attributes")
            .iter()
            .filter(|r| r.qualifier() == 14)
        {
            let name = BASE
                .rows("attributes")
                .iter()
                .find(|r| r.attr() == row.attr())
                .unwrap()
                .get("ATTRIBUTE_NAME");
            self.associate(q, self.attr(name), true);
        }
    }

    pub(crate) fn put_value(&mut self, table: &str, id: Id, attr: Id, mut row: Row) {
        row.set("ELEMENT_ID", id);
        row.set("ATTRIBUTE_ID", attr);
        self.upsert(table, &["ELEMENT_ID", "ATTRIBUTE_ID"], row);
    }

    pub(crate) fn set_simple(&mut self, table: &str, id: Id, name: &str, value: impl ToString) {
        self.put_value(table, id, self.attr(name), row! {"VALUE":value});
    }

    pub(crate) fn put_element(&mut self, id: Id, q: Id, name: &str, parent: Id, prev: Id) {
        self.upsert(
            "elements",
            &["ELEMENT_ID"],
            row! {"ELEMENT_ID":id,"ELEMENT_NAME":name,"QUALIFIER_ID":q},
        );
        let attr = self.attr("HierarchicalAttribute");
        let icon = self
            .value("hierarchicals", id, attr)
            .map_or(-1, |r| r.id("ICON_ID"));
        self.put_value(
            "hierarchicals",
            id,
            attr,
            row! {"PARENT_ELEMENT_ID":parent,"PREVIOUS_ELEMENT_ID":prev,"ICON_ID":icon},
        );
        let a = self.qualifier(q).map_or(-1, |r| r.id("ATTRIBUTE_FOR_NAME"));
        if a >= 0 {
            self.put_primary_name(id, a, name);
        }
    }

    pub(crate) fn remove_elements(&mut self, ids: &BTreeSet<Id>) {
        if ids.is_empty() {
            return;
        }
        let mut expanded = None;
        for (event, owner) in self.history_owners() {
            if ids.contains(&owner) {
                expanded.get_or_insert_with(|| ids.clone()).insert(event);
            }
        }
        let ids = expanded.as_ref().unwrap_or(ids);
        for (key, t) in &mut self.tables {
            let own = t.fields.iter().any(|f| f == "ELEMENT_ID");
            let refs: &[&str] = match key.as_str() {
                "other_elements" | "any_to_any_elements" => &["OTHER_ELEMENT"],
                "element_lists" => &["ELEMENT1_ID", "ELEMENT2_ID"],
                "formula_dependences" => &["SOURCE_ELEMENT_ID"],
                "function_ouners" => &["OUNER_ID"],
                "chart_links" | "table_charts" => &["OTHER_ELEMENT_ID"],
                _ => &[],
            };
            // Editing an untouched table would copy the whole snapshot and
            // discard the original XML representation, even for plugin data.
            let remove = |r: &Row| {
                (own && ids.contains(&r.element()))
                    || refs.iter().any(|field| ids.contains(&r.id(field)))
            };
            if (own || !refs.is_empty()) && t.rows().iter().any(remove) {
                t.edit().retain(|r| !remove(r));
            }
        }
        let belongs = |name: &str| {
            name.trim_start_matches('/')
                .strip_prefix("elements/")
                .and_then(|s| s.split('/').next()?.parse().ok())
                .is_some_and(|id: Id| ids.contains(&id))
        };
        self.streams.retain(|name, _| !belongs(name));
        if self
            .rows("streams")
            .iter()
            .any(|r| belongs(r.get("STREAM_ID")))
        {
            self.edit("streams")
                .retain(|r| !belongs(r.get("STREAM_ID")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn writer_obeys_the_reader_node_budget_for_changed_and_untouched_tables() {
        let mut db = BASE.clone();
        let initial = db.tables.values().map(|t| t.source_nodes).sum::<u32>();
        let _ = db.encode_with_node_limit(initial).unwrap();
        assert!(db.encode_with_node_limit(initial - 1).is_err());
        for i in 999..1075 {
            db.put_value("texts", i, 1, row! {"VALUE":format!("Имя {i}")});
        }
        let bytes = db.encode().unwrap();
        let saved = Database::decode(&bytes).unwrap();
        let count = saved.tables.values().map(|t| t.source_nodes).sum::<u32>();
        assert!(count > initial);
        assert!(db.encode_with_node_limit(count - 1).is_err());
        assert_eq!(db.encode_with_node_limit(count).unwrap(), bytes);
        assert_eq!(saved.encode_with_node_limit(count).unwrap(), bytes);
    }

    #[test]
    fn new_row_branch_defaults_follow_the_actual_table_schema_before_saving() {
        let mut db = BASE.clone();
        let id = db.next_element();
        db.put_value("texts", id, 42, row! {"VALUE":"Заявка"});
        db.put_file(&format!("elements/{id}/44/Core/file"), vec![1, 23])
            .unwrap();
        let saved = Database::decode(&db.encode().unwrap()).unwrap();
        for key in ["texts", "streams"] {
            let row = db.rows(key).last().unwrap();
            let columns = &db.tables[key].fields;
            assert!(row.fields().all(|(k, _)| columns.iter().any(|c| c == k)));
            assert_eq!(db.rows(key), saved.rows(key), "{key}");
            assert!(row.live());
        }
        assert_eq!(db.rows("texts").last().unwrap().id("VALUE_BRANCH_ID"), 0);
        assert_eq!(
            db.rows("streams").last().unwrap().id("CREATED_BRANCH_ID"),
            0
        );
    }

    #[test]
    fn remove_only_copies_tables_with_affected_rows_and_references() {
        let mut db = BASE.clone();
        let id = db.next_element() + 15;
        db.put_value("texts", id, 42, row! {"VALUE":"Строка"});
        db.put_value("doubles", id + 1, 43, row! {"VALUE":1.5});
        db.push(
            "element_lists",
            row! {"ELEMENT1_ID":id+1,"ELEMENT2_ID":id,"ATTRIBUTE_ID":11},
        );
        db.put_file(&format!("elements/{}/44/Core/file", id + 1), vec![1, 23])
            .unwrap();
        let before = Database::decode(&db.encode().unwrap()).unwrap();
        let mut after = before.clone();
        after.remove_elements(&BTreeSet::from([id]));
        for (key, t) in &after.tables {
            let touched = matches!(key.as_str(), "texts" | "element_lists");
            assert_eq!(t.dirty, touched, "{key}");
            assert_eq!(
                Arc::ptr_eq(&t.rows, &before.tables[key].rows),
                !touched,
                "{key}"
            );
        }
        assert!(after.value("texts", id, 42).is_none());
        assert!(before.value("texts", id, 42).is_some());
        assert!(after.connected(11, id + 1).is_empty());
        assert_eq!(before.connected(11, id + 1), [id]);
    }

    #[test]
    fn duplicate_records_and_history_do_not_change_lookup_order() {
        let mut db = BASE.clone();
        for i in 0..80 {
            db.push(
                "texts",
                row! {"ELEMENT_ID":900,"ATTRIBUTE_ID":i,"VALUE":"Запись"},
            );
        }
        db.push(
            "texts",
            row! {"ELEMENT_ID":900,"ATTRIBUTE_ID":88,"VALUE":"Старая","REMOVED_BRANCH_ID":1},
        );
        db.push(
            "texts",
            row! {"ELEMENT_ID":900,"ATTRIBUTE_ID":88,"VALUE":"Текущая"},
        );
        let value = |db: &Database| db.value("texts", 900, 88).unwrap().get("VALUE").to_owned();
        assert_eq!(value(&db), "Старая");
        db.put_value("texts", 900, 88, row! {"VALUE":"Новая"});
        assert_eq!(value(&db), "Старая");
        let snapshot = db.clone();
        db.edit("texts").retain(Row::live);
        assert_eq!(value(&db), "Новая");
        assert_eq!(value(&snapshot), "Старая");
    }
}
