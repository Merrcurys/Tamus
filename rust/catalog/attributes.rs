//! Project-level attribute definitions in Ramus live independently of the
//! classifiers that display them. Sharing a field never copies cell values.
use super::*;
mod matrices;
pub use matrices::MatrixInfo;
mod names;
pub use names::{NamePlan, NameRow};
mod remove;
pub(super) use remove::mentions_number;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AttributeUse {
    /// Each attached qualifier, with its number of records that hold data.
    /// Two price dates, two files or several links still describe one cell.
    pub columns: BTreeMap<Id, usize>,
    /// Values outside the declared schema. Do not lose them by deleting
    /// what looks like an unused definition.
    pub unbound: usize,
}

impl AttributeUse {
    pub fn records(&self) -> usize {
        self.columns.values().sum::<usize>() + self.unbound
    }
}

fn file_key(path: &str) -> Option<(Id, Id)> {
    let (id, rest) = path
        .trim_start_matches('/')
        .strip_prefix("elements/")?
        .split_once('/')?;
    let (field, _) = rest.split_once('/')?;
    Some((id.parse().ok()?, field.parse().ok()?))
}

pub(super) fn reusable(r: &Row) -> bool {
    let kind = r.get("ATTRIBUTE_TYPE_NAME");
    r.live()
        && !r.flag("ATTRIBUTE_SYSTEM")
        && r.get("ATTRIBUTE_TYPE_PLUGIN_NAME")
            == if matches!(kind, "Link" | "TableChart") {
                "Chart"
            } else {
                "Core"
            }
        && !matches!(kind, "Table" | "ElementList")
        && KINDS.iter().any(|k| k.0 == kind)
}

impl Database {
    /// Includes the default name, nested tables and model attributes even
    /// in files that have no matching entry in AttributesQualifier.
    pub fn attribute_usage(&self) -> BTreeMap<Id, AttributeUse> {
        let mut uses = self
            .rows("attributes")
            .iter()
            .filter(|r| r.live() && !r.flag("ATTRIBUTE_SYSTEM"))
            .map(|r| (r.attr(), AttributeUse::default()))
            .collect::<BTreeMap<_, _>>();
        for row in self
            .rows("qualifiers_attributes")
            .iter()
            .filter(|r| r.live())
        {
            if let Some(usage) = uses.get_mut(&row.attr()) {
                usage.columns.insert(row.qualifier(), 0);
            }
        }
        let names = self
            .rows("qualifiers")
            .iter()
            .filter(|r| r.live() && uses.contains_key(&r.id("ATTRIBUTE_FOR_NAME")))
            .map(|r| (r.qualifier(), r.id("ATTRIBUTE_FOR_NAME")))
            .collect::<BTreeMap<_, _>>();
        let mut cells = BTreeSet::new();
        for r in self.rows("elements").iter().filter(|r| r.live()) {
            if let Some(&field) = names.get(&r.qualifier()) {
                cells.insert((r.element(), field));
            }
        }
        for (key, t) in &self.tables {
            if !t.fields.iter().any(|f| f == "ELEMENT_ID")
                || !t.fields.iter().any(|f| f == "ATTRIBUTE_ID")
                || META.contains(&key.as_str())
                || key == "formula_dependences"
            {
                continue;
            }
            for r in t
                .rows()
                .iter()
                .filter(|r| r.live() && uses.contains_key(&r.attr()))
            {
                cells.insert((r.element(), r.attr()));
            }
        }
        for r in self
            .rows("element_lists")
            .iter()
            .filter(|r| r.live() && uses.contains_key(&r.attr()))
        {
            cells.insert((r.id("ELEMENT1_ID"), r.attr()));
            cells.insert((r.id("ELEMENT2_ID"), r.attr()));
        }
        for path in self
            .streams
            .keys()
            .map(String::as_str)
            .chain(self.rows("streams").iter().map(|r| r.get("STREAM_ID")))
        {
            if let Some(pair) = file_key(path)
                && uses.contains_key(&pair.1)
            {
                cells.insert(pair);
            }
        }
        let parent = self.attr("TableElementIdAttribute");
        for r in self
            .rows("longs")
            .iter()
            .filter(|r| r.live() && r.attr() == parent)
        {
            if let Some(a) = self
                .element(r.element())
                .and_then(|e| self.qualifier(e.qualifier()))
                .and_then(|q| q.get("QUALIFIER_NAME").strip_prefix("TableQualifier_"))
                .and_then(|s| s.parse::<Id>().ok())
                .filter(|a| uses.contains_key(a) && self.kind(*a) == "Table")
            {
                cells.insert((r.id("VALUE"), a));
            }
        }
        for (id, field) in cells {
            let Some(usage) = uses.get_mut(&field) else {
                continue;
            };
            match self
                .element(id)
                .and_then(|e| usage.columns.get_mut(&e.qualifier()))
            {
                Some(n) => *n += 1,
                None => usage.unbound += 1,
            }
        }
        uses
    }

