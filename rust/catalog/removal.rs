//! Classifiers are tables with a separate shortcut in QualifiersQualifier.
//! That shortcut can itself be a stream member, formula target or parent.
//! Deleting the table must never cascade into its rows, fields or children.
use super::*;

const TREE: &str = "QualifiersQualifier";
const HIER: &str = "HierarchicalAttribute";
const PREV: &str = "PREVIOUS_ELEMENT_ID";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogCheck {
    pub entry: CatalogEntry,
    pub fields: usize,
    /// First reason preventing removal. Only unblocked rows can be selected.
    pub blocked: Option<String>,
}

struct Review {
    entries: Vec<CatalogCheck>,
    by_q: BTreeMap<Id, usize>,
    by_node: BTreeMap<Id, Id>,
    siblings: Vec<Vec<Id>>,
    retaining_rows: bool,
}
impl Review {
    fn new(p: &Project) -> Self {
        let mut entries = Vec::new();
        let mut by_q = BTreeMap::new();
        let mut by_node = BTreeMap::new();
        for entry in p.catalog_tree() {
            let q = entry.qualifier;
            by_q.insert(q, entries.len());
            if let Some(node) = entry.node {
                by_node.insert(node, q);
            }
            let blocked = if entry.records > 0 {
                Some(format!("Записей в таблице — {}", entry.records))
            } else if entry.children > 0 {
                Some(format!("Вложенных классификаторов — {}", entry.children))
            } else {
                None
            };
            entries.push(CatalogCheck {
                entry,
                fields: 0,
                blocked,
            });
        }
        Self {
            entries,
            by_q,
            by_node,
            siblings: Vec::new(),
            retaining_rows: false,
        }
    }
    fn deny(&mut self, q: Id, why: impl Into<String>) {
        if let Some(&i) = self.by_q.get(&q) {
            self.entries[i].blocked.get_or_insert_with(|| why.into());
        }
    }
    fn references(&mut self, p: &Project) -> Result<()> {
        let db = &p.db;
        // A report or chart can refer to an empty table even when there is
        // no row or cell reference. Inspect each document only once.
        for q in p
            .owner_catalogs()
            .context("Не удалось проверить настройки ответственных")?
        {
            self.deny(q, "Используется для назначения ответственных");
        }
        for r in db.rows("other_element_properties") {
            let q = r.id("QUALIFIER");
            if self.by_q.contains_key(&q) {
                let name = db
                    .attribute(r.id("ATTRIBUTE"))
                    .map_or("", |r| r.get("ATTRIBUTE_NAME"));
                self.deny(q, format!("На таблицу ссылается поле «{name}»"));
            }
        }
        for r in db.rows("element_list_properties") {
            for q in [r.id("QUALIFIER1"), r.id("QUALIFIER2")] {
                if self.by_q.contains_key(&q) {
                    let name = db
                        .attribute(r.attr())
                        .map_or("", |r| r.get("ATTRIBUTE_NAME"));
                    self.deny(q, format!("Матричная проекция «{name}»"));
                }
            }
        }
        for chart in db.charts().into_iter().filter(|v| !v.set) {
            let source = db
                .chart(chart.id)
                .with_context(|| format!("Не удалось проверить график «{}»", chart.name))?;
            for s in source.sources {
                self.deny(s.qualifier, format!("Источник графика «{}»", chart.name));
            }
        }
        for report in db.reports() {
            let reason = || format!("Используется в отчёте «{}»", report.name);
            if let Some(q) = db.report_base(report.id) {
                self.deny(q, reason());
            }
            if report.kind == "XML" {
                let t = db
                    .report_template(report.id)
                    .with_context(|| format!("Не удалось проверить отчёт «{}»", report.name))?;
                if let Some(q) = t.qualifier() {
                    self.deny(q, reason());
                }
                let names = t.checked_references().with_context(|| {
                    format!("Не удалось разобрать ссылки отчёта «{}»", report.name)
                })?;
                for c in &mut self.entries {
                    if names.contains(&c.entry.name) {
                        c.blocked.get_or_insert_with(reason);
                    }
                }
            } else {
                let src = db
                    .jssp(report.id)
                    .and_then(crate::script::references::catalog_literals)
                    .with_context(|| format!("Не удалось проверить отчёт «{}»", report.name))?;
                for c in self.entries.iter_mut().filter(|c| c.blocked.is_none()) {
                    if src.contains(&c.entry.name)
                        || attributes::mentions_number(&src, c.entry.qualifier)
                    {
                        c.blocked = Some(format!("Имя или номер есть в отчёте «{}»", report.name));
                    }
                }
            }
        }
        let owner = db.attr("ATTRIBUTE_EVAL_DEPENDENCE_QUALIFIER");
        let parent = db.attr("TableElementIdAttribute");
        for r in db.rows("longs") {
            if r.attr() == owner && owner >= 0 {
                self.deny(r.id("VALUE"), "Есть зависимости формул");
            }
            if r.attr() == parent
                && parent >= 0
                && let Some(&q) = self.by_node.get(&r.id("VALUE"))
            {
                self.deny(q, "Есть строки вложенной таблицы");
            }
        }
        let icons = [
            "IconsQualifierLeafs",
            "IconsQualifierOpenFolders",
            "IconsQualifierClosedFolders",
        ]
        .map(|s| db.attr(s));
        for r in db
            .rows("texts")
            .iter()
            .filter(|r| r.attr() >= 0 && icons.contains(&r.attr()))
        {
            for q in r
                .get("VALUE")
                .split_whitespace()
                .filter_map(|s| s.parse::<Id>().ok())
            {
                self.deny(q, "Сначала снимите значки по умолчанию");
            }
        }
        Ok(())
    }

