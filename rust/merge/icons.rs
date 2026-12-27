//! Three-way merge the selection for each classifier. An icon can have many
//! classifiers in its Text field and replacing one selection can touch two
//! different Text rows. Resolving those as separate cells can leave two
//! simultaneous defaults for a classifier.
use super::{Conflict, Database, Id, Map, Pick, Resolver, Row, Set, automatic, short};
use crate::catalog::icons::Kind;
use anyhow::{Context, Result, ensure};

type Slot = (Id, Id); // attribute and classifier
type Cell = (Id, Id); // icon and attribute

fn selections(db: &Database, rows: &[&Row]) -> Result<Map<Slot, Id>> {
    let mut choices = Map::new();
    let mut seen = Set::new();
    let icons = db.icon_entries().map(Row::element).collect::<Set<_>>();
    for &row in rows {
        ensure!(
            row.live()
                && row.id("VALUE_BRANCH_ID") <= 0
                && icons.contains(&row.element())
                && seen.insert((row.element(), row.attr()))
                && row.fields().all(|(f, _)| matches!(
                    f,
                    "ELEMENT_ID" | "ATTRIBUTE_ID" | "VALUE" | "VALUE_BRANCH_ID"
                )),
            "Проверьте историю или дополнительные поля значков классификаторов"
        );
        for token in row.get("VALUE").split_whitespace() {
            let q: Id = token
                .parse()
                .context("Проверьте список классификаторов у значка")?;
            ensure!(
                choices.insert((row.attr(), q), row.element()).is_none(),
                "У классификатора #{q} несколько значков одного типа. Оставьте один перед объединением."
            );
        }
    }
    Ok(choices)
}

fn caption(db: &Database, selected: Option<Id>) -> String {
    selected.map_or_else(
        || "Стандартный".to_owned(),
        |id| {
            let label = db
                .value("icons", id, db.attr("IconsAttribute"))
                .map_or("", |r| r.get("NAME"));
            format!("{} · #{id}", short(label))
        },
    )
}

pub(super) fn views(
    base: &Database,
    local: &Database,
    remote: &Database,
    resolver: &mut Resolver<'_>,
) -> Result<Option<[Vec<Row>; 3]>> {
    let kinds = [
        (Kind::Leaf, "значок записи"),
        (Kind::Open, "значок раскрытой ветки"),
        (Kind::Closed, "значок свёрнутой ветки"),
    ]
    .into_iter()
    .map(|(k, text)| (base.attr(k.attribute()), text))
    .filter(|(a, _)| *a >= 0)
    .collect::<Map<_, _>>();
    if kinds.is_empty() {
        return Ok(None);
    }
    let dbs = [base, local, remote];
    let refs = dbs.map(|db| {
        db.rows("texts")
            .iter()
            .filter(|r| kinds.contains_key(&r.attr()))
            .collect::<Vec<_>>()
    });
    if automatic(&refs[0], &refs[1], &refs[2]).is_some() {
        return Ok(None);
    }
    let [old, mine, theirs] = [
        selections(base, &refs[0])?,
        selections(local, &refs[1])?,
        selections(remote, &refs[2])?,
    ];
    let keys = old
        .keys()
        .chain(mine.keys())
        .chain(theirs.keys())
        .collect::<Set<_>>();
    let mut rebuilt = Map::<Cell, Set<Id>>::new();
    for key in keys {
        let &(attr, q) = key;
        let [b, l, r] = [&old, &mine, &theirs].map(|m| m.get(key).copied());
        let pick = automatic(b, l, r).unwrap_or_else(|| {
            let title = base
                .qualifier(q)
                .map_or("", |row| row.get("QUALIFIER_NAME"));
            resolver.choose(Conflict {
                key: format!("icon/{q}/{attr}"),
                title: format!("{} · {} (#{q})", short(title), kinds[&attr]),
                original: caption(base, b),
                local: caption(local, l),
                remote: caption(remote, r),
                order: None,
            })
        });
        if let Some(icon) = if pick == Pick::Local { l } else { r } {
            rebuilt.entry((icon, attr)).or_default().insert(q);
        }
    }
    // Project the same choices into each view. Leave unrelated text fields
    // and unchanged membership lists (including their ordering) untouched.
    let mut merged = Vec::new();
    let mut seen = Set::new();
    for row in refs[2].iter().chain(&refs[1]).chain(&refs[0]) {
        let cell = (row.element(), row.attr());
        if !seen.insert(cell) {
            continue;
        }
        let mut row = (**row).clone();
        let wanted = rebuilt.remove(&cell).unwrap_or_default();
        let numbers = row
            .get("VALUE")
            .split_whitespace()
            .filter_map(|s| s.parse::<Id>().ok())
            .collect::<Set<_>>();
        if numbers != wanted {
            row.set(
                "VALUE",
                wanted.iter().map(|q| format!("{q} ")).collect::<String>(),
            );
        }
        merged.push(row);
    }
    Ok(Some(dbs.map(|db| {
        db.rows("texts")
            .iter()
            .filter(|r| !kinds.contains_key(&r.attr()))
            .chain(merged.iter())
            .cloned()
            .collect()
    })))
}
