use tamus::{Id, Project};

fn fields(p: &Project, q: Id) -> Vec<Id> {
    p.db.columns(q).into_iter().map(|r| r.attr()).collect()
}
#[test]
fn independent_definitions_are_shared_by_number_and_keep_selection_order() {
    let mut p = Project::demo();
    let roles = p.add_catalog("Роли").unwrap();
    let work = p.add_catalog("Этапы").unwrap();
    let code = p.add_attribute("Код", "Text", -1).unwrap();
    let cost = p.add_attribute("Стоимость", "Currency", -1).unwrap();
    let person = p.add_attribute("Роль", "OtherElement", roles).unwrap();
    let name = fields(&p, roles)[0];
    assert!(p.db.attribute_usage()[&code].columns.is_empty());
    assert_eq!(
        p.db.count_new_columns(&[cost, code, cost], &[work, roles, roles])
            .unwrap(),
        4
    );
    assert_eq!(
        p.db.share_attributes(&[cost, code, cost], &[work, roles, roles])
            .unwrap(),
        4
    );
    assert_eq!(
        p.db.share_attributes(&[cost, code, person], &[work])
            .unwrap(),
        1
    );
    let restored = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let mut p = restored;
    let before = p.rsf().unwrap();
    assert_eq!(
        p.db.share_attributes(&[cost, code], &[work, roles])
            .unwrap(),
        0
    );
    assert_eq!(before, p.rsf().unwrap());
    assert_eq!(fields(&p, roles), [name, cost, code]);
    assert_eq!(fields(&p, work), [name, cost, code, person]);
    let row = p.add_item(work, -1, "Расчёт").unwrap();
    let emp = p.add_item(roles, -1, "Аналитик").unwrap();
    p.db.set_cell(row, code, "12").unwrap();
    p.db.set_cell(emp, code, "07").unwrap();
    p.db.set_cell(row, person, &format!("#{emp}")).unwrap();
    p.db.rename_attribute(code, "Артикул").unwrap();
    let links = p.db.attr("QualifierAttributes");
    assert_eq!(
        p.db.rows("element_lists")
            .iter()
            .filter(|r| r.attr() == links)
            .count(),
        5
    );
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Общие поля.ramus");
    p.write_directory(&folder).unwrap();
    let p = Project::open(&folder.join("project.ramus")).unwrap();
    assert_eq!(p.db.columns(work)[2].get("ATTRIBUTE_NAME"), "Артикул");
    assert_eq!(p.db.columns(roles)[2].get("ATTRIBUTE_NAME"), "Артикул");
    assert_eq!(p.db.cell(row, code), "12");
    assert_eq!(p.db.cell(emp, code), "07");
    assert_eq!(p.db.display_cell(row, person), "Аналитик");
    let usage = p.db.attribute_usage();
    assert_eq!(usage[&code].records(), 2);
    assert_eq!(usage[&code].columns[&work], 1);
    assert_eq!(usage[&cost].columns[&work], 0);
    assert_eq!(usage[&code].unbound, 0);
}

#[test]
fn name_collision_in_any_destination_rejects_the_whole_transaction() {
    let mut p = Project::demo();
    let a = p.add_catalog("Заказы").unwrap();
    let b = p.add_catalog("Договоры").unwrap();
    let related = p.add_catalog("Склады").unwrap();
    let qty = p.add_attribute("Объём", "Double", -1).unwrap();
    let label = p.add_attribute("Код", "Text", -1).unwrap();
    let other = p.add_column(b, "Код", "Long", -1).unwrap();
    let mat = p.add_column(b, "Склад", "ElementList", related).unwrap();
    let table = p.add_column(b, "Строки", "Table", -1).unwrap();
    let sys = p.db.system("QualifiersQualifier");
    let before = p.rsf().unwrap();
    for (attrs, groups) in [
        (vec![qty, label], vec![a, b]),
        (vec![label, other], vec![a]),
        (vec![qty], vec![a, sys]),
        (vec![mat], vec![a]),
        (vec![table], vec![a]),
        (vec![qty, -1], vec![a]),
        (vec![qty], vec![-1]),
        (vec![], vec![a]),
        (vec![qty, p.db.attr("AttributeId")], vec![a]),
    ] {
        assert!(p.db.count_new_columns(&attrs, &groups).is_err());
        assert!(p.db.share_attributes(&attrs, &groups).is_err());
    }
    assert!(p.add_attribute("Проекция", "ElementList", b).is_err());
    assert!(p.add_attribute("Вложение", "Table", -1).is_err());
    assert!(p.add_attribute(" ", "Long", -1).is_err());
    assert!(p.add_attribute("Плагин", "Unknown", -1).is_err());
    assert!(p.add_attribute("Должность", "OtherElement", -1).is_err());
    assert_eq!(before, p.rsf().unwrap());
}

#[test]
fn usage_counts_records_once_for_matrices_prices_files_descriptions_and_nested_tables() {
    let mut p = Project::demo();
    let a = p.add_catalog("Заказы").unwrap();
    let b = p.add_catalog("Склады").unwrap();
    let x = p.add_item(a, -1, "Заказ").unwrap();
    let y = p.add_item(b, -1, "Раз").unwrap();
    let z = p.add_item(b, -1, "Два").unwrap();
    let desc = p.add_column(a, "Описание", "HTMLText", -1).unwrap();
    let attachment = p.add_column(a, "Файл", "File", -1).unwrap();
    let mat = p.add_column(a, "Склад", "ElementList", b).unwrap();
    let price = p.add_column(a, "Тариф", "Price", -1).unwrap();
    let table = p.add_table(a, "Состав", &[desc]).unwrap();
    let cc = p.db.table_group(table);
    let qty = p.add_attribute("Кол-во", "Long", -1).unwrap();
    p.db.share_attributes(&[qty], &[cc]).unwrap();
    let first = p.add_table_row(x, table).unwrap();
    let second = p.add_table_row(x, table).unwrap();
    p.db.set_cell(first, qty, "1").unwrap();
    p.db.set_cell(second, qty, "2").unwrap();
    p.db.set_cell(x, desc, "<p>Поставка</p>").unwrap();
    p.db.attach_file(x, attachment, "file.txt", b"data".to_vec())
        .unwrap();
    p.db.set_price(x, price, "2025-03-01", 12.).unwrap();
    p.db.set_price(x, price, "2026-03-01", 22.).unwrap();
    p.db.link_many(mat, &[(x, y), (x, z)], Some("")).unwrap();
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let counts = p.db.attribute_usage();
    for a in [desc, attachment, price, table] {
        assert_eq!(counts[&a].records(), 1, "{a}");
    }
    assert_eq!(counts[&mat].records(), 3);
    assert_eq!(counts[&mat].columns[&a], 1);
    assert_eq!(counts[&mat].columns[&b], 2);
    assert_eq!(counts[&qty].columns[&cc], 2);
    assert_eq!(counts[&desc].columns[&cc], 0);
    assert_eq!(counts[&fields(&p, a)[0]].columns[&a], 1);
    assert!(!counts.contains_key(&p.db.attr("AttributeId")));
}
