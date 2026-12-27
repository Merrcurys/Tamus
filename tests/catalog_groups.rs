use tamus::{
    Id, Project,
    catalog::{CatalogDrop::*, MovePolicy},
};
fn setup() -> (Project, Id, Id, Id) {
    let mut p = Project::demo();
    let a = p.add_catalog("Регионы").unwrap();
    let b = p.add_catalog("Города").unwrap();
    let c = p.add_catalog("Страны").unwrap();
    p.add_item(a, -1, "Урал").unwrap();
    p.add_item(b, -1, "Екатеринбург").unwrap();
    (p, a, b, c)
}
fn order(p: &Project) -> Vec<(Id, usize)> {
    p.catalog_tree()
        .iter()
        .map(|r| (r.qualifier, r.depth))
        .collect()
}
fn reopen(p: &Project) -> Project {
    Project::from_rsf(&p.rsf().unwrap()).unwrap()
}
#[test]
fn wrap_a_classifier_in_a_group_and_move_the_whole_branch_between_siblings() {
    let (mut p, a, b, c) = setup();
    let old = reopen(&p);
    let g = p.group_catalog(b, "Справочники").unwrap();
    assert_eq!(order(&p), [(a, 0), (g, 0), (b, 1), (c, 0)]);
    let row = p
        .catalog_tree()
        .into_iter()
        .find(|r| r.qualifier == b)
        .unwrap();
    assert_eq!((row.parent, row.children, row.records), (g, 0, 1));
    p.move_catalog(a, Inside(g)).unwrap();
    let outer = p.group_catalog(g, "Адреса").unwrap();
    p.move_catalog(outer, After(c)).unwrap();
    assert_eq!(order(&p), [(c, 0), (outer, 0), (g, 1), (b, 2), (a, 2)]);
    let mut p = reopen(&p);
    assert_eq!(p.catalog_tree()[1].children, 1);
    assert_eq!(p.catalog_tree()[2].children, 2);
    assert_eq!(p.db.items(a), old.db.items(a));
    assert_eq!(p.db.items(b), old.db.items(b));
    p.move_catalog(b, Before(outer)).unwrap();
    p.move_catalog(a, Root).unwrap();
    assert_eq!(order(&p), [(c, 0), (b, 0), (outer, 0), (g, 1), (a, 0)]);
    assert!(!p.db.is_catalog_group(g));
    assert!(p.add_item(g, -1, "Первый").is_ok());
    let diff = old.compare(&p).unwrap();
    assert!(
        diff.changes
            .iter()
            .any(|c| c.fields.iter().any(|f| f.name == "После"))
    );
}
#[test]
fn refuse_a_cycle_populated_parent_foreign_node_or_data_in_a_group_without_changes() {
    let (mut p, a, b, c) = setup();
    p.move_catalog(b, Inside(c)).unwrap();
    let outer = p.group_catalog(c, "Адреса").unwrap();
    let before = p.rsf().unwrap();
    let row = p.db.items(a)[0].element();
    for (q, place) in [
        (outer, Inside(c)),
        (c, Inside(c)),
        (c, Before(b)),
        (b, Inside(a)),
        (a, After(a)),
        (a, Before(-1)),
        (p.models[0].qualifier, Root),
    ] {
        assert!(p.move_catalog(q, place).is_err(), "{q} {place:?}");
    }
    assert!(p.group_catalog(-1, "Лишний").is_err());
    assert!(p.group_catalog(a, "Города").is_err());
    assert!(p.add_item(outer, -1, "Пусто").is_err());
    assert!(
        p.plan_item_move(&[row], c, -1, MovePolicy::Preserve)
            .is_err()
    );
    assert_eq!(p.rsf().unwrap(), before);
}
#[test]
fn sibling_position_uses_the_list_after_removing_the_source_and_sort_keeps_levels() {
    let (mut p, a, b, c) = setup();
    let d = p.add_catalog("Адрес").unwrap();
    p.move_catalog(a, After(c)).unwrap();
    assert_eq!(order(&p), [(b, 0), (c, 0), (a, 0), (d, 0)]);
    p.move_catalog(b, Before(a)).unwrap();
    assert_eq!(order(&p), [(c, 0), (b, 0), (a, 0), (d, 0)]);
    p.move_catalog(a, Inside(c)).unwrap();
    p.move_catalog(b, Inside(c)).unwrap();
    p.sort_catalogs().unwrap();
    assert_eq!(order(&p), [(d, 0), (c, 0), (b, 1), (a, 1)]);
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Адреса.ramus");
    p.write_directory(&path).unwrap();
    let restored = Project::open_directory(&path).unwrap();
    assert_eq!(p.catalog_tree(), restored.catalog_tree());
    assert!(p.compare(&restored).unwrap().changes.is_empty());
}

#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn legacy_projects_keep_their_own_classifier_order() {
    for (name, first, last) in [
        ("ru/Model example.rsf", 10, 19),
        ("en/Enterprise activity.rsf", 19, 10),
        ("ru/Пример модели.rsf", 10, 19),
    ] {
        let file = std::path::Path::new("../ramus/dest/doc").join(name);
        let mut p = Project::open(&file).unwrap();
        let original = reopen(&p);
        let tree = p.catalog_tree();
        assert_eq!(tree.len(), 13);
        assert_eq!(tree[0].qualifier, first);
        assert_eq!(tree.iter().filter(|r| r.children > 0).count(), 3);
        assert_eq!(tree.iter().filter(|r| r.depth == 1).count(), 10);
        assert_eq!(tree, original.catalog_tree());
        p.move_catalog(last, Before(first)).unwrap();
        let p = reopen(&p);
        assert_eq!(p.catalog_tree()[0].qualifier, last);
        assert_eq!(p.models.len(), original.models.len());
        assert_eq!(p.db.rows("elements"), original.db.rows("elements"));
        assert!(
            p.compare(&original)
                .unwrap()
                .changes
                .iter()
                .all(|c| c.kind == tamus::compare::Kind::Catalog)
        );
    }
}
