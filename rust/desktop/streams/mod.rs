//! The left list can be filtered and reordered independently of the
//! composition. A draft holds stable keys, including unsaved records.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use tamus::catalog::{CatalogEntry, StreamMember, StreamSource};

mod form;
mod join;
pub(super) use join::Join;
mod register;
pub(super) use register::Register;
#[cfg(test)]
mod tests;

#[derive(Clone, PartialEq, Eq)]
struct Line {
    entry: usize,
    status: String,
}

struct Field {
    attr: Id,
    name: String,
    visible: bool,
}
struct Entry {
    source: StreamSource,
    number: Option<Id>,
    catalog: Id,
    depth: usize,
    label: String,
    hint: String,
    values: Vec<(usize, String)>,
    search: String,
}

struct Create {
    q: Id,
    parent: Id,
    name: String,
    focus: bool,
}

#[derive(Clone, Copy)]
enum Target {
    Arrow(Id),
    Role(Id),
}

pub(super) struct Draft {
    page: Id,
    target: Target,
    stream: Id,
    revision: u64,
    location: String,
    local: bool,
    common: Option<String>,
    auto_before: bool,
    auto: bool,
    original: Vec<Line>,
    lines: Vec<Line>,
    catalogs: Vec<CatalogEntry>,
    fields: BTreeMap<Id, Vec<Field>>,
    entries: Vec<Entry>,
    group: Option<Id>,
    query: String,
    visible: Vec<usize>,
    highlighted: Option<usize>,
    reveal: bool,
    focus: bool,
    bottom: bool,
    create: Option<Create>,
    discard: bool,
    error: String,
}

fn fold(value: &str) -> String {
    value.trim().to_lowercase().replace('ё', "е")
}
fn short(s: &str) -> String {
    let v = s.trim();
    let end = v.floor_char_boundary(520.min(v.len()));
    let mut value = v[..end].split_whitespace().collect::<Vec<_>>().join(" ");
    if end < v.len() {
        value.push('…');
    }
    value
}

impl Draft {
    fn new(doc: &Session, sector: Id) -> Result<Self> {
        Self::for_target(doc, Target::Arrow(sector))
    }

