//! Detaching an empty field and retiring its definition are separate edits.
//! Restrict both to data we can verify without interpreting foreign plugins.
use super::*;
use crate::formula::{Reference, Target};

impl Database {
    fn removable_field(&self, a: Id) -> Result<&str> {
        let field = self.attribute(a).context("Не найден атрибут")?;
        ensure!(
            reusable(field),
            "Здесь можно убрать только обычные пользовательские поля. У матриц и вложенных таблиц собственная структура."
        );
        let mut definitions = self.rows("attributes").iter().filter(|r| r.attr() == a);
        let definition = definitions.next().context("Нет описания поля")?;
        ensure!(
            definitions.next().is_none(),
            "Сохранено несколько версий поля"
        );
        check_branch(definition, "attributes")?;
        Ok(field.get("ATTRIBUTE_NAME"))
    }

    fn check_field_references(&self, q: Option<Id>, a: Id, label: &str) -> Result<()> {
        let in_scope = |group: Id| q.is_none_or(|id| id == group);
        let in_element = |id: Id| self.element(id).is_none_or(|r| in_scope(r.qualifier()));
        ensure!(
            !self
                .rows("qualifiers")
                .iter()
                .any(|r| in_scope(r.qualifier()) && r.id("ATTRIBUTE_FOR_NAME") == a),
            "«{label}» используется для названий записей"
        );
        ensure!(
            !self
                .rows("other_element_properties")
                .iter()
                .any(|r| in_scope(r.id("QUALIFIER")) && r.id("QUALIFIER_ATTRIBUTE") == a),
            "«{label}» используется для отображения ссылок"
        );
        for (table, t) in &self.tables {
            if !t.fields.iter().any(|f| f == "ELEMENT_ID")
                || !t.fields.iter().any(|f| f == "ATTRIBUTE_ID")
            {
                continue;
            }
            ensure!(
                !t.rows()
                    .iter()
                    .any(|r| r.attr() == a && in_element(r.element())),
                "У «{label}» есть сохранённые значения или история в «{table}». Для скрытия столбца используйте «Вид таблицы»."
            );
        }
        let stored_file = self
            .streams
            .keys()
            .map(String::as_str)
            .chain(self.rows("streams").iter().map(|r| r.get("STREAM_ID")))
            .filter_map(file_key)
            .any(|(id, field)| field == a && in_element(id));
        ensure!(
            !stored_file,
            "У «{label}» есть сохранённые файлы или описания"
        );
        ensure!(
            !self
                .rows("formula_dependences")
                .iter()
                .any(|r| r.id("SOURCE_ATTRIBUTE_ID") == a && in_element(r.id("SOURCE_ELEMENT_ID"))),
            "От «{label}» зависят формулы"
        );
        let rules = self.stored_rules();
        let library = crate::script::Library::load(self);
        for (target, source, _) in rules {
            let local = match target {
                Target::Cell { element, .. } => in_element(element),
                Target::Column { qualifier, .. } => in_scope(qualifier),
                Target::Table { table, .. } => in_scope(self.table_group(table)),
            };
            let expr = library
                .parse(source)
                .context("Нельзя проверить все ссылки в формулах")?;
            ensure!(
                !(local && target.attribute() == a
                    || expr.references().any(|reference| match reference {
                        Reference::Attribute(id) => local && id == a,
                        Reference::Cell(id, attr) => attr == a && in_element(id),
                        Reference::Table(table, attr) =>
                            attr == a && in_scope(self.table_group(table)),
                        Reference::Element => false,
                    })),
                "Поле «{label}» участвует в формуле"
            );
        }
        for r in self
            .rows("qualifiers")
            .iter()
            .filter(|v| v.live() && in_scope(v.qualifier()))
        {
            let views = self
                .table_hierarchies(r.qualifier())
                .context("Нельзя проверить сохранённые виды таблицы")?;
            ensure!(
                !views.views.iter().any(|view| view.fields.contains(&a)),
                "«{label}» входит в сохранённую иерархию по полям"
            );
        }
        for entry in self.charts().into_iter().filter(|e| !e.set) {
            let chart = self
                .chart(entry.id)
                .with_context(|| format!("Нельзя проверить график «{}»", entry.name))?;
            let uses = chart.sources.iter().any(|s| {
                in_scope(s.qualifier)
                    && (chart.key == a
                        || chart.values.contains(&a)
                        || s.attributes.contains(&a)
                        || s.filters.iter().any(|(filter, _)| *filter == a))
            });
            ensure!(!uses, "Поле «{label}» участвует в графике «{}»", entry.name);
        }
        for report in self.reports() {
            let used = if report.kind == "XML" {
                self.report_template(report.id)
                    .and_then(|t| t.has_field(label))
            } else {
                self.jssp(report.id)
                    .map(|src| src.contains(label) || mentions_number(src, a))
            }
            .with_context(|| format!("Не удалось проверить отчёт «{}»", report.name))?;
            ensure!(
                !used,
                "В отчёте «{}» найдено обращение к полю «{label}»",
                report.name
            );
        }
        Ok(())
    }

