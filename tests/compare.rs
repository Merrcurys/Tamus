use tamus::{
    Project,
    compare::{Kind, State},
    search::Target,
    templates::Example,
};

#[test]
fn no_false_changes_from_serialization() {
    for case in Example::ALL {
        let p = case.build().unwrap();
        let other = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        let result = p.compare(&other).unwrap();
        assert!(result.changes.is_empty(), "{case:?} {result:?}");
    }
}
#[test]
fn a_rename_is_one_change_and_not_a_new_object() {
    let a = Example::Order.build().unwrap();
    let mut b = a.clone();
    let page = a.models[0].root;
    let block = b.page_mut(page).unwrap().blocks[0].id;
    b.page_mut(page).unwrap().blocks[0].name = "Новая подпись".into();
    let result = a.compare(&b).unwrap();
    assert_eq!(result.changes.len(), 1, "{result:?}");
    let c = &result.changes[0];
    assert_eq!(c.kind, Kind::Block);
    assert_eq!(c.state, State::Edited);
    assert_eq!(c.after, Some(Target::Block { page, block }));
    assert_eq!(c.fields.len(), 1);
    assert_eq!(c.fields[0].name, "Название");
    assert_eq!(c.fields[0].after.as_deref(), Some("Новая подпись"));
}

#[test]
fn field_values_formula_matrix_roles_and_attachment_replacement() {
    use tamus::formula::Target as F;
    let mut a = Project::empty();
    let work = a.add_catalog("Этапы").unwrap();
    let roles = a.add_catalog("Роли").unwrap();
    let role = a.add_item(roles, -1, "Диспетчер").unwrap();
    let item = a.add_item(work, -1, "Заявки").unwrap();
    let matrix = a
        .add_column(work, "Исполнители", "ElementList", roles)
        .unwrap();
    let units = a.add_column(work, "Часы", "Double", -1).unwrap();
    let costs = a.add_column(work, "Сумма", "Double", -1).unwrap();
    a.db.set_cell(item, units, "2").unwrap();
    a.db.link(matrix, item, role, Some("R")).unwrap();
    a.db.put_file("memo.bin", vec![21; 16]).unwrap();
    a.db.put_file("user/prefs", vec![0]).unwrap();
    let mut b = a.clone();
    b.db.set_cell(item, units, "3").unwrap();
    b.set_formula(
        F::Column {
            qualifier: work,
            attribute: costs,
        },
        "[Часы]*2",
        true,
    )
    .unwrap();
    b.db.link(matrix, item, role, Some("A")).unwrap();
    b.db.put_file("memo.bin", vec![22; 16]).unwrap();
    b.db.put_file("user/prefs", vec![1]).unwrap();
    let diff = a.compare(&b).unwrap();
    for kind in [Kind::Matrix, Kind::Item, Kind::Formula, Kind::File] {
        assert!(
            diff.changes.iter().any(|c| c.kind == kind),
            "{kind:?} {diff:?}"
        );
    }
    let file = diff.changes.iter().find(|c| c.kind == Kind::File).unwrap();
    assert_eq!(file.title, "memo.bin");
    assert_ne!(file.fields[0].before, file.fields[0].after);
    let proj = diff
        .changes
        .iter()
        .find(|c| c.kind == Kind::Matrix)
        .unwrap();
    assert!(
        proj.fields
            .iter()
            .any(|f| f.before.as_deref() == Some("R") && f.after.as_deref() == Some("A"))
    );
    let entry = diff.changes.iter().find(|c| c.kind == Kind::Item).unwrap();
    assert!(entry.fields.iter().any(|f| f.name.starts_with("Часы")));
    assert!(!diff.changes.iter().any(|c| c.title == "user/prefs"));
}

#[test]
fn new_and_removed_items_have_correct_destinations() {
    let a = Project::demo();
    let mut b = a.clone();
    let page = b.models[0].root;
    let block = b
        .add_block(page, tamus::Point::new(340., 70.), "Проверить", 3)
        .unwrap();
    let dest = Target::Block { page, block };
    let diff = a.compare(&b).unwrap();
    assert!(
        diff.changes
            .iter()
            .any(|c| c.state == State::Added && c.before.is_none() && c.after == Some(dest))
    );
    let reverse = b.compare(&a).unwrap();
    assert!(
        reverse
            .changes
            .iter()
            .any(|c| c.state == State::Removed && c.after.is_none() && c.before == Some(dest))
    );
    assert_eq!(diff.added, reverse.removed);
}

#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn legacy_renames_do_not_report_other_visual_changes() {
    for name in [
        "ru/Пример модели.rsf",
        "ru/Model example.rsf",
        "en/Enterprise activity.rsf",
    ] {
        let p = Project::open(&std::path::Path::new("../ramus/dest/doc").join(name)).unwrap();
        let other = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        assert!(p.compare(&other).unwrap().changes.is_empty());
        let mut b = other.clone();
        let root = b.models[0].root;
        b.page_mut(root).unwrap().blocks[0].name = "Согласование".into();
        let diff = p.compare(&b).unwrap();
        assert_eq!(diff.changes.len(), 1, "{name}");
        assert_eq!(diff.changes[0].kind, Kind::Block);
    }
}
