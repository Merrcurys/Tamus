//! Move complete branches to a user classifier without changing record IDs.
//! An attribute shared by ID is distinct from a new field with the same title.
use super::*;
use crate::formula::{Reference, Target};
use std::sync::Arc;

mod apply;
mod fields;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovePolicy {
    /// Preserve data by sharing missing attributes or mapping a compatible
    /// value to its counterpart with the same name and type.
    Preserve,
    /// Ramus behaviour. Keep only common attributes, with confirmation.
    Shared,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldAction {
    Shared,
    Attach,
    Map(Id),
    Discard,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveField {
    pub id: Id,
    pub name: String,
    pub kind: String,
    pub count: usize,
    pub action: FieldAction,
}
impl MoveField {
    fn target(&self) -> Option<Id> {
        match self.action {
            FieldAction::Discard => None,
            FieldAction::Map(other) => Some(other),
            _ => Some(self.id),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemMove {
    from: Id,
    to: Id,
    parent: Id,
    policy: MovePolicy,
    roots: Vec<Id>,
    items: BTreeSet<Id>,
    fields: Vec<MoveField>,
    pub blocks: usize,
    pub streams: usize,
    pub files: usize,
    pub automatic: usize,
    // These are shared original rows and blobs. Allow unrelated edits, but
    // disallow confirming an old preview after a value or attachment changed.
    snapshot: Vec<(String, Row)>,
    blobs: BTreeMap<String, Arc<[u8]>>,
    formulas: Vec<(Target, String, bool)>,
}
impl ItemMove {
    pub fn from(&self) -> Id {
        self.from
    }
    pub fn to(&self) -> Id {
        self.to
    }
    pub fn parent(&self) -> Id {
        self.parent
    }
    pub fn roots(&self) -> &[Id] {
        &self.roots
    }
    pub fn items(&self) -> &BTreeSet<Id> {
        &self.items
    }
    pub fn fields(&self) -> &[MoveField] {
        &self.fields
    }
    pub fn discarded(&self) -> usize {
        self.fields
            .iter()
            .filter(|f| f.action == FieldAction::Discard)
            .map(|f| f.count)
            .sum()
    }
    fn map(&self, attr: Id) -> Option<Id> {
        self.fields
            .iter()
            .find(|f| f.id == attr)
            .and_then(MoveField::target)
    }
    pub fn apply(&self, project: &mut Project, confirm_discard: bool) -> Result<()> {
        ensure!(
            self.discarded() == 0 || confirm_discard,
            "Подтвердите удаление значений отсутствующих полей"
        );
        let current = project.plan_item_move(&self.roots, self.to, self.parent, self.policy)?;
        ensure!(
            self == &current,
            "Данные изменились. Проверьте перенос заново."
        );
        let mut next = project.clone();
        self.commit(&mut next)?;
        *project = next;
        Ok(())
    }
}

impl Project {
    /// Move the selection, including descendants. Overlapping selections are
    /// folded into a single branch. Roots are appended in source tree order.
    pub fn plan_item_move(
        &self,
        selected: &[Id],
        to: Id,
        parent: Id,
        policy: MovePolicy,
    ) -> Result<ItemMove> {
        let db = &self.db;
        let first = *selected.first().context("Выберите хотя бы одну запись")?;
        let from = db
            .element(first)
            .context("Нет выбранной записи")?
            .qualifier();
        let catalogs = self.catalogs();
        ensure!(
            from != to
                && [from, to]
                    .iter()
                    .all(|&q| catalogs.iter().any(|r| r.qualifier() == q)),
            "Выберите два разных пользовательских классификатора"
        );
        ensure!(
            parent == -1 || db.element(parent).is_some_and(|r| r.qualifier() == to),
            "Родитель не входит в целевой классификатор"
        );
        ensure!(
            !db.is_catalog_group(to),
            "Выберите классификатор внутри группы"
        );
        let selection = selected.iter().copied().collect::<BTreeSet<_>>();
        let mut roots = vec![];
        let mut items = BTreeSet::new();
        let mut active = BTreeSet::new();
        let mut ancestor = parent;
        while ancestor >= 0 {
            ensure!(
                active.insert(ancestor)
                    && db.element(ancestor).is_some_and(|r| r.qualifier() == to),
                "Исправьте иерархию целевого классификатора"
            );
            ancestor = db.parent(ancestor);
        }
        let mut seen = BTreeSet::new();
        for (id, _) in db.item_tree(from) {
            let up = db.parent(id);
            if selection.contains(&id) || items.contains(&up) {
                ensure!(
                    up == -1 || seen.contains(&up),
                    "Исправьте родителя записи #{id}"
                );
                if !items.contains(&up) {
                    roots.push(id);
                }
                items.insert(id);
            }
            seen.insert(id);
        }
        ensure!(
            selection.is_subset(&items),
            "Переносите записи одного классификатора"
        );
        let hierarchy = db.attr("HierarchicalAttribute");
        for r in db
            .rows("hierarchicals")
            .iter()
            .filter(|r| r.live() && r.attr() == hierarchy)
        {
            ensure!(
                !items.contains(&r.id("PARENT_ELEMENT_ID")) || items.contains(&r.element()),
                "Ветка повреждена. Проверьте родителя записи #{}",
                r.element()
            );
        }
        let mut plan = ItemMove {
            from,
            to,
            parent,
            policy,
            roots,
            items,
            fields: vec![],
            blocks: 0,
            streams: 0,
            files: 0,
            automatic: 0,
            snapshot: vec![],
            blobs: BTreeMap::new(),
            formulas: vec![],
        };
        plan.describe_fields(db)?;
        plan.check_links(self)?;
        plan.prepare_rules(db)?;
        Ok(plan)
    }
}