    fn for_target(doc: &Session, target: Target) -> Result<Self> {
        let p = doc.project();
        let db = &p.db;
        let page = doc.page().context("Нет листа")?;
        let (stream, local) = match target {
            Target::Arrow(id) => {
                let arrow = page.arrow(id).context("Стрелка не найдена")?;
                ensure!(arrow.stream >= 0, "У стрелки нет потока");
                (arrow.stream, arrow.alternative)
            }
            Target::Role(id) => {
                let role = page
                    .block(id)
                    .filter(|b| b.dfds_role())
                    .context("Выберите роль DFDS")?;
                ensure!(
                    role.link < 0
                        || db
                            .element(role.link)
                            .is_some_and(|r| r.live() && r.qualifier() == db.system("F_STREAMS")),
                    "В свойствах роли проверьте ссылку на поток"
                );
                (role.link, !role.name.trim().is_empty())
            }
        };
        let mut pages = BTreeSet::new();
        let mut parts = 0;
        let mut common = None;
        let mut auto = false;
        let mut roles = 0;
        for page in p
            .models
            .iter()
            .flat_map(|m| m.pages.values())
            .filter(|_| stream >= 0)
        {
            for _ in page
                .blocks
                .iter()
                .filter(|b| b.dfds_role() && b.link == stream)
            {
                roles += 1;
                pages.insert(page.id);
            }
            for a in page.arrows.iter().filter(|a| a.stream == stream) {
                parts += 1;
                pages.insert(page.id);
                if common.is_none() && !a.alternative {
                    common = Some(a.name.clone());
                    auto = a.derived || a.name.trim().is_empty();
                }
            }
        }
        if matches!(target, Target::Role(_)) && common.is_none() {
            let name = db.label(stream);
            auto = name.trim().is_empty();
            common = Some(name.to_owned());
        }
        let catalogs = p.catalog_tree();
        let mut columns = BTreeMap::new();
        let mut entries = Vec::new();
        let mut index = BTreeMap::new();
        for group in &catalogs {
            let q = group.qualifier;
            let name = &group.name;
            let node = group.node;
            if let Some(id) = node {
                index.insert(id, entries.len());
            }
            let title = node
                .map(|id| db.label(id))
                .filter(|n| !n.is_empty())
                .unwrap_or(name);
            entries.push(Entry {
                source: StreamSource::Catalog(q),
                number: node,
                catalog: q,
                depth: 0,
                label: title.into(),
                hint: "Классификатор целиком".into(),
                values: Vec::new(),
                search: fold(&format!("{name} {title}")),
            });
            let attr_name = db.qualifier(q).map_or(-1, |r| r.id("ATTRIBUTE_FOR_NAME"));
            let fields = db
                .columns(q)
                .into_iter()
                .filter(|a| {
                    a.attr() != attr_name
                        && !matches!(db.kind(a.attr()), "HTMLText" | "Table" | "ElementList")
                })
                .enumerate()
                .map(|(i, r)| Field {
                    attr: r.attr(),
                    name: short(r.get("ATTRIBUTE_NAME")),
                    visible: i < 2,
                })
                .collect::<Vec<_>>();
            for (id, depth) in db.item_tree(q) {
                let label = db.label(id);
                let mut hint = short(name);
                let mut key = format!("{name} {label}");
                let parent = db.parent(id);
                if parent >= 0 {
                    let parent = db.label(parent);
                    key.push(' ');
                    key.push_str(parent);
                    hint.push_str("  /  ");
                    hint.push_str(&short(parent));
                }
                let mut values = Vec::new();
                for (i, field) in fields.iter().enumerate() {
                    let value = db.display_cell(id, field.attr);
                    if !value.trim().is_empty() {
                        key.push(' ');
                        key.push_str(&value);
                        values.push((i, short(&value)));
                    }
                }
                index.insert(id, entries.len());
                entries.push(Entry {
                    source: StreamSource::Record(id),
                    number: Some(id),
                    catalog: q,
                    depth: depth + 1,
                    label: label.into(),
                    hint,
                    values,
                    search: fold(&key),
                });
            }
            columns.insert(q, fields);
        }
        let mut lines = vec![];
        let mut attached = BTreeSet::new();
        for (id, status) in db.stream_items(stream) {
            ensure!(
                attached.insert(id),
                "В потоке повторяется запись #{id}. Проверьте проект в исходном редакторе."
            );
            let entry = index.get(&id).copied().unwrap_or_else(|| {
                // Retain foreign links (e.g. data from a plug-in) that are
                // outside the picker's normal catalog hierarchy.
                let label = db.label(id);
                let i = entries.len();
                entries.push(Entry {
                    source: StreamSource::Record(id),
                    number: Some(id),
                    catalog: -1,
                    depth: 0,
                    label: label.into(),
                    hint: "Запись вне классификаторов".into(),
                    values: Vec::new(),
                    search: fold(label),
                });
                i
            });
            lines.push(Line {
                entry,
                status: tamus::catalog::stream_status(&status).into(),
            });
        }
        let mut draft = Self {
            page: doc.page_id(),
            target,
            stream,
            revision: doc.revision(),
            location: if stream < 0 {
                "Новый поток роли".into()
            } else if roles > 0 {
                format!(
                    "Ролей  {roles}    ·    Стрелок  {parts}    ·    Листов  {}",
                    pages.len()
                )
            } else {
                format!("Сегментов  {parts}    ·    Листов  {}", pages.len())
            },
            local,
            common,
            auto_before: auto,
            auto,
            original: lines.clone(),
            lines,
            catalogs,
            fields: columns,
            entries,
            group: None,
            query: String::new(),
            visible: Vec::new(),
            highlighted: None,
            reveal: false,
            focus: true,
            bottom: false,
            create: None,
            discard: false,
            error: String::new(),
        };
        draft.filter();
        Ok(draft)
    }

