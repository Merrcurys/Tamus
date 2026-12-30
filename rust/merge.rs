//! Three-way reconciliation of two saved project states with a known base.
//! Keep original tables and unknown streams. Match data by stable keys,
//! never by row number. A route, a list of notes or an attachment is one unit.
//! Preflight can separate new objects whose IDs overlap. It never interprets
//! an opaque plugin field, nor does it renumber a previously shared object.
mod captions;
mod extensions;
mod icons;
mod order;
#[cfg(test)]
mod price_tests;
mod prices;
mod promoted;
mod renumber;
mod reports;
use crate::{Database, Id, Project, Row, storage::Table};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use std::collections::{BTreeMap as Map, BTreeSet as Set};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum Pick {
    Local,
    Remote,
}

#[derive(Clone, Debug, Serialize)]
pub struct Conflict {
    pub key: String,
    pub title: String,
    pub original: String,
    pub local: String,
    pub remote: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<OrderReview>,
}

/// Positions among original siblings or stream members, before insertions.
/// Each row is [original, local, server] and refers to the same base labels.
#[derive(Clone, Debug, Serialize)]
pub struct OrderReview {
    pub first: usize,
    pub rows: Vec<[Id; 3]>,
}

pub type Choices = Map<String, Pick>;

pub enum Outcome {
    Ready(Box<Project>),
    Review(Vec<Conflict>),
}

