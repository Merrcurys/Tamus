use super::*;
fn setup() -> (Editor, Id, Id, Id, Id) {
    let mut p = Project::demo();
    let a = p.add_catalog("Регионы").unwrap();
    let b = p.add_catalog("Города").unwrap();
    let c = p.add_catalog("Склады").unwrap();
    let d = p.add_catalog("Персонал").unwrap();
    p.add_item(c, -1, "Север").unwrap();
    p.move_catalog(c, Inside(b)).unwrap();
    p.move_catalog(b, Inside(a)).unwrap();
    let mut e = Editor::new(Preferences::default());
    e.doc = Session::new(p, true);
    e.switch(View::Catalog);
    e.select_data_source(c);
    e.catalog_entries();
    (e, a, b, c, d)
}
#[test]
fn hit_testing_excludes_the_source_its_children_and_populated_destinations() {
    let (mut e, a, b, c, d) = setup();
    let entries = e.catalog_entries();
    assert_eq!(
        entries.iter().map(|r| r.qualifier).collect::<Vec<_>>(),
        [a, b, c, d]
    );
    for target in 0..=2 {
        for y in [0.09, 0.5, 0.9] {
            assert_eq!(sidebar::destination(&entries, 0, target, y), None);
        }
    }
    assert_eq!(sidebar::destination(&entries, 3, 2, 0.5), None);
    assert_eq!(sidebar::destination(&entries, 3, 1, 0.5), Some(Inside(b)));
    assert_eq!(sidebar::destination(&entries, 3, 2, 0.05), Some(Before(c)));
    assert_eq!(sidebar::destination(&entries, 3, 2, 0.95), Some(After(c)));
    assert_eq!(sidebar::destination(&entries, 3, 0, 0.95), None);
    assert_eq!(sidebar::destination(&entries, 2, 3, 0.05), Some(Before(d)));
}
#[test]
fn folds_are_local_search_shows_ancestors_and_does_not_change_the_folds() {
    let (mut e, a, _, c, _) = setup();
    let before = e.project().rsf().unwrap();
    e.folder_action(Command::Fold(true));
    assert_eq!(e.catalog.q, a);
    assert_eq!(e.catalog.groups.visible(""), [0, 3]);
    assert_eq!(e.catalog.groups.visible("склад"), [0, 1, 2]);
    assert_eq!(e.catalog.groups.visible("о"), [0, 1, 3]);
    assert_eq!(e.catalog.groups.visible(""), [0, 3]);
    e.select_data_source(c);
    e.catalog_entries();
    assert_eq!(e.catalog.groups.visible(""), [0, 1, 2, 3]);
    assert_eq!(e.project().rsf().unwrap(), before);
    assert!(e.doc.can_undo().is_none());
}
#[test]
fn moving_an_entire_branch_reveals_its_destination_and_is_reversible() {
    let (mut e, a, b, c, d) = setup();
    let before = e.project().rsf().unwrap();
    e.folder_action(Command::Move(b, Inside(d)));
    assert_eq!(e.catalog.q, b);
    let list = e.catalog_entries();
    assert_eq!(
        list.iter().map(|r| r.qualifier).collect::<Vec<_>>(),
        [a, d, b, c]
    );
    let saved = e.project().rsf().unwrap();
    e.history(false);
    assert_eq!(e.project().rsf().unwrap(), before);
    e.history(true);
    assert_eq!(e.project().rsf().unwrap(), saved);
    assert_eq!(e.catalog_entries()[3].parent, b);
}

#[test]
fn dragging_a_catalog_folder_in_the_window_moves_its_children_and_one_undo_brings_them_back() {
    let (mut e, a, b, c, d) = setup();
    let before = e.project().rsf().unwrap();
    let mut window = crate::desktop::test_window::Window::new(&mut e, vec2(1190., 770.));
    window.drag_branch(&mut e, "Регионы", "Склады");
    assert_eq!(
        e.project().rsf().unwrap(),
        before,
        "нельзя переместить папку в её потомка"
    );
    window.drag_branch(&mut e, "Города", "Персонал");
    let list = e.catalog_entries();
    assert_eq!(
        list.iter().map(|r| r.qualifier).collect::<Vec<_>>(),
        [a, d, b, c]
    );
    assert_eq!(list[2].parent, d);
    assert_eq!(list[3].parent, b);
    e.history(false);
    assert_eq!(e.project().rsf().unwrap(), before);
}
