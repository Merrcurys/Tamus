//! Read-only project navigator. Relations refer to the same stable objects
//! as search. Navigating a link cannot execute a report or open a file.
use crate::{
    End, Id, Notation, Project,
    hierarchy::{Interfaces, Port},
    search::{Entry, Index, Target},
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    Owner,
    Document,
    Reference,
    Matrix,
    Flow,
    Continuation,
    Source,
    Hierarchy,
    Placement,
}
impl Relation {
    pub fn structural(self) -> bool {
        matches!(self, Self::Hierarchy | Self::Placement)
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Owner => "Ответственность",
            Self::Document => "Состав потока",
            Self::Reference => "Ссылки",
            Self::Matrix => "Матрицы",
            Self::Flow => "Потоки",
            Self::Continuation => "Продолжения",
            Self::Source => "Источники данных",
            Self::Hierarchy => "Иерархия",
            Self::Placement => "Расположение",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
pub struct Link {
    pub relation: Relation,
    pub role: String,
    pub target: Target,
    pub inbound: bool,
}

#[derive(Default)]
pub struct Navigator {
    pub index: Index,
    entries: BTreeMap<Target, usize>,
    connections: BTreeMap<Target, BTreeSet<Link>>,
    // A junction may have many inputs and outputs. Store each endpoint
    // once instead of materializing their Cartesian product.
    junctions: BTreeMap<(Id, Id), [BTreeSet<Link>; 2]>,
    endpoints: BTreeMap<Target, Vec<(Id, Id, usize)>>,
}
impl Navigator {
    pub fn new(p: &Project) -> Self {
        let index = Index::new(p);
        let entries = index
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| (e.target, i))
            .collect();
        let mut nav = Self {
            index,
            entries,
            ..Self::default()
        };
        let mut items = BTreeMap::new();
        let mut sources = BTreeMap::new();
        for m in &p.models {
            let root = Target::Sheet { page: m.root };
            sources.insert(m.qualifier, root);
            items.insert(m.root, root);
        }
        let mut placements = vec![];
        for e in &nav.index.entries {
            match e.target {
                Target::Item { qualifier, item } => {
                    items.insert(item, e.target);
                    placements.push((Target::Catalog { qualifier }, e.target));
                }
                Target::Block { block, .. } => {
                    items.insert(block, e.target);
                }
                Target::Catalog { qualifier } => {
                    sources.insert(qualifier, e.target);
                }
                _ => (),
            }
        }
        for (catalog, item) in placements {
            nav.pair(
                catalog,
                item,
                Relation::Placement,
                "Элемент",
                "Классификатор",
            );
        }
        nav.diagrams(p, &items);
        nav.data(p, &items, &sources);
        nav.outputs(p, &items, &sources);
        nav
    }
    /// Resolve a title, diagram code or ID. Reject a tied match, e.g.
    /// several sectors labelled with the name of the same stream.
    pub fn resolve(&self, input: &str) -> anyhow::Result<Target> {
        anyhow::ensure!(
            !input.trim().is_empty(),
            "Укажите название, код или номер объекта"
        );
        let hits = self.index.search(input, None);
        let Some(first) = hits.first() else {
            anyhow::bail!("Объект «{input}» не найден")
        };
        let tied = hits
            .iter()
            .take_while(|h| h.score == first.score)
            .map(|h| &self.index.entries[h.index])
            .collect::<Vec<_>>();
        if tied.len() > 1 {
            let choices = tied
                .iter()
                .take(6)
                .map(|e| format!("{} · {}", e.label(), e.context))
                .collect::<Vec<_>>();
            anyhow::bail!(
                "Есть несколько совпадений для «{input}». Уточните название, код листа или #номер.\n{}",
                choices.join("\n")
            );
        }
        Ok(tied[0].target)
    }
    pub fn entry(&self, object: Target) -> Option<&Entry> {
        self.entries.get(&object).map(|&i| &self.index.entries[i])
    }
    pub fn links(&self, object: Target) -> impl Iterator<Item = &Link> {
        let adjacent = self
            .endpoints
            .get(&object)
            .into_iter()
            .flatten()
            .flat_map(|&(page, joint, end)| &self.junctions[&(page, joint)][1 - end])
            .filter(move |link| link.target != object);
        self.connections
            .get(&object)
            .into_iter()
            .flatten()
            .chain(adjacent)
    }
    fn pair(&mut self, from: Target, to: Target, relation: Relation, forward: &str, reverse: &str) {
        if from == to || !self.entries.contains_key(&from) || !self.entries.contains_key(&to) {
            return;
        }
        for (key, target, inbound, role) in [(from, to, false, forward), (to, from, true, reverse)]
        {
            self.connections.entry(key).or_default().insert(Link {
                relation,
                role: role.to_owned(),
                target,
                inbound,
            });
        }
    }
    /// Minimum number of links, in either direction. A folder, catalog or
    /// drawing is not a shortcut between all of its contents by default.
    pub fn path(&self, from: Target, to: Target, structure: bool) -> Option<Vec<&Link>> {
        if self.entry(from).is_none() || self.entry(to).is_none() {
            return None;
        }
        if from == to {
            return Some(vec![]);
        }
        let mut previous = BTreeMap::<Target, (Target, &Link)>::new();
        let mut queue = VecDeque::from([from]);
        while let Some(node) = queue.pop_front() {
            for link in self.links(node) {
                let key = link.target;
                if key == from
                    || (!structure && link.relation.structural())
                    || previous.contains_key(&key)
                {
                    continue;
                }
                previous.insert(key, (node, link));
                if key == to {
                    let mut path = vec![];
                    let mut current = key;
                    while current != from {
                        let (parent, step) = previous[&current];
                        path.push(step);
                        current = parent;
                    }
                    path.reverse();
                    return Some(path);
                }
                queue.push_back(key);
            }
        }
        None
    }
    fn diagrams(&mut self, p: &Project, items: &BTreeMap<Id, Target>) {
        use Relation::*;
        use Target::*;
        let db = &p.db;
        let mut documents = BTreeMap::<Id, Vec<_>>::new();
        let attr = db.attr("F_STREAM_ADDED");
        for r in db
            .rows("any_to_any_elements")
            .iter()
            .filter(|r| r.live() && r.attr() == attr && r.element() >= 0)
        {
            let id = r.id("OTHER_ELEMENT");
            if let Some(document) = items
                .get(&id)
                .copied()
                .or_else(|| db.stream_catalog(id).map(|qualifier| Catalog { qualifier }))
            {
                let status = crate::catalog::stream_status(r.get("ELEMENT_STATUS")).trim();
                documents
                    .entry(r.element())
                    .or_default()
                    .push((document, status));
            }
        }
        let owners = p.responsibilities().unwrap_or_default();
        for m in &p.models {
            let ports = Interfaces::new(m);
            for d in m.pages.values() {
                let page = d.id;
                let sheet = Sheet { page };
                for b in &d.blocks {
                    let block = Block { page, block: b.id };
                    self.pair(sheet, block, Placement, "Блок на листе", "На листе");
                    self.pair(
                        block,
                        Sheet { page: b.id },
                        Hierarchy,
                        "Декомпозиция",
                        "Родительский процесс",
                    );
                    for id in owners.get(b) {
                        if let Some(&owner) = items.get(id) {
                            let name = if b.owner >= 0 {
                                "Ответственный"
                            } else if owners.from_roles(b.id) {
                                "Ответственный по роли DFDS"
                            } else {
                                "Ответственный по механизму"
                            };
                            self.pair(block, owner, Owner, name, "Отвечает за блок");
                        }
                    }
                    if b.dfds_role() {
                        if b.owner >= 0 {
                            self.pair(
                                block,
                                Block {
                                    page,
                                    block: b.owner,
                                },
                                Owner,
                                "Связанный процесс",
                                "Роль процесса",
                            );
                        }
                        for (id, _) in p.db.stream_items(b.link) {
                            if let Some(&entry) = items.get(&id) {
                                self.pair(block, entry, Owner, "Состав роли", "Участник роли");
                            }
                        }
                    } else if let Some(&linked) = items.get(&b.link) {
                        self.pair(
                            block,
                            linked,
                            Reference,
                            "Связанный элемент",
                            "Указан в блоке",
                        );
                    }
                }
                for note in 0..d.notes.len() {
                    self.pair(sheet, Note { page, note }, Placement, "Надпись", "На листе");
                }
                for a in &d.arrows {
                    let arrow = Arrow { page, arrow: a.id };
                    self.pair(sheet, arrow, Placement, "Стрелка на листе", "На листе");
                    for (end, anchor) in a.ends().into_iter().enumerate() {
                        if let End::Joint(id, _) = anchor
                            && id >= 0
                        {
                            self.endpoints
                                .entry(arrow)
                                .or_default()
                                .push((page, id, end));
                            self.junctions.entry((page, id)).or_default()[end].insert(Link {
                                relation: Continuation,
                                role: if end == 0 {
                                    "Из узла"
                                } else {
                                    "В узел"
                                }
                                .into(),
                                target: arrow,
                                inbound: end == 1,
                            });
                        }
                        if let End::Block(id, side, _) = anchor {
                            let block = Block { page, block: id };
                            let (role, back) = if d.notation == Notation::Idef0 {
                                match side {
                                    crate::Side::Top => ("Управляет", "Управление"),
                                    crate::Side::Bottom => ("Обеспечивает", "Механизм"),
                                    _ => ("Получатель", "Вход"),
                                }
                            } else {
                                ("Получатель", "Входящий поток")
                            };
                            if end == 0 {
                                self.pair(block, arrow, Flow, "Выход", "Источник");
                            } else {
                                self.pair(arrow, block, Flow, role, back);
                            }
                        }
                    }
                    if let Some(peer) = ports.state(Port::new(page, a.id, 1)).paired() {
                        self.pair(
                            arrow,
                            Arrow {
                                page: peer.page,
                                arrow: peer.arrow,
                            },
                            Continuation,
                            "Продолжение",
                            "Начало на другом листе",
                        );
                    }
                    for &(item, status) in documents.get(&a.stream).into_iter().flatten() {
                        if status.is_empty() {
                            self.pair(arrow, item, Document, "Содержит", "Входит в поток");
                        } else {
                            self.pair(
                                arrow,
                                item,
                                Document,
                                &format!("Содержит · {status}"),
                                &format!("В потоке · {status}"),
                            );
                        }
                    }
                }
            }
        }
    }
    fn data(&mut self, p: &Project, items: &BTreeMap<Id, Target>, sources: &BTreeMap<Id, Target>) {
        let db = &p.db;
        let hierarchy = db.attr("HierarchicalAttribute");
        for r in db
            .rows("hierarchicals")
            .iter()
            .filter(|r| r.attr() == hierarchy)
        {
            if let (Some(&a), Some(&b)) = (
                items.get(&r.id("PARENT_ELEMENT_ID")),
                items.get(&r.element()),
            ) && matches!(b, Target::Item { .. })
            {
                self.pair(a, b, Relation::Hierarchy, "Дочерний элемент", "Родитель");
            }
        }
        let attributes = db
            .rows("attributes")
            .iter()
            .filter(|r| r.live() && !r.flag("ATTRIBUTE_SYSTEM"))
            .map(|r| {
                (
                    r.attr(),
                    (r.get("ATTRIBUTE_TYPE_NAME"), r.get("ATTRIBUTE_NAME")),
                )
            })
            .collect::<BTreeMap<_, _>>();
        for r in db.rows("other_elements") {
            if let (Some(&a), Some(&b), Some(&("OtherElement", label))) = (
                items.get(&r.element()),
                items.get(&r.id("OTHER_ELEMENT")),
                attributes.get(&r.attr()),
            ) {
                self.pair(
                    a,
                    b,
                    Relation::Reference,
                    label,
                    &format!("Ссылается · {label}"),
                );
            }
        }
        for r in db.rows("element_list_properties") {
            let attribute = r.attr();
            let matrix = Target::Matrix { attribute };
            for (name, side) in [("QUALIFIER1", "Строки"), ("QUALIFIER2", "Столбцы")] {
                if let Some(&group) = sources.get(&r.id(name)) {
                    self.pair(matrix, group, Relation::Source, side, "Матричная проекция");
                }
            }
        }
        for r in db.rows("element_lists") {
            let attribute = r.attr();
            let (Some(&a), Some(&b), Some(&("ElementList", name))) = (
                items.get(&r.id("ELEMENT1_ID")),
                items.get(&r.id("ELEMENT2_ID")),
                attributes.get(&attribute),
            ) else {
                continue;
            };
            let matrix = Target::Matrix { attribute };
            let role = r.get("CONNECTION_TYPE");
            let label = if role.is_empty() {
                name.into()
            } else {
                format!("{name} · {role}")
            };
            self.pair(a, b, Relation::Matrix, &label, &label);
            for (obj, side) in [(a, "Строка"), (b, "Столбец")] {
                self.pair(matrix, obj, Relation::Placement, side, "В матрице");
            }
        }
    }
    fn outputs(
        &mut self,
        p: &Project,
        items: &BTreeMap<Id, Target>,
        sources: &BTreeMap<Id, Target>,
    ) {
        let db = &p.db;
        let mut names = BTreeMap::<&str, Vec<Target>>::new();
        for &source in sources.values() {
            if let Some(e) = self.entry(source) {
                names.entry(&e.title).or_default().push(source);
            }
        }
        let exact = names
            .into_iter()
            .filter_map(|(name, ids)| (ids.len() == 1).then(|| (name.to_owned(), ids[0])))
            .collect::<BTreeMap<_, _>>();
        for report in db.reports() {
            let row = Target::Report { report: report.id };
            self.pair(
                Target::Report {
                    report: report.parent,
                },
                row,
                Relation::Hierarchy,
                "Подотчёт",
                "Родительский отчёт",
            );
            if let Ok(t) = db.report_template(report.id) {
                let groups = t
                    .referenced_names()
                    .into_iter()
                    .filter_map(|s| exact.get(&s).copied())
                    .chain(t.qualifier().and_then(|q| sources.get(&q).copied()));
                for source in groups {
                    self.pair(
                        row,
                        source,
                        Relation::Source,
                        "Данные отчёта",
                        "Используется в отчёте",
                    );
                }
            }
        }
        for entry in db.charts() {
            let row = Target::Chart {
                chart: entry.id,
                set: entry.set,
            };
            if entry.set {
                if let Ok(charts) = db.placements(entry.id) {
                    for c in charts {
                        self.pair(
                            row,
                            Target::Chart {
                                chart: c.chart,
                                set: false,
                            },
                            Relation::Source,
                            "График",
                            "Входит в набор",
                        );
                    }
                }
            } else if let Ok(chart) = db.chart(entry.id) {
                for data in chart.sources {
                    if let Some(&source) = sources.get(&data.qualifier) {
                        self.pair(row, source, Relation::Source, "Источник данных", "График");
                    }
                    if let Ok(rows) = data.items(db) {
                        for item in rows {
                            if let Some(&e) = items.get(&item) {
                                self.pair(
                                    row,
                                    e,
                                    Relation::Source,
                                    "Данные для графика",
                                    "Значение на графике",
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}