    pub(super) fn attribute_tree_index(&self, tree: &str, key: &str) -> BTreeMap<Id, Id> {
        let attr = self.attr(key);
        let q = self.system(tree);
        self.rows("longs")
            .iter()
            .filter(|r| {
                r.attr() == attr
                    && r.live()
                    && self
                        .element(r.element())
                        .is_some_and(|e| e.qualifier() == q)
            })
            .map(|r| (r.id("VALUE"), r.element()))
            .collect()
    }
    fn share_plan(&self, attributes: &[Id], groups: &[Id]) -> Result<Vec<(Id, Id, Id)>> {
        ensure!(!attributes.is_empty(), "Выберите поля");
        ensure!(!groups.is_empty(), "Выберите классификаторы");
        let mut unique = BTreeSet::new();
        let mut fields = Vec::new();
        for &a in attributes.iter().filter(|&&a| unique.insert(a)) {
            let row = self
                .attribute(a)
                .with_context(|| format!("Поле #{a} отсутствует"))?;
            check_branch(row, "attributes")?;
            let label = row.get("ATTRIBUTE_NAME");
            ensure!(
                reusable(row),
                "Для «{label}» повторное использование недоступно"
            );
            fields.push((a, label));
        }
        let targets = groups.iter().copied().collect::<BTreeSet<_>>();
        ensure!(
            targets.len().saturating_mul(fields.len()) <= 50000,
            "За одно действие можно проверить до 50 000 пар полей и классификаторов"
        );
        let mut current = BTreeMap::<Id, Vec<&Row>>::new();
        for r in self
            .rows("qualifiers_attributes")
            .iter()
            .filter(|r| targets.contains(&r.qualifier()))
        {
            current.entry(r.qualifier()).or_default().push(r);
        }
        let nodes = self.attribute_tree_index("QualifiersQualifier", "QualifierId");
        let hierarchy = self.attr("HierarchicalAttribute");
        let tree = self.system("QualifiersQualifier");
        let parents = self
            .rows("hierarchicals")
            .iter()
            .filter(|r| {
                r.attr() == hierarchy
                    && r.live()
                    && self
                        .element(r.element())
                        .is_some_and(|e| e.qualifier() == tree)
            })
            .map(|r| r.id("PARENT_ELEMENT_ID"))
            .collect::<BTreeSet<_>>();
        let mut plan = Vec::new();
        for q in targets {
            let r = self
                .qualifier(q)
                .with_context(|| format!("Классификатор #{q} отсутствует"))?;
            check_branch(r, "qualifiers")?;
            let title = r.get("QUALIFIER_NAME");
            let nested = title
                .strip_prefix("TableQualifier_")
                .and_then(|x| x.parse::<Id>().ok())
                .is_some_and(|id| self.kind(id) == "Table" && self.table_group(id) == q);
            ensure!(
                !r.flag("QUALIFIER_SYSTEM") || nested,
                "«{title}» — служебный классификатор"
            );
            ensure!(
                !nodes.get(&q).is_some_and(|node| parents.contains(node)),
                "Выберите классификатор внутри группы «{title}»"
            );
            let mut ids = BTreeSet::new();
            let mut names = BTreeMap::new();
            let mut last = -1;
            for entry in current.remove(&q).unwrap_or_default() {
                if !entry.flag("ATTRIBUTE_SYSTEM") {
                    last = last.max(entry.id("ATTRIBUTE_POSITION"));
                } else {
                    ensure!(
                        !unique.contains(&entry.attr()),
                        "В «{title}» выбранное поле уже служебное"
                    );
                }
                check_branch(entry, "qualifiers_attributes")?;
                if !entry.flag("ATTRIBUTE_SYSTEM")
                    && let Some(row) = self.attribute(entry.attr())
                {
                    ids.insert(row.attr());
                    names.insert(row.get("ATTRIBUTE_NAME"), row.attr());
                }
            }
            for &(a, label) in &fields {
                if ids.contains(&a) {
                    continue;
                }
                if let Some(existing) = names.insert(label, a) {
                    bail!("В «{title}» совпадают названия полей «{label}» #{existing} и #{a}");
                }
                last = last
                    .checked_add(1)
                    .filter(|n| *n <= i32::MAX as Id)
                    .context("Исчерпаны позиции столбцов")?;
                plan.push((q, a, last));
            }
        }
        Ok(plan)
    }
    /// Number of new bindings, excluding already attached fields.
    pub fn count_new_columns(&self, attributes: &[Id], groups: &[Id]) -> Result<usize> {
        self.share_plan(attributes, groups).map(|p| p.len())
    }
    /// Preserve attribute order in each table. Roll back the complete batch
    /// if any classifier, tree link or dependent formula cannot be updated.
    pub fn share_attributes(&mut self, attributes: &[Id], groups: &[Id]) -> Result<usize> {
        let plan = self.share_plan(attributes, groups)?;
        if plan.is_empty() {
            return Ok(0);
        }
        let mut copy = self.clone();
        let nodes = self.attribute_tree_index("AttributesQualifier", "AttributeId");
        let owners = self.attribute_tree_index("QualifiersQualifier", "QualifierId");
        let mut links = Vec::new();
        for &(q, a, pos) in &plan {
            copy.push("qualifiers_attributes",row!{"QUALIFIER_ID":q, "ATTRIBUTE_ID":a, "ATTRIBUTE_SYSTEM":"FALSE", "ATTRIBUTE_POSITION":pos});
            if let (Some(&qnode), Some(&anode)) = (owners.get(&q), nodes.get(&a)) {
                links.push((qnode, anode));
            }
        }
        if !links.is_empty() {
            copy.link_many(self.attr("QualifierAttributes"), &links, Some(""))?;
        }
        *self = copy;
        Ok(plan.len())
    }
}

impl Project {
    /// Create an independent attribute, before choosing classifiers in the
    /// project field library. Matrices and tables are made in their owner.
    pub fn add_attribute(&mut self, name: &str, kind: &str, target: Id) -> Result<Id> {
        ensure!(
            !matches!(kind, "Table" | "ElementList"),
            "Создайте таблицу или матрицу в нужном классификаторе"
        );
        self.define_attribute(None, name, kind, target, None)
    }
}