    fn columns(&mut self, db: &Database) {
        let mut found = BTreeSet::new();
        for r in db.rows("qualifiers") {
            if !found.insert(r.qualifier())
                || r.flag("QUALIFIER_SYSTEM")
                || r.qualifier() < 0
                || check_branch(r, "qualifiers").is_err()
            {
                self.deny(r.qualifier(), "Служебная таблица или история веток");
            }
        }
        for r in db.rows("elements") {
            if !self.retaining_rows || check_branch(r, "elements").is_err() {
                self.deny(r.qualifier(), "Есть записи или история удалённых строк");
            }
        }
        for r in db.rows("qualifiers_attributes") {
            let q = r.qualifier();
            if let Some(&i) = self.by_q.get(&q) {
                if !r.flag("ATTRIBUTE_SYSTEM") {
                    self.entries[i].fields += 1;
                }
                if check_branch(r, "qualifiers_attributes").is_err() {
                    self.deny(q, "Есть история полей таблицы");
                } else if db.kind(r.attr()) == "Table" {
                    self.deny(q, "Есть вложенная таблица");
                } else if !r.flag("ATTRIBUTE_SYSTEM")
                    && db.kind(r.attr()) != "ElementList"
                    && db
                        .attribute(r.attr())
                        .is_none_or(|a| !attributes::reusable(a))
                {
                    self.deny(q, "Есть поля стороннего модуля или неизвестного типа");
                }
            }
        }
        // Unknown plugin tables may also store references to classifiers.
        for (table, t) in &db.tables {
            if matches!(
                table.as_str(),
                "elements" | "qualifiers" | "qualifiers_attributes" | "other_element_properties"
            ) {
                continue;
            }
            for field in t
                .fields
                .iter()
                .filter(|f| f.as_str() == "QUALIFIER" || f.ends_with("QUALIFIER_ID"))
            {
                for r in t.rows() {
                    let q = r.id(field);
                    if self.by_q.contains_key(&q) {
                        self.deny(q, format!("Дополнительные данные в «{table}»"));
                    }
                }
            }
        }
        for c in self.entries.iter_mut().filter(|c| c.blocked.is_none()) {
            let q = c.entry.qualifier;
            if db.table_view_bytes(q).is_some() {
                match db.table_hierarchies(q) {
                    Ok(h) if !h.views.is_empty() => {
                        c.blocked = Some("Есть сохранённые иерархии по полям".into())
                    }
                    Err(_) => c.blocked = Some("Не удалось проверить виды таблицы".into()),
                    _ => {}
                }
            }
        }
    }