struct Resolver<'a> {
    choices: &'a Choices,
    attachments: Map<String, Pick>,
    pending: Map<String, Conflict>,
}
impl Resolver<'_> {
    fn choose(&mut self, conflict: Conflict) -> Pick {
        if let Some(pick) = self.choices.get(&conflict.key) {
            return *pick;
        }
        self.pending.entry(conflict.key.clone()).or_insert(conflict);
        Pick::Remote // intermediate only, never returned as a resolved project
    }
}
fn automatic<T: PartialEq>(base: T, local: T, remote: T) -> Option<Pick> {
    if local == remote || local == base {
        Some(Pick::Remote)
    } else if remote == base {
        Some(Pick::Local)
    } else {
        None
    }
}
fn scope(t: &str) -> Option<&'static [&'static str]> {
    const CELL: &[&str] = &["ELEMENT_ID", "ATTRIBUTE_ID"];
    Some(match t {
        "elements" => &["ELEMENT_ID"],
        "attributes" => &["ATTRIBUTE_ID"],
        "qualifiers" => &["QUALIFIER_ID"],
        "qualifiers_attributes" => &["QUALIFIER_ID", "ATTRIBUTE_ID"],
        "element_list_properties" => &["ATTRIBUTE_ID"],
        "element_lists" => &["ELEMENT1_ID", "ATTRIBUTE_ID", "ELEMENT2_ID"],
        "any_to_any_elements" => &["ELEMENT_ID", "ATTRIBUTE_ID", "OTHER_ELEMENT"],
        // Chart.Link is single-valued per cell. The target is a value,
        // never part of its identity. TableChart is configured per field.
        "chart_links" => CELL,
        "table_charts" => &["ATTRIBUTE_ID"],
        "variant_properties" => &["ATTRIBUTE", "VARIANT_ID"],
        // Keep the entire sequence associated with one object together.
        "attached_files"
        | "booleans"
        | "currencies"
        | "dates"
        | "doubles"
        | "longs"
        | "prices"
        | "texts"
        | "variants"
        | "other_elements"
        | "colors"
        | "fonts"
        | "function_ouners"
        | "function_types"
        | "rectangles"
        | "sector_borders"
        | "sector_points"
        | "sector_properties"
        | "sectors"
        | "statuses"
        | "text_labels"
        | "visual_datas"
        | "readers"
        | "decomposition_types"
        | "dfds_names"
        | "model_preferences"
        | "hierarchicals"
        | "icons" => CELL,
        _ => return None,
    })
}
fn groups<'a>(table: &str, rows: &'a [Row], fields: &[&str]) -> Result<Map<Vec<Id>, Vec<&'a Row>>> {
    let mut groups = Map::<Vec<Id>, Vec<&Row>>::new();
    for row in rows {
        let key = fields
            .iter()
            .map(|name| row.get(name).parse::<Id>())
            .collect::<Result<Vec<_>, _>>()
            .context("Не удалось определить ключ строки Ramus")?;
        groups.entry(key).or_default().push(row);
    }
    if matches!(table, "text_labels" | "sector_points") {
        for list in groups.values_mut() {
            list.sort_by_key(|r| r.id("POSITION"));
        }
    }
    Ok(groups)
}
fn ids(db: &Database, t: &str, field: &str) -> Set<Id> {
    db.rows(t)
        .iter()
        .filter(|r| r.live())
        .map(|r| r.id(field))
        .collect()
}
fn compatible(base: &Database, local: &Database, remote: &Database) -> Result<()> {
    for (t, field) in [
        ("elements", "ELEMENT_ID"),
        ("qualifiers", "QUALIFIER_ID"),
        ("attributes", "ATTRIBUTE_ID"),
    ] {
        let (old, a, b) = (
            ids(base, t, field),
            ids(local, t, field),
            ids(remote, t, field),
        );
        ensure!(
            old.is_subset(&a) && old.is_subset(&b),
            "В одной из версий удалены объекты. Сравните их вручную перед объединением."
        );
        if let Some(id) = a.intersection(&b).find(|i| !old.contains(*i)) {
            bail!(
                "Обе версии создали объект с номером #{id}. Перенесите новые объекты через копирование."
            );
        }
    }
    // Formula expressions determine how cells are interpreted. A concurrent
    // change of the rules must not silently reinterpret the other editor's input.
    for t in [
        "functions",
        "formulas",
        "qualifiers_attributes",
        "attributes",
        "currency_properties",
        "variant_properties",
        "element_list_properties",
    ] {
        ensure!(
            base.rows(t) == local.rows(t) && base.rows(t) == remote.rows(t),
            "Изменились формулы или структура полей. Сравните версии вручную."
        );
    }
    Ok(())
}
fn short(s: &str) -> String {
    let mut x = s
        .chars()
        .take(180)
        .collect::<String>()
        .replace(['\r', '\n', '\t'], " ");
    if s.chars().nth(180).is_some() {
        x.push('…');
    }
    if x.is_empty() { "Пусто".into() } else { x }
}
fn desc(rows: &[&Row]) -> String {
    if rows.is_empty() {
        return "Отсутствует".into();
    }
    let r = rows[0];
    for key in [
        "ELEMENT_NAME",
        "QUALIFIER_NAME",
        "ATTRIBUTE_NAME",
        "VALUE",
        "CONNECTION_TYPE",
        "ELEMENT_STATUS",
        "NAME",
        "TEXT",
        "OTHER_ELEMENT",
        "OTHER_ELEMENT_ID",
    ] {
        if r.contains(key) {
            return short(r.get(key));
        }
    }
    if rows.len() > 1 {
        return format!("Записей · {}", rows.len());
    }
    let mut items = vec![];
    for (k, v) in r
        .fields()
        .filter(|(k, _)| !k.contains("BRANCH") && !matches!(*k, "ELEMENT_ID" | "ATTRIBUTE_ID"))
        .take(5)
    {
        items.push(if k == "DATA" {
            format!("{} байт", v.len())
        } else {
            format!("{k} = {}", short(v))
        });
    }
    short(&items.join(" · "))
}
fn name(db: &Database, table: &str, key: &[Id]) -> (String, String) {
    if table == "table_charts" {
        let attr = key[0];
        let field = db.attribute(attr).map_or("", |r| r.get("ATTRIBUTE_NAME"));
        return (
            format!("{table}/{key:?}"),
            format!("График поля «{}» (#{attr})", short(field)),
        );
    }
    let element = key[0];
    let attribute = key.get(1).copied().unwrap_or(-1);
    let primary = table == "elements"
        || (matches!(table, "texts" | "dfds_names")
            && db
                .element(element)
                .and_then(|e| db.qualifier(e.qualifier()))
                .is_some_and(|q| q.id("ATTRIBUTE_FOR_NAME") == attribute));
    let caption = short(db.label(element));
    if primary {
        return (
            format!("name/{element}"),
            format!("{caption} · название (#{element})"),
        );
    }
    let label = db
        .attribute(attribute)
        .map(|a| a.get("ATTRIBUTE_NAME"))
        .filter(|v| !v.is_empty())
        .unwrap_or(table);
    let title = if table == "any_to_any_elements" && attribute == db.attr("F_STREAM_ADDED") {
        format!(
            "Состав потока #{element} · {} (#{})",
            short(db.label(key[2])),
            key[2]
        )
    } else if table == "element_lists" {
        format!(
            "{}  →  {} · {}",
            caption,
            short(db.label(key[2])),
            short(label)
        )
    } else if table == "qualifiers" {
        format!("Классификатор #{element}")
    } else {
        format!("{} · {} (#{element})", caption, short(label))
    };
    (format!("{table}/{key:?}"), title)
}

