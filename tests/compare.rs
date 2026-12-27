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
        let id = b.page(root).unwrap().blocks[0].id;
        let mut b = other;
        let d = b.page_mut(id).unwrap();
        d.revised = "2012-02-29T04:05:06.000Z".into();
        d.readers.push(tamus::model::Reader {
            name: "Вера".into(),
            date: "2012-02-29".into(),
        });
        d.author = "Инженер".into();
        let after = Project::from_rsf(&b.rsf().unwrap()).unwrap();
        let diff = p.compare(&after).unwrap();
        assert_eq!(diff.changes.len(), 1, "{name} {diff:?}");
        assert_eq!(diff.changes[0].kind, Kind::Sheet);
        assert_eq!(after.page(id).unwrap().arrows, p.page(id).unwrap().arrows);
        b.page_mut(id).unwrap().blocks[0].name = "Согласование".into();
        let after = Project::from_rsf(&b.rsf().unwrap()).unwrap();
        let diff = p.compare(&after).unwrap();
        assert_eq!(diff.changes.len(), 2, "{name} {diff:?}");
        assert_eq!(after.page(id).unwrap().arrows, p.page(id).unwrap().arrows);
    }
}

#[test]
fn legacy_xml_dates_distinguish_edits_from_format_changes() {
    use tamus::{idl::Encoding, render};
    let mut a = Project::demo();
    let m = &mut a.models[0];
    m.created = "10/17/09 3:38 PM".into();
    let root = m.root;
    let page = a.page_mut(root).unwrap();
    page.created = "9/3/09 5:23 PM".into();
    page.revised = "04.09.09, 17:05".into();
    let svg = render::svg(&a.models[0], root).unwrap();
    assert!(svg.contains("03.09.2009") && svg.contains("04.09.2009"));
    let idl = String::from_utf8(a.models[0].idl(Encoding::Utf8).unwrap()).unwrap();
    assert!(idl.contains("CREATION DATE 3/9/2009") && idl.contains("REVISION DATE 4/9/2009"));
    assert!(idl.contains("CREATION DATE 17/10/2009"));
    let mut b = a.clone();
    b.models[0].created = "2009-10-17T15:38:00.000Z".into();
    b.page_mut(root).unwrap().created = "2009-09-03T17:23:00.000Z".into();
    b.page_mut(root).unwrap().revised = "2009-09-04T17:05:00.000Z".into();
    let delta = a.compare(&b).unwrap();
    assert!(delta.changes.is_empty(), "{delta:?}");
    b.page_mut(root).unwrap().revised = "2009-09-04T17:05:00.000123Z".into();
    let delta = a.compare(&b).unwrap();
    assert_eq!(delta.changes.len(), 1);
    assert_eq!(delta.changes[0].fields[0].name, "Изменён");
}

#[test]
fn parent_author_and_ramus_system_revision_reach_only_the_right_branch() {
    use tamus::{Notation, dates::inherited, idl::Encoding, render};
    let mut p = Project::demo();
    let root = p.models[0].root;
    let a0 = p.page(root).unwrap().blocks[0].id;
    let a1 = p.page(a0).unwrap().blocks[0].id;
    let a2 = p.page(a0).unwrap().blocks[1].id;
    p.decompose(a0, a1, Notation::Idef0).unwrap();
    p.decompose(a0, a2, Notation::Idef0).unwrap();
    let d = p.page_mut(root).unwrap();
    d.author = "Ирина".into();
    d.created = "2019-12-01T04:05:06.000Z".into();
    d.system_revised = "2020-05-01T00:00:00.000Z".into();
    let d = p.page_mut(a0).unwrap();
    d.revised = "2021-08-03T00:00:00.000Z".into();
    let d = p.page_mut(a1).unwrap();
    d.created = "2022-10-19T00:00:00.000Z".into();
    d.author = "Лена".into();
    d.system_revised = "2023-02-06T00:00:00.000Z".into();
    let restored = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let m = &restored.models[0];
    let nodes = m.tree();
    let defaults = |id| inherited(m, &nodes).find(|(n, _)| n.id == id).unwrap().1;
    assert_eq!(defaults(a1).revised, Some("2023-02-06T00:00:00.000Z"));
    assert_eq!(defaults(a2).revised, Some("2020-05-01T00:00:00.000Z"));
    assert_eq!(defaults(a2).author, Some("Ирина"));
    assert_eq!(defaults(a2).created, Some("2019-12-01T04:05:06.000Z"));
    let svg = render::svg(m, a0).unwrap();
    assert!(svg.contains("Ирина") && svg.contains("01.12.2019") && svg.contains("03.08.2021"));
    let a = render::svg(m, a1).unwrap();
    assert!(a.contains("Лена") && a.contains("19.10.2022") && a.contains("06.02.2023"));
    let b = render::svg(m, a2).unwrap();
    assert!(b.contains("Ирина") && b.contains("01.12.2019") && b.contains("01.05.2020"));
    let body = String::from_utf8(m.idl(Encoding::Utf8).unwrap()).unwrap();
    assert!(body.contains("REVISION DATE 3/8/2021") && body.contains("REVISION DATE 1/5/2020"));
    let mut without = restored;
    without.page_mut(root).unwrap().system_revised.clear();
    let m = &without.models[0];
    let d = inherited(m, &nodes).find(|(n, _)| n.id == a2).unwrap().1;
    assert_eq!(d.revised, Some("2021-08-03T00:00:00.000Z"));
}

