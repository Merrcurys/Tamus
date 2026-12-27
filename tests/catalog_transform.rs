use tamus::{
    Id, Project,
    catalog::{CatalogDrop, StreamMember, StreamSource, TransformMode::*},
    report::{Section, Template},
};

fn restore(p: &Project) -> Project {
    Project::from_rsf(&p.rsf().unwrap()).unwrap()
}
fn columns(p: &Project, q: Id) -> Vec<Id> {
    p.db.columns(q).iter().map(|r| r.attr()).collect()
}
fn region_tree() -> (Project, Id, [Id; 6], Id, Id) {
    let mut p = Project::demo();
    let q = p.add_catalog("Регионы").unwrap();
    let a = p.add_item(q, -1, "Урал").unwrap();
    let b = p.add_item(q, a, "Екатеринбург").unwrap();
    let c = p.add_item(q, b, "Центр").unwrap();
    let d = p.add_item(q, a, "Пермь").unwrap();
    let e = p.add_item(q, -1, "Сибирь").unwrap();
    let f = p.add_item(q, -1, "Поволжье").unwrap();
    let file = p.add_column(q, "Акт", "File", -1).unwrap();
    p.db.attach_file(c, file, "Акт", vec![0, 12, 255]).unwrap();
    let code = p.add_column(q, "Код офиса", "Text", -1).unwrap();
    p.db.set_cell(d, code, "П1").unwrap();
    let arr = &p.models[0].pages[&p.models[0].root].arrows[0];
    let (stream, id) = (arr.stream, arr.id);
    let members = [
        StreamMember {
            source: StreamSource::Record(a),
            status: "Утверждён".into(),
        },
        StreamMember {
            source: StreamSource::Record(b),
            status: "В работе".into(),
        },
    ];
    p.apply_stream_members(stream, id, &members, true).unwrap();
    (restore(&p), q, [a, b, c, d, e, f], file, stream)
}
#[test]
fn promotion_reuses_shortcuts_keeps_stream_status_and_combines_back_to_the_same_content() {
    let (mut p, q, [a, b, c, d, e, f], file, stream) = region_tree();
    let old = p.clone();
    let members = p.db.stream_items(stream);
    let fields = columns(&p, q);
    let change = p.transform_catalog(q, Promote).unwrap();
    assert_eq!((change.fields, change.records, change.streams), (3, 3, 1));
    assert_eq!(
        change.branches.iter().map(|b| b.node).collect::<Vec<_>>(),
        [a, e, f]
    );
    let first = change.branches[0].qualifier;
    let mut p = restore(&p);
    assert_eq!(columns(&p, q), [fields[0]]);
    assert_eq!(columns(&p, first), fields);
    assert!(p.db.items(q).is_empty());
    assert_eq!(p.db.item_tree(first), [(b, 0), (c, 1), (d, 0)]);
    assert_eq!(p.db.attachment(c, file).unwrap(), [0, 12, 255]);
    assert_eq!(p.db.stream_items(stream), members);
    assert_eq!(
        p.db.stream_members(stream)[0].source,
        StreamSource::Catalog(first)
    );
    assert_eq!(
        p.db.stream_members(stream)[1].source,
        StreamSource::Record(b)
    );
    let back = p.transform_catalog(q, Combine).unwrap();
    assert_eq!(back.records, 6);
    let p = restore(&p);
    assert_eq!(p.db.item_tree(q), old.db.item_tree(q));
    assert_eq!(columns(&p, q), fields);
    assert_eq!(p.db.stream_items(stream), members);
    assert_eq!(p.db.attachment(c, file).unwrap(), [0, 12, 255]);
    assert_eq!(p.db.stream_members(stream), old.db.stream_members(stream));
    assert!(p.compare(&old).unwrap().changes.is_empty());
}

