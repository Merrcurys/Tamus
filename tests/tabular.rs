use tamus::{Project, tabular::Grid};
#[test]
fn roundtrip_nested_xlsx_and_csv() {
    let grid=Grid::from_csv("Магазин","Уровень (Ramus);Название;Штук;Код;Закрыт\r\n0;Север;32;0034;Да\r\n1;\"Склад; 1\";12;0003;Нет\r\n0;Юг;4;0001;Нет\r\n".as_bytes()).unwrap();
    let mut p = Project::empty();
    let q = p.import_grid(&grid, "Магазин").unwrap();
    assert_eq!(
        p.db.item_tree(q).iter().map(|t| t.1).collect::<Vec<_>>(),
        [0, 1, 0]
    );
    let sheet = Grid::catalog(&p.db, q).unwrap();
    assert_eq!(sheet.rows, grid.rows);
    let csv = sheet.csv(b';').unwrap();
    assert_eq!(Grid::from_csv("Копия", &csv).unwrap().rows, grid.rows);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Модель.xlsx");
    std::fs::write(&path, Grid::xlsx(&[sheet.clone(), sheet]).unwrap()).unwrap();
    let book = Grid::open(&path, 1).unwrap();
    assert_eq!(book.title, "Магазин 2");
    assert_eq!(book.rows[1][1], "Склад; 1");
    assert_eq!(book.rows[1][3], "0003");
    let other = p.import_grid(&book, "Копия").unwrap();
    assert_eq!(Grid::catalog(&p.db, other).unwrap().rows, grid.rows);
}
#[test]
fn failed_upload_and_csv_escaping() {
    let mut p = Project::empty();
    let g = Grid::from_csv(
        "Данные",
        "Уровень (Ramus),Название,Деталь\n0,Строка,=FORMULA\n2,Копия,0".as_bytes(),
    )
    .unwrap();
    assert!(p.import_grid(&g, "А").is_err());
    assert_eq!(p.catalogs().len(), 0);
    assert!(
        String::from_utf8(g.csv(b';').unwrap())
            .unwrap()
            .contains("'=FORMULA")
    );
}

#[test]
fn batch_import_preserves_sibling_order_and_isolated_undo_snapshots() {
    let mut p = Project::empty();
    let mut rows = vec![];
    for i in 0..24 {
        for (j, depth) in [0, 1, 1, 2, 2, 1, 2, 3, 1].into_iter().enumerate() {
            rows.push(vec![
                depth.to_string(),
                format!("Группа {i} • {j}"),
                format!("код {i}-{j}"),
                format!("{}", i * 10 + j),
            ]);
        }
    }
    let grid = Grid {
        title: "Отгрузки".into(),
        headers: ["Уровень (Ramus)", "Заказ", "Код", "Штук"]
            .map(String::from)
            .to_vec(),
        kinds: ["Long", "Text", "Text", "Long"].map(String::from).to_vec(),
        rows,
    };
    let q = p.import_grid(&grid, "Отгрузки").unwrap();
    let tree = p.db.item_tree(q);
    assert_eq!(Grid::catalog(&p.db, q).unwrap().rows, grid.rows);
    let earlier = p.clone();
    let a =
        p.db.columns(q)
            .into_iter()
            .find(|r| r.get("ATTRIBUTE_NAME") == "Код")
            .unwrap()
            .attr();
    let changed = tree[75].0;
    let removed = tree[76].0;
    p.db.set_cell(changed, a, "Проверка").unwrap();
    p.delete_item(removed).unwrap();
    let new = p.add_item(q, -1, "Дополнительный").unwrap();
    p.db.set_cell(new, a, "Ещё").unwrap();
    assert_eq!(p.db.cell(changed, a), "Проверка");
    assert!(p.db.element(removed).is_none());
    assert_eq!(p.db.cell(new, a), "Ещё");
    assert_eq!(Grid::catalog(&earlier.db, q).unwrap().rows, grid.rows);
    assert!(earlier.db.element(new).is_none());
    let saved = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(
        Grid::catalog(&saved.db, q).unwrap(),
        Grid::catalog(&p.db, q).unwrap()
    );
    assert_ne!(saved.db.label(changed), "");
}
