use tamus::{Id, Project, formula::Target};

fn name(p: &Project, q: Id) -> Id {
    p.db.qualifier(q).unwrap().id("ATTRIBUTE_FOR_NAME")
}

#[test]
fn choices_preview_empty_values_and_duplicates_before_updating_labels_and_streams() {
    let mut p = Project::demo();
    let root = p.models[0].root;
    let s = p.page(root).unwrap().arrows[0].stream;
    let q = p.add_catalog("Персонал").unwrap();
    let old = name(&p, q);
    let anna = p.add_item(q, -1, "Анна").unwrap();
    let jane = p.add_item(q, anna, "Жанна").unwrap();
    let peter = p.add_item(q, -1, "Пётр").unwrap();
    let code = p.add_column(q, "Табельный номер", "Long", -1).unwrap();
    let role = p.add_column(q, "Должность", "Text", -1).unwrap();
    p.db.set_cell(anna, role, "Технолог").unwrap();
    p.db.set_cell(jane, role, "технолог").unwrap();
    p.set_stream_items(s, &[(anna, "".into())], true).unwrap();
    let before = p.rsf().unwrap();
    let plan = p.plan_catalog_name(q, role).unwrap();
    assert_eq!(
        (
            plan.previous,
            plan.rows.len(),
            plan.missing,
            plan.repeated,
            plan.repairs
        ),
        (old, 3, 1, 1, 0)
    );
    assert!(p.set_catalog_name_field(q, role, false).is_err());
    assert!(p.set_catalog_name_field(q, code, true).is_err());
    assert!(
        p.set_catalog_name_field(p.models[0].qualifier, old, false)
            .is_err()
    );
    assert_eq!(before, p.rsf().unwrap());
    p.set_catalog_name_field(q, role, true).unwrap();
    assert_eq!(
        p.db.columns(q).iter().map(|r| r.attr()).collect::<Vec<_>>(),
        [role, old, code]
    );
    assert_eq!(name(&p, q), role);
    assert_eq!(p.db.label(anna), "Технолог");
    assert_eq!(p.db.cell(anna, old), "Анна");
    assert_eq!(p.db.label(jane), "технолог");
    assert_eq!(p.db.parent(jane), anna);
    assert_eq!(p.db.cell(peter, role), "Пётр");
    assert_eq!(p.page(root).unwrap().arrows[0].name, "Технолог");
    let mut copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    copy.set_user_cell(anna, old, "Анна С.").unwrap();
    assert_eq!(copy.db.label(anna), "Технолог");
    copy.set_user_cell(anna, role, "Диспетчер").unwrap();
    assert_eq!(copy.db.label(anna), "Диспетчер");
    assert_eq!(copy.page(root).unwrap().arrows[0].name, "Диспетчер");
    copy.set_catalog_name_field(q, old, false).unwrap();
    assert_eq!(copy.db.label(anna), "Анна С.");
    assert_eq!(copy.db.cell(anna, role), "Диспетчер");
    assert_eq!(copy.db.label(peter), "Пётр");
    let tmp = tempfile::tempdir().unwrap();
    copy.write_directory(&tmp.path().join("Номер.ramus"))
        .unwrap();
    let restored = Project::open(&tmp.path().join("Номер.ramus/project.ramus")).unwrap();
    assert_eq!(restored.db.cell(anna, role), "Диспетчер");
    assert_eq!(restored.db.label(anna), "Анна С.");
    assert_eq!(name(&restored, q), old);
}
#[test]
fn explicit_reference_captions_keep_their_field_and_shared_names_are_local() {
    let mut p = Project::demo();
    let a = p.add_catalog("Товары").unwrap();
    let b = p.add_catalog("Накладные").unwrap();
    let title = name(&p, a);
    let sku = p.add_column(a, "Код", "Text", -1).unwrap();
    p.db.attach_column(b, sku).unwrap();
    let x = p.add_item(a, -1, "Стул").unwrap();
    let y = p.add_item(b, -1, "Чек").unwrap();
    let plain = p.add_column(b, "Товар", "OtherElement", a).unwrap();
    let code = p.add_column(b, "Артикул", "OtherElement", a).unwrap();
    p.db.set_reference_caption(code, sku).unwrap();
    p.db.set_cell(x, sku, "ART-157").unwrap();
    p.db.set_cell(y, sku, "A-1").unwrap();
    for field in [plain, code] {
        p.db.set_cell(y, field, &format!("#{x}")).unwrap();
    }
    p.set_catalog_name_field(a, sku, false).unwrap();
    assert_eq!(name(&p, b), title);
    assert_eq!(p.db.label(y), "Чек");
    assert_eq!(p.db.display_cell(y, plain), "Стул");
    assert_eq!(p.db.display_cell(y, code), "ART-157");
    assert_eq!(p.db.reference_id(y, plain), Some(x));
    let before = p.rsf().unwrap();
    p.set_catalog_name_field(a, sku, true).unwrap();
    assert_eq!(p.rsf().unwrap(), before);
}

#[test]
fn empty_values_populate_dependents_and_never_overwrite_an_empty_formula() {
    let mut p = Project::demo();
    let q = p.add_catalog("Ведомость").unwrap();
    let code = p.add_column(q, "Шифр", "Text", -1).unwrap();
    let total = p.add_column(q, "Подпись", "Text", -1).unwrap();
    let row = p.add_item(q, -1, "A16").unwrap();
    let target = Target::Cell {
        element: row,
        attribute: total,
    };
    p.set_formula(target, "[Шифр]", true).unwrap();
    p.set_catalog_name_field(q, code, true).unwrap();
    assert_eq!(p.db.cell(row, total), "A16");
    let other = p.add_column(q, "Пустое", "Text", -1).unwrap();
    p.set_formula(
        Target::Column {
            qualifier: q,
            attribute: other,
        },
        "\"\"",
        true,
    )
    .unwrap();
    let before = p.rsf().unwrap();
    let err = p.set_catalog_name_field(q, other, true).unwrap_err();
    assert!(format!("{err:#}").contains("формул"), "{err:#}");
    assert_eq!(p.rsf().unwrap(), before);
}
#[test]
fn ramus_properties_include_the_default_field_once_per_catalog() {
    let mut p = Project::demo();
    let first = p.add_catalog("Поставки").unwrap();
    let second = p.add_catalog("Подрядчики").unwrap();
    let title = name(&p, first);
    let attr = p.db.attr("AttributeId");
    let matrix = p.db.attr("QualifierAttributes");
    let nodes =
        p.db.rows("longs")
            .iter()
            .filter(|r| r.attr() == attr && r.id("VALUE") == title)
            .map(|r| r.element())
            .collect::<Vec<_>>();
    assert_eq!(nodes.len(), 1);
    let labels =
        p.db.rows("element_lists")
            .iter()
            .filter(|r| r.attr() == matrix && r.id("ELEMENT2_ID") == nodes[0])
            .count();
    assert_eq!(labels, 2);
    for q in [first, second] {
        let options = p.db.name_fields(q);
        assert_eq!(options.len(), 1);
        assert_eq!(options[0].attr(), title);
        assert_eq!(p.plan_catalog_name(q, title).unwrap().repairs, 0);
    }
}
