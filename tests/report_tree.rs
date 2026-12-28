use tamus::{
    Id, Project,
    compare::Kind,
    editing::Session,
    report::{ReportDrop::*, Template},
};

fn tree() -> (Project, [Id; 6]) {
    let mut p = Project::demo();
    let top = p
        .add_jssp(-1, "Январь", "<p>Квартал</p>", None, false)
        .unwrap();
    let child = p
        .add_jssp(top, "Бюджет", "<p>Материалы</p>", None, false)
        .unwrap();
    let sub = p.add_report(child, "Список", &Template::default()).unwrap();
    let summary = p
        .add_jssp(top, "акты", r#"<%=data.getReport("Бюджет")%>"#, None, false)
        .unwrap();
    let next = p.add_report(-1, "Апрель", &Template::default()).unwrap();
    let last = p
        .add_jssp(
            -1,
            "Май",
            "<article><title>Май</title></article>",
            None,
            true,
        )
        .unwrap();
    (p, [top, child, sub, summary, next, last])
}
fn order(p: &Project) -> Vec<(Id, usize)> {
    p.db.reports()
        .into_iter()
        .map(|r| (r.id, r.depth))
        .collect()
}

#[test]
fn report_tree_stable_sort_with_undo_and_diff_on_both_levels() {
    let (mut p, [a, b, c, d, e, f]) = tree();
    let same = p.add_jssp(a, "Акты", "<p/>", None, false).unwrap();
    let mut s = Session::new(p.clone(), true);
    let original = p.rsf().unwrap();
    assert!(s.project().db.reports_need_sort());
    assert!(s.edit("Отчёты", Project::sort_reports).unwrap());
    assert_eq!(
        order(s.project()),
        [(e, 0), (f, 0), (a, 0), (d, 1), (same, 1), (b, 1), (c, 2)]
    );
    let diff = p.compare(s.project()).unwrap();
    assert!(!diff.changes.is_empty());
    assert!(
        diff.changes.iter().all(
            |ch| ch.kind == Kind::Report && ch.fields.iter().all(|field| field.name == "После")
        )
    );
    let bytes = s.project().rsf().unwrap();
    let mut saved = Project::from_rsf(&bytes).unwrap();
    assert!(!saved.db.reports_need_sort());
    assert!(!saved.sort_reports().unwrap());
    assert_eq!(bytes, saved.rsf().unwrap());
    assert!(s.undo());
    assert_eq!(original, s.project().rsf().unwrap());
    assert!(s.redo());
    assert_eq!(bytes, s.project().rsf().unwrap());
}

#[test]
fn moving_reports_on_both_sides_preserves_children_and_generated_data() {
    let (mut p, [a, b, c, d, e, f]) = tree();
    let html = p.generate_report(d, &[]).unwrap().html();
    assert!(html.contains("Материалы"));
    assert!(!p.db.report_move_changes_order(b, Before(d)).unwrap());
    assert!(!p.move_report(b, Before(d)).unwrap());
    assert!(p.move_report(a, After(e)).unwrap());
    assert_eq!(order(&p), [(e, 0), (a, 0), (b, 1), (c, 2), (d, 1), (f, 0)]);
    assert!(p.move_report(f, Before(a)).unwrap());
    assert!(p.move_report(b, Into(e)).unwrap());
    assert!(p.move_report(f, Before(b)).unwrap());
    assert_eq!(order(&p), [(e, 0), (f, 1), (b, 1), (c, 2), (a, 0), (d, 1)]);
    assert!(p.move_report(b, Into(-1)).unwrap());
    assert_eq!(order(&p), [(e, 0), (f, 1), (a, 0), (d, 1), (b, 0), (c, 1)]);
    let path = tempfile::tempdir().unwrap();
    let dir = path.path().join("Отчёты.ramus");
    p.write_directory(&dir).unwrap();
    let restored = Project::open_directory(&dir).unwrap();
    assert_eq!(order(&restored), order(&p));
    assert!(p.compare(&restored).unwrap().changes.is_empty());
    assert_eq!(restored.generate_report(d, &[]).unwrap().html(), html);
    let mut saved = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert!(saved.delete_report(b).is_err());
    assert_eq!(order(&saved), order(&p));
    assert_eq!(saved.generate_report(d, &[]).unwrap().html(), html);
}

#[test]
fn no_cycles_cross_tree_links_or_accidental_detachments() {
    let (mut p, [a, b, c, _, _, _]) = tree();
    let foreign = p.models[0].root;
    let bytes = p.rsf().unwrap();
    for target in [
        Into(c),
        Into(b),
        After(c),
        Before(b),
        Before(a),
        Into(foreign),
        Into(-2),
        After(foreign),
        Before(99_999),
    ] {
        assert!(p.move_report(a, target).is_err(), "{target:?}");
        assert_eq!(bytes, p.rsf().unwrap());
    }
    assert!(p.move_report(foreign, Into(a)).is_err());
    assert_eq!(bytes, p.rsf().unwrap());
}
