use super::{Database, Id, Map, Pick, Result, Row, Set};
use crate::persist::{MODERN_VISUAL_DATA, normalize_points, point_type};

// Ramus 2.0.2 stores labels in visual_datas. Editing a diagram in either
// copy restores the built-in text_labels table. Replay just this migration
// before comparing IDs, including on a side with only a lightweight rename.
// Leave the v1 model-tree migration, plugin fields and real ID collisions
// to their normal checks.
pub(super) fn desktop_labels(
    base: &mut Database,
    local: &mut Database,
    remote: &mut Database,
) -> Result<()> {
    const LABELS: &str = "F_TEXT_LABELS";
    if base.system("F_MODEL_TREE") < 0
        || base.attr(LABELS) >= 0
        || (local.attr(LABELS) < 0 && remote.attr(LABELS) < 0)
    {
        return Ok(());
    }
    let models = base.models()?;
    let attached = |db: &Database, q: Id| {
        let attr = db.attr(LABELS);
        attr >= 0
            && db.rows("qualifiers_attributes").iter().any(|row| {
                row.attr() == attr && row.qualifier() == q && row.flag("ATTRIBUTE_SYSTEM")
            })
    };
    let affected = models
        .iter()
        .map(|m| m.qualifier)
        .filter(|&q| attached(local, q) || attached(remote, q))
        .collect::<Vec<_>>();
    for db in [base, local, remote] {
        if db.attr(LABELS) < 0 {
            db.expand_schema()?;
        }
        let attr = db.attr(LABELS);
        for &q in &affected {
            db.associate(q, attr, true);
        }
        // Editors can touch different models first. Compare the generated
        // associations in the same order, preserving ATTRIBUTE_POSITION
        // and the exact definitions and order of all other fields.
        db.edit("qualifiers_attributes")
            .sort_by_key(|row| (row.attr() == attr).then(|| row.qualifier()));
    }
    Ok(())
}

// Before Ramus 2.0 the first edit of a diagram unpacked *all* its routes
// from a single byte stream. Two editors can therefore both add point rows
// for an existing arrow when only one actually rerouted it.
pub(super) fn routes(
    base: &Database,
    local: &Database,
    remote: &Database,
) -> Result<Map<Id, crate::legacy::Route>> {
    let [mine, theirs] = [local, remote].map(|db| {
        db.rows("visual_datas")
            .iter()
            .filter(|row| row.get("DATA") == MODERN_VISUAL_DATA)
            .map(Row::element)
            .collect::<Set<_>>()
    });
    let mut routes = Map::new();
    for row in base.rows("visual_datas") {
        if mine.contains(&row.element()) && theirs.contains(&row.element()) {
            crate::legacy::page(row.get("DATA"), &mut routes)?;
        }
    }
    Ok(routes)
}

pub(super) fn pick(
    original: &crate::legacy::Route,
    local: &[&Row],
    remote: &[&Row],
) -> Option<Pick> {
    let mut points = original.points.clone();
    if points.len() < 2 {
        return None;
    }
    // Same normalization as store_arrow. Ordinate IDs are allocated afresh
    // and depend on every previously saved arrow on this page.
    normalize_points(&mut points);
    let unchanged = |rows: &[&Row]| {
        rows.len() == points.len()
            && rows.iter().zip(&points).enumerate().all(|(i, (row, p))| {
                row.id("POSITION") == i as Id
                    && row.id("POINT_TYPE") == point_type(&points, i)
                    && row.get("X_POSITION").parse::<f64>() == Ok(p.x)
                    && row.get("Y_POSITION").parse::<f64>() == Ok(p.y)
            })
    };
    match (unchanged(local), unchanged(remote)) {
        (true, false) => Some(Pick::Remote),
        (false, true) => Some(Pick::Local),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        End, Notation, Point, Project,
        merge::{Choices, Outcome, prepare},
    };

    // Make a pre-2.0 page without requiring the upstream example files in CI.
    fn legacy_project() -> Project {
        let mut p = Project::new("Согласование", Notation::Idef0);
        let root = p.models[0].root;
        let points = [Point::new(100., 110.), Point::new(300., 110.)];
        let id = p
            .connect(root, End::Free(points[0]), End::Free(points[1]), "")
            .unwrap();
        let mut db = p.to_database().unwrap();
        let mut raw = Vec::new();
        // Version, route count, two empty names, no leader, point count.
        for n in [1i32, 1, 0, 0] {
            raw.extend(n.to_le_bytes());
        }
        raw.push(0);
        raw.extend(2i32.to_le_bytes());
        for p in points {
            for n in [p.x, p.y] {
                raw.push(1);
                raw.extend(0i32.to_le_bytes());
                raw.extend(n.to_le_bytes());
            }
            for n in [0i32, 0, -1] {
                raw.extend(n.to_le_bytes());
            }
        }
        raw.extend(1i32.to_le_bytes());
        raw.extend(id.to_le_bytes());
        raw.push(1); // no label
        let stream = raw
            .iter()
            .map(|b| format!("{:02X}", b ^ 0x80))
            .collect::<String>();
        db.edit("sector_points").clear();
        db.edit("visual_datas")
            .iter_mut()
            .find(|r| r.element() == root)
            .unwrap()
            .set("DATA", stream);
        let p = Project::from_rsf(&db.encode().unwrap()).unwrap();
        assert_eq!(p.page(root).unwrap().arrows[0].points, points);
        p
    }

    fn bend(p: &mut Project, y: f64) {
        let root = p.models[0].root;
        let points = &mut p.page_mut(root).unwrap().arrows[0].points;
        points.insert(1, Point::new(100., y));
        points.insert(2, Point::new(300., y));
    }

    #[test]
    fn unchanged_route_on_first_save_does_not_override_a_bend() {
        let base = legacy_project();
        let root = base.models[0].root;
        let (mut me, mut other) = (base.clone(), base.clone());
        bend(&mut me, 90.);
        other.page_mut(root).unwrap().author = "Автор".into();
        for (l, r) in [(&me, &other), (&other, &me)] {
            let plan = prepare(&base, l, r, &Choices::new()).unwrap();
            let Outcome::Ready(p) = plan.outcome else {
                panic!("Лишний конфликт")
            };
            let page = p.page(root).unwrap();
            assert_eq!(page.author, "Автор");
            assert_eq!(
                page.arrows[0].points,
                me.page(root).unwrap().arrows[0].points
            );
        }
    }

    #[test]
    fn two_different_bends_are_still_a_conflict() {
        let base = legacy_project();
        let root = base.models[0].root;
        let (mut me, mut other) = (base.clone(), base.clone());
        bend(&mut me, 90.);
        bend(&mut other, 130.);
        let plan = prepare(&base, &me, &other, &Choices::new()).unwrap();
        let Outcome::Review(items) = plan.outcome else {
            panic!("Потерян конфликт")
        };
        let item = items
            .iter()
            .find(|c| c.key.starts_with("sector_points/"))
            .unwrap();
        for (pick, y) in [(Pick::Local, 90.), (Pick::Remote, 130.)] {
            let choices = Choices::from([(item.key.clone(), pick)]);
            let plan = prepare(&base, &me, &other, &choices).unwrap();
            let Outcome::Ready(p) = plan.outcome else {
                panic!("{items:?}")
            };
            assert_eq!(p.page(root).unwrap().arrows[0].points[1].y, y);
        }
    }
}
