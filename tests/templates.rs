use tamus::{Project, templates::Example};
#[test]
fn editable_examples_are_complete_and_reopen() {
    for kind in Example::ALL {
        let p = kind.build().unwrap();
        let copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        let m = &copy.models[0];
        let warnings = m.issues();
        assert!(warnings.is_empty(), "{kind:?}: {warnings:?}");
        assert_eq!(m.project, kind.title());
        assert_eq!(copy.db.charts().len(), p.db.charts().len());
        assert_eq!(copy.db.reports().len(), p.db.reports().len());
        assert!(!m.pages[&m.root].blocks.is_empty());
        for r in copy.db.reports() {
            let doc = copy.generate_report(r.id, &[]).unwrap();
            assert!(doc.blocks.len() >= 2, "{kind:?}");
        }
        let html = copy.web(Default::default()).unwrap();
        assert!(html.contains(&m.name));
    }
}
#[test]
fn costs_are_calculated_from_live_cells() {
    let mut p = Example::Cost.build().unwrap();
    let q = p.catalogs()[0].qualifier();
    let first = p.db.items(q)[0].element();
    let hourly =
        p.db.columns(q)
            .into_iter()
            .find(|r| r.get("ATTRIBUTE_NAME") == "Ставка")
            .unwrap()
            .attr();
    let chart = p.db.chart(p.db.charts()[0].id).unwrap();
    assert_eq!(
        chart.data(&p.db).unwrap().values,
        [vec![Some(3600.)], vec![Some(9000.)], vec![Some(1600.)]]
    );
    p.db.set_cell(first, hourly, "1800").unwrap();
    assert_eq!(chart.data(&p.db).unwrap().values[0][0], Some(5400.));
    let fresh = Example::Cost.build().unwrap();
    assert_eq!(chart.data(&fresh.db).unwrap().values[0][0], Some(3600.));
}
#[test]
fn matrix_links_actual_model_processes() {
    let p = Example::Team.build().unwrap();
    let q = p.models[0].qualifier;
    let matrix =
        p.db.columns(q)
            .into_iter()
            .find(|r| p.db.kind(r.attr()) == "ElementList")
            .unwrap()
            .attr();
    let reopened = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(reopened.db.matrix_labels(matrix), ["R", "A", "C", "I"]);
    for b in p.models[0].pages.values().flat_map(|d| &d.blocks) {
        let roles = p.db.connected(matrix, b.id);
        assert!(roles.contains(&b.owner));
        let links =
            p.db.rows("element_lists")
                .iter()
                .filter(|r| r.attr() == matrix && r.id("ELEMENT1_ID") == b.id)
                .map(|r| r.get("CONNECTION_TYPE"))
                .collect::<Vec<_>>();
        for status in ["A", "R"] {
            assert_eq!(links.iter().filter(|&&s| s == status).count(), 1);
        }
    }
}

#[test]
fn captions_do_not_occlude_routes_on_any_example() {
    let mut bad = Vec::new();
    for ex in Example::ALL {
        let p = ex.build().unwrap();
        for d in p.models[0].pages.values() {
            let paths = d.arrow_geometry();
            for a in &paths {
                let arrow = d.arrow(a.id).unwrap();
                if arrow.hidden || arrow.name.is_empty() {
                    continue;
                }
                if d.blocks.iter().any(|b| b.rect.overlaps(a.label))
                    || paths
                        .iter()
                        .any(|b| b.id != a.id && a.label.overlaps(b.label))
                    || paths.iter().any(|b| {
                        b.points
                            .windows(2)
                            .any(|s| tamus::routing::crosses(s[0], s[1], a.label))
                    })
                {
                    bad.push((ex, arrow.name.clone(), a.label, a.points.clone()));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
