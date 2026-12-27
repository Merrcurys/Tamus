use super::*;
use crate::formula::{Reference, Target};

#[derive(Default)]
pub(super) struct Plan {
    pub groups: BTreeSet<Id>,
    pub rows: BTreeSet<Id>,
    pub streams: BTreeSet<Id>,
    pub catalog_nodes: BTreeMap<Id, Id>,
    pub nested: BTreeMap<Id, (Id, Id)>,
    pub blocks: BTreeSet<Id>,
    pub omit_tables: bool,
}

impl Plan {
    /// Follow explicit model relations and foreign keys, including cycles,
    /// without pulling in unrelated catalogs, report forms or user settings.
    pub fn new(db: &Database, m: &Model, options: Options) -> Result<Self> {
        Self::collect(db, Some(m), options, Vec::new(), Vec::new(), false)
    }
    pub(super) fn catalogs(
        db: &Database,
        groups: Vec<Id>,
        rows: Vec<Id>,
        omit_tables: bool,
    ) -> Result<Self> {
        Self::collect(db, None, Options::default(), groups, rows, omit_tables)
    }
    fn collect(
        db: &Database,
        model: Option<&Model>,
        options: Options,
        mut groups: Vec<Id>,
        mut queue: Vec<Id>,
        omit_tables: bool,
    ) -> Result<Self> {
        let mut plan = Plan {
            omit_tables,
            ..Default::default()
        };
        let model_group = model.map(|m| m.qualifier);
        let base = db.attr("F_BASE_FUNCTION_QUALIFIER_ID");
        let models = db
            .rows("longs")
            .iter()
            .filter(|r| base >= 0 && r.attr() == base)
            .map(|r| r.id("VALUE"))
            .collect::<BTreeSet<_>>();
        groups.extend(model_group);
        let mut edges = BTreeMap::<Id, Vec<Id>>::new();
        let mut q_edges = BTreeMap::<Id, Vec<Id>>::new();
        let mut table_groups = BTreeMap::new();
        for r in db
            .rows("attributes")
            .iter()
            .filter(|r| r.get("ATTRIBUTE_TYPE_NAME") == "Table" && r.live())
        {
            let q = db.table_group(r.attr());
            if q >= 0 {
                table_groups.insert(q, r.attr());
            }
        }
        let by_id = db
            .rows("elements")
            .iter()
            .filter(|r| r.live())
            .map(|r| (r.element(), r.qualifier()))
            .collect::<BTreeMap<_, _>>();
        if options.all_catalogs {
            for q in db.rows("qualifiers").iter().filter(|r| {
                !r.flag("QUALIFIER_SYSTEM") && r.live() && !models.contains(&r.qualifier())
            }) {
                groups.push(q.qualifier());
                queue.extend(db.items(q.qualifier()).into_iter().map(Row::element));
            }
        }
        for d in model.into_iter().flat_map(|m| m.pages.values()) {
            for b in &d.blocks {
                plan.blocks.insert(b.id);
                queue.extend([b.id, b.owner, b.link]);
            }
            for a in &d.arrows {
                if a.stream >= 0 {
                    plan.streams.insert(a.stream);
                    queue.push(a.stream);
                }
            }
        }
        let user = db
            .rows("attributes")
            .iter()
            .filter(|r| r.live() && !r.flag("ATTRIBUTE_SYSTEM"))
            .map(Row::attr)
            .collect::<BTreeSet<_>>();
        for r in db
            .rows("other_elements")
            .iter()
            .filter(|r| user.contains(&r.attr()))
        {
            edges
                .entry(r.element())
                .or_default()
                .push(r.id("OTHER_ELEMENT"));
        }
        for r in db
            .rows("element_lists")
            .iter()
            .filter(|r| user.contains(&r.attr()))
        {
            let (a, b) = (r.id("ELEMENT1_ID"), r.id("ELEMENT2_ID"));
            edges.entry(a).or_default().push(b);
            edges.entry(b).or_default().push(a);
        }
        let added = db.attr("F_STREAM_ADDED");
        for r in db
            .rows("any_to_any_elements")
            .iter()
            .filter(|r| r.live() && r.attr() == added)
        {
            edges
                .entry(r.element())
                .or_default()
                .push(r.id("OTHER_ELEMENT"));
        }
        let table = db.attr("TableElementIdAttribute");
        for r in db
            .rows("longs")
            .iter()
            .filter(|r| !omit_tables && r.attr() == table)
        {
            if let Some(&attr) = by_id.get(&r.element()).and_then(|q| table_groups.get(q)) {
                let parent = r.id("VALUE");
                plan.nested.insert(r.element(), (parent, attr));
                edges.entry(parent).or_default().push(r.element());
                edges.entry(r.element()).or_default().push(parent);
            }
        }
        let library = crate::script::Library::load(db);
        for (target, source, _) in db.stored_rules() {
            if omit_tables && matches!(target, Target::Table { .. }) {
                continue;
            }
            let Ok(expr) = library.parse(source) else {
                continue;
            };
            let deps = match target {
                Target::Cell { element, .. } => edges.entry(element).or_default(),
                Target::Column { qualifier, .. } | Target::Table { qualifier, .. } => {
                    q_edges.entry(qualifier).or_default()
                }
            };
            for r in expr.references() {
                if let Reference::Cell(id, _) = r {
                    deps.push(id);
                }
            }
        }
        let streams = db.system("F_STREAMS");
        let catalog_tree = db.system("QualifiersQualifier");
        let mut visited = BTreeSet::new();
        while !groups.is_empty() || !queue.is_empty() {
            while let Some(q) = groups.pop() {
                if q < 0
                    || plan.groups.contains(&q)
                    || (models.contains(&q) && Some(q) != model_group)
                {
                    continue;
                }
                let Some(data) = db.qualifier(q) else {
                    continue;
                };
                if data.flag("QUALIFIER_SYSTEM") && !table_groups.contains_key(&q) {
                    continue;
                }
                plan.groups.insert(q);
                if let Some(ids) = q_edges.remove(&q) {
                    queue.extend(ids);
                }
                // Include referenced empty schemas so a fresh copy may be
                // edited immediately, even when a foreign key has no value.
                for column in db.columns(q) {
                    let a = column.attr();
                    match db.kind(a) {
                        "Table" if !omit_tables => groups.push(db.table_group(a)),
                        "OtherElement" => {
                            if let Some(r) = db
                                .rows("other_element_properties")
                                .iter()
                                .find(|r| r.id("ATTRIBUTE") == a)
                            {
                                groups.push(r.id("QUALIFIER"));
                            }
                        }
                        "ElementList" => {
                            if let Some(r) = db
                                .rows("element_list_properties")
                                .iter()
                                .find(|r| r.attr() == a)
                            {
                                groups.extend([r.id("QUALIFIER1"), r.id("QUALIFIER2")]);
                            }
                        }
                        _ => {}
                    }
                }
            }
            let Some(id) = queue.pop() else { continue };
            if id < 0 || !visited.insert(id) {
                continue;
            }
            if let Some(&q) = by_id.get(&id) {
                if q == catalog_tree {
                    if let Some(link) = db.stream_catalog(id).filter(|q| !models.contains(q)) {
                        plan.catalog_nodes.insert(id, link);
                        groups.push(link);
                    }
                    continue;
                } else if q == streams {
                    plan.streams.insert(id);
                } else if plan.blocks.contains(&id) || plan.nested.contains_key(&id) {
                    plan.rows.insert(id);
                    groups.push(q);
                } else if !models.contains(&q)
                    && db.qualifier(q).is_some_and(|r| !r.flag("QUALIFIER_SYSTEM"))
                {
                    plan.rows.insert(id);
                    groups.push(q);
                    let parent = db.parent(id);
                    if by_id.get(&parent) == Some(&q) {
                        queue.push(parent);
                    }
                } else {
                    // References to blocks outside the branch are cut.
                    continue;
                }
            }
            if let Some(ids) = edges.remove(&id) {
                queue.extend(ids);
            }
            ensure!(
                visited.len() <= 500_000,
                "Слишком много связанных элементов"
            );
        }
        plan.nested.retain(|id, _| plan.rows.contains(id));
        Ok(plan)
    }
}
