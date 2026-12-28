//! Build a read-only index once per report. The query language alternates
//! between process, stream and classifier rows. Keep all three identities.
use crate::{Database, End, Id, Notation, Project, Side};
use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Links {
    streams: BTreeMap<(Id, Side), Vec<Id>>,
    functions: BTreeMap<(Id, Side), Vec<Id>>,
    owners: BTreeMap<Id, Vec<Id>>,
    roles: BTreeMap<Id, Vec<Id>>,
    items: BTreeMap<Id, Vec<Id>>,
    projections: BTreeMap<(Id, Id), Vec<Id>>,
}

pub(super) struct Graph<'a> {
    db: &'a Database,
    names: BTreeMap<Id, &'a str>,
    qualifiers: BTreeMap<Id, Id>,
    columns: BTreeMap<(Id, &'a str), Id>,
    qualifiers_by_name: BTreeMap<&'a str, Id>,
    qualifier_names: BTreeMap<Id, &'a str>,
    // Depth-first position and one-based position among siblings.
    order: BTreeMap<Id, (usize, usize)>,
    codes: BTreeMap<Id, String>,
    idef: BTreeMap<Id, String>,
    groups: BTreeSet<Id>,
    children: BTreeMap<Id, Vec<Id>>,
    models: BTreeSet<Id>,
    stream: Id,
    statuses: BTreeMap<(Id, Id), &'a str>,
    links: Links,
}
pub(super) fn owner(s: &str) -> bool {
    matches!(s, "Owners" | "Собственники" | "Власники")
}
pub(super) fn role(s: &str) -> bool {
    matches!(s, "Roles" | "Роли" | "Ролі")
}
pub(super) fn streams(s: &str) -> bool {
    matches!(s, "Streams" | "Потоки")
}
pub(super) fn serial(s: &str) -> bool {
    matches!(s, "НПП" | "SerialNumber")
}
pub(super) fn sides(s: &str) -> Option<(&'static [Side], bool)> {
    use Side::*;
    let all = ["Все", "Всі", "All"].iter().find_map(|p| s.strip_prefix(p));
    let sides: &[Side] = match all.unwrap_or(s) {
        "Входы" | "Входи" | "Inputs" => &[Left],
        "Выходы" | "Виходи" | "Outputs" => &[Right],
        "Управление" | "Управління" | "Controls" => &[Top],
        "Механизмы" | "Механізми" | "Mechanisms" => &[Bottom],
        "ВходыУправление" | "ВходиУправління" | "InputsControls" => {
            &[Left, Top]
        }
        "ВходыМеханизмы" | "ВходиМеханізми" | "InputsMechanisms" => {
            &[Left, Bottom]
        }
        "ВходыУправлениеМеханизмы" | "ВходиУправлінняМеханізми" | "InputsControlsMechanisms" => {
            &[Left, Top, Bottom]
        }
        _ => return None,
    };
    Some((sides, all.is_some()))
}

/// RowSet.resort reads an explicit predecessor chain. If an old project
/// names a missing predecessor (sector 271 in Enterprise activity.rsf),
/// Ramus resumes at the first remaining entry of its row index. Its order
/// matters when two streams share an IDEF0Buffer bucket. Restrict this to
/// flat lists with unambiguous pointers. Leave newly drawn arrows in their
/// original order when the file has no such chain.
fn sector_positions(db: &Database) -> BTreeMap<Id, usize> {
    let tree = db.system("F_SECTORS");
    if tree < 0 {
        return BTreeMap::new();
    }
    let mut levels = db.levels(tree);
    let Some(rows) = levels.remove(&-1) else {
        return BTreeMap::new();
    };
    if !levels.is_empty() {
        return BTreeMap::new();
    }
    sector_chain(rows)
}

// java.util.Hashtable starts at 11 buckets and grows at a load of 0.75.
fn bucket_count(len: usize) -> usize {
    let mut capacity = 11;
    while len > capacity * 3 / 4 {
        capacity = capacity * 2 + 1;
    }
    capacity
}

