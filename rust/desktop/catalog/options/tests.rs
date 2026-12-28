use super::*;
fn sample() -> (Editor, Id, Id, Id) {
    let mut p = Project::demo();
    let q = p.add_catalog("Отгрузки").unwrap();
    let first = p.add_column(q, "Тариф", "Long", -1).unwrap();
    let second = p.add_column(q, "Стоимость", "Currency", -1).unwrap();
    let mut e = Editor::new(Preferences::default());
    e.doc = Session::new(p, true);
    e.switch(View::Catalog);
    e.select_data_source(q);
    (e, q, first, second)
}
#[test]
fn catalog_preferences_share_the_field_order_naming_icons_formula_and_history_editors() {
    let (mut e, q, a, b) = sample();
    e.open_catalog_options(false);
    let Some(Dialog::CatalogOptions(mut f)) = e.dialog.take() else {
        panic!()
    };
    assert_eq!(f.q, q);
    assert!(!f.changed());
    f.order.swap(1, 2);
    assert!(f.guard() && f.discard);
    assert!(f.guard() && !f.discard);
    f.save(&mut e.doc).unwrap();
    assert_eq!(e.project().db.columns(q)[1].attr(), b);
    assert!(e.doc.undo());
    assert_eq!(e.project().db.columns(q)[1].attr(), a);
    e.catalog_action(q, Action::Library);
    assert!(matches!(e.dialog, Some(Dialog::Attributes(_))));
    e.catalog_action(q, Action::Names);
    assert!(matches!(e.dialog, Some(Dialog::Names(_))));
    e.catalog_action(q, Action::Icons);
    assert!(matches!(e.dialog, Some(Dialog::CatalogIcons(_))));
    e.catalog_action(q, Action::Field(a));
    assert!(matches!(e.dialog,Some(Dialog::Data(Form::Attribute{attr,..})) if attr==a));
    e.catalog_action(
        q,
        Action::Formula(Target::Column {
            qualifier: q,
            attribute: a,
        }),
    );
    assert!(matches!(e.dialog, Some(Dialog::Formula(_))));
    e.catalog_action(q, Action::History(b));
    assert!(matches!(e.dialog, Some(Dialog::CellHistory(_))));
    assert!(!e.doc.dirty());
}
#[test]
fn catalog_options_keep_a_changed_list_separate_from_table_rows() {
    let (mut e, q, a, _) = sample();
    e.open_catalog_options(true);
    let Some(Dialog::CatalogOptions(mut f)) = e.dialog.take() else {
        panic!()
    };
    assert!(f.show_list);
    f.list.test_edit(a, "42");
    assert!(f.changed());
    e.doc
        .edit("Переименовать", |p| {
            p.rename_catalog(q, "Работы")
        })
        .unwrap();
    assert!(f.save(&mut e.doc).is_err());
    assert!(e.project().db.catalog_list_fields().is_empty());
    assert!(e.doc.undo());
    f.save(&mut e.doc).unwrap();
    let n = e
        .project()
        .catalog_tree()
        .into_iter()
        .find(|r| r.qualifier == q)
        .unwrap()
        .node
        .unwrap();
    assert_eq!(e.project().db.cell(n, a), "42");
    assert!(e.project().db.items(q).is_empty());
    assert!(e.doc.undo());
    assert!(!e.doc.dirty());
}
