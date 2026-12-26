//! Resolve collisions of independent allocations. Work on the local copy,
//! keeping server identifiers stable. Unknown schemas and ambiguous edits
//! are deliberately left for comparison by the authors.
use super::{Database, Id, Map, Row, Set, ids, scope, stable_table_paths};
use anyhow::{Context, Result, bail, ensure};

type Replacements = Map<Id, Id>;

fn reserve(next: &mut Id) -> Result<Id> {
    let n = *next;
    *next = n
        .checked_add(1)
        .context("Не осталось свободных номеров в проекте")?;
    Ok(n)
}

fn ordinary(db: &Database, q: Id) -> bool {
    db.qualifier(q).is_some_and(|group| {
        !group.flag("QUALIFIER_SYSTEM")
            || matches!(group.get("QUALIFIER_NAME"), "F_STREAMS" | "F_SECTORS")
            || group
                .get("QUALIFIER_NAME")
                .strip_prefix("TableQualifier_")
                .and_then(|a| a.parse::<Id>().ok())
                .is_some_and(|a| db.kind(a) == "Table" && db.table_group(a) == q)
    })
}

// A first geometry edit in v1 adds the built-in schema and one tree entry
// per model. The same automatically created entry can receive different
// numbers on the two machines. Reproduce this exact migration on the base,
// at the server numbers, before treating user additions as independent.
fn upgrade(base: &mut Database, local: &Database, remote: &Database) -> Result<Replacements> {
    const TREE: &str = "F_MODEL_TREE";
    let mut aliases = Map::new();
    if base.system(TREE) >= 0 || local.system(TREE) < 0 || remote.system(TREE) < 0 {
        return Ok(aliases);
    }
    let models = base.models()?;
    let Some(first) = models.first() else {
        return Ok(aliases);
    };
    let mut start = remote
        .qualifier_node(TREE, first.qualifier)
        .context("Не найден узел модели на сервере")?;
    let first_available = base.next_element();
    ensure!(
        start >= first_available,
        "Номер нового узла модели уже занят"
    );
    base.expand_schema()?;
    base.fill_model_tree(&models, &mut start)?;
    for model in &models {
        let q = model.qualifier;
        let server = base
            .qualifier_node(TREE, q)
            .context("Не найден узел модели")?;
        let mine = local
            .qualifier_node(TREE, q)
            .context("Не найден узел локальной модели")?;
        ensure!(
            mine >= first_available
                && remote.qualifier_node(TREE, q) == Some(server)
                && local
                    .element(mine)
                    .is_some_and(|e| e.qualifier() == local.system(TREE))
                && aliases.insert(mine, server).is_none(),
            "Участники по-разному изменили дерево старого проекта"
        );
        let applied = |db: &Database| {
            db.rows("qualifiers_attributes")
                .iter()
                .filter(|r| r.qualifier() == q)
                .count()
        };
        if applied(local) > applied(base) && applied(remote) > applied(base) {
            base.attach_function_attrs(q);
        }
    }
    *base = Database::decode(&base.encode()?)?;
    Ok(aliases)
}