fn sector_chain(mut rows: Vec<(Id, Id)>) -> BTreeMap<Id, usize> {
    let mut next = BTreeMap::new();
    for &(id, prev) in &rows {
        if next.insert(prev, id).is_some() {
            return BTreeMap::new();
        }
    }
    let capacity = bucket_count(rows.len());
    rows.sort_by_key(|&(id, _)| {
        let key = (id as u64) ^ ((id as u64) >> 32);
        std::cmp::Reverse((key & 0x7fff_ffff) as usize % capacity)
    });
    let mut fallback = rows.into_iter().map(|(id, _)| id);
    let mut positions = BTreeMap::new();
    let mut prev = -1;
    while let Some(id) = next
        .get(&prev)
        .copied()
        .filter(|id| !positions.contains_key(id))
        .or_else(|| fallback.find(|id| !positions.contains_key(id)))
    {
        positions.insert(id, positions.len());
        prev = id;
    }
    positions
}

impl<'a> Graph<'a> {
    pub fn new(p: &Project, db: &'a Database, model: &str) -> Result<Self> {
        let mut g = Self {
            db,
            names: BTreeMap::new(),
            qualifiers: BTreeMap::new(),
            columns: BTreeMap::new(),
            qualifiers_by_name: BTreeMap::new(),
            qualifier_names: BTreeMap::new(),
            order: BTreeMap::new(),
            codes: BTreeMap::new(),
            idef: BTreeMap::new(),
            groups: BTreeSet::new(),
            children: BTreeMap::new(),
            models: p.models.iter().map(|m| m.qualifier).collect(),
            stream: db.system("F_STREAMS"),
            statuses: BTreeMap::new(),
            links: Links::default(),
        };
        let mut wanted = BTreeSet::from([g.stream]);
        for q in db
            .rows("qualifiers")
            .iter()
            .filter(|r| r.live() && !r.flag("QUALIFIER_SYSTEM"))
        {
            let name = q.get("QUALIFIER_NAME");
            let id = q.qualifier();
            wanted.insert(id);
            g.qualifiers_by_name.insert(name, id);
            g.qualifier_names.insert(id, name);
            for a in db.columns(id) {
                g.columns.insert((id, a.get("ATTRIBUTE_NAME")), a.attr());
            }
        }
        // A table's rows belong to a hidden qualifier. They are reachable
        // through their owner's Table field only, never by its system name
        // as a top-level report source. The visible name is the table's name.
        let table_names: BTreeMap<_, _> = db
            .rows("attributes")
            .iter()
            .filter(|a| a.live() && a.get("ATTRIBUTE_TYPE_NAME") == "Table")
            .map(|a| (a.attr(), a.get("ATTRIBUTE_NAME")))
            .collect();
        for row in db
            .rows("qualifiers")
            .iter()
            .filter(|q| q.live() && q.flag("QUALIFIER_SYSTEM"))
        {
            let Some(name) = row
                .get("QUALIFIER_NAME")
                .strip_prefix("TableQualifier_")
                .and_then(|s| s.parse::<Id>().ok())
                .and_then(|a| table_names.get(&a))
            else {
                continue;
            };
            let id = row.qualifier();
            wanted.insert(id);
            g.qualifier_names.insert(id, *name);
            for a in db.columns(id) {
                g.columns.insert((id, a.get("ATTRIBUTE_NAME")), a.attr());
            }
        }
        for r in db
            .rows("elements")
            .iter()
            .filter(|r| r.live() && wanted.contains(&r.qualifier()))
        {
            g.names.insert(r.element(), r.get("ELEMENT_NAME"));
            g.qualifiers.insert(r.element(), r.qualifier());
        }
        for q in wanted {
            let mut numbers = Vec::<usize>::new();
            let mut ancestors = Vec::new();
            for (index, (id, depth)) in db.item_tree(q).into_iter().enumerate() {
                ensure!(depth <= 256, "В классификаторе слишком много уровней");
                ancestors.truncate(depth);
                if let Some(&parent) = ancestors.last() {
                    g.children.entry(parent).or_default().push(id);
                }
                ancestors.push(id);
                numbers.resize(depth + 1, 0);
                numbers[depth] += 1;
                g.order.insert(id, (index, numbers[depth]));
                g.codes.insert(
                    id,
                    numbers
                        .iter()
                        .map(usize::to_string)
                        .collect::<Vec<_>>()
                        .join("."),
                );
            }
        }
        for r in db
            .rows("hierarchicals")
            .iter()
            .filter(|r| g.qualifiers.contains_key(&r.element()))
        {
            let parent = r.id("PARENT_ELEMENT_ID");
            if g.qualifiers.get(&parent) == g.qualifiers.get(&r.element()) {
                g.groups.insert(parent);
            }
        }
        let added = db.attr("F_STREAM_ADDED");
        for r in db
            .rows("any_to_any_elements")
            .iter()
            .filter(|r| r.attr() == added)
        {
            let raw = r.get("ELEMENT_STATUS");
            let status = crate::catalog::stream_status(raw);
            if !status.trim().is_empty() {
                g.statuses
                    .insert((r.element(), r.id("OTHER_ELEMENT")), status);
            }
            g.links
                .items
                .entry(r.element())
                .or_default()
                .push(r.id("OTHER_ELEMENT"));
        }
        for r in db.rows("element_lists") {
            let (a, b) = (r.id("ELEMENT1_ID"), r.id("ELEMENT2_ID"));
            g.links
                .projections
                .entry((a, r.attr()))
                .or_default()
                .push(b);
            g.links
                .projections
                .entry((b, r.attr()))
                .or_default()
                .push(a);
        }
        for r in db.rows("other_elements") {
            let b = r.id("OTHER_ELEMENT");
            if g.qualifiers.contains_key(&b) && g.qualifiers.contains_key(&r.element()) {
                g.links
                    .projections
                    .entry((r.element(), r.attr()))
                    .or_default()
                    .push(b);
            }
        }
        let chosen = p.selected_models(model)?;
        let responsibilities = p.responsibilities().unwrap_or_default();
        let mut nlinks = 0usize;
        let positions = sector_positions(db);
        for m in &p.models {
            let tree = m.tree();
            for n in &tree {
                g.idef.insert(n.id, n.code.clone());
            }
            if !chosen.contains(&m.root) {
                continue;
            }
            let mut children = BTreeMap::<Id, Vec<Id>>::new();
            for n in tree {
                children.entry(n.parent).or_default().push(n.id);
            }
            let mut ordered = Vec::new();
            for d in m.pages.values() {
                for b in &d.blocks {
                    for &owner in responsibilities.get(b) {
                        g.links.owners.entry(b.id).or_default().push(owner);
                        g.links.owners.entry(owner).or_default().push(b.id);
                    }
                    if b.link >= 0 {
                        g.links.roles.entry(b.id).or_default().push(b.link);
                        g.links.roles.entry(b.link).or_default().push(b.id);
                    }
                }
                for arrow in &d.arrows {
                    ordered.push((
                        positions.get(&arrow.id).copied().unwrap_or(usize::MAX),
                        d.notation,
                        arrow,
                    ));
                }
            }
            ordered.sort_by_key(|&(rank, _, _)| rank);
            for (_, notation, arrow) in ordered {
                let stream = arrow.stream;
                if stream < 0 {
                    continue;
                }
                for (i, end) in [arrow.a, arrow.b].into_iter().enumerate() {
                    let End::Block(id, mut side, _) = end else {
                        continue;
                    };
                    if notation == Notation::Dfds {
                        side = if i == 0 { Side::Right } else { Side::Left };
                    }
                    let mut queue = vec![id];
                    while let Some(block) = queue.pop() {
                        let items = g.links.items.get(&stream).map_or(&[][..], Vec::as_slice);
                        nlinks += items.len() + 1;
                        ensure!(nlinks <= 2_000_000, "Слишком много связей в отчёте");
                        g.links
                            .streams
                            .entry((block, side))
                            .or_default()
                            .push(stream);
                        for e in std::iter::once(&stream).chain(items) {
                            g.links.functions.entry((*e, side)).or_default().push(block);
                        }
                        if arrow.tunnel[i] == 1
                            && let Some(sub) = children.get(&block)
                        {
                            queue.extend(sub);
                        }
                    }
                }
            }
        }
        // A stream can refer to an entire catalog. Ramus puts the ID of
        // its shortcut in F_STREAM_ADDED, not the ID of a catalog record.
        // Index only those shortcuts for display. Keep the system tree out
        // of the set of query sources and never enumerate its other rows.
        let tree = db.system("QualifiersQualifier");
        if let Some(group) = db.qualifier(tree) {
            for &id in g.links.items.values().flatten() {
                if let std::collections::btree_map::Entry::Vacant(slot) = g.names.entry(id)
                    && let Some(node) = db.element(id).filter(|r| r.qualifier() == tree)
                    && db.stream_catalog(id).is_some()
                {
                    slot.insert(node.get("ELEMENT_NAME"));
                    g.qualifiers.insert(id, tree);
                    g.qualifier_names.insert(tree, group.get("QUALIFIER_NAME"));
                }
            }
        }
        Ok(g)
    }

