use super::{
    Block, Column, Document, Line, Properties, Section, Table, Template,
    graph::{Graph, serial},
};
use crate::{Database, Id, Project};
use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeMap, BTreeSet};

pub fn escape_name(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if matches!(c, '.' | '[' | ']' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

pub(super) fn words(input: &str) -> Result<Vec<String>> {
    let trimmed = input.trim();
    let path = trimmed
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .unwrap_or(trimmed);
    let mut parts = vec![];
    let mut word = String::new();
    let mut chars = path.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => word.push(chars.next().context("Оборвано экранирование")?),
            '.' => {
                parts.push(word.trim().to_owned());
                ensure!(parts.len() <= 32, "Слишком длинная цепочка связей");
                word.clear();
            }
            _ => word.push(c),
        }
    }
    parts.push(word.trim().into());
    ensure!(
        parts.iter().all(|s| !s.is_empty()),
        "В запросе «{input}» есть пустое имя"
    );
    Ok(parts)
}

#[derive(Clone, Debug)]
enum Part {
    Text(String),
    Field(Vec<String>, String),
}
fn parts(input: &str) -> Result<Vec<Part>> {
    let mut result = Vec::new();
    let mut word = String::new();
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => word.push(chars.next().unwrap_or('\\')),
            '[' => {
                if !word.is_empty() {
                    result.push(Part::Text(std::mem::take(&mut word)));
                }
                let mut field = String::new();
                loop {
                    let c = chars
                        .next()
                        .context("Не закрыта квадратная скобка в отчёте")?;
                    if c == ']' {
                        break;
                    }
                    field.push(c);
                    if c == '\\' {
                        field.push(chars.next().context("Оборвано экранирование")?)
                    }
                }
                let mut path = words(&field)?;
                ensure!(
                    path.len() > 1,
                    "Укажите классификатор и поле в ссылке [{field}]"
                );
                let name = path.pop().unwrap();
                result.push(Part::Field(path, name));
            }
            _ => word.push(c),
        }
    }
    if !word.is_empty() {
        result.push(Part::Text(word));
    }
    Ok(result)
}

#[derive(Default, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Cell {
    value: String,
    serials: Vec<usize>,
    ids: Vec<Id>,
}
impl Cell {
    fn number(mut self, n: usize) -> String {
        for offset in self.serials.into_iter().rev() {
            self.value.insert_str(offset, &n.to_string());
        }
        self.value
    }
}

struct ContextRow<'a> {
    path: &'a [String],
    ids: &'a [Id],
}

/// Each traversal is bounded across the *whole* document. An acyclic model
/// can still have exponentially many paths through a many-to-many matrix.
struct Run<'a> {
    graph: Graph<'a>,
    sources: BTreeMap<String, Vec<Id>>,
    work: usize,
    bytes: usize,
}

