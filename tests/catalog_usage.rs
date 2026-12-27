use tamus::{
    Project,
    chart::{Chart, Kind, Source},
    formula::Target,
};

#[test]
fn explicit_references_survive_a_refused_deletion_even_without_materializing_the_model() {
    let mut p = Project::demo();
    let q = p.add_catalog("Роли").unwrap();
    let u = p.add_catalog("Документы").unwrap();
    let price = p.add_column(q, "Норма", "Long", -1).unwrap();
    let hours = p.add_column(u, "Часы", "Long", -1).unwrap();
    let person = p.add_item(q, -1, "Эксперт").unwrap();
    let report = p.add_item(u, -1, "Справка").unwrap();
    let target = Target::Cell {
        element: report,
        attribute: hours,
    };
    p.db.set_cell(person, price, "4").unwrap();
    p.set_formula(target, "[Роли.Эксперт.Норма]*2", true)
        .unwrap();
    let baseline = p.rsf().unwrap();
    let result = p.delete_item(person);
    assert!(
        result
            .unwrap_err()
            .to_string()
            .to_lowercase()
            .contains("формул")
    );
    assert_eq!(p.rsf().unwrap(), baseline);
    p.db.set_cell(person, price, "6").unwrap();
    assert_eq!(p.db.cell(report, hours), "12");
    p.set_formula(target, "", false).unwrap();
    p.delete_item(person).unwrap();
    assert_eq!(p.db.cell(report, hours), "12");
}

#[test]
fn protect_absolute_cross_catalog_column_references_before_the_first_result_exists() {
    let mut p = Project::empty();
    let q = p.add_catalog("Роли").unwrap();
    let u = p.add_catalog("Заказы").unwrap();
    let amount = p.add_column(q, "Часы", "Long", -1).unwrap();
    let sum = p.add_column(u, "Дни", "Long", -1).unwrap();
    let person = p.add_item(q, -1, "Эксперт").unwrap();
    p.db.set_cell(person, amount, "24").unwrap();
    p.set_formula(
        Target::Column {
            qualifier: u,
            attribute: sum,
        },
        "[Роли.Эксперт.Часы]/8",
        false,
    )
    .unwrap();
    let mut p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert!(p.delete_item(person).is_err());
    let row = p.add_item(u, -1, "Поставка").unwrap();
    p.recalculate().unwrap();
    assert_eq!(p.db.cell(row, sum), "3");
}

#[test]
fn usage_sees_live_diagram_and_both_ends_of_links_and_embedded_data() {
    use tamus::catalog::CatalogUsage;
    let mut p = Project::demo();
    let root = p.models[0].root;
    let stream = p.page(root).unwrap().arrows[0].stream;
    let q = p.add_catalog("Роли").unwrap();
    let u = p.add_catalog("Регламенты").unwrap();
    let head = p.add_item(q, -1, "Управление").unwrap();
    let person = p.add_item(q, head, "Эксперт").unwrap();
    let free = p.add_item(q, head, "Позже").unwrap();
    let attached = p.add_item(q, -1, "Справка").unwrap();
    let item = p.add_item(u, -1, "Требования").unwrap();
    let matrix = p.add_column(q, "Проверяет", "ElementList", u).unwrap();
    let reference = p.add_column(u, "Держатель", "OtherElement", q).unwrap();
    let file = p.add_column(q, "Доверенность", "File", -1).unwrap();
    let table = p.add_column(u, "Состав", "Table", -1).unwrap();
    p.add_table_row(item, table).unwrap();
    p.db.attach_file(attached, file, "скан.pdf", vec![81, 9])
        .unwrap();
    p.db.link(matrix, person, item, Some("Читает")).unwrap();
    p.db.set_cell(item, reference, "Эксперт").unwrap();
    let b = &mut p.page_mut(root).unwrap().blocks[0];
    b.owner = person;
    b.link = person;
    p.set_stream_items(stream, &[(item, "".into())], true)
        .unwrap();
    let check = |p: &Project| {
        let links = CatalogUsage::new(p);
        assert_eq!(links.unread, 0);
        assert_eq!(links.get(head).children, 2);
        assert_eq!(links.get(person).blocks, 1);
        assert_eq!(links.get(item).streams, 1);
        assert_eq!(links.get(person).references, 1);
        assert_eq!(links.get(item).references, 1);
        assert_eq!(links.get(person).matrices, 1);
        assert_eq!(links.get(item).matrices, 1);
        assert_eq!(links.get(item).rows, 1);
        assert_eq!(links.get(attached).files, 1);
        assert!(links.get(free).unlinked());
        assert!(!links.get(person).unlinked());
    };
    check(&p);
    let mut p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    check(&p);
    assert!(p.check_item_removal(head).is_err());
    p.delete_item(person).unwrap();
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(p.db.cell(item, reference), "");
    assert!(p.db.connected(matrix, item).is_empty());
    assert_eq!(p.page(root).unwrap().blocks[0].owner, -1);
    assert_eq!(p.page(root).unwrap().blocks[0].link, -1);
}

