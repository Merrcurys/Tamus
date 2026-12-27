//! Ramus converts a first-level element to a classifier by reusing its
//! ELEMENT_ID as the shortcut. Stream membership and status then survive
//! both directions without copying a single arrow or renumbering a row.
use super::*;

const TREE: &str = "QualifiersQualifier";
const HIER: &str = "HierarchicalAttribute";
const PREV: &str = "PREVIOUS_ELEMENT_ID";
const PARENT: &str = "PARENT_ELEMENT_ID";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TransformMode {
    /// Replace first-level rows with classifiers, as in Ramus.
    Promote,
    /// Keep a full copy of the original hierarchy in each new table.
    /// The original row IDs, contents and links remain in use.
    Preserve,
    /// Convert a classifier group (including nested groups) into rows.
    Combine,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransformBranch {
    pub name: String,
    pub node: Id,
    pub qualifier: Id,
    pub depth: usize,
    pub records: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogTransform {
    pub mode: TransformMode,
    pub branches: Vec<TransformBranch>,
    pub fields: usize,
    pub records: usize,
    /// The element IDs on these links stay fixed while their role changes.
    pub streams: usize,
}

fn name_field(db: &Database, q: Id) -> Result<Id> {
    let id = db
        .qualifier(q)
        .context("Нет классификатора")?
        .id("ATTRIBUTE_FOR_NAME");
    ensure!(
        db.kind(id) == "Text" && db.columns(q).iter().any(|a| a.attr() == id),
        "Выберите текстовое поле названия в классификаторе #{q}"
    );
    Ok(id)
}

// Read the element and column tables once, even when combining hundreds
// of small classifiers. Keep source column positions and sibling order.
#[derive(Default)]
struct Index {
    columns: Vec<(Id, Id)>,
    levels: BTreeMap<Id, Vec<(Id, Id)>>,
}

fn index(db: &Database, groups: &BTreeSet<Id>) -> Result<BTreeMap<Id, Index>> {
    let mut out = groups
        .iter()
        .map(|&id| (id, Index::default()))
        .collect::<BTreeMap<_, _>>();
    let h = db.attr(HIER);
    for r in db
        .rows("qualifiers_attributes")
        .iter()
        .filter(|r| !r.flag("ATTRIBUTE_SYSTEM"))
    {
        if let Some(idx) = out.get_mut(&r.qualifier()) {
            idx.columns.push((r.id("ATTRIBUTE_POSITION"), r.attr()));
        }
    }
    for r in db.rows("elements") {
        if let Some(idx) = out.get_mut(&r.qualifier()) {
            let id = r.element();
            let hier = db
                .value("hierarchicals", id, h)
                .with_context(|| format!("Нет положения записи #{id}"))?;
            idx.levels
                .entry(hier.id(PARENT))
                .or_default()
                .push((id, hier.id(PREV)));
        }
    }
    Ok(out)
}

/// Validate both the parent tree and the linked list at every level. The
/// editor can display malformed trees for repair but must not convert them.
fn records(db: &Database, order: Vec<(Id, usize)>) -> Result<Vec<(Id, usize)>> {
    let mut parents = vec![];
    let mut previous = BTreeMap::new();
    let h = db.attr(HIER);
    for &(id, depth) in &order {
        parents.truncate(depth);
        let parent = parents.last().copied().unwrap_or(-1);
        let prev = previous.insert(parent, id).unwrap_or(-1);
        let row = db
            .value("hierarchicals", id, h)
            .with_context(|| format!("Нет положения записи #{id}"))?;
        ensure!(
            parents.len() == depth && row.id(PARENT) == parent && row.id(PREV) == prev,
            "Проверьте положение записи «{}» (#{id})",
            db.label(id)
        );
        parents.push(id);
    }
    Ok(order)
}

fn check_records(
    p: &Project,
    items: &BTreeSet<Id>,
    promoted: &BTreeSet<Id>,
    title: Id,
) -> Result<()> {
    let db = &p.db;
    let h = db.attr(HIER);
    let mut present = BTreeSet::new();
    let mut ordered = BTreeSet::new();
    for (table, t) in &db.tables {
        if !t.fields.iter().any(|f| f == "ELEMENT_ID") {
            continue;
        }
        for r in t.rows() {
            let id = r.element();
            if !items.contains(&id) {
                continue;
            }
            check_branch(r, table)?;
            match table.as_str() {
                "elements" => ensure!(present.insert(id), "Повторяется номер записи #{id}"),
                "hierarchicals" if r.attr() == h => {
                    ensure!(ordered.insert(id), "Неоднозначный порядок записи #{id}")
                }
                "texts" if r.attr() == title && r.get("VALUE") == db.label(id) => {}
                _ if promoted.contains(&id) => bail!(
                    "В верхней строке «{}» есть дополнительные данные. Выберите «Сохранить верхние записи».",
                    db.label(id)
                ),
                _ => {}
            }
        }
    }
    ensure!(
        &present == items && &ordered == items,
        "Проверьте состав и порядок записей"
    );
    if promoted.is_empty() {
        return Ok(());
    }
    let usage = CatalogUsage::new(p);
    for &id in promoted {
        let u = usage.get(id);
        ensure!(
            u.blocks + u.formulas + u.matrices + u.references + u.charts + u.files + u.rows == 0,
            "У верхней записи «{}» есть связи. Выберите «Сохранить верхние записи».",
            db.label(id)
        );
    }
    for path in db
        .streams
        .keys()
        .map(String::as_str)
        .chain(db.rows("streams").iter().map(|r| r.get("STREAM_ID")))
    {
        if let Some(id) = path
            .trim_start_matches('/')
            .strip_prefix("elements/")
            .and_then(|path| path.split('/').next()?.parse().ok())
        {
            ensure!(
                !promoted.contains(&id),
                "У записи #{id} есть файлы. Выберите «Сохранить верхние записи»."
            );
        }
    }
    Ok(())
}

fn stream_count(db: &Database, ids: &BTreeSet<Id>) -> usize {
    let attr = db.attr("F_STREAM_ADDED");
    db.rows("any_to_any_elements")
        .iter()
        .filter(|r| r.live() && r.attr() == attr && ids.contains(&r.id("OTHER_ELEMENT")))
        .count()
}

impl Project {
    /// Commit once, after all rows, external references and the final
    /// hierarchy have been checked. The desktop previews this on a snapshot.
    pub fn transform_catalog(&mut self, q: Id, mode: TransformMode) -> Result<CatalogTransform> {
        let mut next = self.clone();
        let tree = next.catalog_tree();
        let at = tree
            .iter()
            .position(|e| e.qualifier == q)
            .context("Нет пользовательского классификатора")?;
        let source = &tree[at];
        let node = source
            .node
            .context("Проверьте запись классификатора в дереве")?;
        let title = name_field(&next.db, q)?;
        let result = if mode == TransformMode::Combine {
            ensure!(source.children > 0, "Выберите группу классификаторов");
            ensure!(
                source.records == 0,
                "У группы есть собственные записи. Сначала перенесите их."
            );
            let children = tree[at + 1..]
                .iter()
                .take_while(|r| r.depth > source.depth)
                .collect::<Vec<_>>();
            next.combine_tables(source, &children, title)?
        } else {
            ensure!(source.children == 0, "Выберите таблицу внутри группы");
            ensure!(source.records > 0, "Нет записей для преобразования");
            next.split_table(q, node, title, mode)?
        };
        next.refresh_titles();
        *self = next;
        Ok(result)
    }

    fn split_table(
        &mut self,
        q: Id,
        group: Id,
        title: Id,
        mode: TransformMode,
    ) -> Result<CatalogTransform> {
        self.check_transform(&BTreeSet::from([q]))?;
        let order = records(&self.db, self.db.item_tree(q))?;
        let promote = mode == TransformMode::Promote;
        let roots = order
            .iter()
            .filter(|r| r.1 == 0)
            .map(|r| r.0)
            .collect::<BTreeSet<_>>();
        let mut items = BTreeSet::new();
        let mut branches = Vec::<TransformBranch>::new();
        let mut names = self
            .db
            .rows("qualifiers")
            .iter()
            .map(|r| r.get("QUALIFIER_NAME").to_owned())
            .collect::<BTreeSet<_>>();
        let mut numbers = self.db.next("qualifiers", "QUALIFIER_ID");
        let mut targets = BTreeMap::new();
        for &(id, depth) in &order {
            items.insert(id);
            if depth == 0 {
                let base = self.db.label(id).to_owned();
                ensure!(!base.trim().is_empty(), "Укажите название для записи #{id}");
                let mut name = base.clone();
                let mut n = 1;
                while !names.insert(name.clone()) {
                    ensure!(
                        !promote,
                        "Классификатор «{base}» уже существует. Выберите «Сохранить верхние записи» для добавления номера."
                    );
                    n += 1;
                    name = format!("{base} ({n})");
                }
                let node = if promote { id } else { self.allocate() };
                branches.push(TransformBranch {
                    name,
                    node,
                    qualifier: numbers,
                    depth: 0,
                    records: 0,
                });
                numbers = numbers
                    .checked_add(1)
                    .context("Закончились номера классификаторов")?;
                if promote {
                    continue;
                }
            }
            let dest = branches.last_mut().context("Нет верхнего уровня")?;
            dest.records += 1;
            targets.insert(id, dest.qualifier);
        }
        let promoted = if promote { roots } else { BTreeSet::new() };
        check_records(self, &items, &promoted, title)?;
        let streams = stream_count(&self.db, &promoted);
        let tree = self.db.system(TREE);
        let tree_name = self
            .db
            .qualifier(tree)
            .context("Нет дерева классификаторов")?
            .id("ATTRIBUTE_FOR_NAME");
        ensure!(
            tree_name >= 0 && tree_name != title,
            "Проверьте поле названия дерева"
        );
        let columns = self
            .db
            .columns(q)
            .iter()
            .map(|r| r.attr())
            .collect::<Vec<_>>();
        let attrs = self
            .db
            .rows("qualifiers_attributes")
            .iter()
            .filter(|r| r.qualifier() == q)
            .cloned()
            .collect::<Vec<_>>();
        // Every pair adds a column and an element-list row to RSF.
        // Bound the cross product before reserving any rows or links.
        ensure!(
            branches.len().saturating_mul(columns.len()) <= crate::storage::MAX_NODES as usize / 12,
            "Столько таблиц и столбцов не поместится в RSF"
        );
        self.bind_catalog_fields(q)?;
        let nodes = self
            .db
            .attribute_tree_index("AttributesQualifier", "AttributeId");
        let links = columns
            .iter()
            .map(|id| {
                nodes
                    .get(id)
                    .copied()
                    .context("Нет записи столбца в дереве")
            })
            .collect::<Result<Vec<_>>>()?;
        let original = self.db.qualifier(q).context("Нет таблицы")?.clone();
        for r in self.db.edit("elements") {
            if let Some(&to) = targets.get(&r.element()) {
                r.set("QUALIFIER_ID", to);
            }
        }
        if promote {
            self.db
                .edit("texts")
                .retain(|r| !promoted.contains(&r.element()) || r.attr() != title);
            let hierarchy = self.db.attr(HIER);
            for r in self.db.edit("hierarchicals").iter_mut().filter(|r| {
                r.attr() == hierarchy
                    && targets.contains_key(&r.element())
                    && promoted.contains(&r.id(PARENT))
            }) {
                r.set(PARENT, -1);
            }
        } else {
            // Each retained root starts its own sibling list now.
            let hierarchy = self.db.attr(HIER);
            for row in self.db.edit("hierarchicals").iter_mut().filter(|r| {
                r.attr() == hierarchy && targets.contains_key(&r.element()) && r.id(PARENT) < 0
            }) {
                row.set(PREV, -1);
            }
        }
        let mut previous = -1;
        for branch in &branches {
            let mut row = original.clone();
            row.set("QUALIFIER_ID", branch.qualifier);
            row.set("QUALIFIER_NAME", &branch.name);
            self.db.push("qualifiers", row);
            for src in &attrs {
                let mut row = src.clone();
                row.set("QUALIFIER_ID", branch.qualifier);
                self.db.push("qualifiers_attributes", row);
            }
            self.db
                .put_element(branch.node, tree, &branch.name, group, previous);
            self.db
                .set_simple("longs", branch.node, "QualifierId", branch.qualifier);
            previous = branch.node;
        }
        let pairs = branches
            .iter()
            .flat_map(|b| links.iter().map(move |&id| (b.node, id)))
            .collect::<Vec<_>>();
        let link = self.db.attr("QualifierAttributes");
        self.db.link_many(link, &pairs, Some(""))?;
        let old = columns
            .iter()
            .zip(&links)
            .filter(|(id, _)| **id != title)
            .map(|(_, &node)| (group, node))
            .collect::<Vec<_>>();
        self.db.link_many(link, &old, None)?;
        self.db
            .edit("qualifiers_attributes")
            .retain(|r| r.qualifier() != q || r.flag("ATTRIBUTE_SYSTEM") || r.attr() == title);
        self.db.set_column_order(q, &[title])?;
        Ok(CatalogTransform {
            mode,
            branches,
            records: targets.len(),
            fields: columns.len(),
            streams,
        })
    }

    fn combine_tables(
        &mut self,
        source: &CatalogEntry,
        children: &[&CatalogEntry],
        title: Id,
    ) -> Result<CatalogTransform> {
        let q = source.qualifier;
        let scope = children
            .iter()
            .map(|r| r.qualifier)
            .chain([q])
            .collect::<BTreeSet<_>>();
        self.check_transform(&scope)?;
        let mut tables = index(&self.db, &scope)?;
        let mut branches = Vec::new();
        let mut nodes = BTreeSet::new();
        let mut upper = BTreeSet::new();
        let mut items = BTreeSet::new();
        let mut top = BTreeMap::new();
        let mut fields = Vec::new();
        let mut columns = BTreeMap::new();
        let mut fill = BTreeMap::new();
        let mut ids = BTreeSet::new();
        for group in std::iter::once(source).chain(children.iter().copied()) {
            let from = group.qualifier;
            let mut data = tables.remove(&from).context("Не найдена таблица")?;
            let name = self
                .db
                .qualifier(from)
                .context("Не найден классификатор")?
                .id("ATTRIBUTE_FOR_NAME");
            ensure!(
                self.db.kind(name) == "Text" && data.columns.iter().any(|&(_, a)| a == name),
                "Выберите текстовое поле названия в классификаторе #{from}"
            );
            data.columns.sort_by_key(|r| r.0);
            for (_, a) in data.columns {
                let field = self
                    .db
                    .attribute(a)
                    .context("Не найдено определение поля")?;
                let label = field.get("ATTRIBUTE_NAME");
                if let Some(other) = columns.insert(label, a) {
                    ensure!(
                        other == a,
                        "У разных полей совпадает название «{label}» (#{other} и #{a}). Переименуйте одно из них."
                    );
                }
                if ids.insert(a) {
                    fields.push(a);
                }
            }
            if q == from {
                continue;
            }
            ensure!(
                group.records == 0 || group.children == 0,
                "У подгруппы «{}» есть собственные записи",
                group.name
            );
            let id = group.node.context("У таблицы нет положения в дереве")?;
            nodes.insert(id);
            if group.parent == q {
                upper.insert(id);
            }
            fill.insert(id, group.name.clone());
            let order = records(&self.db, Database::ordered_items(data.levels))?;
            for &(row, depth) in &order {
                ensure!(items.insert(row), "Повторяется номер записи #{row}");
                if depth == 0 {
                    top.insert(row, id);
                }
                if name != title {
                    let label = self.db.label(row);
                    if let Some(old) = self.db.value("texts", row, title) {
                        ensure!(
                            old.get("VALUE") == label,
                            "У записи «{label}» в поле названия уже записано другое значение. Проверьте столбцы перед объединением."
                        );
                    } else {
                        fill.insert(row, label.to_owned());
                    }
                }
            }
            branches.push(TransformBranch {
                name: group.name.clone(),
                node: id,
                qualifier: from,
                depth: group.depth - source.depth - 1,
                records: order.len(),
            });
        }
        check_records(self, &items, &BTreeSet::new(), title)?;
        let streams = stream_count(&self.db, &nodes);
        let tree = self.db.system(TREE);
        let tree_name = self
            .db
            .qualifier(tree)
            .context("Нет дерева классификаторов")?
            .id("ATTRIBUTE_FOR_NAME");
        ensure!(
            tree_name >= 0 && tree_name != title,
            "Проверьте поле названия дерева"
        );
        let hierarchy = self.db.attr(HIER);
        let field_link = self.db.attr("QualifierAttributes");
        let qualifier_id = self.db.attr("QualifierId");
        self.db
            .edit("longs")
            .retain(|r| r.attr() != qualifier_id || !nodes.contains(&r.element()));
        self.db
            .edit("texts")
            .retain(|r| r.attr() != tree_name || !nodes.contains(&r.element()));
        self.db
            .edit("element_lists")
            .retain(|r| r.attr() != field_link || !nodes.contains(&r.id("ELEMENT1_ID")));
        for r in self.db.edit("elements") {
            if nodes.contains(&r.element()) || items.contains(&r.element()) {
                r.set("QUALIFIER_ID", q);
                if let Some(name) = fill.get(&r.element()) {
                    r.set("ELEMENT_NAME", name);
                }
            }
        }
        for r in self
            .db
            .edit("hierarchicals")
            .iter_mut()
            .filter(|r| r.attr() == hierarchy)
        {
            if upper.contains(&r.element()) {
                r.set(PARENT, -1);
            } else if let Some(&id) = top.get(&r.element()) {
                r.set(PARENT, id);
            }
        }
        for (id, text) in fill {
            self.db.put_primary_name(id, title, &text);
        }
        // Retiring the definition must not delete its former shortcut, now
        // a real record that may still be linked to document streams.
        for child in children {
            if self.db.table_view_bytes(child.qualifier).is_some() {
                self.db.remove_file(&hierarchy::path(child.qualifier))?;
            }
        }
        let keep = |r: &Row| r.qualifier() == q || !scope.contains(&r.qualifier());
        self.db.edit("qualifiers_attributes").retain(keep);
        self.db.edit("qualifiers").retain(keep);
        for &a in &fields {
            self.db.associate(q, a, false);
        }
        self.db.set_column_order(q, &fields)?;
        self.bind_catalog_fields(q)?;
        Ok(CatalogTransform {
            mode: TransformMode::Combine,
            branches,
            records: items.len() + nodes.len(),
            fields: fields.len(),
            streams,
        })
    }
}
