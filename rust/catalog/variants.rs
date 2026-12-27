//! Ordered Variant dictionaries. Ramus stores the stable option ID on
//! each element and the presentation order only on variant_properties.
use super::*;

const OPTIONS: &str = "variant_properties";
const VALUES: &str = "variants";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariantOption {
    /// None means a new entry. IDs are local to the attribute.
    pub id: Option<Id>,
    pub value: String,
}
impl VariantOption {
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            id: None,
            value: value.into(),
        }
    }
}
impl Database {
    fn option_rows(&self, attr: Id) -> impl Iterator<Item = &Row> {
        self.rows(OPTIONS)
            .iter()
            .filter(move |r| r.id("ATTRIBUTE") == attr)
    }
    fn option_cells(&self, attr: Id) -> impl Iterator<Item = &Row> {
        self.rows(VALUES).iter().filter(move |r| r.attr() == attr)
    }
    pub fn variant_options(&self, attr: Id) -> Vec<VariantOption> {
        let mut rows = self
            .option_rows(attr)
            .filter(|r| r.live())
            .collect::<Vec<_>>();
        rows.sort_by_key(|r| r.id("POSITION"));
        rows.into_iter()
            .map(|r| VariantOption {
                id: Some(r.id("VARIANT_ID")),
                value: r.get("VALUE").to_owned(),
            })
            .collect()
    }
    pub fn variant_usage(&self, attr: Id) -> BTreeMap<Id, usize> {
        let mut counts = BTreeMap::new();
        for r in self.option_cells(attr).filter(|r| r.live()) {
            *counts.entry(r.id("VARIANT_ID")).or_default() += 1;
        }
        counts
    }
    fn last_option_id(&self, attr: Id) -> Id {
        // Include dangling references from old projects. Assigning their
        // number to a new option would silently reinterpret an existing cell.
        self.option_rows(attr)
            .chain(self.option_cells(attr))
            .map(|r| r.id("VARIANT_ID"))
            .max()
            .unwrap_or(-1)
    }
    fn insert_option(&mut self, attr: Id, id: Id, position: Id, value: &str) {
        self.push(
            OPTIONS,
            row! {"ATTRIBUTE":attr,"VARIANT_ID":id,"VALUE":value,"POSITION":position},
        );
    }
    pub(super) fn variant_for_value(&mut self, attr: Id, value: &str) -> Result<Id> {
        let mut position = 0;
        for r in self.option_rows(attr) {
            if r.live() && r.get("VALUE") == value {
                return Ok(r.id("VARIANT_ID"));
            }
            check_branch(r, OPTIONS)?;
            position = position.max(r.id("POSITION").saturating_add(1));
        }
        ensure!(
            position <= i32::MAX as Id,
            "В списке слишком много вариантов"
        );
        let id = self
            .last_option_id(attr)
            .checked_add(1)
            .context("Исчерпаны номера вариантов")?;
        self.insert_option(attr, id, position, value);
        Ok(id)
    }
    /// Validate the complete edit before writing. Used entries can be
    /// renamed in place but never deleted. Keep any vendor-specific fields.
    pub fn set_variant_options(&mut self, attr: Id, items: &[VariantOption]) -> Result<()> {
        ensure!(
            self.kind(attr) == "Variant",
            "Выберите атрибут типа «Набор вариантов»"
        );
        ensure!(
            items.len() <= i32::MAX as usize,
            "В списке слишком много вариантов"
        );
        if self.variant_options(attr) == items {
            return Ok(());
        }
        let mut old = BTreeMap::new();
        for row in self.option_rows(attr) {
            check_branch(row, OPTIONS)?;
            let id = row.id("VARIANT_ID");
            ensure!(
                id >= 0 && old.insert(id, row.get("VALUE")).is_none(),
                "У варианта отсутствует или повторяется номер"
            );
        }
        let mut max = self.last_option_id(attr);
        let mut names = BTreeSet::new();
        let mut retained = BTreeMap::new();
        let mut added = Vec::new();
        for (i, item) in items.iter().enumerate() {
            ensure!(
                !item.value.trim().is_empty(),
                "Вариант {} не заполнен",
                i + 1
            );
            ensure!(
                names.insert(&item.value),
                "Повторяется вариант «{}»",
                item.value
            );
            if let Some(id) = item.id {
                ensure!(old.contains_key(&id), "Номер варианта #{id} не найден");
                ensure!(
                    retained.insert(id, (i, item.value.as_str())).is_none(),
                    "Номер варианта #{id} повторяется"
                );
            } else {
                max = max.checked_add(1).context("Исчерпаны номера вариантов")?;
                added.push((max, i as Id, item.value.as_str()));
            }
        }
        let mut changed = Vec::new();
        for row in self.option_cells(attr) {
            let id = row.id("VARIANT_ID");
            let Some(&label) = old.get(&id) else {
                continue;
            };
            let Some(&(_, replacement)) = retained.get(&id) else {
                bail!(
                    "Вариант «{label}» ещё используется в записи #{}. Сначала выберите другое значение.",
                    row.element()
                );
            };
            if label != replacement {
                check_branch(row, VALUES)?;
                changed.push((row.element(), attr));
            }
        }
        self.update_sources(&changed, |db| {
            db.edit(OPTIONS).retain_mut(|r| {
                if r.id("ATTRIBUTE") != attr {
                    return true;
                }
                let Some(&(i, value)) = retained.get(&r.id("VARIANT_ID")) else {
                    return false;
                };
                r.set("POSITION", i);
                r.set("VALUE", value);
                true
            });
            for (id, pos, value) in added {
                db.insert_option(attr, id, pos, value);
            }
            Ok(())
        })
    }
}