    fn nodes(&mut self, p: &Project) -> Result<()> {
        let db = &p.db;
        let tree = db.system(TREE);
        let title = db
            .qualifier(tree)
            .map_or(-1, |r| r.id("ATTRIBUTE_FOR_NAME"));
        let key = db.attr("QualifierId");
        let hierarchy = db.attr(HIER);
        let fields = db.attr("QualifierAttributes");
        let attributes = db.system("AttributesQualifier");
        let added = db.attr("F_STREAM_ADDED");
        let usage = CatalogUsage::new(p);
        ensure!(
            usage.unread == 0,
            "Не удалось проверить все ссылки формул и графиков"
        );
        for c in self.entries.iter_mut().filter(|c| c.blocked.is_none()) {
            let Some(node) = c.entry.node else { continue };
            let u = usage.get(node);
            let why = if u.blocks > 0 {
                "Есть связь с функциональным блоком"
            } else if u.streams > 0 && !self.retaining_rows {
                "Участвует в составе потока"
            } else if u.formulas > 0 {
                "Используется в формуле"
            } else if u.charts > 0 {
                "Используется в графике"
            } else if u.children > 0 && !self.retaining_rows {
                "Есть дочерние элементы"
            } else if node < 0 || tree < 0 || key < 0 || hierarchy < 0 {
                "Повреждена запись дерева"
            } else {
                continue;
            };
            c.blocked = Some(why.into());
        }
        // A tolerant tree view can recover an order from cycles or gaps.
        // Never use such a guess when rewiring the remaining neighbours.
        for (parent, level) in db.levels(tree) {
            let ids = crate::project::sibling_order(level);
            let mut last = -1;
            let valid = ids.iter().all(|&id| {
                let Some(row) = db.value("hierarchicals", id, hierarchy) else {
                    return false;
                };
                let good = row.id("PARENT_ELEMENT_ID") == parent && row.id(PREV) == last;
                last = id;
                good
            });
            if valid {
                self.siblings.push(ids)
            } else {
                for id in ids {
                    if let Some(&q) = self.by_node.get(&id) {
                        self.deny(q, "Нарушен порядок классификаторов на этом уровне");
                    }
                }
            }
        }
        let mut shortcuts = BTreeSet::new();
        for r in db
            .rows("longs")
            .iter()
            .filter(|r| r.attr() == key && key >= 0)
        {
            let q = r.id("VALUE");
            if self.by_q.contains_key(&q)
                && (!shortcuts.insert(q) || self.by_node.get(&r.element()) != Some(&q))
            {
                self.deny(q, "Неоднозначная связь с деревом");
            }
        }
        let mut present = BTreeSet::new();
        let mut order = BTreeSet::new();
        let mut successors = BTreeSet::new();
        // remove_elements also removes incoming references. Only the
        // standard field links may be retired along with a shortcut.
        for (table, t) in &db.tables {
            let owns = t.fields.iter().any(|f| f == "ELEMENT_ID");
            let refs = t
                .fields
                .iter()
                .filter(|f| {
                    matches!(
                        f.as_str(),
                        "OTHER_ELEMENT"
                            | "ELEMENT1_ID"
                            | "ELEMENT2_ID"
                            | "SOURCE_ELEMENT_ID"
                            | "OUNER_ID"
                            | "OTHER_ELEMENT_ID"
                            | "PARENT_ELEMENT_ID"
                    )
                })
                .collect::<Vec<_>>();
            if !owns && refs.is_empty() {
                continue;
            }
            for r in t.rows() {
                let id = r.element();
                if owns && let Some(&q) = self.by_node.get(&id) {
                    let safe = match table.as_str() {
                        "elements" => r.qualifier() == tree && present.insert(id),
                        "hierarchicals" => r.attr() == hierarchy && order.insert(id),
                        "texts" => r.attr() == title && title >= 0,
                        "longs" => r.attr() == key && r.id("VALUE") == q,
                        _ => false,
                    };
                    if !safe || check_branch(r, table).is_err() {
                        let reason = if table == "functions" {
                            "Есть формула столбца".into()
                        } else {
                            format!("Свойства или история в «{table}»")
                        };
                        self.deny(q, reason);
                    }
                }
                for field in &refs {
                    let Some(&q) = self.by_node.get(&r.id(field)) else {
                        continue;
                    };
                    if table == "element_lists"
                        && field.as_str() == "ELEMENT1_ID"
                        && r.attr() == fields
                        && fields >= 0
                        && db
                            .element(r.id("ELEMENT2_ID"))
                            .is_some_and(|e| e.qualifier() == attributes)
                        && check_branch(r, table).is_ok()
                    {
                        continue;
                    }
                    if self.retaining_rows
                        && table == "hierarchicals"
                        && field.as_str() == "PARENT_ELEMENT_ID"
                        && r.attr() == hierarchy
                        && self.by_node.contains_key(&id)
                        && check_branch(r, table).is_ok()
                    {
                        continue;
                    }
                    if table == "any_to_any_elements" && r.attr() == added {
                        if !self.retaining_rows || check_branch(r, table).is_err() {
                            self.deny(q, "Есть связь с потоком");
                        }
                    } else {
                        self.deny(q, format!("Связь или история в «{table}»"));
                    }
                }
                if table == "hierarchicals"
                    && let Some(&q) = self.by_node.get(&r.id(PREV))
                {
                    let old = r.id(PREV);
                    if r.attr() != hierarchy
                        || !successors.insert(old)
                        || old == id
                        || db.parent(old) != r.id("PARENT_ELEMENT_ID")
                        || check_branch(r, table).is_err()
                        || db.element(id).is_none_or(|e| e.qualifier() != tree)
                    {
                        self.deny(q, "Нельзя безопасно изменить порядок соседей");
                    }
                }
            }
        }
        for c in self.entries.iter_mut().filter(|c| c.blocked.is_none()) {
            let Some(id) = c.entry.node else { continue };
            if !present.contains(&id)
                || !shortcuts.contains(&c.entry.qualifier)
                || !order.contains(&id)
            {
                c.blocked = Some("Не хватает данных о порядке классификаторов".into());
            }
        }
        Ok(())
    }
    fn files(&mut self, db: &Database) {
        let paths = self
            .by_q
            .keys()
            .map(|&q| (hierarchy::path(q), q))
            .collect::<BTreeMap<_, _>>();
        let names = db.streams.keys().map(|s| (s.as_str(), None)).chain(
            db.rows("streams")
                .iter()
                .map(|r| (r.get("STREAM_ID"), Some(r))),
        );
        for (file, row) in names {
            let path = file.trim_start_matches('/');
            if let Some(node) = path
                .strip_prefix("elements/")
                .and_then(|s| s.split('/').next()?.parse().ok())
                && let Some(&q) = self.by_node.get(&node)
            {
                self.deny(q, "У классификатора есть вложения");
            }
            if let Some(&q) = paths.get(path)
                && let Some(r) = row
                && (check_branch(r, "streams").is_err() || db.file(path).is_none())
            {
                self.deny(q, "Есть история или повреждены настройки вида");
            }
        }
    }
    fn check(mut self, p: &Project) -> Self {
        self.columns(&p.db);
        if self.entries.iter().any(|c| c.blocked.is_none()) {
            self.files(&p.db);
            if let Err(e) = self.references(p).and_then(|()| self.nodes(p)) {
                for c in &mut self.entries {
                    c.blocked.get_or_insert_with(|| format!("{e:#}"));
                }
            }
        }
        self
    }
}

