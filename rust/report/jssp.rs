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
    Qualifier(Id),
    Item(Row),
    Rows(usize),
}
#[derive(Clone)]
struct Rows {
    qualifier: Id,
    items: Vec<usize>,
    position: usize,
}
struct View<'a> {
    db: &'a Database,
    graph: Graph<'a>,
    base: Option<Id>,
    selected: BTreeSet<Id>,
    handles: Vec<Object>,
    collections: Vec<Rows>,
    known: BTreeMap<Row, usize>,
    output: String,
    work: usize,
    reads: usize,
}
fn numeric(n: impl Into<i64>) -> Val {
    Val::Number(n.into() as f64)
}
fn ident(v: &Val) -> Result<Id> {
    let x = v.number()?;
    ensure!(
        (0.0..=9_007_199_254_740_991.).contains(&x) && x.fract() == 0.,
        "Некорректный номер"
    );
    Ok(x as Id)
}
impl View<'_> {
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
    fn get_row(&self, index: usize) -> Result<Row> {
        let Object::Item(row) = self.object(index)? else {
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
    fn collect(&mut self, mut q: Id, rows: &[Row]) -> Result<Val> {
        self.charge(rows.len() + 1)?;
        if let Some(first) = rows.first() {
            q = self.graph.group(first.id);
        }
        let items = rows
            .iter()
            .map(|&row| self.key(row))
            .collect::<Result<Vec<_>>>()?;
        let i = self.collections.len();
        self.collections.push(Rows {
            items,
            qualifier: q,
            position: 0,
        });
        self.save(Object::Rows(i))
    }
    fn follow(&mut self, rows: &[Row], link: &str) -> Result<Vec<Row>> {
        let mut next = Vec::new();
        for row in rows {
            let ids = self.graph.connected(row.id, link)?;
            self.charge(1 + ids.len())?;
            next.extend(ids.into_iter().map(|id| Row { id, from: row.id }));
        }
        Ok(next)
    }
    fn query(&mut self, start: Option<Row>, path: &str, literal: bool) -> Result<Val> {
        let parts = if literal {
            vec![path.to_string()]
        } else {
            query::words(path)?
        };
        let mut it = parts.iter();
        let mut q = -1;
        let mut rows = if let Some(row) = start {
            vec![row]
        } else {
            let source = it.next().context("Нужен источник")?;
            self.charge(self.db.rows("elements").len() + 1)?;
            q = self.graph.qualifier(source).unwrap_or(-1);
            let ids = self.graph.source(source)?;
            self.charge(ids.len())?;
            ids.into_iter()
                .filter(|id| {
                    self.selected.is_empty()
                        || Some(self.graph.group(*id)) != self.base
                        || self.selected.contains(id)
                })
                .map(|id| Row { id, from: -1 })
                .collect::<Vec<_>>()
        };
        for link in it {
            rows = self.follow(&rows, link)?;
            q = -1;
        }
        self.collect(q, &rows)
    }
    fn source(&self, v: &Val) -> Result<String> {
        match v {
            Val::Host(key) => {
                let Object::Qualifier(id) = self.object(*key)? else {
                    bail!("Нужен классификатор")
                };
                Ok(self.qualifier_name(id)?.into())
            }
            Val::Number(_) => Ok(self.qualifier_name(ident(v)?)?.into()),
            _ => v.string(),
        }
    }
    fn attribute(&mut self, row: Row, field: &str) -> Result<Val> {
        self.reads = self
            .reads
            .checked_sub(1)
            .context("Слишком много полей отчёта")?;
        if let Some(a) = self.graph.attribute(row.id, field) {
            let t = self.db.kind(a);
            if matches!(
                t,
                "Long" | "Double" | "Price" | "Currency" | "Boolean" | "Date"
            ) {
                let s = self.db.cell(row.id, a);
                if s.is_empty() {
                    return Ok(Val::Null);
                }
                if t == "Boolean" {
                    return Ok(Val::Bool(s == "1" || s == "true"));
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
            ("getId" | "id" | "getElementId" | "elementId", []) => Ok(numeric(id)),
            ("getName" | "name" | "toString", []) => self.attribute(row, "Name"),
            ("getCode", []) => self.attribute(row, "Code"),
            ("getAttribute" | "get" | "[]", [v]) => self.attribute(row, &v.string()?),
            ("getElementStatus", []) => Val::text(self.graph.status(&[row.from, id])),
            ("isParent", []) => Ok(Val::Bool(self.graph.is_parent(id))),
            ("getElement", []) => Ok(Val::Host(self.key(row)?)),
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
            ("getLevel", []) => {
                let mut level = 0;
                let mut item = id;
                while self.db.parent(item) >= 0 {
                    item = self.db.parent(item);
                    level += 1;
                    ensure!(level <= 256, "Слишком глубокое дерево объектов");
                }
                Ok(numeric(level))
            }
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
            ("get" | "[]" | "getRow", [v]) if !matches!(v, Val::Text(_)) => {
                let k = usize::try_from(ident(v)?)?;
                Ok(r.items.get(k).copied().map_or(Val::Null, Val::Host))
            }
            ("getRowById" | "getRow", [v]) => {
                self.charge(len + 1)?;
                let text = v.string()?;
                for &k in &self.collections[i].items {
                    let row = self.get_row(k)?;
                    if if name == "getRowById" {
                        row.id == ident(v)?
                    } else {
                        self.db.label(row.id) == text
                    } {
                        return Ok(Val::Host(k));
                    }
                }
                Ok(Val::Null)
            }
            ("getConnection", [v]) => {
                self.charge(len + 1)?;
                let parents = self.collections[i]
                    .items
                    .iter()
                    .map(|&k| self.get_row(k))
                    .collect::<Result<Vec<_>>>()?;
                let children = self.follow(&parents, &v.string()?)?;
                self.collect(-1, &children)
            }
            ("iterator", []) => {
                self.charge(len + 1)?;
                let mut it = self.collections[i].clone();
                it.position = 0;
                let next = self.collections.len();
                self.collections.push(it);
                self.save(Object::Rows(next))
            }
            ("hasNext", []) => Ok(Val::Bool(pos < len)),
            ("first", []) => {
                self.collections[i].position = 0;
                Ok(Val::Null)
            }
            ("next", []) => {
                let next = r.items.get(pos).copied();
                self.collections[i].position = pos + 1;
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
                    self.output.len() + s.len() <= PAGE_LIMIT,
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
            Object::Item(row) => self.item(row, name, args),
            Object::Rows(i) => self.rows(i, name, args),
        }
    }
}

impl Database {
    fn jssp_path(&self, id: Id) -> String {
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
        let graph = Graph::new(self, &db, "")?;
        ensure!(
            selection.is_empty()
                || base.is_some() && selection.iter().all(|&id| Some(graph.group(id)) == base),
            "Выберите строки базового классификатора"
        );
        let mut view = View {
            db: &db,
            graph,
            base,
            selected: selection.iter().copied().collect(),
            handles: vec![Object::Data, Object::Output],
            collections: Vec::new(),
            known: BTreeMap::new(),
            output: String::new(),
            work: 2_000_000,
            reads: 120_000,
        };
        script::run_template(source, &mut view)?;
        markup::document(title, &view.output)
    }
}
