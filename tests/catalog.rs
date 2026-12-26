use tamus::{Notation, Project};

#[test]
fn catalog_tree_attributes_and_projections() {
    let mut p = Project::new("Заказ", Notation::Idef0);
    let staff = p.add_catalog("Персонал").unwrap();
    let docs = p.add_catalog("Документы").unwrap();
    let catalog = p.add_item(staff, -1, "Управление").unwrap();
    let director = p.add_item(staff, catalog, "Директор").unwrap();
    let manager = p.add_item(staff, catalog, "Менеджер").unwrap();
    let bill = p.add_item(docs, -1, "Накладная").unwrap();
    assert!(p.db.move_item(catalog, director, 0).is_err());
    p.db.move_item(manager, catalog, 0).unwrap();
    assert_eq!(
        p.db.item_tree(staff),
        vec![(catalog, 0), (manager, 1), (director, 1)]
    );
    let mut types = vec![];
    for (kind, text, expected) in [
        ("Text", "ООО «Мир»", "ООО «Мир»"),
        ("Long", "12", "12"),
        ("Double", "35,21", "35.21"),
        ("Date", "01.03.2026", "2026-03-01"),
        ("Boolean", "1", "Да"),
        ("Currency", "12.5", "12.5"),
        ("Price", "15.50", "15.5"),
        ("OtherElement", "Накладная", "Накладная"),
        ("HTMLText", "<p>Пример</p>", "<p>Пример</p>"),
        ("Variant", "Проверено", "Проверено"),
    ] {
        let attr = p.add_column(staff, kind, kind, docs).unwrap();
        p.db.set_cell(director, attr, text).unwrap();
        types.push((attr, expected));
    }
    let file = p.add_column(staff, "Файл", "File", -1).unwrap();
    p.db.attach_file(director, file, "тест.dat", vec![0, 255, 1])
        .unwrap();
    let matrix = p.add_column(staff, "Выдача", "ElementList", docs).unwrap();
    assert!(p.db.link(matrix, bill, director, Some("")).is_err());
    p.db.link(matrix, director, bill, Some("Согласование"))
        .unwrap();
    let mut reread = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    for (a, value) in types {
        assert_eq!(reread.db.cell(director, a), value);
    }
    assert_eq!(reread.db.connected(matrix, director), vec![bill]);
    assert_eq!(reread.db.cell(bill, matrix), "Директор");
    assert_eq!(
        reread
            .db
            .file(&format!("elements/{director}/{file}/Core/file")),
        Some([0, 255, 1].as_slice())
    );
    reread.delete_item(director).unwrap();
    assert!(reread.db.connected(matrix, bill).is_empty());
    assert_eq!(reread.db.children(staff, catalog), vec![manager]);
}

#[test]
fn json_browser() {
    let mut p = Project::demo();
    p.add_catalog("Материалы").unwrap();
    let q = Project::from_tamus(&p.tamus(0).unwrap()).unwrap();
    assert_eq!(q.models[0].project, "Обработка заказа");
    assert_eq!(q.catalogs()[0].get("QUALIFIER_NAME"), "Материалы");
    assert_eq!(q.models[0].tree()[4].code, "A3");
    assert_eq!(
        q.models[0]
            .pages
            .values()
            .map(|p| p.arrows.len())
            .sum::<usize>(),
        12
    );
    let mut json: serde_json::Value = serde_json::from_slice(&p.tamus(0).unwrap()).unwrap();
    json["pages"]["root"]["arrows"][0]["b"]["id"] = "missing".into();
    assert!(Project::from_tamus(&serde_json::to_vec(&json).unwrap()).is_err());
}

#[test]
fn stream_title_from_rows_and_statuses() {
    let mut p = Project::demo();
    let root = p.models[0].root;
    let stream = p.page(root).unwrap().arrows[0].stream;
    let q = p.add_catalog("Документы").unwrap();
    let a = p.add_item(q, -1, "Опись").unwrap();
    let b = p.add_item(q, -1, "Бланк").unwrap();
    p.set_stream_items(stream, &[(a, String::new()), (b, "1|Одобрен".into())], true)
        .unwrap();
    let mut p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let title = |p: &Project| p.models[0].pages[&root].arrows[0].name.clone();
    assert_eq!(title(&p), "Опись;\nБланк (Одобрен)");
    assert_eq!(p.db.label(stream), "");
    let rows = p.db.rows("any_to_any_elements");
    assert!(
        !rows
            .iter()
            .find(|r| r.element() == stream && r.id("OTHER_ELEMENT") == a)
            .unwrap()
            .contains("ELEMENT_STATUS")
    );
    let col = p.db.columns(q)[0].attr();
    p.db.set_cell(a, col, "Отчёт").unwrap();
    p.refresh_titles();
    assert_eq!(title(&p), "Отчёт;\nБланк (Одобрен)");
    p.rename_stream(stream, "Папка");
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(title(&p), "Папка");
    assert_eq!(p.db.stream_items(stream).len(), 2);
}

#[test]
fn nested_tables_reuse_columns() {
    let mut p = Project::empty();
    let q = p.add_catalog("Отгрузки").unwrap();
    let attr = p.add_column(q, "Масса", "Double", -1).unwrap();
    let t = p.add_column(q, "Состав", "Table", -1).unwrap();
    let table = p.db.table_group(t);
    p.db.attach_column(table, attr).unwrap();
    p.db.rename_attribute(attr, "Масса, кг").unwrap();
    p.rename_catalog(q, "Накладные").unwrap();
    let a = p.add_item(q, -1, "Два").unwrap();
    let b = p.add_item(q, -1, "Блок").unwrap();
    let r = p.add_table_row(a, t).unwrap();
    p.db.set_cell(r, attr, "2,5").unwrap();
    p.db.sort_children(q);
    let mut p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(p.db.children(q, -1), [b, a]);
    assert_eq!(p.db.table_rows(a, t), [r]);
    assert_eq!(p.db.cell(r, attr), "2.5");
    assert_eq!(p.db.columns(table)[1].get("ATTRIBUTE_NAME"), "Масса, кг");
    p.delete_item(a).unwrap();
    assert!(p.db.element(r).is_none());
}