#[test]
fn preserve_roots_with_extra_data_and_start_each_new_table_with_its_own_sibling_list() {
    let (mut p, q, [a, b, c, d, e, f], file, stream) = region_tree();
    p.db.attach_file(e, file, "Документ", vec![1, 22, 3])
        .unwrap();
    let raw = p.rsf().unwrap();
    let err = p.transform_catalog(q, Promote).unwrap_err();
    assert!(err.to_string().contains("Сохранить верхние записи"));
    assert_eq!(raw, p.rsf().unwrap());
    let change = p.transform_catalog(q, Preserve).unwrap();
    assert_eq!((change.streams, change.records), (0, 6));
    let mut p = restore(&p);
    for (branch, root) in change.branches.iter().zip([a, e, f]) {
        assert_ne!(branch.node, root);
        assert_eq!(p.db.children(branch.qualifier, -1), [root]);
        assert_eq!(
            p.db.value("hierarchicals", root, p.db.attr("HierarchicalAttribute"))
                .unwrap()
                .id("PREVIOUS_ELEMENT_ID"),
            -1
        );
    }
    assert_eq!(p.db.attachment(e, file).unwrap(), [1, 22, 3]);
    assert_eq!(
        p.db.stream_members(stream)[0].source,
        StreamSource::Record(a)
    );
    let n = change.branches.iter().map(|v| v.node).collect::<Vec<_>>();
    p.transform_catalog(q, Combine).unwrap();
    let p = restore(&p);
    assert_eq!(
        p.db.item_tree(q),
        [
            (n[0], 0),
            (a, 1),
            (b, 2),
            (c, 3),
            (d, 2),
            (n[1], 0),
            (e, 1),
            (n[2], 0),
            (f, 1)
        ]
    );
    assert_eq!(p.db.attachment(e, file).unwrap(), [1, 22, 3]);
}

#[test]
fn nested_tables_become_a_single_hierarchy_with_the_union_of_fields() {
    let mut p = Project::demo();
    let q = p.add_catalog("Компания").unwrap();
    let sub = p.add_catalog("Производство").unwrap();
    let a = p.add_catalog("Сборка").unwrap();
    let b = p.add_catalog("Склад").unwrap();
    let c = p.add_catalog("Продажи").unwrap();
    for (id, parent) in [(sub, q), (a, sub), (b, sub), (c, q)] {
        p.move_catalog(id, CatalogDrop::Inside(parent)).unwrap();
    }
    let x = p.add_item(a, -1, "Начальник").unwrap();
    let y = p.add_item(b, -1, "Кладовщик").unwrap();
    let z = p.add_item(c, -1, "Стажёр").unwrap();
    let amount = p.add_column(b, "Стаж", "Long", -1).unwrap();
    p.db.set_cell(y, amount, "13").unwrap();
    let phone = p.add_column(c, "Телефон", "Text", -1).unwrap();
    p.db.set_cell(z, phone, "+71").unwrap();
    let change = p.transform_catalog(q, Combine).unwrap();
    let nodes = change.branches.iter().map(|b| b.node).collect::<Vec<_>>();
    assert_eq!(change.fields, 3);
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("Компания.ramus");
    p.write_directory(&path).unwrap();
    let read = Project::open_directory(&path).unwrap();
    assert_eq!(read.catalogs().len(), 1);
    assert_eq!(
        read.db.item_tree(q),
        [
            (nodes[0], 0),
            (nodes[1], 1),
            (x, 2),
            (nodes[2], 1),
            (y, 2),
            (nodes[3], 0),
            (z, 1)
        ]
    );
    assert_eq!(read.db.cell(y, amount), "13");
    assert_eq!(read.db.cell(z, phone), "+71");
    assert_eq!(read.db.label(nodes[0]), "Производство");
}