pub(super) fn elements(
    base: &mut Database,
    local: &mut Database,
    remote: &Database,
) -> Result<Replacements> {
    let all = |db: &Database| ids(db, "elements", "ELEMENT_ID");
    let old = all(base);
    let mine = all(local);
    let theirs = all(remote);
    let first_new = base.next_element();
    let mut next = local.next_element().max(remote.next_element());
    let aliases = upgrade(base, local, remote)?;
    let reserved = aliases.values().copied().collect::<Set<_>>();
    let mut mapping = aliases
        .iter()
        .filter(|(k, v)| k != v)
        .map(|(&k, &v)| (k, v))
        .collect::<Map<_, _>>();
    for &id in mine.intersection(&theirs).filter(|i| !old.contains(i)) {
        if aliases.contains_key(&id) {
            continue;
        }
        ensure!(
            id >= first_new && id > 0,
            "Номер #{id} мог использоваться в истории. Сравните проекты вручную."
        );
        for (db, generated) in [(&*local, false), (remote, reserved.contains(&id))] {
            if generated {
                continue;
            }
            let item = db.element(id).context("Объект не найден")?;
            ensure!(
                ordinary(base, item.qualifier()),
                "Обе версии создали служебный объект #{id}. Перенесите его вручную."
            );
        }
        mapping.insert(id, reserve(&mut next)?);
    }
    if mapping.is_empty() {
        return Ok(mapping);
    }
    for (db, set) in [(&*local, &mine), (remote, &theirs)] {
        ensure!(
            db.rows("elements").len() == set.len()
                && db
                    .rows("elements")
                    .iter()
                    .all(|r| r.id("CREATED_BRANCH_ID") <= 0),
            "Версии содержат историю веток или повторяющиеся номера. Сравните проекты вручную."
        );
    }
    ensure!(
        base.rows("qualifiers") == local.rows("qualifiers")
            && base.rows("qualifiers") == remote.rows("qualifiers"),
        "Изменились классификаторы. Проверьте номера новых объектов вручную."
    );

    // A numeric cell or a qualifier/attribute ID may have the same number
    // as a new element. Only these system Long values actually reference it.
    let links = [
        "F_LINK",
        "TableElementIdAttribute",
        "ATTRIBUTE_CHART",
        "ATTRIBUTE_CHART_SET",
    ]
    .map(|name| local.attr(name));
    let names = local.tables.keys().cloned().collect::<Vec<_>>();
    for table in names {
        if table == "streams" || base.rows(&table) == local.rows(&table) {
            continue;
        }
        let known = &crate::storage::BASE.tables;
        ensure!(
            scope(&table).is_some()
                && known.get(&table).is_some_and(|t| local.tables[&table]
                    .fields
                    .iter()
                    .all(|f| t.fields.contains(f))),
            "Изменилась дополнительная таблица «{table}». Нужна ручная проверка ссылок."
        );
        let keys: &[&str] = match table.as_str() {
            "hierarchicals" => &[
                "ELEMENT_ID",
                "PARENT_ELEMENT_ID",
                "PREVIOUS_ELEMENT_ID",
                "ICON_ID",
            ],
            "element_lists" => &["ELEMENT1_ID", "ELEMENT2_ID"],
            "other_elements" | "any_to_any_elements" => &["ELEMENT_ID", "OTHER_ELEMENT"],
            "chart_links" => &["ELEMENT_ID", "OTHER_ELEMENT_ID"],
            "sector_borders" => &["ELEMENT_ID", "FUNCTION"],
            "function_ouners" => &["ELEMENT_ID", "OUNER_ID"],
            _ => &["ELEMENT_ID"],
        };
        let mapped = |r: &Row, key: &str| mapping.get(&r.id(key)).copied();
        let is_link = |r: &Row| table == "longs" && r.attr() >= 0 && links.contains(&r.attr());
        if !local.rows(&table).iter().any(|r| {
            keys.iter().any(|k| mapped(r, k).is_some())
                || (is_link(r) && mapped(r, "VALUE").is_some())
        }) {
            continue;
        }
        for r in local.edit(&table) {
            ensure!(
                r.id("VALUE_BRANCH_ID") <= 0,
                "Таблица «{table}» содержит историю веток. Сравните её вручную."
            );
            for key in keys {
                if let Some(new) = mapped(r, key) {
                    r.set(key, new);
                }
            }
            if is_link(r)
                && let Some(new) = mapped(r, "VALUE")
            {
                r.set("VALUE", new);
            }
        }
    }
    attachments(base, local, remote, &mapping)?;
    Ok(mapping)
}