fn replace_table(out: &mut Database, source: &Database, name: &str) {
    if let Some(previous) = out.tables.remove(name) {
        out.streams.remove(&previous.path);
    }
    if let Some(t) = source.tables.get(name) {
        out.tables.insert(name.to_owned(), t.clone());
        if let Some(bytes) = source.streams.get(&t.path) {
            out.streams.insert(t.path.clone(), bytes.clone());
        }
    }
}
fn same(a: Option<&Table>, b: Option<&Table>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.same_layout(b) && a.rows() == b.rows(),
        (None, None) => true,
        _ => false,
    }
}
fn stable_table_paths(db: &Database) -> Set<&str> {
    db.tables
        .values()
        .map(|t| t.path.as_str())
        .chain(["data/sequences.xml", "data/application_metadata.xml"])
        .collect()
}
fn file_label(bytes: Option<&std::sync::Arc<[u8]>>) -> String {
    use sha2::{Digest, Sha256};
    bytes
        .map(|b| {
            format!(
                "{} байт · {}",
                b.len(),
                &format!("{:x}", Sha256::digest(b))[..12]
            )
        })
        .unwrap_or_else(|| "Отсутствует".into())
}
fn files(
    base: &Database,
    local: &Database,
    remote: &Database,
    out: &mut Database,
    r: &mut Resolver<'_>,
) -> Result<()> {
    let special = [base, local, remote]
        .into_iter()
        .flat_map(stable_table_paths)
        .collect::<Set<_>>();
    let paths = base
        .streams
        .keys()
        .chain(local.streams.keys())
        .chain(remote.streams.keys())
        .collect::<Set<_>>();
    let mut prefer_edits = reports::prefer_edits(base, local, remote);
    for path in paths {
        if special.contains(path.as_str()) {
            continue;
        }
        let (b, l, s) = (
            base.streams.get(path),
            local.streams.get(path),
            remote.streams.get(path),
        );
        let side = r
            .attachments
            .get(path)
            .copied()
            .or_else(|| automatic(b, l, s))
            .or_else(|| prefer_edits(path))
            .unwrap_or_else(|| {
                if let Some(conflict) = reports::conflict(base, local, remote, path) {
                    return r.choose(conflict);
                }
                r.choose(Conflict {
                    key: format!("file/{path}"),
                    title: short(path),
                    original: file_label(b),
                    local: file_label(l),
                    remote: file_label(s),
                    order: None,
                })
            });
        if side == Pick::Local {
            if path.starts_with("data/") {
                if let Some(bytes) = l {
                    out.streams.insert(path.clone(), bytes.clone());
                } else {
                    out.streams.remove(path);
                }
            } else if let Some(bytes) = l {
                out.put_file(path, bytes.to_vec())?;
            } else {
                out.remove_file(path)?;
            }
        }
    }
    Ok(())
}

/// Strict mode for callers that require the original IDs.
pub fn reconcile(
    base: &Project,
    local: &Project,
    remote: &Project,
    choices: &Choices,
) -> Result<Outcome> {
    Ok(run(base, local, remote, choices, false)?.outcome)
}

/// A proposed reconciliation. Display the ID changes before applying it.
/// Compare the merged project with `normalized` when present, so an unrelated
/// addition by the other author is never shown as an edit of our new object.
pub struct Plan {
    pub outcome: Outcome,
    pub reassigned: Map<Id, Id>,
    pub normalized: Option<Box<Project>>,
}

pub fn prepare(
    base: &Project,
    local: &Project,
    remote: &Project,
    choices: &Choices,
) -> Result<Plan> {
    run(base, local, remote, choices, true)
}