    fn hint(&self, e: &Entry) -> String {
        let mut parts = Vec::new();
        if let Some(fields) = self.fields.get(&e.catalog) {
            for (i, value) in &e.values {
                let col = &fields[*i];
                if col.visible {
                    parts.push(format!("{} {value}", col.name));
                }
            }
        }
        if self.group.is_some() {
            parts.push(e.hint.clone());
        } else {
            parts.insert(0, e.hint.clone());
        }
        if let Some(id) = e.number {
            parts.insert(0, format!("#{id}"));
        }
        parts.join("   ·   ")
    }
    fn filter(&mut self) {
        let key = fold(&self.query);
        let id = key.strip_prefix('#').and_then(|s| s.parse::<Id>().ok());
        let words = key.split_whitespace().collect::<Vec<_>>();
        self.visible.clear();
        self.visible.extend(
            self.entries
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    !matches!(r.source, StreamSource::New { .. })
                        && self.group.is_none_or(|q| q == r.catalog)
                        && id.map_or_else(
                            || words.iter().all(|w| r.search.contains(w)),
                            |x| r.number == Some(x),
                        )
                })
                .map(|(i, _)| i),
        );
        self.highlighted = (!self.visible.is_empty()).then_some(0);
        self.reveal = true;
    }
    fn toggle(&mut self, entry: usize) {
        if let Some(i) = self.lines.iter().position(|row| row.entry == entry) {
            self.lines.remove(i);
        } else {
            let status = self
                .original
                .iter()
                .find(|row| row.entry == entry)
                .map_or_else(String::new, |row| row.status.clone());
            self.lines.push(Line { entry, status });
            self.bottom = true;
        }
    }
    fn begin_create(&mut self) {
        let target = self.group.or_else(|| {
            self.highlighted
                .map(|i| self.entries[self.visible[i]].catalog)
        });
        let mut choices = self.catalogs.iter().filter(|g| g.children == 0);
        if let Some(g) = choices
            .clone()
            .find(|g| Some(g.qualifier) == target)
            .or_else(|| choices.next())
        {
            let query = self.query.trim();
            let name = if self.visible.is_empty() && !query.starts_with('#') {
                query.to_string()
            } else {
                String::new()
            };
            self.create = Some(Create {
                q: g.qualifier,
                parent: -1,
                name,
                focus: true,
            });
        }
    }
    fn insert_new(&mut self) {
        if self
            .create
            .as_ref()
            .is_none_or(|c| c.name.trim().is_empty())
        {
            return;
        }
        let c = self.create.take().unwrap();
        let name = c.name.trim().to_owned();
        let group = self.catalogs.iter().find(|g| g.qualifier == c.q).unwrap();
        let entry = self.entries.len();
        self.entries.push(Entry {
            source: StreamSource::New {
                catalog: c.q,
                parent: c.parent,
                name: name.clone(),
            },
            number: None,
            catalog: c.q,
            depth: 0,
            label: name,
            hint: format!("Новая запись  ·  {}", short(&group.name)),
            values: Vec::new(),
            search: String::new(),
        });
        self.toggle(entry);
        self.focus = true;
    }
    fn order(&mut self) {
        self.lines
            .sort_by_key(|r| self.entries[r.entry].number.unwrap_or(Id::MAX));
    }
    fn automatic(&self) -> bool {
        self.auto || self.common.as_deref().is_some_and(|s| s.trim().is_empty())
    }
    fn preview(&self) -> String {
        if !self.automatic() {
            return self.common.clone().unwrap_or_default();
        }
        let mut caption = String::new();
        for row in &self.lines {
            if !caption.is_empty() {
                caption.push_str(";\n");
            }
            caption.push_str(&self.entries[row.entry].label);
            if !row.status.trim().is_empty() {
                caption.push_str(" (");
                caption.push_str(&row.status);
                caption.push(')');
            }
        }
        caption
    }
    fn changed(&self) -> bool {
        self.lines != self.original || self.auto != self.auto_before
    }
    pub(super) fn guard(&mut self) -> bool {
        self.discard = self.changed()
            || self
                .create
                .as_ref()
                .is_some_and(|c| !c.name.trim().is_empty());
        self.discard
    }
    fn apply(&self, doc: &mut Session) -> Result<()> {
        ensure!(self.create.is_none(), "Сначала завершите добавление записи");
        if !self.changed() {
            return Ok(());
        }
        ensure!(
            self.revision == doc.revision() && self.page == doc.page_id(),
            "Проект изменился. Откройте состав потока заново."
        );
        let members = self
            .lines
            .iter()
            .map(|line| StreamMember {
                source: self.entries[line.entry].source.clone(),
                status: line.status.clone(),
            })
            .collect::<Vec<_>>();
        doc.edit("Состав потока", |p| match self.target {
            Target::Arrow(sector) => {
                p.apply_stream_members(self.stream, sector, &members, self.automatic())
            }
            Target::Role(role) => p.apply_role_members(self.page, role, &members, self.automatic()),
        })
    }
}

impl Editor {
    pub(super) fn open_stream(&mut self, sector: Id) {
        let draft = Draft::new(&self.doc, sector);
        self.show_composition(draft);
    }

    pub(super) fn open_role_stream(&mut self, id: Id) {
        let draft = Draft::for_target(&self.doc, Target::Role(id));
        self.show_composition(draft);
    }

    fn show_composition(&mut self, draft: Result<Draft>) {
        if let Some(d) = self.result(draft) {
            self.canvas.stop();
            self.dialog = Some(Dialog::Stream(Box::new(d)));
        }
    }
}
