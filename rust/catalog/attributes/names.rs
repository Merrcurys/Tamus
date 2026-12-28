//! Ramus reads its column list from qualifiers_attributes but the properties
//! dialog follows QualifierAttributes links between two service trees.
use super::*;

const TREE: &str = "QualifiersQualifier";
const FIELDS: &str = "AttributesQualifier";
const LINKS: &str = "QualifierAttributes";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameRow {
    pub id: Id,
    pub before: String,
    pub after: String,
    pub empty: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamePlan {
    pub previous: Id,
    pub field: Id,
    pub rows: Vec<NameRow>,
    pub missing: usize,
    pub repeated: usize,
    pub repairs: usize,
}

impl Database {
    fn missing_field_links(&self, q: Id) -> Vec<(Id, Option<Id>)> {
        let map = self.attribute_tree_index(FIELDS, "AttributeId");
        let links = self.attr(LINKS);
        let owner = self.qualifier_node(TREE, q);
        let linked = self
            .rows("element_lists")
            .iter()
            .filter(|r| r.attr() == links && Some(r.id("ELEMENT1_ID")) == owner && r.live())
            .map(|r| r.id("ELEMENT2_ID"))
            .collect::<BTreeSet<_>>();
        self.columns(q)
            .into_iter()
            .map(Row::attr)
            .map(|a| (a, map.get(&a).copied()))
            .filter(|(_, node)| node.is_none_or(|id| !linked.contains(&id)))
            .collect()
    }
    pub fn name_fields(&self, q: Id) -> Vec<&Row> {
        self.columns(q)
            .into_iter()
            .filter(|r| {
                !r.flag("ATTRIBUTE_SYSTEM")
                    && matches!(
                        (
                            r.get("ATTRIBUTE_TYPE_PLUGIN_NAME"),
                            r.get("ATTRIBUTE_TYPE_NAME")
                        ),
                        ("Core", "Text") | ("IDEF0", "DFDSName")
                    )
            })
            .collect()
    }
    pub(crate) fn unlink_field_node(&mut self, q: Id, a: Id) -> Result<()> {
        if let Some(node) = self.qualifier_node(TREE, q)
            && let Some(&field) = self.attribute_tree_index(FIELDS, "AttributeId").get(&a)
        {
            let link = self.attr(LINKS);
            let mut found = false;
            for r in self.rows("element_lists").iter().filter(|r| {
                r.attr() == link && r.id("ELEMENT1_ID") == node && r.id("ELEMENT2_ID") == field
            }) {
                check_branch(r, "element_lists")?;
                found = true;
            }
            if found {
                self.link(link, node, field, None)?;
            }
        }
        Ok(())
    }
}

impl Project {
    pub(in crate::catalog) fn new_attribute_node(&mut self, a: Id) -> Result<Id> {
        let r = self.db.attribute(a).context("Нет определения поля")?;
        let name = r.get("ATTRIBUTE_NAME").to_string();
        let kind = format!(
            "{}.{}",
            r.get("ATTRIBUTE_TYPE_PLUGIN_NAME"),
            r.get("ATTRIBUTE_TYPE_NAME")
        );
        let group = self.db.system(FIELDS);
        ensure!(
            group >= 0 && self.db.attr("AttributeId") >= 0,
            "Нет служебного списка атрибутов"
        );
        let prev = self.db.children(group, -1).last().copied().unwrap_or(-1);
        let node = self.allocate();
        self.db.put_element(node, group, &name, -1, prev);
        self.db.set_simple("longs", node, "AttributeId", a);
        self.db.set_simple("texts", node, "AttributeTypeName", kind);
        Ok(node)
    }
    // Only on explicit edits to this classifier, never on a read/save.
    pub(crate) fn bind_catalog_fields(&mut self, q: Id) -> Result<()> {
        let missing = self.db.missing_field_links(q);
        if missing.is_empty() {
            return Ok(());
        }
        let node = if let Some(id) = self.db.qualifier_node(TREE, q) {
            id
        } else {
            let name = self
                .db
                .qualifier(q)
                .context("Нет классификатора")?
                .get("QUALIFIER_NAME")
                .to_owned();
            self.tree_entry(TREE, q, &name, -1)
        };
        let mut pairs = Vec::new();
        for (attr, existing) in missing {
            let id = match existing {
                Some(id) => id,
                None => self.new_attribute_node(attr)?,
            };
            pairs.push((node, id));
        }
        self.db.link_many(self.db.attr(LINKS), &pairs, Some(""))
    }

    /// The displayed title can change without rewriting every text column
    /// or any foreign key. Empty source values need an explicit choice.
    pub fn plan_catalog_name(&self, q: Id, field: Id) -> Result<NamePlan> {
        let db = &self.db;
        let group = self
            .catalogs()
            .into_iter()
            .find(|r| r.qualifier() == q)
            .context("Выберите пользовательский классификатор")?;
        ensure!(
            !db.is_catalog_group(q),
            "Выберите классификатор внутри группы"
        );
        check_branch(group, "qualifiers")?;
        let previous = group.id("ATTRIBUTE_FOR_NAME");
        let columns = db.name_fields(q);
        ensure!(
            columns.iter().any(|r| r.attr() == field),
            "Название должно быть текстовым полем этого классификатора"
        );
        ensure!(
            previous < 0 || columns.iter().any(|r| r.attr() == previous),
            "Неизвестный тип исходного названия"
        );
        for r in db
            .rows("qualifiers_attributes")
            .iter()
            .filter(|r| r.qualifier() == q)
        {
            check_branch(r, "qualifiers_attributes")?;
        }
        let mut rows = Vec::new();
        let mut missing = 0;
        let mut repeated = 0;
        let mut labels = BTreeSet::new();
        let mut ids = BTreeSet::new();
        for row in db.rows("elements").iter().filter(|r| r.qualifier() == q) {
            check_branch(row, "elements")?;
            let id = row.element();
            ensure!(ids.insert(id), "Повторяется номер записи #{id}");
            let before = row.get("ELEMENT_NAME").to_string();
            let after = if previous == field {
                before.clone()
            } else {
                db.cell(id, field)
            };
            let empty = after.trim().is_empty();
            if empty {
                missing += 1;
            }
            let effective = if empty { &before } else { &after };
            if !labels.insert(effective.trim().to_lowercase()) {
                repeated += 1;
            }
            rows.push(NameRow {
                id,
                before,
                after,
                empty,
            });
        }
        for table in ["texts", "dfds_names"] {
            let mut seen = BTreeSet::new();
            for cell in db.rows(table).iter().filter(|r| {
                ids.contains(&r.element()) && (r.attr() == field || r.attr() == previous)
            }) {
                check_branch(cell, table)?;
                ensure!(
                    seen.insert((cell.element(), cell.attr())),
                    "Повторяется значение названия у записи #{}",
                    cell.element()
                );
            }
        }
        let repairs = db.missing_field_links(q).len();
        Ok(NamePlan {
            previous,
            field,
            rows,
            missing,
            repeated,
            repairs,
        })
    }

    pub fn set_catalog_name_field(&mut self, q: Id, field: Id, fill_empty: bool) -> Result<()> {
        use crate::formula::Target;
        let plan = self.plan_catalog_name(q, field)?;
        if plan.previous == field && plan.repairs == 0 {
            return Ok(());
        }
        let mut copy = self.clone();
        let db = &mut copy.db;
        if plan.previous != field {
            ensure!(
                fill_empty || plan.missing == 0,
                "Пустых названий {}. Заполните значения или разрешите перенос прежних названий.",
                plan.missing
            );
            let mut fill = BTreeSet::new();
            let mut titles = BTreeMap::new();
            for row in &plan.rows {
                if row.empty {
                    ensure!(
                        !row.before.trim().is_empty(),
                        "У записи #{} нет прежнего названия",
                        row.id
                    );
                    fill.insert(row.id);
                }
                titles.insert(
                    row.id,
                    if row.empty {
                        row.before.as_str()
                    } else {
                        row.after.as_str()
                    },
                );
            }
            if !fill.is_empty() {
                ensure!(
                    !db.formula_targets().into_iter().any(|target| match target {
                        Target::Cell { element, attribute } =>
                            attribute == field && fill.contains(&element),
                        Target::Column {
                            qualifier,
                            attribute,
                        } => qualifier == q && attribute == field,
                        Target::Table { .. } => false,
                    }),
                    "Пустое название вычисляется формулой. Сначала исправьте формулу."
                );
            }
            let mut order = db
                .columns(q)
                .iter()
                .map(|r| r.attr())
                .filter(|&id| id != field)
                .collect::<Vec<_>>();
            order.insert(0, field);
            db.set_column_order(q, &order)?;
            let previous = plan.previous;
            let source_table = if db.kind(previous) == "DFDSName" {
                "dfds_names"
            } else {
                "texts"
            };
            // Legacy rows may have a label only in ELEMENT_NAME. Materialise
            // it before that fallback starts referring to the new field.
            if previous >= 0 {
                let stored = db
                    .rows(source_table)
                    .iter()
                    .filter(|r| r.live() && r.attr() == previous)
                    .map(Row::element)
                    .collect::<BTreeSet<_>>();
                for row in plan
                    .rows
                    .iter()
                    .filter(|r| !stored.contains(&r.id) && !r.before.is_empty())
                {
                    db.put_primary_name(row.id, previous, &row.before);
                }
            }
            db.edit("qualifiers")
                .iter_mut()
                .find(|r| r.live() && r.qualifier() == q)
                .context("Нет классификатора")?
                .set("ATTRIBUTE_FOR_NAME", field);
            for row in db
                .edit("elements")
                .iter_mut()
                .filter(|r| r.qualifier() == q)
            {
                row.set("ELEMENT_NAME", titles[&row.element()]);
            }
            if !fill.is_empty() {
                let cells = fill.iter().map(|&id| (id, field)).collect::<Vec<_>>();
                db.update_sources(&cells, |db| {
                    for id in fill {
                        db.put_primary_name(id, field, titles[&id]);
                    }
                    Ok(())
                })?;
            }
        }
        if plan.repairs > 0 {
            copy.db.expand_schema()?;
            copy.bind_catalog_fields(q)?;
        }
        copy.refresh_titles();
        *self = copy;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_stored_only_as_element_labels_are_materialized_on_explicit_switch() {
        let mut p = Project::demo();
        let q = p.add_catalog("Реестр").unwrap();
        let name = p.db.columns(q)[0].attr();
        let code = p.add_column(q, "Артикул", "Text", -1).unwrap();
        let item = p.add_item(q, -1, "Лестница").unwrap();
        p.db.set_cell(item, code, "А8").unwrap();
        p.db.edit("texts")
            .retain(|r| r.element() != item || r.attr() != name);
        assert!(p.db.value("texts", item, name).is_none());
        let before = p.rsf().unwrap();
        let mut p = Project::from_rsf(&before).unwrap();
        assert_eq!(p.rsf().unwrap(), before);
        p.set_catalog_name_field(q, code, false).unwrap();
        assert_eq!(p.db.label(item), "А8");
        assert_eq!(p.db.cell(item, name), "Лестница");
        p.set_catalog_name_field(q, name, false).unwrap();
        assert_eq!(p.db.label(item), "Лестница");
        assert_eq!(p.db.cell(item, code), "А8");
    }
    #[test]
    fn missing_link_is_repaired_only_when_requested_and_only_in_the_current_classifier() {
        let mut p = Project::demo();
        let a = p.add_catalog("Заявки").unwrap();
        let b = p.add_catalog("Договоры").unwrap();
        let title = p.db.columns(a)[0].attr();
        let node = p.db.attribute_tree_index(FIELDS, "AttributeId")[&title];
        p.db.remove_elements(&BTreeSet::from([node]));
        let snapshot = p.rsf().unwrap();
        let mut p = Project::from_rsf(&snapshot).unwrap();
        assert_eq!(p.plan_catalog_name(a, title).unwrap().repairs, 1);
        assert_eq!(p.rsf().unwrap(), snapshot);
        p.set_catalog_name_field(a, title, false).unwrap();
        assert_eq!(p.plan_catalog_name(a, title).unwrap().repairs, 0);
        assert_eq!(p.plan_catalog_name(b, title).unwrap().repairs, 1);
        p.set_catalog_name_field(b, title, false).unwrap();
        assert_eq!(p.plan_catalog_name(b, title).unwrap().repairs, 0);
        let id = p.db.attr("AttributeId");
        assert_eq!(
            p.db.rows("longs")
                .iter()
                .filter(|r| r.attr() == id && r.id("VALUE") == title)
                .count(),
            1
        );
    }
    #[test]
    fn conflicting_versions_of_a_name_prevent_changes() {
        let mut p = Project::demo();
        let q = p.add_catalog("Договоры").unwrap();
        let id = p.add_item(q, -1, "Поставка").unwrap();
        let reference = p.add_column(q, "Номер", "Text", -1).unwrap();
        p.db.set_cell(id, reference, "А8").unwrap();
        let mut copy = p.db.value("texts", id, reference).unwrap().clone();
        copy.set("VALUE_BRANCH_ID", 2);
        p.db.push("texts", copy);
        let before = p.rsf().unwrap();
        assert!(p.set_catalog_name_field(q, reference, false).is_err());
        assert_eq!(p.rsf().unwrap(), before);
    }
}