fn run(
    base: &Project,
    local: &Project,
    remote: &Project,
    choices: &Choices,
    separate: bool,
) -> Result<Plan> {
    // Materialize the exact same representation on both sides, including
    // edits still held in the local diagram and legacy storage backfills.
    let [base, local, remote] = [base, local, remote].map(Project::rsf);
    let (b, l, s) = (base?, local?, remote?);
    if let Some(side) = automatic(&b, &l, &s) {
        return Ok(Plan {
            outcome: Outcome::Ready(Box::new(Project::from_rsf(if side == Pick::Local {
                &l
            } else {
                &s
            })?)),
            reassigned: Map::new(),
            normalized: None,
        });
    }
    let mut base = Database::decode(&b)?;
    let mut local = Database::decode(&l)?;
    let mut remote = Database::decode(&s)?;
    promoted::desktop_labels(&mut base, &mut local, &mut remote)?;
    // Schema and deletion checks still apply even when renumbering is enabled.
    let reassigned = if separate {
        renumber::elements(&mut base, &mut local, &remote)?
    } else {
        Map::new()
    };
    compatible(&base, &local, &remote)?;
    if separate {
        renumber::geometry(&base, &mut local, &mut remote)?;
    }
    let outcome = combine(&base, &local, &remote, choices)?;
    let normalized = if reassigned.is_empty() || matches!(outcome, Outcome::Review(_)) {
        None
    } else {
        Some(Box::new(Project::from_database(local)?))
    };
    Ok(Plan {
        outcome,
        reassigned,
        normalized,
    })
}

