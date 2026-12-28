//! User columns on the system list of classifiers belong to the shortcut
//! nodes, not to the catalog records. The system name and hierarchy stay fixed.
use super::{
    BTreeMap, BTreeSet, Context, Database, Id, Project, Result, Row, attributes::reusable,
    check_branch, ensure, scalar,
};

const LIST: &str = "QualifiersQualifier";
const LINK: &str = "QualifierId";

impl Database {
    pub fn catalog_list_fields(&self) -> Vec<Id> {
        self.columns(self.system(LIST))
            .into_iter()
            .map(Row::attr)
            .collect()
    }
    pub fn list_field_options(&self) -> Vec<&Row> {
        let fields = self
            .catalog_list_fields()
            .into_iter()
            .collect::<BTreeSet<_>>();
        let mut rows = self
            .rows("attributes")
            .iter()
            .filter(|r| {
                !r.flag("ATTRIBUTE_SYSTEM")
                    && r.live()
                    && (fields.contains(&r.attr()) || reusable(r))
            })
            .collect::<Vec<_>>();
        rows.sort_by_cached_key(|r| super::name_key(r.get("ATTRIBUTE_NAME")));
        rows
    }
    pub fn editable_list_value(&self, a: Id) -> bool {
        self.attribute(a).is_some_and(reusable)
            && matches!(
                self.kind(a),
                "Text" | "Date" | "Double" | "Long" | "Boolean" | "Currency"
            )
    }
    fn checked_catalog_node(&self, q: Id) -> Result<Id> {
        let tree = self.system(LIST);
        let link = self.attr(LINK);
        ensure!(
            tree >= 0 && link >= 0,
            "Нет служебного списка классификаторов"
        );
        let mut links = self.rows("longs").iter().filter(|r| {
            r.attr() == link
                && r.id("VALUE") == q
                && self
                    .element(r.element())
                    .is_some_and(|e| e.qualifier() == tree)
        });
        let row = links
            .next()
            .context("У классификатора нет записи в системном списке")?;
        ensure!(
            links.next().is_none(),
            "У классификатора несколько записей в системном списке"
        );
        check_branch(row, "longs")?;
        let node = row.element();
        check_branch(
            self.element(node).context("Нет записи в списке")?,
            "elements",
        )?;
        ensure!(
            self.cell_rows("longs", node, link).len() == 1,
            "У записи несколько классификаторов"
        );
        Ok(node)
    }
}

impl Project {
    /// This is a separate attribute namespace. Never use a caller-supplied
    /// node ID and never detach a column which stores existing project data.
    pub fn set_catalog_list_fields(
        &mut self,
        q: Id,
        order: &[Id],
        values: &BTreeMap<Id, String>,
    ) -> Result<bool> {
        let db = &self.db;
        ensure!(
            self.catalogs().iter().any(|r| r.qualifier() == q),
            "Нужен пользовательский классификатор"
        );
        let tree = db.system(LIST);
        let node = db.checked_catalog_node(q)?;
        let system = db.qualifier(tree).context("Нет системного списка")?;
        check_branch(system, "qualifiers")?;
        let mut fixed = BTreeSet::from([system.id("ATTRIBUTE_FOR_NAME")]);
        let mut active = BTreeSet::new();
        for r in db
            .rows("qualifiers_attributes")
            .iter()
            .filter(|r| r.qualifier() == tree)
        {
            check_branch(r, "qualifiers_attributes")?;
            if r.flag("ATTRIBUTE_SYSTEM") {
                fixed.insert(r.attr());
            } else {
                ensure!(active.insert(r.attr()), "В списке есть повторяющиеся поля");
            }
        }
        let existing = db.catalog_list_fields();
        ensure!(
            existing.len() == active.len(),
            "В списке отсутствует описание одного из полей"
        );
        let allowed = db
            .list_field_options()
            .iter()
            .map(|r| r.attr())
            .collect::<BTreeSet<_>>();
        let mut selected = BTreeSet::new();
        for &a in order {
            ensure!(
                selected.insert(a) && !fixed.contains(&a) && allowed.contains(&a),
                "Проверьте выбранные поля списка"
            );
            check_branch(db.attribute(a).context("Нет атрибута")?, "attributes")?;
        }
        if !active.is_subset(&selected) {
            let counts = db.attribute_usage();
            for a in active.difference(&selected) {
                let field = db.attribute(*a).context("Нет атрибута")?;
                let name = field.get("ATTRIBUTE_NAME");
                ensure!(
                    reusable(field) && counts.get(a).and_then(|u| u.columns.get(&tree)) == Some(&0),
                    "Поле «{name}» может содержать значения списка. Сначала очистите их."
                );
            }
        }
        let mut changed = existing != order;
        let mut copy = db.clone();
        if changed {
            copy.edit("qualifiers_attributes").retain(|r| {
                r.qualifier() != tree || r.flag("ATTRIBUTE_SYSTEM") || selected.contains(&r.attr())
            });
            for &a in order {
                copy.associate(tree, a, false);
            }
            copy.set_column_order(tree, order)?;
        }
        for (&a, text) in values {
            ensure!(
                selected.contains(&a) && copy.editable_list_value(a),
                "Для этого поля недоступно изменение значения"
            );
            let table = scalar(copy.kind(a)).context("Тип поля не поддерживается")?;
            let cells = copy.cell_rows(table, node, a);
            ensure!(cells.len() <= 1, "У свойства несколько значений");
            if let Some(r) = cells.first() {
                check_branch(r, table)?;
            }
            if copy.cell(node, a) != *text {
                let name = copy
                    .attribute(a)
                    .context("Нет атрибута")?
                    .get("ATTRIBUTE_NAME")
                    .to_owned();
                copy.set_cell(node, a, text)
                    .with_context(|| format!("Поле «{name}»"))?;
                changed = true;
            }
        }
        if changed {
            self.db = copy;
        }
        Ok(changed)
    }
}
