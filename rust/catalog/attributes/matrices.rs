//! Edit native ElementList definitions. System fields and ordinary scalar
//! fields are never eligible. Retire both ends, labels and tree metadata
//! together, retaining the classifier records themselves.
use super::*;

const PROPS: &str = "element_list_properties";
const LINKS: &str = "element_lists";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MatrixInfo {
    pub attribute: Id,
    pub name: String,
    pub left: Id,
    pub right: Id,
    pub links: usize,
    pub tagged: usize,
}

fn user_definition(r: &Row) -> bool {
    r.live()
        && !r.flag("ATTRIBUTE_SYSTEM")
        && r.get("ATTRIBUTE_TYPE_NAME") == "ElementList"
        && r.get("ATTRIBUTE_TYPE_PLUGIN_NAME") == "Core"
}

impl Database {
    pub fn matrix_info(&self) -> Vec<MatrixInfo> {
        let mut totals = BTreeMap::<Id, (usize, usize)>::new();
        for r in self.rows(LINKS).iter().filter(|r| r.live()) {
            let counts = totals.entry(r.attr()).or_default();
            counts.0 += 1;
            counts.1 += usize::from(!r.get("CONNECTION_TYPE").is_empty());
        }
        self.rows(PROPS)
            .iter()
            .filter(|r| r.live())
            .filter_map(|r| {
                let a = r.attr();
                let field = self.attribute(a).filter(|r| user_definition(r))?;
                let (links, tagged) = totals.get(&a).copied().unwrap_or_default();
                Some(MatrixInfo {
                    attribute: a,
                    name: field.get("ATTRIBUTE_NAME").to_owned(),
                    left: r.id("QUALIFIER1"),
                    right: r.id("QUALIFIER2"),
                    links,
                    tagged,
                })
            })
            .collect()
    }
    pub(crate) fn matrix_definition(&self, a: Id) -> Result<&Row> {
        let mut definitions = self.rows("attributes").iter().filter(|r| r.attr() == a);
        let field = definitions.next().context("Матрица не найдена")?;
        ensure!(
            definitions.next().is_none() && user_definition(field),
            "Не удалось однозначно определить пользовательскую матрицу #{a}"
        );
        check_branch(field, "attributes")?;
        let mut configs = self.rows(PROPS).iter().filter(|r| r.attr() == a);
        let config = configs.next().context("Нет свойств матрицы")?;
        ensure!(configs.next().is_none(), "Свойства матрицы повторяются");
        check_branch(config, PROPS)?;
        Ok(config)
    }