#[test]
fn naming_collisions_need_a_lossless_choice_and_incompatible_schema_is_atomic() {
    let (mut p, q, _, _, _) = region_tree();
    p.add_catalog("Урал").unwrap();
    let data = p.rsf().unwrap();
    assert!(p.transform_catalog(q, Promote).is_err());
    assert_eq!(p.rsf().unwrap(), data);
    let plan = p.transform_catalog(q, Preserve).unwrap();
    assert_eq!(plan.branches[0].name, "Урал (2)");
    let a = plan.branches[0].qualifier;
    let b = plan.branches[1].qualifier;
    p.add_column(a, "Ключ", "Long", -1).unwrap();
    p.add_column(b, "Ключ", "Text", -1).unwrap();
    let data = p.rsf().unwrap();
    assert!(
        p.transform_catalog(q, Combine)
            .unwrap_err()
            .to_string()
            .contains("Ключ")
    );
    assert_eq!(p.rsf().unwrap(), data);
}

#[test]
fn externally_named_sources_cannot_be_emptied_or_retired_under_a_report_or_reference() {
    let (p, q, _, _, _) = region_tree();
    for mode in [Promote, Preserve, Combine] {
        let mut copy = p.clone();
        let target = if mode == Combine {
            copy.transform_catalog(q, Promote).unwrap().branches[0].qualifier
        } else {
            q
        };
        let mut t = Template::new(target, "");
        t.sections.push(Section::label("Отделы"));
        copy.add_report(-1, "Список", &t).unwrap();
        let bytes = copy.rsf().unwrap();
        assert!(
            copy.transform_catalog(q, mode)
                .unwrap_err()
                .to_string()
                .contains("Список")
        );
        assert_eq!(copy.rsf().unwrap(), bytes);
    }
    let mut copy = p.clone();
    copy.add_attribute("Регион", "OtherElement", q).unwrap();
    assert!(copy.transform_catalog(q, Preserve).is_err());
}

#[test]
fn keep_mode_preserves_named_columns_and_works_inside_a_group() {
    let (mut original, q, [a, b, c, _, e, f], _, _) = region_tree();
    let outer = original.group_catalog(q, "Справочники").unwrap();
    let new_title = columns(&original, q)[2];
    for (id, value) in [(a, "У-1"), (b, "У-2"), (c, "У-3"), (e, "С-1"), (f, "П-1")] {
        original.db.set_cell(id, new_title, value).unwrap();
    }
    original
        .set_catalog_name_field(q, new_title, false)
        .unwrap();
    let mut p = restore(&original);
    let order = columns(&p, q);
    let seed = p.rsf().unwrap();
    assert!(p.transform_catalog(q, Promote).is_err());
    assert_eq!(p.rsf().unwrap(), seed);
    let change = p.transform_catalog(q, Preserve).unwrap();
    let mut p = restore(&p);
    for branch in &change.branches {
        let r = p.db.qualifier(branch.qualifier).unwrap();
        assert_eq!(r.id("ATTRIBUTE_FOR_NAME"), new_title);
        assert_eq!(columns(&p, branch.qualifier), order);
    }
    assert_eq!(p.db.label(b), "У-2");
    assert_eq!(p.db.cell(b, order[1]), "Екатеринбург");
    p.transform_catalog(q, Combine).unwrap();
    let restored = restore(&p);
    assert_eq!(restored.catalog_tree()[1].parent, outer);
    assert_eq!(restored.db.cell(b, order[1]), "Екатеринбург");
    assert_eq!(restored.db.label(b), "У-2");
    assert_eq!(columns(&restored, q), order);
}

#[test]
fn combining_a_different_name_column_must_not_overwrite_an_existing_value() {
    let mut p = Project::demo();
    let q = p.add_catalog("Отделы").unwrap();
    let row = p.add_item(q, -1, "Отдел контроля").unwrap();
    let code = p.add_column(q, "Артикул", "Text", -1).unwrap();
    p.db.set_cell(row, code, "Д-2").unwrap();
    p.set_catalog_name_field(q, code, false).unwrap();
    let group = p.group_catalog(q, "Справочники").unwrap();
    let before = p.rsf().unwrap();
    assert!(p.transform_catalog(group, Combine).is_err());
    assert_eq!(before, p.rsf().unwrap());
}