impl Project {
    // A structural conversion preserves the identities of the moved
    // records and shortcuts. Existing stream links therefore remain valid.
    pub(super) fn check_transform(&self, groups: &BTreeSet<Id>) -> Result<()> {
        let mut review = Review::new(self);
        review.retaining_rows = true;
        for check in &mut review.entries {
            if groups.contains(&check.entry.qualifier) {
                check.blocked = None;
            }
        }
        let review = review.check(self);
        for q in groups {
            let i = *review
                .by_q
                .get(q)
                .context("Нет пользовательского классификатора")?;
            let c = &review.entries[i];
            if let Some(reason) = &c.blocked {
                bail!("«{}». {reason}", c.entry.name);
            }
            ensure!(
                c.entry.node.is_some(),
                "Проверьте положение «{}» в дереве",
                c.entry.name
            );
        }
        Ok(())
    }

    /// Review every table in tree order, including folded or filtered rows.
    pub fn catalog_removals(&self) -> Vec<CatalogCheck> {
        Review::new(self).check(self).entries
    }

    /// Retire the entire selection or nothing. The attribute definitions
    /// remain in the project, even when the last table using one is gone.
    pub fn delete_catalogs(&mut self, ids: &BTreeSet<Id>) -> Result<()> {
        ensure!(!ids.is_empty(), "Отметьте классификаторы");
        let review = Review::new(self).check(self);
        let mut nodes = BTreeSet::new();
        for q in ids {
            let &i = review
                .by_q
                .get(q)
                .with_context(|| format!("Нет пользовательского классификатора #{q}"))?;
            let check = &review.entries[i];
            if let Some(why) = &check.blocked {
                bail!("«{}». {why}", check.entry.name);
            }
            nodes.extend(check.entry.node);
        }
        let mut copy = self.db.clone();
        if !nodes.is_empty() {
            let mut links = BTreeMap::new();
            for level in review.siblings {
                let mut last = -1;
                for id in level {
                    if nodes.contains(&id) {
                        links.insert(id, last);
                    } else {
                        last = id;
                    }
                }
            }
            ensure!(
                links.len() == nodes.len(),
                "Не удалось определить положение в дереве"
            );
            for row in copy.edit("hierarchicals") {
                if let Some(&v) = links.get(&row.id(PREV)) {
                    row.set(PREV, v);
                }
            }
            copy.remove_elements(&nodes);
        }
        for &q in ids {
            if copy.table_view_bytes(q).is_some() {
                copy.remove_file(&hierarchy::path(q))?;
            }
        }
        copy.clear_history_settings(ids)?;
        copy.edit("qualifiers_attributes")
            .retain(|r| !ids.contains(&r.qualifier()));
        copy.edit("qualifiers")
            .retain(|r| !ids.contains(&r.qualifier()));
        self.db = copy;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ambiguous_order_or_branch_history_blocks_the_entire_change() {
        let mut p = Project::demo();
        let a = p.add_catalog("Заявки").unwrap();
        let b = p.add_catalog("Перечень").unwrap();
        let left = p.db.qualifier_node(TREE, a).unwrap();
        let right = p.db.qualifier_node(TREE, b).unwrap();
        let mut cycle = p.clone();
        cycle
            .db
            .edit("hierarchicals")
            .iter_mut()
            .find(|r| r.element() == left)
            .unwrap()
            .set(PREV, right);
        for id in [a, b] {
            let check = cycle
                .catalog_removals()
                .into_iter()
                .find(|c| c.entry.qualifier == id)
                .unwrap();
            assert!(check.blocked.is_some());
            assert!(cycle.delete_catalogs(&BTreeSet::from([id])).is_err());
        }
        let mut history = p.clone();
        history
            .db
            .edit("hierarchicals")
            .iter_mut()
            .find(|r| r.element() == right)
            .unwrap()
            .set("VALUE_BRANCH_ID", 3);
        assert!(history.delete_catalogs(&BTreeSet::from([a])).is_err());
        let mut link = p.clone();
        link.db
            .edit("element_lists")
            .iter_mut()
            .find(|r| r.id("ELEMENT1_ID") == left)
            .unwrap()
            .set("VALUE_BRANCH_ID", 3);
        assert!(link.delete_catalogs(&BTreeSet::from([a])).is_err());
        p.delete_catalogs(&BTreeSet::from([a, b])).unwrap();
        assert!(p.catalogs().is_empty());
    }
}
