use super::*;
fn sample() -> (Editor, Id, Id, Id, [Id; 3]) {
    let mut p = Project::demo();
    let q = p.add_catalog("Реестр").unwrap();
    let groups = p.add_catalog("Роли").unwrap();
    let left = p.add_item(groups, -1, "Менеджер").unwrap();
    let right = p.add_item(groups, -1, "Юрист").unwrap();
    let a = p.add_item(q, -1, "Счёт").unwrap();
    let b = p.add_item(q, a, "Приложение").unwrap();
    let c = p.add_item(q, -1, "Договор").unwrap();
    let kind = p.add_column(q, "Тип", "Text", -1).unwrap();
    let mat = p.add_column(q, "Участники", "ElementList", groups).unwrap();
    p.db.set_cell(a, kind, "Б").unwrap();
    p.db.set_cell(b, kind, "А").unwrap();
    p.db.set_cell(c, kind, "Б").unwrap();
    p.db.link_many(mat, &[(a, left), (a, right), (b, left)], Some(""))
        .unwrap();
    let mut e = Editor::new(Preferences::default());
    e.doc = Session::new(p, true);
    e.switch(View::Catalog);
    e.select_data_source(q);
    (e, q, kind, mat, [a, b, c])
}
fn open(e: &mut Editor) -> Box<Draft> {
    e.open_grouping(e.catalog.q);
    match e.dialog.take() {
        Some(Dialog::Grouping(d)) => d,
        _ => panic!(),
    }
}
fn apply(e: &mut Editor, d: &mut Draft) {
    d.apply(&mut e.doc, &mut e.catalog.grouping).unwrap();
}
fn settings(e: &mut Editor) -> Hierarchies {
    e.catalog
        .grouping
        .settings(&e.doc.project().db, e.doc.revision(), e.catalog.q)
        .current
        .clone()
}
fn shown(e: &mut Editor) -> Arc<Display> {
    let rows = e.record_items();
    e.catalog.grouping.display(e.catalog.q, &rows).unwrap()
}
#[test]
fn grouping_does_not_change_base_tree_or_duplicate_records_in_card_navigation() {
    let (mut e, q, _, mat, [a, b, c]) = sample();
    let original = e.project().rsf().unwrap();
    let mut d = open(&mut e);
    d.insert(mat);
    d.insert(mat);
    assert!(d.guard());
    apply(&mut e, &mut d);
    assert!(!e.doc.dirty());
    let display = shown(&mut e);
    assert_eq!(display.len(), 7);
    assert_eq!(&*display.unique, &[(a, 0), (b, 0), (c, 0)]);
    assert_eq!(display.position(a), Some(1));
    assert!(matches!(display.slot(4),Slot::Item{element,number:1,..} if element==a));
    assert!(Arc::ptr_eq(&shown(&mut e), &display));
    e.catalog.grouping.toggle(0);
    assert!(!e.catalog.grouping.accepts(q, b));
    assert!(e.catalog.grouping.accepts(q, a));
    let next = shown(&mut e);
    assert_eq!(next.len(), 5);
    assert_eq!(next.position(a), Some(2));
    assert_eq!(next.position(b), None);
    e.catalog.item = b;
    assert_eq!(e.catalog.active_item(&e.project().db), -1);
    e.catalog.reveal_item = true;
    assert_eq!(shown(&mut e).position(b), Some(2));
    let mut d = open(&mut e);
    d.views.active = None;
    apply(&mut e, &mut d);
    assert_eq!(&*e.record_items(), &[(a, 0), (b, 1), (c, 0)]);
    assert_eq!(e.project().db.parent(b), a);
    assert_eq!(e.project().rsf().unwrap(), original);
    assert_eq!(e.catalog.q, q);
}
#[test]
fn saved_view_undo_redo_and_reordering_after_an_edit() {
    let (mut e, q, kind, mat, [a, b, c]) = sample();
    let mut d = open(&mut e);
    d.insert(kind);
    d.add_view();
    d.insert(mat);
    d.views.active = Some(0);
    d.write = true;
    apply(&mut e, &mut d);
    let saved = e.project().rsf().unwrap();
    let fresh = Project::from_rsf(&saved).unwrap();
    assert_eq!(fresh.db.table_hierarchies(q).unwrap(), d.views);
    assert_eq!(&*e.record_items(), &[(b, 0), (a, 0), (c, 0)]);
    assert!(e.doc.undo());
    assert_eq!(&*e.record_items(), &[(a, 0), (b, 1), (c, 0)]);
    assert_eq!(settings(&mut e), Hierarchies::default());
    assert!(e.doc.redo());
    assert_eq!(e.project().rsf().unwrap(), saved);
    assert_eq!(settings(&mut e), d.views);
    let mut stale = open(&mut e);
    e.doc
        .edit("Изменить значение", |p| {
            p.db.set_cell(c, kind, "А")
        })
        .unwrap();
    assert_eq!(&*e.record_items(), &[(b, 0), (c, 0), (a, 0)]);
    stale.drop_view();
    assert!(stale.apply(&mut e.doc, &mut e.catalog.grouping).is_err());
    let mut next = open(&mut e);
    next.drop_view();
    assert!(next.guard());
    assert_eq!(next.views.views.len(), 1);
    next.write = true;
    apply(&mut e, &mut next);
    assert!(
        e.project()
            .db
            .table_hierarchies(q)
            .unwrap()
            .active
            .is_none()
    );
}
#[test]
fn local_selection_survives_editing_filters_and_collapsing_groups() {
    let (mut e, q, kind, _, [a, b, c]) = sample();
    let mut d = open(&mut e);
    d.insert(kind);
    apply(&mut e, &mut d);
    assert_eq!(shown(&mut e).len(), 5);
    e.catalog.grouping.fold(q, true);
    assert!(!e.catalog.grouping.accepts(q, a));
    assert_eq!(shown(&mut e).len(), 2);
    assert!(e.record_items().is_empty());
    e.catalog.grouping.fold(q, false);
    assert!(e.catalog.grouping.accepts(q, a));
    assert_eq!(shown(&mut e).len(), 5);
    e.catalog.filter = "рилож".into();
    assert_eq!(&*e.record_items(), &[(b, 0)]);
    assert_eq!(shown(&mut e).len(), 2);
    e.catalog.filter.clear();
    e.doc
        .edit("Изменить тип", |p| p.db.set_cell(b, kind, "Б"))
        .unwrap();
    assert_eq!(shown(&mut e).len(), 4);
    assert_eq!(&*e.record_items(), &[(a, 0), (b, 0), (c, 0)]);
    let doc = &e.project().db;
    assert!(doc.table_hierarchies(q).unwrap().views.is_empty());
}
#[test]
fn invalid_level_keeps_editor_intact_and_switching_to_baseline_is_possible() {
    let (mut e, _, _, _, _) = sample();
    let before = e.project().rsf().unwrap();
    let mut d = open(&mut e);
    d.add_view();
    d.write = true;
    assert!(d.apply(&mut e.doc, &mut e.catalog.grouping).is_err());
    d.insert(-1);
    assert!(d.apply(&mut e.doc, &mut e.catalog.grouping).is_err());
    d.drop_view();
    apply(&mut e, &mut d);
    assert_eq!(e.project().rsf().unwrap(), before);
    assert!(!e.doc.dirty());
}