fn attachments(
    base: &Database,
    local: &mut Database,
    remote: &Database,
    mapping: &Replacements,
) -> Result<()> {
    let tables = [base, &*local]
        .into_iter()
        .flat_map(stable_table_paths)
        .collect::<Set<_>>();
    let mut paths = Map::new();
    for (path, bytes) in &local.streams {
        if tables.contains(path.as_str()) {
            continue;
        }
        let changed = base.streams.get(path) != Some(bytes);
        let id = path
            .strip_prefix("elements/")
            .and_then(|p| p.split_once('/'))
            .and_then(|(id, rest)| Some((id.parse::<Id>().ok()?, rest)));
        if !changed && !id.is_some_and(|(id, _)| mapping.contains_key(&id)) {
            continue;
        }
        let file = id.and_then(|(id, rest)| {
            let attr = rest.strip_suffix("/Core/file")?.parse::<Id>().ok()?;
            (local.kind(attr) == "File").then_some((id, attr))
        });
        let Some((id, attr)) = file else {
            bail!("У файла «{path}» могут быть собственные ссылки. Перенесите изменения вручную.");
        };
        if let Some(new) = mapping.get(&id) {
            let target = format!("elements/{new}/{attr}/Core/file");
            ensure!(
                changed
                    && local.value("attached_files", *new, attr).is_some()
                    && [base, &*local, remote]
                        .iter()
                        .all(|db| db.file(&target).is_none()),
                "Не удалось безопасно перенести вложение «{path}»"
            );
            paths.insert(path.clone(), target);
        }
    }
    for (old, new) in paths {
        let data = local.streams.remove(&old).context("Нет вложения")?;
        local.streams.insert(new.clone(), data);
        let mut count = 0;
        for r in local.edit("streams") {
            if r.get("STREAM_ID").trim_start_matches('/') == old && r.live() {
                r.set("STREAM_ID", format!("/{new}"));
                count += 1;
            }
        }
        ensure!(count == 1, "Неоднозначная запись вложения «{old}»");
    }
    Ok(())
}

// The writer allocates fresh ordinates when a page changes, including for
// unchanged routes. Compare by the complete set of slots that share an ID.
// This keeps coincident positions independent and preserves common junctions.
type Slots = Vec<(Id, Id, usize)>;
struct Space {
    table: &'static str,
    sequence: &'static str,
    index: &'static str,
    fields: &'static [&'static str],
}
impl Space {
    fn slots(&self, db: &Database) -> Map<Id, Slots> {
        let mut uses = Map::<Id, Slots>::new();
        for r in db.rows(self.table) {
            for (axis, field) in self.fields.iter().enumerate() {
                let key = r.id(field);
                if key >= 0 {
                    uses.entry(key)
                        .or_default()
                        .push((r.element(), r.id(self.index), axis));
                }
            }
        }
        for group in uses.values_mut() {
            group.sort_unstable();
        }
        uses
    }
    fn apply(&self, db: &mut Database, map: &Replacements, next: Id) {
        if map.is_empty() {
            return;
        }
        for r in db.edit(self.table) {
            for field in self.fields {
                if let Some(new) = map.get(&r.id(field)) {
                    r.set(field, new);
                }
            }
        }
        db.sequences
            .insert(self.sequence.to_owned(), next.to_string());
    }
    fn split(&self, base: &Database, local: &mut Database, remote: &mut Database) -> Result<()> {
        if local.rows(self.table) == base.rows(self.table)
            || remote.rows(self.table) == base.rows(self.table)
        {
            return Ok(());
        }
        let [old, mine, theirs] = [base, &*local, &*remote].map(|db| self.slots(db));
        if self.table == "sector_borders" {
            // Two independent splits of a shared segment or two competing
            // decompositions would produce duplicate or disconnected ends.
            for (id, slots) in &old {
                ensure!(
                    super::automatic(Some(slots), mine.get(id), theirs.get(id)).is_some(),
                    "Обе версии изменили подключения узла #{id}. Сверьте ветки вручную."
                );
            }
        }
        let mut next = old
            .keys()
            .chain(mine.keys())
            .chain(theirs.keys())
            .copied()
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .context("Слишком большой номер узла")?;
        for db in [base, &*local, &*remote] {
            if let Some(s) = db.sequences.get(self.sequence) {
                next = next.max(s.parse::<Id>()?);
            }
        }
        let mut known = Map::new();
        if self.table == "sector_points" {
            for (&n, slots) in &old {
                // Only reuse a base label if neither side kept it for a
                // different set of points. Endpoint IDs can span multiple
                // pages and are never inferred from coordinate labels.
                if [&mine, &theirs]
                    .iter()
                    .all(|m| m.get(&n).is_none_or(|v| v == slots))
                {
                    known.insert(slots, n);
                }
            }
        }
        let mut server = Map::new();
        for (&n, slots) in &theirs {
            if !old.contains_key(&n) {
                let target = *known.entry(slots).or_insert(n);
                if target != n {
                    server.insert(n, target);
                }
            }
        }
        let mut client = Map::new();
        for (&n, slots) in &mine {
            if old.contains_key(&n) {
                continue;
            }
            if let Some(&target) = known.get(slots) {
                if target != n {
                    client.insert(n, target);
                }
            } else if theirs.contains_key(&n) {
                client.insert(n, reserve(&mut next)?);
            }
        }
        self.apply(remote, &server, next);
        self.apply(local, &client, next);
        Ok(())
    }
}

