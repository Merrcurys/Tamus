//! JSSP bridge. Handles refer exclusively to the report's read-only graph.
//! The output is lowered to the same lines and cells as an XML report.
//! No HTML, CSS, URLs or JavaScript from a module reach an external viewer.
use super::{BASE, Document, NAME, TYPE, graph::Graph, markup, query};
use crate::{
    Database, Id, Project,
    script::{self, DataValue as Val, Host},
    storage::escape,
};
use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeMap, BTreeSet};
mod console;
mod docbook;
mod include;
mod table;

const DATA: usize = 0;
const OUT: usize = 1;
const MAX_HANDLES: usize = 130_000;
const PAGE_LIMIT: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Ord, PartialOrd, Eq, PartialEq)]
struct Row {
    id: Id,
    from: Id,
}
#[derive(Clone, Copy)]
enum Object {
    Data,
    Output,
    Report(Id),
    Qualifier(Id),
    Item(Row),
    Element(Row),
    Rows(usize),
    Table(usize),
}
#[derive(Clone)]
struct Rows {
    qualifier: Id,
    items: Vec<usize>,
    position: usize,
    handle: Val,
    // Preserve each path's position, not just the preceding element ID.
    // The same element can be reached through several distinct branches.
    parent: Option<usize>,
    origins: Vec<usize>,
    depth: usize,
    default_attr: Option<std::sync::Arc<str>>,
}
struct View<'a> {
    db: &'a Database,
    project: &'a Project,
    model: String,
    model_changes: usize,
    graph: Graph<'a>,
    base: Option<Id>,
    selected: BTreeSet<Id>,
    handles: Vec<Object>,
    collections: Vec<Rows>,
    tables: Vec<table::Table>,
    known: BTreeMap<Row, usize>,
    elements: BTreeMap<Row, usize>,
    output: String,
    reports: &'a BTreeMap<Id, usize>,
    requested: Option<Id>,
    inserts: Vec<(usize, Id)>,
    inserted_bytes: usize,
    work: usize,
    reads: usize,
}
fn numeric(n: impl Into<i64>) -> Val {
    Val::Number(n.into() as f64)
}
fn ident(v: &Val) -> Result<Id> {
    if let Val::ElementId(id) = v {
        ensure!(*id >= 0, "Некорректный номер");
        return Ok(*id);
    }
    let x = v.number()?;
    ensure!(
        (0.0..=9_007_199_254_740_991.).contains(&x) && x.fract() == 0.,
        "Некорректный номер"
    );
    Ok(x as Id)
}
impl<'a> View<'a> {
    fn for_source(
        project: &'a Project,
        db: &'a Database,
        base: Option<Id>,
        filter: &[Id],
        reports: &'a BTreeMap<Id, usize>,
        limits: (usize, usize),
    ) -> Result<Self> {
        let graph = Graph::new(project, db, "")?;
        ensure!(
            filter.is_empty()
                || base.is_some() && filter.iter().all(|&id| Some(graph.group(id)) == base),
            "Выберите строки базового классификатора"
        );
        Ok(Self {
            db,
            project,
            model: String::new(),
            model_changes: 0,
            graph,
            base,
            selected: filter.iter().copied().collect(),
            handles: vec![Object::Data, Object::Output],
            collections: Vec::new(),
            tables: Vec::new(),
            known: BTreeMap::new(),
            elements: BTreeMap::new(),
            output: String::new(),
            reports,
            requested: None,
            inserts: Vec::new(),
            inserted_bytes: 0,
            work: limits.0,
            reads: limits.1,
        })
    }
    fn charge(&mut self, cost: usize) -> Result<()> {
        self.work = self
            .work
            .checked_sub(cost)
            .context("Слишком много строк или переходов по связям")?;
        Ok(())
    }
    fn save(&mut self, item: Object) -> Result<Val> {
        ensure!(
            self.handles.len() < MAX_HANDLES,
            "Превышено число объектов отчёта"
        );
        let index = self.handles.len();
        self.handles.push(item);
        Ok(Val::Host(index))
    }
    fn object(&self, id: usize) -> Result<Object> {
        self.handles.get(id).copied().context("Объект не найден")
    }
    fn key(&mut self, item: Row) -> Result<usize> {
        if let Some(key) = self.known.get(&item) {
            return Ok(*key);
        }
        let Val::Host(k) = self.save(Object::Item(item))? else {
            unreachable!()
        };
        self.known.insert(item, k);
        Ok(k)
    }
    fn element(&mut self, row: Row) -> Result<Val> {
        if let Some(&key) = self.elements.get(&row) {
            return Ok(Val::Host(key));
        }
        let Val::Host(k) = self.save(Object::Element(row))? else {
            unreachable!()
        };
        self.elements.insert(row, k);
        Ok(Val::Host(k))
    }
    fn get_row(&self, index: usize) -> Result<Row> {
        let (Object::Item(row) | Object::Element(row)) = self.object(index)? else {
            bail!("Ожидается строка")
        };
        Ok(row)
    }
    fn qualifier_name(&self, q: Id) -> Result<&str> {
        self.db
            .qualifier(q)
            .map(|row| row.get("QUALIFIER_NAME"))
            .context("Классификатор не найден")
    }
    fn store_rows(&mut self, mut rows: Rows) -> Result<usize> {
        let i = self.collections.len();
        rows.handle = self.save(Object::Rows(i))?;
        self.collections.push(rows);
        Ok(i)
    }
    fn collect(
        &mut self,
        q: Id,
        rows: &[Row],
        parent: Option<usize>,
        origins: Vec<usize>,
    ) -> Result<usize> {
        self.charge(rows.len() + 1)?;
        let qualifier = rows.first().map_or(q, |first| self.graph.group(first.id));
        let depth = parent.map_or(1, |i| self.collections[i].depth + 1);
        ensure!(depth <= 64, "В таблице запроса больше 64 столбцов");
        ensure!(
            parent.is_none() || rows.len() == origins.len(),
            "Нарушена связь между строками"
        );
        let items = rows
            .iter()
            .map(|&r| self.key(r))
            .collect::<Result<Vec<_>>>()?;
        self.store_rows(Rows {
            items,
            qualifier,
            handle: Val::Null,
            position: 0,
            parent,
            origins,
            depth,
            default_attr: None,
        })
    }
    fn follow(&mut self, i: usize, link: &str) -> Result<usize> {
        let mut children = Vec::new();
        let mut origins = Vec::new();
        for j in 0..self.collections[i].items.len() {
            let from = self.get_row(self.collections[i].items[j])?.id;
            let ids = self.graph.connected(from, link)?;
            self.charge(1 + ids.len())?;
            origins.resize(children.len() + ids.len(), j);
            children.extend(ids.into_iter().map(|id| Row { id, from }));
        }
        self.collect(-1, &children, Some(i), origins)
    }
    fn query(&mut self, start: Option<Row>, path: &str, literal: bool) -> Result<Val> {
        let parts = if literal {
            vec![path.to_owned()]
        } else {
            query::words(path)?
        };
        let (source, links) = parts.split_first().context("Нужен источник")?;
        let (q, from, ids) = if let Some(row) = start {
            // A query on a single row starts with its first connection.
            // A query on the whole data set starts with the qualifier.
            (-1, row.id, self.graph.connected(row.id, source)?)
        } else {
            self.charge(self.db.rows("elements").len() + 1)?;
            (
                self.graph.qualifier(source).unwrap_or(-1),
                -1,
                self.graph.source(source)?,
            )
        };
        self.charge(ids.len())?;
        let rows = ids
            .into_iter()
            .filter(|id| {
                start.is_some()
                    || self.selected.is_empty()
                    || Some(self.graph.group(*id)) != self.base
                    || self.selected.contains(id)
            })
            .map(|id| Row { id, from })
            .collect::<Vec<_>>();
        let mut i = self.collect(q, &rows, None, Vec::new())?;
        for link in links {
            i = self.follow(i, link)?;
        }
        Ok(self.collections[i].handle.clone())
    }
    fn source(&self, v: &Val) -> Result<String> {
        match v {
            Val::Host(key) => {
                let Object::Qualifier(id) = self.object(*key)? else {
                    bail!("Нужен классификатор")
                };
                Ok(self.qualifier_name(id)?.into())
            }
            Val::Number(_) | Val::ElementId(_) => Ok(self.qualifier_name(ident(v)?)?.into()),
            _ => v.string(),
        }
    }
    // Row.toString/getName use the stream's own label. The virtual field
    // "Название" may instead expand the list of documents on the stream.
    fn name(&self, row: Row) -> Result<Val> {
        let status = self.graph.status(&[row.from, row.id]);
        let title = self.graph.item_title(row.id, status);
        if title.is_empty() {
            return Val::text(self.graph.value(row.id, "Name", status)?);
        }
        Val::text(title)
    }
    fn attribute(&mut self, row: Row, field: &str) -> Result<Val> {
        self.reads = self
            .reads
            .checked_sub(1)
            .context("Слишком много полей отчёта")?;
        if let Some(a) = self.graph.attribute(row.id, field) {
            let t = self.db.kind(a);
            if t == "Boolean" {
                // cell() returns localized captions, not the underlying flag.
                // Keep an absent attribute distinct from an explicit false.
                return Ok(self
                    .db
                    .value("booleans", row.id, a)
                    .map_or(Val::Null, |r| Val::Bool(r.flag("VALUE"))));
            }
            if matches!(t, "Long" | "Double" | "Price" | "Currency" | "Date") {
                let s = self.db.cell(row.id, a);
                if s.is_empty() {
                    return Ok(Val::Null);
                }
                if t == "Date" {
                    return Ok(Val::from_value(&crate::formula::Value::date(&s)?));
                }
                if let Ok(n) = s.parse::<f64>()
                    && n.is_finite()
                {
                    return Ok(Val::Number(n));
                }
            }
        }
        let status = self.graph.status(&[row.from, row.id]);
        Val::text(self.graph.value(row.id, field, status)?)
    }
    fn data(&mut self, name: &str, args: &[Val]) -> Result<Val> {
        match (name, args) {
            ("getReport", [v]) => {
                self.charge(self.db.rows("elements").len() + 1)?;
                let id = self.db.report_id(&v.string()?)?;
                if !self.reports.contains_key(&id) {
                    self.requested = Some(id);
                    bail!("Нужно сформировать вложенный отчёт");
                }
                self.save(Object::Report(id))
            }
            ("setModelName", [v]) => {
                let model = v.string()?;
                if model != self.model {
                    self.model_changes += 1;
                    ensure!(
                        self.model_changes <= 16,
                        "Слишком много смен модели в одном отчёте"
                    );
                    self.charge(self.db.rows("elements").len() + 1)?;
                    self.graph = Graph::new(self.project, self.db, &model)?;
                    self.model = model;
                }
                Ok(Val::Null)
            }
            ("getRows" | "getRowSet", [q]) => self.query(None, &self.source(q)?, true),
            ("getRowsByQuery" | "getBaseRowsByQuery", [v]) => self.query(None, &v.string()?, false),
            ("getRowsByQuery", [Val::Host(k), v]) => {
                self.query(Some(self.get_row(*k)?), &v.string()?, false)
            }
            ("getAttribute", [Val::Host(k), v]) => self.attribute(self.get_row(*k)?, &v.string()?),
            ("getBaseRows", []) => {
                let q = self
                    .base
                    .context("Для отчёта не выбран базовый классификатор")?;
                let name = self.qualifier_name(q)?.to_string();
                self.query(None, &name, true)
            }
            ("getQualifier", [q]) => {
                let id = self
                    .graph
                    .qualifier(&self.source(q)?)
                    .context("Классификатор не найден")?;
                self.save(Object::Qualifier(id))
            }
            ("findRow", [v]) => {
                let id = ident(v)?;
                if self.graph.group(id) < 0 {
                    Ok(Val::Null)
                } else {
                    Ok(Val::Host(self.key(Row { id, from: -1 })?))
                }
            }
            _ => bail!("Не поддерживается вызов data.{name}"),
        }
    }
    fn item(&mut self, row: Row, name: &str, args: &[Val]) -> Result<Val> {
        let id = row.id;
        let q = self.graph.group(id);
        match (name, args) {
            ("getId" | "id", []) => Ok(numeric(self.graph.sibling_number(id) as Id)),
            ("getElementId" | "elementId", []) => Ok(Val::ElementId(id)),
            ("getName" | "name" | "toString", []) => self.name(row),
            ("getCode" | "getNativeCode", []) => Val::text(self.graph.code(id)),
            ("getAttribute" | "get" | "[]", [v]) => self.attribute(row, &v.string()?),
            ("getElementStatus", []) => Val::text(self.graph.status(&[row.from, id])),
            ("isParent", []) => Ok(Val::Bool(self.graph.is_parent(id))),
            ("isLeaf", []) => Ok(Val::Bool(self.graph.children(id).is_empty())),
            ("getChildCount", []) => Ok(numeric(self.graph.children(id).len() as i64)),
            ("getChildAt", [v]) => {
                let index = usize::try_from(ident(v)?)?;
                if let Some(&id) = self.graph.children(id).get(index) {
                    Ok(Val::Host(self.key(Row { id, from: -1 })?))
                } else {
                    Ok(Val::Null)
                }
            }
            ("getAttributeNames", []) => {
                self.charge(self.db.rows("qualifiers_attributes").len() + 1)?;
                let attrs = self.db.columns(q);
                ensure!(attrs.len() <= 8192, "Слишком много атрибутов");
                let mut values = Vec::with_capacity(attrs.len());
                for a in attrs {
                    let name = a.get("ATTRIBUTE_NAME");
                    self.charge(name.len() / 16 + 1)?;
                    values.push(Val::text(name)?);
                }
                Ok(Val::List(values.into()))
            }
            ("getElement" | "element", []) => self.element(row),
            ("getQualifier", []) => self.save(Object::Qualifier(q)),
            ("getQualifierId", []) => Ok(numeric(q)),
            ("getQualifierName" | "qualifierName", []) => Val::text(self.qualifier_name(q)?),
            ("getConnection", [v]) => self.query(Some(row), &v.string()?, true),
            ("getRowsByQuery", [v]) => self.query(Some(row), &v.string()?, false),
            ("getParent", []) => {
                let parent = self.db.parent(id);
                if parent < 0 {
                    Ok(Val::Null)
                } else {
                    Ok(Val::Host(self.key(Row {
                        id: parent,
                        from: -1,
                    })?))
                }
            }
            ("getLevel", []) => Ok(numeric(self.graph.level(id) as i64)),
            _ => bail!("Не поддерживается свойство строки {name}"),
        }
    }
    fn rows(&mut self, i: usize, name: &str, args: &[Val]) -> Result<Val> {
        let r = &self.collections[i];
        let q = r.qualifier;
        let len = r.items.len();
        let pos = r.position;
        let current = pos.checked_sub(1).and_then(|j| r.items.get(j)).copied();
        match (name, args) {
            ("size" | "getRowCount" | "getSize" | "length", []) => Ok(numeric(len as i64)),
            ("isEmpty", []) => Ok(Val::Bool(len == 0)),
            ("getQualifierName" | "qualifierName", []) => Val::text(self.qualifier_name(q)?),
            ("getQualifier", []) => self.save(Object::Qualifier(q)),
            ("get" | "[]" | "getRow", [v])
                if !matches!(v, Val::Text(_))
                    && (name != "getRow" || !matches!(v, Val::ElementId(_))) =>
            {
                let k = usize::try_from(ident(v)?)?;
                Ok(r.items.get(k).copied().map_or(Val::Null, Val::Host))
            }
            ("getRowById" | "getRow", [v]) => {
                self.charge(len + 1)?;
                let id = (name == "getRowById" || matches!(v, Val::ElementId(_)))
                    .then(|| ident(v))
                    .transpose()?;
                let text = v.string()?;
                for &k in &self.collections[i].items {
                    let row = self.get_row(k)?;
                    if id.map_or_else(|| self.db.label(row.id) == text, |id| id == row.id) {
                        return Ok(Val::Host(k));
                    }
                }
                Ok(Val::Null)
            }
            ("getConnection", [v]) => {
                let j = self.follow(i, &v.string()?)?;
                Ok(self.collections[j].handle.clone())
            }
            ("toTable" | "asTable", []) => self.make_table(i),
            ("getUniqueRows" | "sort", []) => self.copy_rows(i, name == "sort"),
            ("getParent", []) => Ok(r
                .parent
                .map_or(Val::Null, |j| self.collections[j].handle.clone())),
            ("toString", []) => self.join_rows(i),
            ("getDefaultAttribute", []) => Ok(r.default_attr.clone().map_or(Val::Null, Val::Text)),
            ("setDefaultAttribute", [Val::Text(field)]) => {
                self.collections[i].default_attr = Some(field.clone());
                Ok(Val::Null)
            }
            ("getCurrentAttribute", []) => {
                let field = r.default_attr.clone().context("Не указан атрибут")?;
                self.attribute(self.get_row(current.context("Не выбрана строка")?)?, &field)
            }
            ("indexOf", [v]) => self.index_of(i, v),
            ("iterator", []) => {
                self.charge(len + 1)?;
                let mut it = self.collections[i].clone();
                it.position = 0;
                // Iterating an independent copy must not consume the source.
                let next = self.store_rows(it)?;
                Ok(self.collections[next].handle.clone())
            }
            ("hasNext", []) => Ok(Val::Bool(pos < len)),
            ("first", []) => {
                self.seek(i, 0)?;
                Ok(Val::Null)
            }
            ("next", []) => {
                let next = r.items.get(pos).copied();
                self.seek(i, pos + 1)?;
                Ok(next.map_or(Val::Null, Val::Host))
            }
            ("getCurrent", []) => Ok(current.map_or(Val::Null, Val::Host)),
            ("getNumber", []) => Ok(numeric(pos as i64)),
            ("getAttribute", [v]) => self.attribute(
                self.get_row(current.context("Не выбрана строка")?)?,
                &v.string()?,
            ),
            _ => bail!("Не поддерживается свойство набора {name}"),
        }
    }
}
impl Host for View<'_> {
    fn global(&mut self, name: &str) -> Result<Val> {
        match name {
            "data" => Ok(Val::Host(DATA)),
            "doc" | "document" | "out" => Ok(Val::Host(OUT)),
            _ => bail!("Нет объекта {name}"),
        }
    }
    fn member(&mut self, key: usize, name: &str, args: &[Val]) -> Result<Val> {
        self.charge(1)?;
        match self.object(key)? {
            Object::Data => self.data(name, args),
            Object::Output => {
                ensure!(
                    matches!(name, "print" | "println" | "write" | "printText") && args.len() <= 1,
                    "Недопустимый вызов doc.{name}"
                );
                if let Some(Val::Host(k)) = args.first()
                    && let Object::Report(id) = self.object(*k)?
                {
                    self.inserted_bytes += self.reports[&id];
                    ensure!(
                        self.output.len() + self.inserted_bytes <= PAGE_LIMIT
                            && self.inserts.len() < 4096,
                        "Слишком много вложенных отчётов"
                    );
                    self.inserts.push((self.output.len(), id));
                    return Ok(Val::Null);
                }
                let mut s = match args.first() {
                    Some(Val::Host(k)) => self.member(*k, "toString", &[])?.string()?,
                    Some(v) => v.string()?,
                    None => String::new(),
                };
                if name == "printText" {
                    s = escape(&s);
                }
                if name == "println" {
                    s.push('\n');
                }
                ensure!(
                    self.output.len() + s.len() + self.inserted_bytes <= PAGE_LIMIT,
                    "Вывод шаблона превышает 8 МиБ"
                );
                self.output.push_str(&s);
                Ok(Val::Null)
            }
            Object::Qualifier(q) => match (name, args) {
                ("name" | "getName" | "toString", []) => Val::text(self.qualifier_name(q)?),
                ("id" | "getId" | "getQualifierId", []) => Ok(numeric(q)),
                _ => bail!("Недоступное свойство классификатора {name}"),
            },
            Object::Report(_) => bail!("Выведите вложенный отчёт целиком"),
            // Row.getId() is its one-based position among siblings. The
            // object returned by Row.getElement() has a persistent long ID.
            Object::Element(row) if args.is_empty() && matches!(name, "getId" | "id") => {
                Ok(Val::ElementId(row.id))
            }
            Object::Item(row) | Object::Element(row) => self.item(row, name, args),
            Object::Rows(i) => self.rows(i, name, args),
            Object::Table(i) => self.table(i, name, args),
        }
    }
}

