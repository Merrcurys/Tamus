//! Classifier groups in Ramus are empty classifiers with child shortcuts in
//! QualifiersQualifier. A group's node ID is not a classifier or a row ID.
use super::{BTreeMap, BTreeSet, Context, Database, Id, Project, Result, check_branch, ensure};

const TREE: &str = "QualifiersQualifier";
const LINK: &str = "QualifierId";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogEntry {
    pub qualifier: Id,
    pub node: Option<Id>,
    pub parent: Id,
    pub depth: usize,
    pub name: String,
    pub children: usize,
    pub records: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CatalogDrop {
    /// Append to the root, without changing the order of the other branches.
    Root,
    Inside(Id),
    Before(Id),
    After(Id),
}

impl Database {
    fn catalog_link(&self, node: Id, link: Id) -> Option<Id> {
        self.value("longs", node, link)
            .map(|r| r.id("VALUE"))
            .filter(|id| *id >= 0)
    }
    pub fn is_catalog_group(&self, q: Id) -> bool {
        let Some(node) = self.qualifier_node(TREE, q) else {
            return false;
        };
        let h = self.attr("HierarchicalAttribute");
        let tree = self.system(TREE);
        self.rows("hierarchicals").iter().any(|r| {
            r.attr() == h
                && r.id("PARENT_ELEMENT_ID") == node
                && r.live()
                && self
                    .element(r.element())
                    .is_some_and(|e| e.qualifier() == tree)
        })
    }
}
impl Project {
    /// A read never adds shortcuts. Files without a complete tree retain
    /// access to every user classifier, including misplaced or orphaned ones.
    pub fn catalog_tree(&self) -> Vec<CatalogEntry> {
        let rows = self.catalogs();
        let db = &self.db;
        let mut available = rows
            .iter()
            .map(|r| (r.qualifier(), r.get("QUALIFIER_NAME")))
            .collect::<BTreeMap<_, _>>();
        let mut counts = BTreeMap::<Id, usize>::new();
        for r in db.rows("elements").iter().filter(|r| r.live()) {
            *counts.entry(r.qualifier()).or_default() += 1;
        }
        let tree = db.system(TREE);
        let link = db.attr(LINK);
        let mut entries = Vec::<CatalogEntry>::new();
        let mut path = Vec::<usize>::new();
        if tree >= 0 && link >= 0 {
            for (node, depth) in db.item_tree(tree) {
                path.truncate(depth);
                let Some(q) = db.catalog_link(node, link) else {
                    continue;
                };
                let Some(title) = available.remove(&q) else {
                    continue;
                };
                if path
                    .last()
                    .is_some_and(|&i| entries[i].node != Some(db.parent(node)))
                {
                    path.clear();
                }
                let parent = path.last().map_or(-1, |&i| {
                    entries[i].children += 1;
                    entries[i].qualifier
                });
                let level = path.len();
                path.push(entries.len());
                entries.push(CatalogEntry {
                    qualifier: q,
                    node: Some(node),
                    parent,
                    depth: level,
                    name: title.into(),
                    children: 0,
                    records: *counts.get(&q).unwrap_or(&0),
                });
            }
        }
        for r in rows {
            let q = r.qualifier();
            if let Some(title) = available.remove(&q) {
                entries.push(CatalogEntry {
                    qualifier: q,
                    node: None,
                    parent: -1,
                    depth: 0,
                    name: title.into(),
                    children: 0,
                    records: *counts.get(&q).unwrap_or(&0),
                });
            }
        }
        entries
    }

    fn prepare_catalog_tree(&mut self) -> Result<(Id, BTreeMap<Id, Id>)> {
        if self.db.system(TREE) < 0
            || self.db.attr(LINK) < 0
            || self.db.attr("HierarchicalAttribute") < 0
        {
            self.db.expand_schema()?;
        }
        let db = &self.db;
        let tree = db.system(TREE);
        let link = db.attr(LINK);
        let hierarchy = db.attr("HierarchicalAttribute");
        ensure!(
            tree >= 0 && link >= 0 && hierarchy >= 0,
            "Нет дерева классификаторов"
        );
        let entries = self.catalog_tree();
        let mut nodes = BTreeMap::new();
        let mut seen = BTreeSet::new();
        for e in &entries {
            if let Some(id) = e.node {
                ensure!(seen.insert(id), "Проверьте повторяющиеся записи в дереве");
                nodes.insert(e.qualifier, id);
                let expected = if e.parent == -1 {
                    -1
                } else {
                    *nodes.get(&e.parent).context("Не найдена группа")?
                };
                ensure!(
                    db.parent(id) == expected,
                    "Проверьте родителя классификатора «{}»",
                    e.name
                );
            }
        }
        for row in db.rows("elements").iter().filter(|r| r.qualifier() == tree) {
            check_branch(row, "elements")?;
            ensure!(
                seen.contains(&row.element()),
                "В дереве есть неизвестный или повторный узел #{}. Перемещение отменено.",
                row.element()
            );
        }
        for (table, a) in [("hierarchicals", hierarchy), ("longs", link)] {
            for r in db
                .rows(table)
                .iter()
                .filter(|r| r.attr() == a && seen.contains(&r.element()))
            {
                check_branch(r, table)?;
            }
        }
        for e in entries.iter().filter(|e| e.node.is_none()) {
            let node = self.tree_entry(TREE, e.qualifier, &e.name, -1);
            nodes.insert(e.qualifier, node);
        }
        Ok((tree, nodes))
    }

    /// The destination is expressed in classifier IDs, including for files
    /// where the shortcut node is synthesized only when the edit is applied.
    pub fn move_catalog(&mut self, q: Id, place: CatalogDrop) -> Result<()> {
        let mut next = self.clone();
        let (tree, nodes) = next.prepare_catalog_tree()?;
        let id = *nodes
            .get(&q)
            .context("Выберите пользовательский классификатор")?;
        let db = &mut next.db;
        let (parent, position) = match place {
            CatalogDrop::Root => (-1, usize::MAX),
            CatalogDrop::Inside(parent) => {
                let parent_id = *nodes.get(&parent).context("Выберите группу")?;
                ensure!(
                    db.items(parent).is_empty(),
                    "В выбранном классификаторе есть записи. Выберите группу или пустой классификатор."
                );
                (parent_id, usize::MAX)
            }
            CatalogDrop::Before(sibling) | CatalogDrop::After(sibling) => {
                let target = *nodes
                    .get(&sibling)
                    .context("Нет соседнего классификатора")?;
                ensure!(id != target, "Выберите другое место");
                let parent = db.parent(target);
                let index = db
                    .children(tree, parent)
                    .into_iter()
                    .filter(|c| *c != id)
                    .position(|c| c == target)
                    .context("Нет соседнего классификатора")?;
                (
                    parent,
                    index + usize::from(matches!(place, CatalogDrop::After(_))),
                )
            }
        };
        db.move_item(id, parent, position)?;
        *self = next;
        Ok(())
    }

    /// Create a new empty classifier and put the existing one inside it,
    /// replacing it at the very same position in its parent's list.
    pub fn group_catalog(&mut self, q: Id, title: &str) -> Result<Id> {
        let mut next = self.clone();
        let group = next.add_catalog(title.trim())?;
        next.move_catalog(group, CatalogDrop::Before(q))?;
        next.move_catalog(q, CatalogDrop::Inside(group))?;
        *self = next;
        Ok(group)
    }

    pub fn sort_catalogs(&mut self) -> Result<()> {
        let mut next = self.clone();
        let (tree, _) = next.prepare_catalog_tree()?;
        next.db.sort_children(tree);
        *self = next;
        Ok(())
    }
}