#[test]
fn a_changed_order_of_automatic_terms_is_visible_without_an_explicit_rename() {
    let mut p = Project::demo();
    let root = p.models[0].root;
    let stream = p.page(root).unwrap().arrows[0].stream;
    let q = p.add_catalog("Источники").unwrap();
    let one = p.add_item(q, -1, "Факт").unwrap();
    let two = p.add_item(q, -1, "План").unwrap();
    p.set_stream_items(
        stream,
        &[(one, String::new()), (two, "1|одобрен".into())],
        true,
    )
    .unwrap();
    let mut other = p.clone();
    other
        .set_stream_items(
            stream,
            &[(two, "1|одобрен".into()), (one, String::new())],
            true,
        )
        .unwrap();
    let result = p.compare(&other).unwrap();
    assert!(!result.changes.is_empty());
    for c in result.changes {
        assert_eq!(c.kind, Kind::Arrow);
        // A different line wrap can also move an automatic caption.
        assert!(
            c.fields
                .iter()
                .all(|f| matches!(f.name.as_str(), "Подпись" | "Подпись по составу")),
            "{c:?}"
        );
        let field = c
            .fields
            .iter()
            .find(|f| f.name == "Подпись по составу")
            .unwrap();
        assert_eq!(field.before.as_deref(), Some("Факт;\nПлан (одобрен)"));
        assert_eq!(field.after.as_deref(), Some("План (одобрен);\nФакт"));
    }
}

#[test]
fn free_attribute_and_first_binding_are_separate_changes() {
    let mut p = Project::demo();
    let q = p.add_catalog("Реестр").unwrap();
    let mut between = p.clone();
    let id = between.add_attribute("Единица", "Variant", -1).unwrap();
    between
        .db
        .set_variant_options(id, &[tamus::catalog::VariantOption::new("кг")])
        .unwrap();
    let diff = p.compare(&between).unwrap();
    assert_eq!((diff.added, diff.edited), (1, 0));
    let field = &diff.changes[0];
    assert_eq!(field.kind, Kind::Column);
    assert_eq!(field.context, "Набор атрибутов");
    assert!(
        field
            .fields
            .iter()
            .any(|f| f.after.as_deref() == Some("кг"))
    );
    let mut linked = between.clone();
    linked.db.share_attributes(&[id], &[q]).unwrap();
    let diff = between.compare(&linked).unwrap();
    assert_eq!((diff.added, diff.edited), (0, 1));
    let field = &diff.changes[0];
    assert_eq!(field.kind, Kind::Column);
    assert_eq!(field.after, Some(Target::Catalog { qualifier: q }));
    assert_eq!(field.fields.len(), 1);
    let restored = Project::from_rsf(&linked.rsf().unwrap()).unwrap();
    assert!(linked.compare(&restored).unwrap().changes.is_empty());
    assert_eq!(between.compare(&p).unwrap().removed, 1);
}

#[test]
fn saved_view_comparison_tracks_order_selection_and_children_without_touching_records() {
    use tamus::catalog::{Hierarchies, Hierarchy};
    let mut p = Project::demo();
    let q = p.add_catalog("Договоры").unwrap();
    let key = p.add_column(q, "Тип", "Text", -1).unwrap();
    let stage = p.add_column(q, "Статус", "Text", -1).unwrap();
    p.add_item(q, -1, "Тест").unwrap();
    let mut b = p.clone();
    let mut settings = Hierarchies {
        active: None,
        views: vec![Hierarchy {
            fields: vec![key, stage],
            show_base: false,
        }],
    };
    b.db.set_table_hierarchies(q, &settings).unwrap();
    let diff = p.compare(&b).unwrap();
    assert_eq!(diff.changes.len(), 1);
    assert_eq!(diff.changes[0].kind, Kind::Catalog);
    assert_eq!(diff.changes[0].fields.len(), 2);
    let mut c = b.clone();
    settings.views[0].fields.reverse();
    settings.views[0].show_base = true;
    settings.active = Some(0);
    c.db.set_table_hierarchies(q, &settings).unwrap();
    let restored = Project::from_rsf(&c.rsf().unwrap()).unwrap();
    assert!(c.compare(&restored).unwrap().changes.is_empty());
    let diff = b.compare(&restored).unwrap();
    assert_eq!(diff.changes.len(), 1);
    let fields = &diff.changes[0].fields;
    assert_eq!(fields.len(), 3);
    assert!(
        fields
            .iter()
            .any(|f| f.name == "Выбранный вид" && f.after.as_deref() == Some("1"))
    );
    assert!(
        fields
            .iter()
            .any(|f| f.after == Some(format!("#{stage} → #{key}")))
    );
    settings.active = None;
    c.db.set_table_hierarchies(q, &settings).unwrap();
    assert_eq!(c.compare(&restored).unwrap().changes[0].fields.len(), 1);
}