pub(super) fn geometry(base: &Database, local: &mut Database, remote: &mut Database) -> Result<()> {
    for space in [
        Space {
            table: "sector_borders",
            sequence: "crosspoint_sequence",
            index: "ATTRIBUTE_ID",
            fields: &["CROSSPOINT"],
        },
        Space {
            table: "sector_points",
            sequence: "ordinates__sequence",
            index: "POSITION",
            fields: &["X_ORDINATE_ID", "Y_ORDINATE_ID"],
        },
    ] {
        space.split(base, local, remote)?;
    }
    Ok(())
}

type Siblings = Map<(Id, Id), Map<Id, Id>>;

fn children(db: &Database) -> Siblings {
    let h = db.attr("HierarchicalAttribute");
    let ignored = [db.system("F_SECTORS"), db.system("F_STREAMS")];
    let mut groups = Siblings::new();
    for row in db
        .rows("hierarchicals")
        .iter()
        .filter(|r| r.attr() == h && r.live())
    {
        let Some(e) = db.element(row.element()) else {
            continue;
        };
        let q = e.qualifier();
        if ignored.contains(&q) {
            continue;
        }
        let normalize = |id: Id| if id <= 0 { -1 } else { id };
        groups
            .entry((q, normalize(row.id("PARENT_ELEMENT_ID"))))
            .or_default()
            .insert(row.element(), normalize(row.id("PREVIOUS_ELEMENT_ID")));
    }
    groups
}

// Locate a single append-only chain. A new child must never replace a
// sibling of the other author in the lookup by PREVIOUS_ELEMENT_ID.
fn tail(old: &Map<Id, Id>, side: &Map<Id, Id>, existing: &Set<Id>) -> Option<(Id, Id, Id)> {
    if !old.iter().all(|(id, prev)| side.get(id) == Some(prev)) {
        return None;
    }
    let mut seen = Set::new();
    let mut next = Map::new();
    for (&id, &prev) in side {
        if next.insert(prev, id).is_some() || existing.contains(&id) != old.contains_key(&id) {
            return None;
        }
    }
    let mut last = -1;
    let mut first = None;
    while let Some(&id) = next.get(&last) {
        if !seen.insert(id) {
            return None;
        }
        if !old.contains_key(&id) && first.is_none() {
            first = Some((id, last));
        }
        last = id;
    }
    let (first, after) = first?;
    (seen.len() == side.len()).then_some((first, after, last))
}

pub(super) fn order(
    base: &Database,
    local: &Database,
    remote: &Database,
    out: &mut Database,
) -> Result<()> {
    let existing = ids(base, "elements", "ELEMENT_ID");
    let extra = |db: &Database| {
        db.rows("elements")
            .iter()
            .any(|r| !existing.contains(&r.element()))
    };
    if !extra(local) || !extra(remote) {
        return Ok(());
    }
    let [old, mine, theirs] = [base, local, remote].map(children);
    let mut links = Map::new();
    let empty = Map::new();
    for (group, a) in mine {
        let Some(b) = theirs.get(&group) else {
            continue;
        };
        let previous = old.get(&group).unwrap_or(&empty);
        if a == *previous
            || b == previous
            || ![&a, b]
                .iter()
                .any(|rows| rows.keys().any(|id| !existing.contains(id)))
        {
            continue;
        }
        let (Some((first, after, _)), Some((_, theirs_after, last))) =
            (tail(previous, &a, &existing), tail(previous, b, &existing))
        else {
            bail!("Участники изменили порядок объектов в одной группе. Сравните её вручную.");
        };
        ensure!(
            after == theirs_after,
            "Не совпадает порядок объектов в группе"
        );
        links.insert(first, last);
    }
    if !links.is_empty() {
        let h = out.attr("HierarchicalAttribute");
        for row in out.edit("hierarchicals") {
            if row.attr() == h
                && let Some(prev) = links.remove(&row.element())
            {
                row.set("PREVIOUS_ELEMENT_ID", prev);
            }
        }
        ensure!(links.is_empty(), "Потеряны связи с новыми объектами");
    }
    Ok(())
}