    /// Check all references before showing the confirmation and again at
    /// apply time. A non-empty column is never dropped as a side effect.
    pub fn check_column_detach(&self, q: Id, a: Id) -> Result<()> {
        let name = self.removable_field(a)?;
        let owner = self.qualifier(q).context("Не найдена таблица")?;
        check_branch(owner, "qualifiers")?;
        if owner.flag("QUALIFIER_SYSTEM") {
            ensure!(
                owner
                    .get("QUALIFIER_NAME")
                    .strip_prefix("TableQualifier_")
                    .and_then(|s| s.parse::<Id>().ok())
                    .is_some_and(|id| self.kind(id) == "Table" && self.table_group(id) == q),
                "Служебную таблицу менять нельзя"
            );
        }
        let cols = self.columns(q);
        ensure!(
            cols.iter().filter(|r| r.attr() == a).count() == 1,
            "Нет однозначной связи с таблицей"
        );
        self.check_field_references(Some(q), a, name)?;
        ensure!(
            cols.len() > 1,
            "В таблице должен остаться хотя бы один столбец"
        );
        for r in self
            .rows("qualifiers_attributes")
            .iter()
            .filter(|r| r.qualifier() == q)
        {
            check_branch(r, "qualifiers_attributes")?;
        }
        Ok(())
    }

    pub fn detach_column(&mut self, q: Id, a: Id) -> Result<()> {
        self.check_column_detach(q, a)?;
        let mut copy = self.clone();
        let order = self
            .columns(q)
            .into_iter()
            .map(Row::attr)
            .filter(|id| *id != a)
            .collect::<Vec<_>>();
        copy.edit("qualifiers_attributes")
            .retain(|r| r.qualifier() != q || r.attr() != a);
        copy.set_column_order(q, &order)?;
        if let Some(node) = self.qualifier_node("QualifiersQualifier", q)
            && let Some(&field) = self
                .attribute_tree_index("AttributesQualifier", "AttributeId")
                .get(&a)
        {
            let link = self.attr("QualifierAttributes");
            let mut found = false;
            for r in self.rows("element_lists").iter().filter(|r| {
                r.attr() == link && r.id("ELEMENT1_ID") == node && r.id("ELEMENT2_ID") == field
            }) {
                check_branch(r, "element_lists")?;
                found = true;
            }
            if found {
                copy.link(link, node, field, None)?;
            }
        }
        *self = copy;
        Ok(())
    }
}

fn mentions_number(source: &str, id: Id) -> bool {
    source
        .split(|c: char| !c.is_ascii_digit())
        .any(|n| !n.is_empty() && n.parse::<Id>() == Ok(id))
}

const OPTIONS: &[&str] = &[
    "currency_properties",
    "other_element_properties",
    "variant_properties",
];

