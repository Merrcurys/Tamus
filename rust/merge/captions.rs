//! Automatic captions are stored as physical rectangles in an RSF. A
//! generated width is not a second decision about the membership of a
//! stream. Only exact layout matches recognized by the normal reader qualify.
use super::{Database, Id, Map, Project, Row, Set};
use anyhow::Result;

const TABLE: &str = "sector_properties";
const BOUNDS: [&str; 6] = [
    "TEXT_X",
    "TEXT_Y",
    "TEXT_WIDTH",
    "TEXT_HIEGHT",
    "SHOW_TILDA",
    "TILDA_POS",
];

fn automatic(db: &Database, streams: &Set<Id>) -> Result<Map<Id, Id>> {
    let p = Project::from_database(db.clone())?;
    Ok(p.models
        .iter()
        .flat_map(|m| m.pages.values())
        .flat_map(|p| &p.arrows)
        .filter(|a| {
            streams.contains(&a.stream)
                && a.derived
                && !a.alternative
                && !a.hidden
                && a.label.is_some()
                && a.cached_label == a.label
        })
        .map(|a| (a.id, a.stream))
        .collect())
}

fn groups(db: &Database) -> Map<Id, Vec<&Row>> {
    let attr = db.attr("F_STREAM_ADDED");
    let mut groups = Map::<Id, Vec<&Row>>::new();
    for row in db
        .rows("any_to_any_elements")
        .iter()
        .filter(|r| r.live() && r.attr() == attr)
    {
        groups.entry(row.element()).or_default().push(row);
    }
    groups
}

/// Work on copies only. Unrelated graphics, visibility, transparency,
/// manually moved labels and saved positions in imported files stay intact.
pub(super) fn normalize(
    base: &Database,
    local: &mut Database,
    remote: &mut Database,
) -> Result<Map<Id, Id>> {
    let table = "any_to_any_elements";
    if local.rows(table) == remote.rows(table) {
        return Ok(Map::new());
    }
    let [old, mine, theirs] = [base, &*local, &*remote].map(groups);
    let streams = old
        .keys()
        .filter(|s| mine.get(s) != theirs.get(s))
        .copied()
        .collect::<Set<_>>();
    if streams.is_empty() {
        return Ok(Map::new());
    }
    let original = automatic(base, &streams)?;
    if original.is_empty() {
        return Ok(original);
    }
    let [left, right] = [automatic(local, &streams)?, automatic(remote, &streams)?];
    let attr = base.attr("F_SECTOR_PROPERTIES");
    let previous = base
        .rows(TABLE)
        .iter()
        .filter(|r| r.live() && r.attr() == attr)
        .map(|r| (r.element(), r))
        .collect::<Map<_, _>>();
    for (db, auto) in [(local, &left), (remote, &right)] {
        if auto.is_empty() {
            continue;
        }
        for r in db
            .edit(TABLE)
            .iter_mut()
            .filter(|r| r.live() && r.attr() == attr)
        {
            let id = r.element();
            if let Some(&stream) = original.get(&id)
                && auto.get(&id) == Some(&stream)
                && let Some(src) = previous.get(&id)
            {
                for key in BOUNDS {
                    if src.contains(key) {
                        r.set(key, src.get(key));
                    } else {
                        r.clear(key);
                    }
                }
            }
        }
    }
    Ok(original
        .into_iter()
        .filter(|(id, s)| left.get(id) == Some(s) && right.get(id) == Some(s))
        .collect())
}

pub(super) fn reflow(db: &mut Database, captions: &Map<Id, Id>) -> Result<()> {
    if captions.is_empty() {
        return Ok(());
    }
    let mut p = Project::from_database(db.clone())?;
    let mut changes = Map::new();
    for page in p.models.iter_mut().flat_map(|m| m.pages.values_mut()) {
        let mut reset = Set::new();
        for a in &mut page.arrows {
            if captions.get(&a.id) == Some(&a.stream) && a.derived && !a.alternative && !a.hidden {
                a.reset_caption();
                reset.insert(a.id);
            }
        }
        if reset.is_empty() {
            continue;
        }
        for (a, g) in page.arrows.iter().zip(page.arrow_geometry()) {
            if reset.contains(&a.id) {
                changes.insert(a.id, (g.label, g.leader));
            }
        }
    }
    let attr = db.attr("F_SECTOR_PROPERTIES");
    for r in db
        .edit(TABLE)
        .iter_mut()
        .filter(|r| r.live() && r.attr() == attr)
    {
        if let Some((l, leader)) = changes.get(&r.element()) {
            r.set("TEXT_X", l.x);
            r.set("TEXT_Y", l.y);
            r.set("TEXT_WIDTH", l.w);
            r.set("TEXT_HIEGHT", l.h);
            r.set("SHOW_TILDA", i32::from(leader.is_some()));
            r.set("TILDA_POS", leader.unwrap_or(0.));
        }
    }
    Ok(())
}