impl Run<'_> {
    fn charge(&mut self, work: usize, bytes: usize) -> Result<()> {
        self.work = self.work.saturating_add(work);
        self.bytes = self.bytes.saturating_add(bytes);
        ensure!(
            self.work <= 2_000_000 && self.bytes <= 32 * 1024 * 1024,
            "Слишком большой отчёт. Сократите запрос или выберите меньше элементов"
        );
        Ok(())
    }
    fn paths(&mut self, words: &[String], row: &ContextRow<'_>) -> Result<Vec<Vec<Id>>> {
        let prefix = row
            .path
            .iter()
            .zip(words)
            .take_while(|(a, b)| a == b)
            .count();
        let mut current = if prefix > 0 {
            vec![row.ids[..prefix].to_vec()]
        } else {
            ensure!(
                row.path.is_empty(),
                "Разные базовые классификаторы «{}» и «{}»",
                row.path[0],
                words[0]
            );
            let base = &words[0];
            if !self.sources.contains_key(base) {
                self.sources.insert(base.clone(), self.graph.source(base)?);
            }
            self.charge(self.sources[base].len(), 0)?;
            self.sources[base].iter().map(|&id| vec![id]).collect()
        };
        for link in &words[prefix.max(1)..] {
            let mut next = Vec::<Vec<Id>>::new();
            for path in current {
                let ids = self.graph.connected(*path.last().unwrap(), link)?;
                self.charge(1 + ids.len() * (path.len() + 1), 0)?;
                for id in ids {
                    let mut new = path.clone();
                    new.push(id);
                    next.push(new);
                }
            }
            current = next;
        }
        Ok(current)
    }
    fn fill(&mut self, parts: &[Part], row: &ContextRow<'_>) -> Result<Cell> {
        let mut result = Cell::default();
        for part in parts {
            match part {
                Part::Text(text) => {
                    self.charge(1, text.len())?;
                    result.value.push_str(text);
                }
                Part::Field(path, key) if serial(key) => {
                    ensure!(
                        !row.path.is_empty() && path.first() == row.path.first(),
                        "Нумерация доступна только в таблице с тем же источником"
                    );
                    result.serials.push(result.value.len());
                }
                Part::Field(path, key) => {
                    let mut seen = BTreeSet::new();
                    for trace in self.paths(path, row)? {
                        let id = *trace.last().unwrap();
                        let status = self.graph.status(&trace);
                        if !seen.insert((id, status)) {
                            continue;
                        }
                        let value = self.graph.value(id, key, status)?;
                        self.charge(1, value.len() + 2)?;
                        if seen.len() > 1 {
                            result.value.push_str("; ");
                        }
                        result.value.push_str(&value);
                        result.ids.push(id);
                    }
                }
            }
        }
        Ok(result)
    }

    fn table(
        &mut self,
        props: &Properties,
        columns: &[Column],
        base: &ContextRow<'_>,
    ) -> Result<Option<Table>> {
        let query = words(props.get("Quary"))?;
        let paths = self.paths(&query, base)?;
        if paths.is_empty() {
            return Ok(None);
        }
        let mut headers = vec![];
        let mut fields = vec![];
        let mut order = vec![];
        for (i, col) in columns.iter().enumerate() {
            headers.push(self.fill(&parts(col.title.get("Text"))?, base)?.value);
            fields.push(parts(col.body.get("Text"))?);
            let priority = col.title.get("ColumnOrderNumber");
            if !priority.is_empty() {
                order.push((
                    priority
                        .parse::<usize>()
                        .context("Проверьте номер сортировки")?,
                    i,
                ));
            }
        }
        order.sort_unstable();
        let mut seen = BTreeSet::new();
        let mut rows = vec![];
        for ids in paths {
            self.charge(1 + columns.len(), 0)?;
            let row = ContextRow {
                path: &query,
                ids: &ids,
            };
            let cells = fields
                .iter()
                .map(|parts| self.fill(parts, &row))
                .collect::<Result<Vec<_>>>()?;
            // Ramus gives each serial marker a distinct identity. Two
            // consumers of the same stream may share an owner and still
            // require two rows, even when their displayed values coincide.
            let numbered = cells.iter().any(|c| !c.serials.is_empty());
            if numbered || seen.insert(cells.clone()) {
                rows.push(cells);
            }
        }
        if !order.is_empty() {
            rows.sort_by(|a, b| {
                order
                    .iter()
                    .map(|&(_, i)| {
                        let (s, t) = (&a[i].value, &b[i].value);
                        let numeric = |s: &str| {
                            s.replace(',', ".")
                                .parse::<f64>()
                                .ok()
                                .filter(|v| v.is_finite())
                        };
                        match (numeric(s), numeric(t)) {
                            (Some(x), Some(y)) => x.total_cmp(&y),
                            (Some(_), None) => std::cmp::Ordering::Less,
                            (None, Some(_)) => std::cmp::Ordering::Greater,
                            _ => s.to_lowercase().cmp(&t.to_lowercase()),
                        }
                    })
                    .find(|cmp| !cmp.is_eq())
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        let rows = rows
            .into_iter()
            .enumerate()
            .map(|(i, row)| row.into_iter().map(|c| c.number(i + 1)).collect())
            .collect();
        Ok(Some(Table {
            props: props.clone(),
            columns: columns.to_vec(),
            headers,
            rows,
            header_rows: 1,
            merged: Vec::new(),
        }))
    }

    fn sections(&mut self, t: &Template, base: &ContextRow<'_>, doc: &mut Document) -> Result<()> {
        let mut pending = Vec::new();
        for (i, section) in t.sections.iter().enumerate() {
            self.charge(1, section.props().weight())?;
            if let Some(&id) = base.ids.first() {
                let children = self.graph.is_parent(id);
                match section.props().get("printFor") {
                    "haveChilds" if !children => {
                        pending.clear();
                        continue;
                    }
                    "haveNoChilds" if children => {
                        pending.clear();
                        continue;
                    }
                    _ => {}
                }
            }
            match section {
                Section::Label(props) => {
                    let content = parts(props.get("Text"))?;
                    let text = self.fill(&content, base)?.value;
                    if text.trim().is_empty() {
                        continue;
                    }
                    let line = Block::Line(Line {
                        props: props.clone(),
                        text,
                    });
                    if props.yes("ConnectWithNextTable") {
                        pending.push(line);
                    } else {
                        doc.blocks.push(line);
                    }
                }
                Section::Table { props, columns } => {
                    self.charge(
                        columns.len(),
                        columns
                            .iter()
                            .map(|c| c.title.weight() + c.body.weight())
                            .sum(),
                    )?;
                    if let Some(table) = self
                        .table(props, columns, base)
                        .with_context(|| format!("Таблица {} · {}", i + 1, props.get("Quary")))?
                    {
                        doc.blocks.append(&mut pending);
                        doc.blocks.push(Block::Table(table));
                    }
                    pending.clear();
                }
            }
            ensure!(
                doc.blocks.len() <= 50_000,
                "Превышено допустимое число разделов отчёта"
            );
        }
        Ok(())
    }
}

fn first_source(t: &Template) -> Result<Option<String>> {
    for s in &t.sections {
        match s {
            Section::Label(p) => {
                for piece in parts(p.get("Text"))? {
                    if let Part::Field(path, _) = piece {
                        return Ok(Some(path[0].clone()));
                    }
                }
            }
            Section::Table { props, .. } => return Ok(Some(words(props.get("Quary"))?[0].clone())),
        }
    }
    Ok(None)
}
pub(super) fn generate(
    p: &Project,
    db: &Database,
    title: &str,
    t: &Template,
    selection: &[Id],
) -> Result<Document> {
    let graph = Graph::new(p, db, t.props.get("ReportFunction"))?;
    let mut run = Run {
        graph,
        sources: BTreeMap::new(),
        work: 0,
        bytes: 0,
    };
    let mut doc = Document {
        title: title.to_owned(),
        blocks: vec![],
    };
    let name = first_source(t)?;
    if !t.props.yes("SameBaseQualifier")
        && let Some(base) = name
    {
        let ids = run.graph.source(&base)?;
        let filter = selection.iter().copied().collect::<BTreeSet<_>>();
        let mut any = false;
        for id in ids
            .into_iter()
            .filter(|id| filter.is_empty() || filter.contains(id))
        {
            run.sections(
                t,
                &ContextRow {
                    path: std::slice::from_ref(&base),
                    ids: &[id],
                },
                &mut doc,
            )?;
            any = true;
        }
        if !filter.is_empty() && !any {
            bail!("Выбранные элементы не относятся к «{base}»")
        }
    } else {
        run.sections(
            t,
            &ContextRow {
                path: &[],
                ids: &[],
            },
            &mut doc,
        )?;
    }
    Ok(doc)
}

/// Rename a qualifier at the start of a query or a bracketed field, without
/// replacing visible text, escaped literals or similarly named qualifiers.
pub(crate) fn rename_qualifier(t: &mut Template, old: &str, new: &str) -> bool {
    let old_name = escape_name(old);
    let new_name = escape_name(new);
    let reference = format!("[{old_name}.");
    let mut changed = false;
    let mut update = |p: &mut Properties| {
        let q = p.get("Quary");
        if let Some(suffix) = q.strip_prefix(&old_name)
            && (suffix.is_empty() || suffix.starts_with('.'))
        {
            p.set("Quary", format!("{new_name}{suffix}"));
            changed = true;
        }
        for key in ["Text", "Quary"] {
            let text = p.get(key);
            if !text.contains(&reference) {
                continue;
            }
            let mut out = String::new();
            let mut escaped = false;
            let mut rest = text;
            while let Some(c) = rest.chars().next() {
                if !escaped && let Some(suffix) = rest.strip_prefix(&reference) {
                    out.push('[');
                    out.push_str(&new_name);
                    out.push('.');
                    rest = suffix;
                    continue;
                }
                escaped = c == '\\' && !escaped;
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
            if out != text {
                p.set(key, out);
                changed = true;
            }
        }
    };
    for s in &mut t.sections {
        update(s.props_mut());
        if let Section::Table { columns, .. } = s {
            for c in columns {
                update(&mut c.title);
                update(&mut c.body);
            }
        }
    }
    changed
}

/// Identify static references with the report parser itself. Literal text,
/// escaped brackets and similarly named classifiers are not references.
impl Template {
    pub fn referenced_names(&self) -> BTreeSet<String> {
        let mut result = BTreeSet::new();
        let model = self.props.get("ReportFunction");
        if !model.is_empty() {
            result.insert(model.to_string());
        }
        let mut collect = |p: &Properties| {
            if let Ok(path) = words(p.get("Quary"))
                && let Some(s) = path.first()
            {
                result.insert(s.clone());
            }
            if let Ok(values) = parts(p.get("Text")) {
                for part in values {
                    if let Part::Field(path, _) = part
                        && let Some(s) = path.first()
                    {
                        result.insert(s.clone());
                    }
                }
            }
        };
        for s in &self.sections {
            collect(s.props());
            if let Section::Table { columns, .. } = s {
                for column in columns {
                    collect(&column.title);
                    collect(&column.body);
                }
            }
        }
        result
    }
}