fn combine(
    base: &Database,
    local: &Database,
    remote: &Database,
    choices: &Choices,
) -> Result<Outcome> {
    let (mut mine, mut theirs) = (local.clone(), remote.clone());
    let generated = captions::normalize(base, &mut mine, &mut theirs)?;
    let (local, remote) = (&mine, &theirs);
    let mut out = remote.clone();
    let mut resolver = Resolver {
        choices,
        pending: Map::new(),
        attachments: Map::new(),
    };
    attachments(base, local, remote, &mut out, &mut resolver)?;
    let calculated = base.automatic_cells()?;
    let names = base
        .tables
        .keys()
        .chain(local.tables.keys())
        .chain(remote.tables.keys())
        .collect::<Set<_>>();
    for table in names {
        if table == "streams" || table == "attached_files" {
            continue;
        } // kept in sync with individual files below
        if !crate::storage::BASE.tables.contains_key(table) {
            let side = extensions::pick(table, [base, local, remote])?;
            if side == Pick::Local {
                replace_table(&mut out, local, table);
            }
            continue;
        }
        let (b, l, s) = (
            base.tables.get(table),
            local.tables.get(table),
            remote.tables.get(table),
        );
        let fields = scope(table);
        if same(l, s) || same(b, l) {
            continue;
        }
        if same(b, s) {
            replace_table(&mut out, local, table);
            continue;
        }
        let (Some(b), Some(l), Some(s), Some(fields)) = (b, l, s, fields) else {
            bail!(
                "Обе версии изменили таблицу «{table}». Сохраните локальную копию и сравните данные модуля в исходной, своей и серверной версиях. Автоматический перенос остановлен."
            );
        };
        ensure!(
            b.same_layout(l) && b.same_layout(s),
            "Изменилась схема таблицы {table}"
        );
        let ordered = if table == "hierarchicals" {
            order::views(base, local, remote, &mut resolver)?
        } else if table == "texts" {
            icons::views(base, local, remote, &mut resolver)?
        } else {
            None
        };
        let [br, lr, sr] = ordered
            .as_ref()
            .map(|lists| lists.each_ref().map(Vec::as_slice))
            .unwrap_or([b.rows(), l.rows(), s.rows()]);
        let (bg, lg, sg) = (
            groups(table, br, fields)?,
            groups(table, lr, fields)?,
            groups(table, sr, fields)?,
        );
        let routes = if table == "sector_points" {
            promoted::routes(base, local, remote)?
        } else {
            Map::new()
        };
        let mut order = Vec::new();
        let mut seen = Set::new();
        for row in s.rows().iter().chain(l.rows()) {
            let item = fields.iter().map(|key| row.id(key)).collect::<Vec<_>>();
            if seen.insert(item.clone()) {
                order.push(item);
            }
        }
        let mut rows = Vec::with_capacity(s.rows().len());
        for key in order {
            let (bv, lv, sv) = (
                bg.get(&key).map(Vec::as_slice).unwrap_or_default(),
                lg.get(&key).map(Vec::as_slice).unwrap_or_default(),
                sg.get(&key).map(Vec::as_slice).unwrap_or_default(),
            );
            let agreed = automatic(bv, lv, sv).or_else(|| {
                if table == "any_to_any_elements" && key[1] == base.attr("F_STREAM_ADDED") {
                    order::streams::status_pick([bv, lv, sv])
                } else {
                    None
                }
            });
            let side = if let Some(side) = agreed {
                side
            } else if bv.is_empty()
                && let Some(route) = routes.get(&key[0])
                && key[1] == base.attr("F_SECTOR_POINTS")
                && let Some(side) = promoted::pick(route, lv, sv)
            {
                side
            } else if fields == ["ELEMENT_ID", "ATTRIBUTE_ID"]
                && calculated.contains(&(key[0], key[1]))
            {
                // Both editors calculated the same output using different inputs.
                // Recompute after combining the inputs instead of asking the user.
                Pick::Remote
            } else if table == "prices" {
                rows.extend(prices::combine(
                    name(base, table, &key),
                    [bv, lv, sv],
                    &mut resolver,
                ));
                continue;
            } else {
                let (id, title) = name(base, table, &key);
                let describe = |version: &Database, rows: &[&Row]| {
                    if matches!(table.as_str(), "chart_links" | "table_charts")
                        && let [row] = rows
                    {
                        let chart = row.id("OTHER_ELEMENT_ID");
                        return format!("{} (#{chart})", short(version.chart_name(chart)));
                    }
                    if table == "any_to_any_elements"
                        && key[1] == base.attr("F_STREAM_ADDED")
                        && let [r] = rows
                    {
                        let status = crate::catalog::stream_status(r.get("ELEMENT_STATUS"));
                        if status.trim().is_empty() {
                            "Без статуса".to_owned()
                        } else {
                            short(status)
                        }
                    } else {
                        desc(rows)
                    }
                };
                resolver.choose(Conflict {
                    key: id,
                    title,
                    original: describe(base, bv),
                    local: describe(local, lv),
                    remote: describe(remote, sv),
                    order: None,
                })
            };
            let picked = if side == Pick::Local { lv } else { sv };
            rows.extend(picked.iter().copied().cloned());
        }
        if table == "any_to_any_elements" {
            order::streams::apply(base, local, remote, &mut rows, &mut resolver)?;
        }
        *out.edit(table) = rows;
    }
    for (key, value) in &local.sequences {
        if remote.sequences.get(key) == Some(value) || base.sequences.get(key) == Some(value) {
            continue;
        }
        let old = out
            .sequences
            .get(key)
            .map(|v| v.parse::<i64>())
            .transpose()?
            .unwrap_or(0);
        out.sequences
            .insert(key.clone(), value.parse::<i64>()?.max(old).to_string());
    }
    match automatic(&base.metadata, &local.metadata, &remote.metadata) {
        Some(Pick::Local) => out.metadata = local.metadata.clone(),
        Some(Pick::Remote) => {}
        None => bail!("Обе версии изменили состав модулей проекта"),
    }
    files(base, local, remote, &mut out, &mut resolver)?;
    if !resolver.pending.is_empty() {
        return Ok(Outcome::Review(resolver.pending.into_values().collect()));
    }
    validate_hierarchy(base, &out)?;
    reports::reconnect(local, remote, &mut out)?;
    if !calculated.is_empty() {
        let inputs = changed_inputs(base, &out)?;
        if !inputs.is_empty() {
            out.update_sources(&inputs, |_| Ok(()))?;
        }
    }
    captions::reflow(&mut out, &generated)?;
    let merged = Project::from_rsf(&out.encode()?).context("Объединённый проект не читается")?;
    for model in &merged.models {
        model.ensure_consistent()?;
    }
    Ok(Outcome::Ready(Box::new(merged)))
}