#[test]
fn charts_bind_selected_rows_and_table_owners_but_all_rows_can_follow_deletions() {
    use tamus::catalog::CatalogUsage;
    let mut p = Project::empty();
    let q = p.add_catalog("Продажи").unwrap();
    let name = p.db.columns(q)[0].attr();
    let cost = p.add_column(q, "Итого", "Double", -1).unwrap();
    let pos = p.add_item(q, -1, "Деталь").unwrap();
    let c = Chart::new(Kind::Bar, Source::new(&p.db, q).unwrap(), name, vec![cost]);
    let chart = p.add_chart("Динамика", &c).unwrap();
    assert_eq!(CatalogUsage::new(&p).get(pos).charts, 1);
    assert!(
        p.delete_item(pos)
            .unwrap_err()
            .to_string()
            .contains("Динамика")
    );
    let mut c = c;
    c.sources[0].all = true;
    c.sources[0].elements.clear();
    p.update_chart(chart, "Динамика", &c).unwrap();
    p.delete_item(pos).unwrap();
    let q2 = p.add_catalog("Продукция").unwrap();
    let table = p.add_column(q2, "Калькуляция", "Table", -1).unwrap();
    let assembly = p.add_item(q2, -1, "Узел").unwrap();
    let group = p.db.table_group(table);
    p.db.attach_column(group, cost).unwrap();
    let row = p.add_table_row(assembly, table).unwrap();
    let c = Chart::new(
        Kind::Bar,
        Source::table(&p.db, assembly, table).unwrap(),
        p.db.columns(group)[0].attr(),
        vec![cost],
    );
    p.add_chart("Затраты", &c).unwrap();
    let mut p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(CatalogUsage::new(&p).get(assembly).charts, 1);
    assert!(p.delete_item(assembly).is_err());
    p.delete_table_row(assembly, table, row).unwrap();
}

#[test]
fn deleting_a_record_may_remove_its_own_formula_but_never_a_foreign_reference_to_its_table() {
    let mut p = Project::empty();
    let q = p.add_catalog("Партии").unwrap();
    let col = p.add_column(q, "Вес", "Long", -1).unwrap();
    let table = p.add_column(q, "Строки", "Table", -1).unwrap();
    p.db.attach_column(p.db.table_group(table), col).unwrap();
    let a = p.add_item(q, -1, "Материалы").unwrap();
    let b = p.add_item(q, -1, "Отгрузка").unwrap();
    let row = p.add_table_row(a, table).unwrap();
    p.db.set_cell(row, col, "23").unwrap();
    let target = Target::Cell {
        element: b,
        attribute: col,
    };
    p.set_formula(target, &format!("E{row}A{col}+2"), true)
        .unwrap();
    assert_eq!(p.db.cell(b, col), "25");
    assert!(p.delete_table_row(a, table, row).is_err());
    assert!(p.delete_item(a).is_err());
    p.delete_item(b).unwrap();
    p.delete_item(a).unwrap();
    assert!(p.db.element(row).is_none());
}

#[test]
fn removing_unlinked_records_rechecks_the_whole_selection_and_keeps_sibling_order() {
    let mut p = Project::demo();
    let q = p.add_catalog("Категории").unwrap();
    let root = p.add_item(q, -1, "Основные").unwrap();
    let a = p.add_item(q, root, "А").unwrap();
    let b = p.add_item(q, root, "Б").unwrap();
    let c = p.add_item(q, root, "В").unwrap();
    let d = p.add_item(q, -1, "Дополнительные").unwrap();
    let e = p.add_item(q, -1, "Другие").unwrap();
    let file = p.add_column(q, "Документ", "File", -1).unwrap();
    p.db.attach_file(c, file, "список.txt", vec![1, 2, 3])
        .unwrap();
    let other = p.add_catalog("Должности").unwrap();
    let foreign = p.add_item(other, -1, "Гость").unwrap();
    let link = p.add_column(other, "Категория", "OtherElement", q).unwrap();
    p.db.set_cell(foreign, link, "А").unwrap();
    let before = p.rsf().unwrap();
    for invalid in [
        vec![],
        vec![b, b],
        vec![b, c],
        vec![b, a],
        vec![b, root],
        vec![d, foreign],
        vec![b, 99999],
    ] {
        assert!(p.delete_unlinked(q, &invalid).is_err());
        assert_eq!(p.rsf().unwrap(), before);
    }
    assert_eq!(p.delete_unlinked(q, &[d, b]).unwrap(), 2);
    let restored = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(restored.db.children(q, -1), [root, e]);
    assert_eq!(restored.db.children(q, root), [a, c]);
    assert!(restored.db.element(b).is_none());
    assert_eq!(restored.db.cell(foreign, link), "А");
    assert_eq!(restored.db.attachment(c, file).unwrap(), [1, 2, 3]);
}