    pub fn children(&self, id: Id) -> &[Id] {
        self.children.get(&id).map_or(&[], Vec::as_slice)
    }
    pub(super) fn sibling_number(&self, id: Id) -> usize {
        self.order.get(&id).map_or(0, |p| p.1)
    }
    pub(super) fn code(&self, id: Id) -> &str {
        self.codes.get(&id).map_or("", String::as_str)
    }
    pub fn level(&self, id: Id) -> usize {
        self.codes
            .get(&id)
            .map_or(1, |code| code.split('.').count())
    }
    pub fn is_parent(&self, id: Id) -> bool {
        self.groups.contains(&id)
    }
    pub fn source(&self, name: &str) -> Result<Vec<Id>> {
        let mut ids = if owner(name) || role(name) {
            let groups = self
                .links
                .owners
                .keys()
                .filter_map(|id| self.qualifiers.get(id))
                .filter(|q| !self.models.contains(q))
                .collect::<BTreeSet<_>>();
            self.qualifiers
                .iter()
                .filter(|(_, q)| groups.contains(q))
                .map(|(id, _)| *id)
                .collect()
        } else {
            let q = if streams(name) {
                self.stream
            } else {
                *self
                    .qualifiers_by_name
                    .get(name)
                    .with_context(|| format!("Нет классификатора «{name}»"))?
            };
            self.qualifiers
                .iter()
                .filter(|(_, group)| **group == q)
                .map(|(id, _)| *id)
                .collect::<Vec<_>>()
        };
        self.sort(&mut ids);
        Ok(ids)
    }
    pub fn group(&self, id: Id) -> Id {
        self.qualifiers.get(&id).copied().unwrap_or(-1)
    }
    pub fn qualifier(&self, name: &str) -> Option<Id> {
        self.qualifiers_by_name.get(name).copied()
    }
    fn sort(&self, ids: &mut Vec<Id>) {
        ids.sort_by_key(|e| {
            (
                self.group(*e),
                self.order.get(e).map_or(usize::MAX, |p| p.0),
                *e,
            )
        });
        ids.dedup();
    }
    fn order_side(&self, rows: &mut Vec<Id>, process: bool) {
        if process {
            // The original IDEF0Buffer enumerates streams through a Java
            // Hashtable, from the highest bucket to the lowest. The order
            // matters for automatic report numbering. Classifier rows,
            // in contrast, follow the order of the stored hierarchy.
            let mut seen = BTreeSet::new();
            rows.retain(|e| seen.insert(*e));
            let capacity = bucket_count(rows.len());
            let key = |v: Id| ((v as u64) ^ ((v as u64) >> 32)) as u32;
            rows.reverse();
            rows.sort_by_key(|e| {
                let code = key(*e)
                    .wrapping_mul(31)
                    .wrapping_add(key(self.stream))
                    .wrapping_mul(31);
                std::cmp::Reverse((code & 0x7fff_ffff) as usize % capacity)
            });
        } else {
            self.sort(rows);
        }
    }
    pub fn connected(&self, id: Id, name: &str) -> Result<Vec<Id>> {
        let q = self.group(id);
        let process = self.models.contains(&q);
        let mut rows = Vec::new();
        if let Some((sides, all)) = sides(name) {
            let links = if process {
                &self.links.streams
            } else {
                &self.links.functions
            };
            for side in sides {
                if let Some(items) = links.get(&(id, *side)) {
                    let mut group = Vec::new();
                    group.extend(
                        items
                            .iter()
                            .copied()
                            .filter(|e| process || all || !self.is_parent(*e)),
                    );
                    self.order_side(&mut group, process);
                    rows.extend(group);
                }
            }
            return Ok(rows);
        } else if q == self.stream {
            let group = match name {
                "Классификаторы" | "Класифікатори" | "Catalogs" | "Qualifiers" => {
                    None
                }
                _ => Some(
                    self.qualifier(name)
                        .with_context(|| format!("Нет классификатора «{name}»"))?,
                ),
            };
            if let Some(items) = self.links.items.get(&id) {
                rows.extend(
                    items
                        .iter()
                        .copied()
                        .filter(|e| group.is_none_or(|q| self.group(*e) == q)),
                );
            }
        } else if owner(name) || role(name) {
            let links = if owner(name) {
                &self.links.owners
            } else {
                &self.links.roles
            };
            if let Some(items) = links.get(&id) {
                rows.extend(
                    items
                        .iter()
                        .copied()
                        .filter(|e| process || !self.is_parent(*e)),
                );
            }
        } else if let Some(a) = self.columns.get(&(q, name)) {
            ensure!(
                matches!(self.db.kind(*a), "ElementList" | "OtherElement" | "Table"),
                "Поле «{name}» не задаёт связь"
            );
            if self.db.kind(*a) == "Table" {
                rows = self.db.table_rows(id, *a);
            } else if let Some(items) = self.links.projections.get(&(id, *a)) {
                rows.extend(items);
            }
        } else if let Some(a) = self.db.rows("attributes").iter().find(|r| {
            r.live()
                && r.get("ATTRIBUTE_NAME") == name
                && r.get("ATTRIBUTE_TYPE_NAME") == "ElementList"
        }) {
            if let Some(items) = self.links.projections.get(&(id, a.attr())) {
                rows.extend(items);
            }
        } else {
            bail!(
                "Для «{}» нет связи «{name}»",
                self.names.get(&id).copied().unwrap_or_default()
            );
        }
        self.sort(&mut rows);
        Ok(rows)
    }
    pub fn status(&self, trace: &[Id]) -> &'a str {
        match trace {
            [.., stream, id] => self
                .statuses
                .get(&(*stream, *id))
                .copied()
                .unwrap_or_default(),
            _ => "",
        }
    }

    pub(super) fn item_title(&self, id: Id, status: &str) -> String {
        let label = self.names.get(&id).copied().unwrap_or_default();
        if status.is_empty() {
            label.to_string()
        } else {
            format!("{label} ({status})")
        }
    }
    pub(super) fn attribute(&self, id: Id, name: &str) -> Option<Id> {
        self.columns.get(&(self.group(id), name)).copied()
    }
    pub fn value(&self, id: Id, name: &str, status: &str) -> Result<String> {
        let q = self.group(id);
        // In Ramus the Name keyword on a stream means its attached catalog
        // rows (with their per-link status), even for a hand-labelled arrow.
        if matches!(name, "Название" | "Назва" | "Name") {
            if q == self.stream {
                let mut values = self
                    .links
                    .items
                    .get(&id)
                    .into_iter()
                    .flatten()
                    .map(|&item| self.item_title(item, self.status(&[id, item])))
                    .collect::<Vec<_>>();
                values.sort_by_cached_key(|s| s.to_lowercase());
                return Ok(values.join("; "));
            }
            if !status.is_empty() {
                return Ok(self.item_title(id, status));
            }
        }
        if let Some(a) = self.columns.get(&(q, name)) {
            return Ok(self.db.display_cell(id, *a));
        }
        let label = self.names.get(&id).copied().unwrap_or_default();
        Ok(match name {
            "Название" | "Назва" | "Name" | "Текст" | "Text" => label.to_owned(),
            "НазваниеКлассификатора" | "НазваКласифікатора" | "CatalogName" | "QualifierName" => {
                self.qualifier_names
                    .get(&q)
                    .copied()
                    .unwrap_or("Потоки")
                    .to_owned()
            }
            "Код" | "Code" => self.code(id).to_owned(),
            "КодIDEF0" | "CodeIDEF0" => self.idef.get(&id).cloned().unwrap_or_default(),
            _ => bail!("У элемента «{label}» нет поля «{name}»"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Id, bucket_count, sector_chain};

    fn ordered(rows: Vec<(Id, Id)>) -> Vec<Id> {
        let mut positions = sector_chain(rows).into_iter().collect::<Vec<_>>();
        positions.sort_by_key(|&(_, i)| i);
        positions.into_iter().map(|(id, _)| id).collect()
    }

    #[test]
    fn sector_chain_honours_predecessors_only_when_unambiguous() {
        assert_eq!(ordered(vec![(3, 5), (1, 3), (5, -1)]), [5, 3, 1]);
        assert!(ordered(vec![(3, -1), (1, -1)]).is_empty());
        assert!(ordered(vec![(5, -1), (1, 5), (3, 5)]).is_empty());
        assert!(ordered(vec![]).is_empty());
    }

    #[test]
    fn sector_chain_can_resume_after_a_missing_link_or_cycle() {
        assert_eq!(ordered(vec![(7, 42), (1, 7), (4, -1)]), [4, 7, 1]);
        assert_eq!(ordered(vec![(7, 1), (1, 7), (4, -1)]), [4, 7, 1]);
        assert_eq!(ordered(vec![(7, 7), (1, 1)]), [7, 1]);
        assert_eq!([8, 9, 17, 18].map(bucket_count), [11, 23, 23, 47]);
    }
}