impl Database {
    pub(crate) fn jssp_path(&self, id: Id) -> String {
        format!("elements/{id}/{}/report.jssp", self.attr(NAME))
    }
    pub fn jssp(&self, id: Id) -> Result<&str> {
        self.check_report(id)?;
        ensure!(
            matches!(self.report_type(id), "JSSP" | "DOC_BOOK"),
            "Ожидается отчёт JSSP или DocBook"
        );
        let bytes = self
            .file(&self.jssp_path(id))
            .context("В отчёте нет файла report.jssp")?;
        std::str::from_utf8(bytes).context("Нужна кодировка UTF-8")
    }
    pub fn report_base(&self, id: Id) -> Option<Id> {
        self.value("longs", id, self.attr(BASE))
            .map(|r| r.id("VALUE"))
            .filter(|id| *id >= 0)
    }
}
impl Project {
    /// An editable report for the active diagram. The numeric fallback
    /// keeps the original Ramus engine working when no base rows are set.
    pub fn process_passport(&self, qualifier: Id) -> Result<String> {
        ensure!(
            self.models.iter().any(|m| m.qualifier == qualifier),
            "Для паспорта процессов выберите модель"
        );
        Ok(include_str!("passport.jssp").replace("MODEL_ID", &qualifier.to_string()))
    }

