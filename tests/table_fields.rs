use tamus::{Id, Project, transfer::Options};

fn fields(p: &Project, group: Id) -> Vec<(Id, &str)> {
    p.db.columns(group)
        .into_iter()
        .map(|r| (r.attr(), r.get("ATTRIBUTE_NAME")))
        .collect()
}
fn check(p: &Project) {
    let q = p
        .catalogs()
        .into_iter()
        .find(|r| r.get("QUALIFIER_NAME") == "Заявки")
        .unwrap()
        .qualifier();
    let attr = |name: &str| {
        fields(p, q)
            .into_iter()
            .find(|(_, s)| *s == name)
            .unwrap()
            .0
    };
    let a = attr("Состав");
    let price = attr("Цена");
    let count = attr("Количество");
    let sub = p.db.table_group(a);
    assert_eq!(fields(p, sub), [(count, "Количество"), (price, "Цена")]);
    let owner = p.db.items(q)[0].element();
    let rows = p.db.table_rows(owner, a);
    assert_eq!(rows.len(), 1);
    assert_eq!(p.db.cell(rows[0], count), "5");
    assert_eq!(p.db.display_cell(rows[0], price), "12.5");
    assert_eq!(p.db.cell(owner, count), "9");
}
#[test]
fn columns_share_definitions_not_values_and_travel_without_extra_name_field() {
    let mut p = Project::demo();
    let q = p.add_catalog("Заявки").unwrap();
    let owner = p.add_item(q, -1, "Монтаж").unwrap();
    let price = p.add_column(q, "Цена", "Double", -1).unwrap();
    let count = p.add_column(q, "Количество", "Long", -1).unwrap();
    p.db.set_cell(owner, count, "9").unwrap();
    let table = p.add_table(q, "Состав", &[count, price]).unwrap();
    let row = p.add_table_row(owner, table).unwrap();
    assert_eq!(p.db.cell(row, count), "");
    p.db.set_cell(row, count, "5").unwrap();
    p.db.set_cell(row, price, "12,5").unwrap();
    check(&p);
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    check(&p);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Каталог.ramus");
    p.write_directory(&path).unwrap();
    check(&Project::open(&path.join("project.ramus")).unwrap());
    let (copy, stats) = p
        .copy_branch(
            p.models[0].root,
            Options {
                all_catalogs: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(stats.external, 0);
    check(&Project::from_rsf(&copy.rsf().unwrap()).unwrap());
}

#[test]
fn invalid_nested_schema_is_rejected_before_reserving_any_identifiers() {
    let mut p = Project::demo();
    let q = p.add_catalog("Заказы").unwrap();
    let partner = p.add_catalog("Подрядчики").unwrap();
    let label = p.add_column(q, "Код", "Text", -1).unwrap();
    let other = p.add_column(partner, "Код", "Long", -1).unwrap();
    let link = p
        .add_column(q, "Поставщик", "ElementList", partner)
        .unwrap();
    let table = p.add_table(q, "Состав", &[label]).unwrap();
    let system = p.db.attr("TableElementIdAttribute");
    let snapshot = p.rsf().unwrap();
    for columns in [
        vec![],
        vec![-1],
        vec![label, label],
        vec![label, other],
        vec![link],
        vec![table],
        vec![system],
    ] {
        assert!(p.add_table(q, "Строки", &columns).is_err());
    }
    assert!(
        p.add_table(p.db.table_group(table), "Уровень", &[other])
            .is_err()
    );
    assert_eq!(snapshot, p.rsf().unwrap());
}
