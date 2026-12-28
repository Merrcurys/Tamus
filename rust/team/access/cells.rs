//! Replay only ordinary value edits on classifiers granted by the server.
//! Never apply client-supplied rows or replace database tables. The caller
//! compares the entire reconstructed RSF with the submitted bytes.
use super::*;
use crate::{Row, formula::Target};

type Cell = (Id, Id);

struct Scope {
    items: BTreeMap<Id, Id>,
    columns: BTreeMap<(Id, Id), &'static str>,
    formulas: BTreeSet<Target>,
}
impl Scope {
    fn new(base: &Project, catalogs: &BTreeSet<Id>) -> Result<Self> {
        let known = base
            .catalogs()
            .into_iter()
            .map(Row::qualifier)
            .collect::<BTreeSet<_>>();
        ensure!(catalogs.is_subset(&known), Problem::Scope);
        let db = &base.db;
        let items = db
            .rows("elements")
            .iter()
            .filter(|r| r.live() && catalogs.contains(&r.qualifier()))
            .map(|r| (r.element(), r.qualifier()))
            .collect();
        let mut columns = BTreeMap::new();
        for r in db.rows("qualifiers_attributes") {
            if !r.live() || r.flag("ATTRIBUTE_SYSTEM") || !catalogs.contains(&r.qualifier()) {
                continue;
            }
            let a = r.attr();
            if !db
                .attribute(a)
                .is_some_and(|field| field.live() && !field.flag("ATTRIBUTE_SYSTEM"))
            {
                continue;
            }
            let table = match db.kind(a) {
                "Text" | "DFDSName" | "Boolean" | "Long" | "Double" | "Date" | "Currency"
                | "Variant" | "OtherElement" => {
                    crate::catalog::scalar(db.kind(a)).context(Problem::Scope)?
                }
                "HTMLText" => "Core/index.html",
                _ => continue,
            };
            columns.insert((r.qualifier(), a), table);
        }
        let formulas = db.formula_targets().into_iter().collect();
        Ok(Self {
            items,
            columns,
            formulas,
        })
    }
    fn editable(&self, (element, attribute): Cell, table: &str) -> bool {
        let Some(&qualifier) = self.items.get(&element) else {
            return false;
        };
        self.columns.get(&(qualifier, attribute)) == Some(&table)
            && !self.formulas.contains(&Target::Cell { element, attribute })
            && !self.formulas.contains(&Target::Column {
                qualifier,
                attribute,
            })
    }
}

// Read the candidate value using the *original* column type. Dictionary
// edits and relationship changes must never be smuggled in via a label.
fn input(base: &Database, row: &Row) -> Result<String> {
    Ok(match base.kind(row.attr()) {
        "DFDSName" => row.get("SHORT_NAME").to_owned(),
        "Boolean" => {
            if row.flag("VALUE") {
                "1".into()
            } else {
                "0".into()
            }
        }
        "OtherElement" => {
            let id = row.id("OTHER_ELEMENT");
            ensure!(base.element(id).is_some_and(Row::live), Problem::Scope);
            format!("#{id}")
        }
        "Variant" => base
            .rows("variant_properties")
            .iter()
            .find(|v| {
                v.live()
                    && v.id("ATTRIBUTE") == row.attr()
                    && v.id("VARIANT_ID") == row.id("VARIANT_ID")
            })
            .context(Problem::Scope)?
            .get("VALUE")
            .to_owned(),
        _ => row.get("VALUE").to_owned(),
    })
}

fn values(
    scope: &Scope,
    base: &Database,
    next: &Database,
    table: &str,
    changes: &mut Vec<(Cell, String)>,
) -> Result<()> {
    let rows = |r: &&Row| r.live() && scope.editable((r.element(), r.attr()), table);
    let mut before = BTreeMap::new();
    for r in base.rows(table).iter().filter(rows) {
        ensure!(
            before.insert((r.element(), r.attr()), r).is_none(),
            Problem::Scope
        );
    }
    // Preserve insertion order for newly filled cells, even after sorting
    // the grid differently. Existing rows keep their original positions.
    let mut seen = BTreeSet::new();
    for new in next.rows(table).iter().filter(rows) {
        let key = (new.element(), new.attr());
        ensure!(seen.insert(key), Problem::Scope);
        if before.remove(&key) != Some(new) {
            changes.push((key, input(base, new)?));
        }
    }
    changes.extend(before.into_keys().map(|k| (k, String::new())));
    Ok(())
}

fn descriptions(
    scope: &Scope,
    base: &Database,
    next: &Database,
    changes: &mut Vec<(Cell, String)>,
) -> Result<()> {
    let mut seen = BTreeSet::new();
    for (path, _) in base.files().chain(next.files()) {
        let Some(rest) = path
            .strip_prefix("elements/")
            .and_then(|s| s.strip_suffix("/Core/index.html"))
        else {
            continue;
        };
        let Some((id, a)) = rest.split_once('/') else {
            continue;
        };
        let (Ok(id), Ok(a)) = (id.parse::<Id>(), a.parse::<Id>()) else {
            continue;
        };
        if !scope.editable((id, a), "Core/index.html") || !seen.insert((id, a)) {
            continue;
        }
        let canonical = format!("elements/{id}/{a}/Core/index.html");
        if base.file(&canonical) != next.file(&canonical) {
            let data = next.file(&canonical).unwrap_or_default();
            changes.push(((id, a), std::str::from_utf8(data)?.to_owned()));
        }
    }
    Ok(())
}

pub(super) fn replay(
    base: &Project,
    next: &Database,
    catalogs: &BTreeSet<Id>,
    db: &mut Database,
) -> Result<()> {
    let scope = Scope::new(base, catalogs)?;
    let mut changes = vec![];
    for table in scope.columns.values().copied().collect::<BTreeSet<_>>() {
        if table == "Core/index.html" {
            descriptions(&scope, &base.db, next, &mut changes)?;
        } else if base.db.rows(table) != next.rows(table) {
            values(&scope, &base.db, next, table, &mut changes)?;
        }
    }
    if changes.is_empty() {
        return Ok(());
    }
    let sources = changes.iter().map(|(key, _)| *key).collect::<Vec<_>>();
    // Recompute automatic formulas from the trusted snapshot once. No
    // expression or computed cell from the submission is used as input.
    db.update_sources(&sources, |working| {
        for ((element, attribute), value) in changes {
            working.set_cell_raw(element, attribute, &value)?;
        }
        Ok(())
    })
}
