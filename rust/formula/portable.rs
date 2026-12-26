//! Schema 4 stores column rules as ordinary Eval attributes. Individual
//! cell rules live in separate SQL tables, which the original YAML exporter
//! omits. Keep them as a versioned property stream when saving a directory.
use super::references::Cell;
use crate::{Database, Row};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const FILE: &str = "properties/tamus-cell-formulas-v1.json";
#[derive(Serialize, Deserialize)]
struct Entry {
    cell: Cell,
    automatic: bool,
    formula: String,
    sources: BTreeSet<Cell>,
}
impl Database {
    pub(crate) fn retain_cell_rules(&mut self) -> Result<()> {
        if self.rows("formulas").is_empty() {
            return Ok(());
        }
        ensure!(
            self.file(FILE).is_none(),
            "Занято имя служебного потока {FILE}"
        );
        let mut sources = BTreeMap::<Cell, BTreeSet<Cell>>::new();
        for r in self.rows("formula_dependences") {
            sources
                .entry((r.element(), r.attr()))
                .or_default()
                .insert((r.id("SOURCE_ELEMENT_ID"), r.id("SOURCE_ATTRIBUTE_ID")));
        }
        let mut list = self
            .rows("formulas")
            .iter()
            .map(|r| {
                let cell = (r.element(), r.attr());
                Entry {
                    cell,
                    formula: r.get("FORMULA").into(),
                    automatic: r.flag("AUTORECALCULATE"),
                    sources: sources.remove(&cell).unwrap_or_default(),
                }
            })
            .collect::<Vec<_>>();
        list.sort_by_key(|r| r.cell);
        let mut bytes = serde_json::to_vec_pretty(&list)?;
        bytes.push(b'\n');
        self.put_file(FILE, bytes)
    }

    pub(crate) fn restore_cell_rules(&mut self) -> Result<()> {
        if !self.rows("formulas").is_empty() {
            return Ok(());
        }
        let Some(file) = self.file(FILE) else {
            return Ok(());
        };
        let rules: Vec<Entry> =
            serde_json::from_slice(file).context("Не удалось прочитать формулы ячеек Tamus")?;
        let elements = self
            .rows("elements")
            .iter()
            .map(Row::element)
            .collect::<BTreeSet<_>>();
        let attrs = self
            .rows("attributes")
            .iter()
            .map(Row::attr)
            .collect::<BTreeSet<_>>();
        let mut seen = BTreeSet::new();
        for rule in rules {
            let (id, attr) = rule.cell;
            ensure!(
                seen.insert(rule.cell) && elements.contains(&id) && attrs.contains(&attr),
                "Неизвестная или повторная ячейка E{id}A{attr}"
            );
            self.insert_cell_formula(id, attr, &rule.formula, rule.automatic, &rule.sources);
        }
        self.remove_file(FILE)
    }
}
