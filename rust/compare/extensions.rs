//! Expose changes to unrecognized modules in the version viewer and
//! publication preview without interpreting private data or running a plugin.
use super::{Database, Kind, Record, Records, Result, Set, file_summary};
use crate::storage::BASE;

impl Records {
    pub(super) fn extensions(&mut self, db: &Database) -> Result<()> {
        let mut known = Set::from(["data/sequences.xml", "data/application_metadata.xml"]);
        for (name, table) in &db.tables {
            known.insert(table.path.as_str());
            if BASE.tables.contains_key(name) {
                continue;
            }
            let mut item = Record::new(name, &table.path, None);
            item.put("Путь", &table.path);
            item.put("Столбцов", table.fields.len());
            item.put("Записей", table.rows().len());
            let bytes = table.snapshot(db)?;
            item.put("XML целиком", file_summary(&bytes));
            self.all.insert((Kind::Extension, name.clone()), item);
        }
        for (path, data) in &db.streams {
            if path.starts_with("data/") && !known.contains(path.as_str()) {
                let mut item = Record::new(path, "Данные модуля", None);
                item.put("Содержимое", file_summary(data));
                self.all.insert((Kind::Extension, path.clone()), item);
            }
        }
        Ok(())
    }
}