// The name and bytes of a Ramus attachment live in different streams. Treat
// them as a single value even when an editor changed only one of the two.
fn attachments(
    base: &Database,
    local: &Database,
    remote: &Database,
    out: &mut Database,
    resolver: &mut Resolver<'_>,
) -> Result<()> {
    const NAME: &str = "attached_files";
    let dbs = [base, local, remote];
    let mut schemas = dbs.iter().filter_map(|db| db.tables.get(NAME));
    let Some(schema) = schemas.next() else {
        return Ok(());
    };
    ensure!(
        schemas.all(|t| t.path == schema.path && t.fields == schema.fields),
        "Изменилась схема вложений"
    );
    let [old, mine, theirs] =
        dbs.map(|db| groups(NAME, db.rows(NAME), &["ELEMENT_ID", "ATTRIBUTE_ID"]));
    let maps = [old?, mine?, theirs?];
    let mut seen = Set::new();
    let mut merged = vec![];
    for row in remote
        .rows(NAME)
        .iter()
        .chain(local.rows(NAME))
        .chain(base.rows(NAME))
    {
        let key = [row.element(), row.attr()];
        if !seen.insert(key) {
            continue;
        }
        let path = format!("elements/{}/{}/Core/file", key[0], key[1]);
        let versions: [_; 3] = std::array::from_fn(|i| {
            (
                maps[i]
                    .get(key.as_slice())
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
                dbs[i].streams.get(&path),
            )
        });
        let [b, l, s] = versions;
        let pick = automatic(b, l, s).unwrap_or_else(|| {
            let (id, title) = name(base, NAME, &key);
            let [original, local, remote] =
                versions.map(|(rows, bytes)| format!("{} · {}", desc(rows), file_label(bytes)));
            resolver.choose(Conflict {
                key: id,
                title,
                original,
                local,
                remote,
                order: None,
            })
        });
        resolver.attachments.insert(path, pick);
        let rows = if pick == Pick::Local { l.0 } else { s.0 };
        merged.extend(rows.iter().copied().cloned());
    }
    if merged != remote.rows(NAME) {
        if !out.tables.contains_key(NAME) {
            out.tables.insert(NAME.into(), schema.clone());
        }
        *out.edit(NAME) = merged;
    }
    Ok(())
}

// Re-evaluate only dependencies of inputs which actually changed. Recalculating
// a whole column can overwrite unrelated values cached by legacy Ramus.
fn changed_inputs(base: &Database, out: &Database) -> Result<Vec<(Id, Id)>> {
    let mut inputs = Set::new();
    let tables = base
        .tables
        .keys()
        .chain(out.tables.keys())
        .collect::<Set<_>>();
    for table in tables {
        let Some(fields) = scope(table) else {
            continue;
        };
        let matrix = table == "element_lists";
        if (!matrix && fields != ["ELEMENT_ID", "ATTRIBUTE_ID"])
            || base.rows(table) == out.rows(table)
        {
            continue;
        }
        let b = groups(table, base.rows(table), fields)?;
        let m = groups(table, out.rows(table), fields)?;
        for key in b.keys().chain(m.keys()) {
            if b.get(key) != m.get(key) {
                inputs.insert((key[0], key[1]));
                if matrix {
                    inputs.insert((key[2], key[1]));
                }
            }
        }
    }
    Ok(inputs.into_iter().collect())
}

// Two individually valid reparenting operations may place A under B and B
// under A. Reject new cycles, including cycles between sibling pointers.
fn validate_hierarchy(base: &Database, out: &Database) -> Result<()> {
    let rows = out.rows("hierarchicals");
    if base.rows("hierarchicals") == rows {
        return Ok(());
    }
    let hierarchy = out.attr("HierarchicalAttribute");
    for field in ["PARENT_ELEMENT_ID", "PREVIOUS_ELEMENT_ID"] {
        let links = rows
            .iter()
            .filter(|r| r.attr() == hierarchy && r.live() && r.id(field) > 0)
            .map(|r| (r.element(), r.id(field)))
            .collect::<Map<_, _>>();
        let mut done = Set::new();
        for start in links.keys() {
            if done.contains(start) {
                continue;
            }
            let mut active = Set::new();
            let mut cur = *start;
            while let Some(&next) = links.get(&cur) {
                if done.contains(&cur) {
                    break;
                }
                ensure!(
                    active.insert(cur),
                    "После объединения в дереве возник цикл у элемента #{cur}. Перенесите изменения вручную."
                );
                cur = next;
            }
            done.extend(active);
        }
    }
    Ok(())
}