    pub fn matrix_labels(&self, a: Id) -> Vec<String> {
        self.rows(PROPS)
            .iter()
            .find(|r| r.live() && r.attr() == a)
            .map(|r| {
                r.get("CONNECTION_TYPES")
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn configure_matrix(&mut self, a: Id, name: &str, labels: &[String]) -> Result<()> {
        self.matrix_definition(a)?;
        let name = name.trim();
        ensure!(
            !name.is_empty() && !name.chars().any(char::is_control),
            "Укажите название матрицы в одну строку"
        );
        let labels = labels.iter().map(|s| s.trim()).collect::<Vec<_>>();
        let mut used = BTreeSet::new();
        for &s in &labels {
            ensure!(
                !s.is_empty() && !s.chars().any(char::is_control),
                "Для каждой метки нужна одна непустая строка"
            );
            ensure!(used.insert(s.to_lowercase()), "Метка «{s}» повторяется");
        }
        let old = self
            .attribute(a)
            .context("Нет матрицы")?
            .get("ATTRIBUTE_NAME");
        let mut next = self.clone();
        if old != name {
            ensure!(
                !self.matrix_info().iter().any(
                    |m| m.attribute != a && m.name.trim().to_lowercase() == name.to_lowercase()
                ),
                "Такое название матрицы уже есть"
            );
            self.check_field_references(None, a, old)?;
            next.rename_attribute(a, name)?;
        }
        if self.matrix_labels(a) != labels {
            if !next
                .tables
                .get(PROPS)
                .is_some_and(|t| t.fields.iter().any(|f| f == "CONNECTION_TYPES"))
            {
                next.expand_schema()?;
            }
            let row = next
                .edit(PROPS)
                .iter_mut()
                .find(|r| r.attr() == a && r.live())
                .context("Матрица не найдена")?;
            if labels.is_empty() {
                row.clear("CONNECTION_TYPES")
            } else {
                row.set("CONNECTION_TYPES", labels.join("\n"))
            }
        }
        *self = next;
        Ok(())
    }

    fn remove_one_matrix(&mut self, a: Id) -> Result<()> {
        let config = self.matrix_definition(a)?;
        let (left, right) = (config.id("QUALIFIER1"), config.id("QUALIFIER2"));
        let name = self
            .attribute(a)
            .context("Нет матрицы")?
            .get("ATTRIBUTE_NAME")
            .to_owned();
        let endpoints = BTreeSet::from([left, right]);
        for q in &endpoints {
            ensure!(
                self.qualifier(*q)
                    .is_some_and(|r| !r.flag("QUALIFIER_SYSTEM")),
                "Нет обычного классификатора #{q}"
            );
        }
        let mut attached = BTreeSet::new();
        for row in self
            .rows("qualifiers_attributes")
            .iter()
            .filter(|r| r.attr() == a)
        {
            check_branch(row, "qualifiers_attributes")?;
            ensure!(
                !row.flag("ATTRIBUTE_SYSTEM")
                    && endpoints.contains(&row.qualifier())
                    && attached.insert(row.qualifier()),
                "Найдена лишняя привязка матрицы"
            );
        }
        ensure!(
            attached == endpoints,
            "У матрицы есть неполная привязка к таблицам"
        );
        let mut pairs = BTreeSet::new();
        for row in self.rows(LINKS).iter().filter(|r| r.attr() == a) {
            check_branch(row, LINKS)?;
            let pair = (row.id("ELEMENT1_ID"), row.id("ELEMENT2_ID"));
            ensure!(
                self.element(pair.0).is_some_and(|r| r.qualifier() == left)
                    && self.element(pair.1).is_some_and(|r| r.qualifier() == right)
                    && pairs.insert(pair),
                "В матрице есть повторная или повреждённая связь"
            );
        }
        for q in endpoints {
            let remaining = self
                .columns(q)
                .into_iter()
                .map(Row::attr)
                .filter(|&id| id != a)
                .collect::<Vec<_>>();
            ensure!(
                !remaining.is_empty(),
                "Классификатор #{q} останется без полей"
            );
            for row in self
                .rows("qualifiers_attributes")
                .iter()
                .filter(|r| r.qualifier() == q)
            {
                check_branch(row, "qualifiers_attributes")?;
            }
            self.edit("qualifiers_attributes")
                .retain(|r| r.qualifier() != q || r.attr() != a);
            self.set_column_order(q, &remaining)?;
            self.unlink_field_node(q, a)?;
        }
        self.edit(PROPS).retain(|r| r.attr() != a);
        self.edit(LINKS).retain(|r| r.attr() != a);
        let node = self.retirement(a, &name)?;
        self.retire_definition(a, node)
    }

    fn without_matrices(&self, selection: &BTreeSet<Id>) -> Result<Self> {
        ensure!(!selection.is_empty(), "Выберите хотя бы одну матрицу");
        let mut out = self.clone();
        for &a in selection {
            out.remove_one_matrix(a)
                .with_context(|| format!("Нельзя удалить матрицу #{a}"))?;
        }
        Ok(out)
    }
    pub fn check_matrix_removal(&self, selection: &BTreeSet<Id>) -> Result<()> {
        self.without_matrices(selection).map(|_| ())
    }
    pub fn delete_matrices(&mut self, selection: &BTreeSet<Id>) -> Result<()> {
        *self = self.without_matrices(selection)?;
        Ok(())
    }
}
