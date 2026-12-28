//! Consolidate duplicate records inside one user classifier. Build a typed
//! preview first, then re-check it and apply the choices on a snapshot.
use super::*;
use std::sync::Arc;

mod apply;
mod collect;

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum Slot {
    Name,
    Icon,
    Field(Id),
    Price(Id, String),
    Matrix(Id, Id, Id),
    Relation(Id, Id, Id),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Payload {
    rows: Vec<(String, Row)>,
    files: Vec<(String, Arc<[u8]>)>,
    label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeValue {
    /// Original record, or one endpoint of the original connection.
    pub item: Id,
    pub source: String,
    pub text: String,
    data: Payload,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeField {
    slot: Slot,
    pub title: String,
    pub options: Vec<MergeValue>,
}
impl MergeField {
    pub fn needs_decision(&self) -> bool {
        self.options.len() > 1
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ItemMerge {
    keep: Id,
    retired: BTreeSet<Id>,
    q: Id,
    fields: Vec<MergeField>,
    children: Vec<Id>,
    pub usage: ItemUsage,
}
impl ItemMerge {
    fn contains(&self, id: Id) -> bool {
        id == self.keep || self.retired.contains(&id)
    }
    fn map(&self, id: Id) -> Id {
        if self.retired.contains(&id) {
            self.keep
        } else {
            id
        }
    }
    pub fn target(&self) -> Id {
        self.keep
    }
    pub fn sources(&self) -> &BTreeSet<Id> {
        &self.retired
    }
    /// Includes both automatic transfers into empty fields and conflicts.
    pub fn fields(&self) -> &[MergeField] {
        &self.fields
    }
    pub fn conflicts(&self) -> impl Iterator<Item = &MergeField> {
        self.fields.iter().filter(|f| f.needs_decision())
    }

    /// One zero-based selection for each conflict in preview order. No
    /// choice is inferred for distinct non-empty values, even for files.
    pub fn apply(&self, project: &mut Project, choices: &[usize]) -> Result<()> {
        ensure!(
            self.conflicts().count() == choices.len(),
            "Выберите значение для каждого спорного поля"
        );
        ensure!(
            self.conflicts()
                .zip(choices)
                .all(|(f, &n)| n < f.options.len()),
            "Неверный номер варианта"
        );
        let current = project
            .plan_item_merge(self.keep, &self.retired.iter().copied().collect::<Vec<_>>())?;
        ensure!(
            self == &current,
            "Данные изменились. Проверьте объединение заново."
        );
        let mut next = project.clone();
        self.commit(&mut next, choices)?;
        *project = next;
        Ok(())
    }
}

impl Project {
    pub fn plan_item_merge(&self, keep: Id, sources: &[Id]) -> Result<ItemMerge> {
        let db = &self.db;
        let q = db.element(keep).context("Нет основной записи")?.qualifier();
        ensure!(
            self.catalogs().iter().any(|r| r.qualifier() == q),
            "Объединять можно только элементы пользовательского классификатора"
        );
        let retired: BTreeSet<_> = sources.iter().copied().collect();
        ensure!(
            !retired.is_empty() && !retired.contains(&keep),
            "Выберите другие элементы для объединения"
        );
        ensure!(
            retired
                .iter()
                .all(|&id| db.element(id).is_some_and(|r| r.qualifier() == q)),
            "Выберите элементы одного классификатора"
        );
        let mut current = keep;
        let mut visited = BTreeSet::new();
        while current >= 0 {
            ensure!(visited.insert(current), "Цикл в дереве основной записи");
            ensure!(
                !retired.contains(&current),
                "Основная запись находится внутри удаляемой ветки. Сначала переместите её."
            );
            current = db.parent(current);
        }
        let usage = CatalogUsage::new(self);
        let mut plan = ItemMerge {
            keep,
            retired,
            q,
            fields: vec![],
            children: vec![],
            usage: ItemUsage::default(),
        };
        for &id in &plan.retired {
            let u = usage.get(id);
            let sum = &mut plan.usage;
            sum.blocks += u.blocks;
            sum.streams += u.streams;
            sum.matrices += u.matrices;
            sum.references += u.references;
            sum.formulas += u.formulas;
            sum.charts += u.charts;
            sum.files += u.files;
            sum.rows += u.rows;
        }
        plan.children = db
            .item_tree(q)
            .into_iter()
            .map(|(id, _)| id)
            .filter(|&id| !plan.retired.contains(&id) && plan.retired.contains(&db.parent(id)))
            .collect();
        plan.usage.children = plan.children.len();
        plan.fields = plan.collect_fields(db)?;
        Ok(plan)
    }
}
