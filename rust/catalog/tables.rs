//! A nested Ramus table has one system qualifier. Its data columns are
//! shared attributes, so choosing the column must not clone the attribute
//! or copy the values from the parent record.
use super::*;

impl Database {
    pub fn table_fields(&self) -> impl Iterator<Item = &Row> {
        self.rows("attributes").iter().filter(|r| {
            let kind = r.get("ATTRIBUTE_TYPE_NAME");
            r.live()
                && !r.flag("ATTRIBUTE_SYSTEM")
                && r.get("ATTRIBUTE_TYPE_PLUGIN_NAME") == "Core"
                && !matches!(kind, "Table" | "ElementList")
                && KINDS.iter().any(|k| k.0 == kind)
        })
    }

    fn validate_table_fields(&self, columns: &[Id]) -> Result<()> {
        ensure!(!columns.is_empty(), "Выберите хотя бы один столбец");
        let choices = self
            .table_fields()
            .map(|r| (r.attr(), r))
            .collect::<BTreeMap<_, _>>();
        let mut names = BTreeSet::new();
        for a in columns {
            let row = choices
                .get(a)
                .context("Столбец недоступен для строк таблицы")?;
            check_branch(row, "attributes")?;
            let name = row.get("ATTRIBUTE_NAME");
            ensure!(
                names.insert(name),
                "Название «{name}» повторяется. Выберите один из столбцов."
            );
        }
        Ok(())
    }
}

impl Project {
    // The branch copier fills the schema in its second pass. Starting with an
    // implicit label would add an extra column to tables that don't have it.
    pub(crate) fn table_shell(&mut self, q: Id, name: &str) -> Result<Id> {
        self.create_column(q, name, "Table", -1, Some(&[]))
    }

    /// Set up a new table with exactly the selected fields, in that order.
    /// No implicit name column is needed for a row in a subtable.
    pub fn add_table(&mut self, q: Id, name: &str, columns: &[Id]) -> Result<Id> {
        self.db.validate_table_fields(columns)?;
        self.create_column(q, name, "Table", -1, Some(columns))
    }
}
