//! Direct, typed references to classifier entries. The live model is the
//! authority for diagram links even before it has been saved for the first time.
use super::*;
use crate::formula::{Reference, Target};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ItemUsage {
    pub children: usize,
    pub blocks: usize,
    pub streams: usize,
    pub matrices: usize,
    pub references: usize,
    pub formulas: usize,
    pub charts: usize,
    pub rows: usize,
    pub files: usize,
    pub history: usize,
}
impl ItemUsage {
    /// A leaf with no known links, files or embedded records. Plain values
    /// (including an HTML description) are still user data.
    pub fn unlinked(self) -> bool {
        self == Self::default()
    }

    pub fn counts(&self) -> [(&'static str, usize); 10] {
        [
            ("Дочерние элементы", self.children),
            ("Блоки", self.blocks),
            ("Потоки", self.streams),
            ("Связи в матрицах", self.matrices),
            ("Ссылки", self.references),
            ("Формулы", self.formulas),
            ("Графики", self.charts),
            ("Вложенные строки", self.rows),
            ("Файлы", self.files),
            ("Записи истории", self.history),
        ]
    }
}

/// A classifier can have a column rule that references one specific record
/// even if the classifier itself is still empty. Ramus stores these rules
/// separately from the cell dependency table.
#[derive(Default)]
struct Links {
    formulas: BTreeSet<(Id, Target)>,
    charts: BTreeSet<(Id, Id)>,
    uncertain: usize,
}
impl Links {
    fn new(db: &Database) -> Self {
        let mut links = Self::default();
        for row in db.rows("formula_dependences").iter().filter(|r| r.live()) {
            links.formulas.insert((
                row.id("SOURCE_ELEMENT_ID"),
                Target::Cell {
                    element: row.element(),
                    attribute: row.attr(),
                },
            ));
        }
        let rules = db.stored_rules();
        if !rules.is_empty() {
            let library = crate::script::Library::load(db);
            for (target, text, _) in rules {
                if let Target::Cell { element, .. } = target {
                    links.formulas.insert((element, target));
                }
                if let Ok(expr) = library.parse(text) {
                    for r in expr.references() {
                        if let Reference::Cell(id, _) = r {
                            links.formulas.insert((id, target));
                        }
                    }
                } else {
                    links.uncertain += 1;
                }
            }
        }
        let parent = db.attr("TableElementIdAttribute");
        for entry in db.charts().into_iter().filter(|c| !c.set) {
            if let Ok(chart) = db.chart(entry.id) {
                for source in chart.sources {
                    if !source.all {
                        links
                            .charts
                            .extend(source.elements.into_iter().map(|id| (id, entry.id)));
                    }
                    for (a, value) in source.filters {
                        if a == parent
                            && let Ok(id) = value.parse::<Id>()
                        {
                            links.charts.insert((id, entry.id));
                        }
                    }
                }
            } else {
                links.uncertain += 1;
            }
        }
        links
    }
    fn check(&self, db: &Database, deleted: &BTreeSet<Id>) -> Result<()> {
        for &(src, target) in &self.formulas {
            if !deleted.contains(&src)
                || matches!(target,Target::Cell{element,..} if deleted.contains(&element))
            {
                continue;
            }
            let name = db
                .attribute(target.attribute())
                .map_or("", |r| r.get("ATTRIBUTE_NAME"));
            bail!("Элемент #{src} нужен формуле поля «{name}». Измените формулу перед удалением.")
        }
        for &(src, id) in &self.charts {
            if deleted.contains(&src) {
                bail!(
                    "Элемент #{src} используется в графике «{}». Сначала измените источник данных.",
                    db.chart_name(id)
                )
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct CatalogUsage {
    usage: BTreeMap<Id, ItemUsage>,
    /// Number of unsupported chart or formula definitions. Do not promise
    /// that every dependency of an opaque legacy plugin has been found.
    pub unread: usize,
}
impl CatalogUsage {
    pub fn get(&self, id: Id) -> ItemUsage {
        self.usage.get(&id).copied().unwrap_or_default()
    }

    pub fn new(project: &Project) -> Self {
        let mut map = BTreeMap::<Id, ItemUsage>::new();
        let db = &project.db;
        let links = Links::new(db);
        for (_, owner) in db.history_owners() {
            map.entry(owner).or_default().history += 1;
        }
        for (src, _) in links.charts {
            map.entry(src).or_default().charts += 1;
        }
        for (src, _) in links.formulas {
            map.entry(src).or_default().formulas += 1;
        }
        for b in project
            .models
            .iter()
            .flat_map(|m| m.pages.values())
            .flat_map(|p| &p.blocks)
        {
            if b.owner >= 0 {
                map.entry(b.owner).or_default().blocks += 1;
            }
            if b.link >= 0 && b.link != b.owner {
                map.entry(b.link).or_default().blocks += 1;
            }
        }
        let hierarchy = db.attr("HierarchicalAttribute");
        for r in db
            .rows("hierarchicals")
            .iter()
            .filter(|r| r.live() && r.attr() == hierarchy)
        {
            let parent = r.id("PARENT_ELEMENT_ID");
            if parent >= 0 {
                map.entry(parent).or_default().children += 1;
            }
        }
        let table = db.attr("TableElementIdAttribute");
        for r in db
            .rows("longs")
            .iter()
            .filter(|r| r.live() && r.attr() == table)
        {
            map.entry(r.id("VALUE")).or_default().rows += 1;
        }
        for r in db.rows("attached_files").iter().filter(|r| r.live()) {
            map.entry(r.element()).or_default().files += 1;
        }
        // A reference *to* a chart belongs to the record. It is not
        // a chart source and may move together with its owner.
        for r in db.rows("chart_links").iter().filter(|r| r.live()) {
            map.entry(r.element()).or_default().references += 1;
        }
        for r in db.rows("element_lists").iter().filter(|r| r.live()) {
            let a = r.id("ELEMENT1_ID");
            let b = r.id("ELEMENT2_ID");
            map.entry(a).or_default().matrices += 1;
            if a != b {
                map.entry(b).or_default().matrices += 1;
            }
        }
        let stream = db.attr("F_STREAM_ADDED");
        for key in ["other_elements", "any_to_any_elements"] {
            for r in db.rows(key).iter().filter(|r| r.live()) {
                let other = r.id("OTHER_ELEMENT");
                if key == "any_to_any_elements" && r.attr() == stream {
                    map.entry(other).or_default().streams += 1;
                } else if other >= 0 {
                    map.entry(other).or_default().references += 1;
                    if other != r.element() {
                        map.entry(r.element()).or_default().references += 1;
                    }
                }
            }
        }
        Self {
            usage: map,
            unread: links.uncertain,
        }
    }
}
impl Project {
    /// Resolve embedded rows by ownership, including tables nested more
    /// than one level deep. Do not follow arbitrary integer fields.
    fn removal_set(&self, id: Id) -> BTreeSet<Id> {
        let mut sub = BTreeMap::<Id, Vec<Id>>::new();
        let owner = self.db.attr("TableElementIdAttribute");
        for r in self
            .db
            .rows("longs")
            .iter()
            .filter(|r| r.live() && r.attr() == owner && owner >= 0)
        {
            if self
                .db
                .element(r.element())
                .and_then(|e| self.db.qualifier(e.qualifier()))
                .is_some_and(|q| {
                    q.flag("QUALIFIER_SYSTEM")
                        && q.get("QUALIFIER_NAME").starts_with("TableQualifier_")
                })
            {
                sub.entry(r.id("VALUE")).or_default().push(r.element());
            }
        }
        let mut deleted = BTreeSet::new();
        let mut stack = vec![id];
        while let Some(next) = stack.pop() {
            if deleted.insert(next)
                && let Some(more) = sub.remove(&next)
            {
                stack.extend(more);
            }
        }
        deleted
    }
    pub fn check_item_removal(&self, id: Id) -> Result<()> {
        let q = self.db.element(id).context("Нет элемента")?.qualifier();
        ensure!(
            self.catalogs().iter().any(|r| r.qualifier() == q),
            "Элемент не принадлежит классификатору"
        );
        ensure!(
            self.db.children(q, id).is_empty(),
            "Сначала переместите дочерние элементы"
        );
        Links::new(&self.db).check(&self.db, &self.removal_set(id))
    }
    pub fn delete_item(&mut self, id: Id) -> Result<()> {
        self.check_item_removal(id)?;
        let q = self.db.element(id).context("Нет элемента")?.qualifier();
        let parent = self.db.parent(id);
        let mut siblings = self.db.children(q, parent);
        siblings.retain(|n| *n != id);
        self.remove_rows(self.removal_set(id))?;
        self.db.reorder(parent, &siblings);
        Ok(())
    }
    pub fn check_table_row_removal(&self, id: Id, a: Id, row: Id) -> Result<()> {
        ensure!(self.db.table_rows(id, a).contains(&row), "Нет строки");
        Links::new(&self.db).check(&self.db, &self.removal_set(row))
    }
    pub fn delete_table_row(&mut self, id: Id, a: Id, row: Id) -> Result<()> {
        self.check_table_row_removal(id, a, row)?;
        self.remove_rows(self.removal_set(row))
    }
    fn remove_rows(&mut self, deleted: BTreeSet<Id>) -> Result<()> {
        let mut dirty = BTreeSet::new();
        for r in self.db.rows("element_lists") {
            let (a, b) = (r.id("ELEMENT1_ID"), r.id("ELEMENT2_ID"));
            if deleted.contains(&a) || deleted.contains(&b) {
                dirty.extend([(a, r.attr()), (b, r.attr())]);
            }
        }
        for r in self.db.rows("other_elements") {
            if deleted.contains(&r.id("OTHER_ELEMENT")) {
                dirty.insert((r.element(), r.attr()));
            }
        }
        let link = self.db.attr("F_LINK");
        self.db
            .update_sources(&dirty.into_iter().collect::<Vec<_>>(), |db| {
                db.remove_elements(&deleted);
                if link >= 0
                    && db
                        .rows("longs")
                        .iter()
                        .any(|r| r.attr() == link && deleted.contains(&r.id("VALUE")))
                {
                    db.edit("longs")
                        .retain(|r| r.attr() != link || !deleted.contains(&r.id("VALUE")));
                }
                Ok(())
            })?;
        for b in self
            .models
            .iter_mut()
            .flat_map(|m| m.pages.values_mut())
            .flat_map(|p| &mut p.blocks)
        {
            if deleted.contains(&b.owner) {
                b.owner = -1;
            }
            if deleted.contains(&b.link) {
                b.link = -1;
            }
        }
        self.refresh_titles();
        Ok(())
    }
}

/// Bulk cleanup is intentionally stricter than deleting one reviewed record.
/// Only leaf records of one user classifier can participate. Values in a
/// regular text/number field do not by themselves make the record linked.
impl Project {
    pub fn delete_unlinked(&mut self, q: Id, ids: &[Id]) -> Result<usize> {
        ensure!(
            self.catalogs().iter().any(|r| r.qualifier() == q),
            "Выберите пользовательский классификатор"
        );
        let keys = ids.iter().copied().collect::<BTreeSet<_>>();
        ensure!(
            !keys.is_empty() && keys.len() == ids.len(),
            "Выберите разные записи"
        );
        let usage = CatalogUsage::new(self);
        ensure!(
            usage.unread == 0,
            "В проекте есть непроверенные формулы или графики. Проверьте записи по отдельности"
        );
        let mut found = BTreeSet::new();
        for r in self
            .db
            .rows("elements")
            .iter()
            .filter(|r| keys.contains(&r.element()))
        {
            check_branch(r, "elements")?;
            ensure!(
                r.qualifier() == q && found.insert(r.element()),
                "Выбор содержит запись из другого классификатора или ветки"
            );
            ensure!(
                usage.get(r.element()).unlinked(),
                "У записи №{} есть связи, файлы или дочерние элементы",
                r.element()
            );
        }
        ensure!(found == keys, "Не все выбранные записи найдены");
        for table in [
            "texts",
            "dfds_names",
            "doubles",
            "longs",
            "dates",
            "booleans",
            "currencies",
            "prices",
            "variants",
            "hierarchicals",
        ] {
            for r in self
                .db
                .rows(table)
                .iter()
                .filter(|r| keys.contains(&r.element()))
            {
                check_branch(r, table)?;
            }
        }
        for (path, _) in self.db.files() {
            if let Some((id, _)) = path
                .strip_prefix("elements/")
                .and_then(|s| s.split_once('/'))
                && let Ok(id) = id.parse::<Id>()
                && keys.contains(&id)
            {
                ensure!(
                    path.ends_with("/Core/index.html"),
                    "У записи №{id} есть встроенные файлы. Проверьте её отдельно"
                );
            }
        }
        let mut orders = Vec::new();
        for (parent, rows) in self.db.levels(q) {
            if rows.iter().any(|(id, _)| keys.contains(id)) {
                let mut ordered = crate::project::sibling_order(rows);
                ordered.retain(|id| !keys.contains(id));
                orders.push((parent, ordered));
            }
        }
        let mut next = self.clone();
        let count = keys.len();
        next.remove_rows(keys)?;
        for (parent, ordered) in orders {
            next.db.reorder(parent, &ordered);
        }
        *self = next;
        Ok(count)
    }
}