    pub fn add_jssp(
        &mut self,
        parent: Id,
        name: &str,
        source: &str,
        base: Option<Id>,
        docbook: bool,
    ) -> Result<Id> {
        let mut next = self.clone();
        next.db.expand_schema()?;
        let id = next.new_report_id(parent, name)?;
        ensure!(
            next.db.attr(TYPE) >= 0,
            "В шаблоне нет атрибута типа отчёта"
        );
        next.db
            .set_simple("texts", id, TYPE, if docbook { "DOC_BOOK" } else { "JSSP" });
        next.set_jssp(id, source, base)?;
        *self = next;
        Ok(id)
    }
    pub fn set_jssp(&mut self, id: Id, source: &str, base: Option<Id>) -> Result<()> {
        self.db.check_report(id)?;
        ensure!(
            matches!(self.db.report_type(id), "JSSP" | "DOC_BOOK"),
            "Тип отчёта не соответствует шаблону"
        );
        ensure!(!source.trim().is_empty(), "Укажите шаблон отчёта");
        script::validate_template(source)?;
        let mut db = self.db.clone();
        let a = db.attr(BASE);
        if let Some(q) = base {
            ensure!(
                a >= 0
                    && self
                        .report_sources()
                        .into_iter()
                        .any(|r| r.qualifier() == q),
                "Нет источника отчёта"
            );
            db.set_simple("longs", id, BASE, q);
        } else if a >= 0 {
            db.edit("longs")
                .retain(|r| r.element() != id || r.attr() != a);
        }
        db.put_file(&db.jssp_path(id), source.as_bytes().to_vec())?;
        self.db = db;
        Ok(())
    }
    pub fn preview_jssp(
        &self,
        title: &str,
        source: &str,
        base: Option<Id>,
        selection: &[Id],
    ) -> Result<Document> {
        let db = self.to_database()?;
        include::render(self, &db, title, source, base, selection)
    }
}