impl Database {
    fn definition_node(&self, a: Id) -> Result<Option<Id>> {
        let group = self.system("AttributesQualifier");
        let key = self.attr("AttributeId");
        let mut nodes = self
            .rows("longs")
            .iter()
            .filter(|r| r.attr() == key && r.id("VALUE") == a)
            .map(Row::element);
        let Some(node) = nodes.next() else {
            return Ok(None);
        };
        ensure!(
            nodes.next().is_none() && self.element(node).is_some_and(|r| r.qualifier() == group),
            "Нет однозначной записи атрибута в дереве проекта"
        );
        ensure!(
            self.children(group, node).is_empty(),
            "У атрибута есть дочерние элементы"
        );
        let title = self
            .qualifier(group)
            .context("Нет дерева атрибутов")?
            .id("ATTRIBUTE_FOR_NAME");
        let kind = self.attr("AttributeTypeName");
        let hierarchy = self.attr("HierarchicalAttribute");
        for (table, t) in &self.tables {
            let refers = |row: &Row| {
                [
                    "OTHER_ELEMENT",
                    "ELEMENT1_ID",
                    "ELEMENT2_ID",
                    "SOURCE_ELEMENT_ID",
                    "OUNER_ID",
                    "OTHER_ELEMENT_ID",
                ]
                .iter()
                .any(|key| row.id(key) == node)
            };
            let owner = t.fields.iter().any(|f| f == "ELEMENT_ID");
            let refs = t.fields.iter().any(|f| {
                matches!(
                    f.as_str(),
                    "OTHER_ELEMENT"
                        | "ELEMENT1_ID"
                        | "ELEMENT2_ID"
                        | "SOURCE_ELEMENT_ID"
                        | "OUNER_ID"
                        | "OTHER_ELEMENT_ID"
                )
            });
            if !owner && !refs {
                continue;
            }
            for r in t.rows() {
                ensure!(!refs || !refers(r), "Запись атрибута связана с «{table}»");
                if !owner || r.element() != node {
                    continue;
                }
                check_branch(r, table)?;
                ensure!(
                    match table.as_str() {
                        "elements" => true,
                        "hierarchicals" => r.attr() == hierarchy,
                        "texts" => r.attr() == title || r.attr() == kind,
                        "longs" => r.attr() == key,
                        _ => false,
                    },
                    "Есть дополнительные свойства записи атрибута в «{table}»"
                );
            }
        }
        let prefix = format!("elements/{node}/");
        ensure!(
            !self
                .streams
                .keys()
                .map(String::as_str)
                .chain(self.rows("streams").iter().map(|r| r.get("STREAM_ID")))
                .any(|p| p.trim_start_matches('/').starts_with(&prefix)),
            "У записи атрибута есть вложенные файлы"
        );
        Ok(Some(node))
    }
    fn retired_node(&self, a: Id) -> Result<Option<Id>> {
        let name = self.removable_field(a)?;
        ensure!(
            !self
                .rows("qualifiers_attributes")
                .iter()
                .any(|r| r.attr() == a),
            "Сначала отсоедините «{name}» от всех таблиц"
        );
        self.check_field_references(None, a, name)?;
        for (table, t) in &self.tables {
            if table == "attributes" {
                continue;
            }
            if OPTIONS.contains(&table.as_str()) {
                for r in t.rows().iter().filter(|r| r.id("ATTRIBUTE") == a) {
                    check_branch(r, table)?;
                }
                continue;
            }
            if !t.fields.iter().any(|f| f.contains("ATTRIBUTE")) {
                continue;
            }
            ensure!(
                !t.rows().iter().any(|r| r.fields().any(|(key, value)| {
                    (key == "ATTRIBUTE"
                        || key == "QUALIFIER_ATTRIBUTE"
                        || key.ends_with("ATTRIBUTE_ID"))
                        && value.parse::<Id>() == Ok(a)
                })),
                "В «{table}» есть дополнительные сведения об атрибуте"
            );
        }
        let dependencies = [
            self.attr("ATTRIBUTE_EVAL_FUNCTION_DEPENDENCE_SOURCE_ATTRIBUTE"),
            self.attr("ATTRIBUTE_EVAL_DEPENDENCE_ATTRIBUTE"),
        ];
        ensure!(
            !self
                .rows("longs")
                .iter()
                .any(|r| dependencies.contains(&r.attr()) && r.id("VALUE") == a),
            "Сохранена зависимость от «{name}»"
        );
        self.definition_node(a)
    }

    pub fn check_attribute_removal(&self, a: Id) -> Result<()> {
        self.retired_node(a).map(|_| ())
    }

    /// Retire an unbound definition only, including its type configuration
    /// and the Ramus tree node. Rewire the successor without rewriting every
    /// sibling or resetting custom icon IDs in old files.
    pub fn delete_attribute(&mut self, a: Id) -> Result<()> {
        let node = self.retired_node(a)?;
        if let Some(id) = node {
            let key = self.attr("HierarchicalAttribute");
            let prev = self
                .value("hierarchicals", id, key)
                .map_or(-1, |r| r.id("PREVIOUS_ELEMENT_ID"));
            let next = |r: &Row| r.attr() == key && r.id("PREVIOUS_ELEMENT_ID") == id;
            for r in self.rows("hierarchicals").iter().filter(|r| next(r)) {
                check_branch(r, "hierarchicals")?;
                ensure!(
                    r.id("PARENT_ELEMENT_ID") == self.parent(id)
                        && self
                            .element(r.element())
                            .is_some_and(|e| e.qualifier() == self.system("AttributesQualifier")),
                    "Некорректная последовательность в дереве атрибутов"
                );
            }
            for r in self.edit("hierarchicals").iter_mut().filter(|r| next(r)) {
                r.set("PREVIOUS_ELEMENT_ID", prev);
            }
            self.remove_elements(&BTreeSet::from([id]));
        }
        for table in OPTIONS {
            if self.rows(table).iter().any(|r| r.id("ATTRIBUTE") == a) {
                self.edit(table).retain(|r| r.id("ATTRIBUTE") != a);
            }
        }
        self.edit("attributes").retain(|r| r.attr() != a);
        Ok(())
    }
}
