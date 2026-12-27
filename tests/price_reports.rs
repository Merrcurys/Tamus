use tamus::{Id, Project, catalog::CatalogDrop, tabular::Grid};
fn sample() -> (Project, Id, Id, Id) {
    let mut p = Project::demo();
    let a = p.add_catalog("Магазины").unwrap();
    let b = p.add_catalog("Склады").unwrap();
    let other = p.add_catalog("Прочее").unwrap();
    let mut id = -1;
    for (q, name) in [(a, "00124"), (b, "Предзаказ"), (other, "=INDIRECT(A1)")] {
        let attr = p.add_column(q, "Тариф", "Price", -1).unwrap();
        let item = p.add_item(q, -1, name).unwrap();
        if q == a {
            id = item;
            p.db.set_price(item, attr, "2026-03-01", 145.125).unwrap();
            p.db.set_price(item, attr, "2025-01-01", 97.5).unwrap();
            p.db.set_price(item, attr, "2026-01-01", 165.30).unwrap();
        } else {
            p.db.set_price(item, attr, "2026-04-15", 0.).unwrap();
        }
    }
    let g = p.group_catalog(a, "Торговля").unwrap();
    p.move_catalog(b, CatalogDrop::Inside(g)).unwrap();
    (p, g, a, id)
}
#[test]
fn dated_snapshot_keeps_missing_prices_blank_and_zeroes_numeric() {
    let (p, g, a, id) = sample();
    let before = p.rsf().unwrap();
    let grid = p.price_grid(Some(g), Some("28.02.2026")).unwrap();
    assert_eq!(grid.rows.len(), 2);
    assert_eq!(
        grid.rows[0][..5],
        ["00124", "Тариф", "165.3", "67.8", "2026-01-01"]
    );
    assert_eq!(grid.rows[0][7], id.to_string());
    assert_eq!(grid.rows[0][9], "2026-02-28");
    assert_eq!(grid.rows[1][2], "");
    assert_eq!(grid.rows[1][4], "");
    let later = p.price_grid(None, Some("2026-04-15")).unwrap();
    assert_eq!(later.rows.len(), 3);
    assert_eq!(later.rows[0][2], "145.125");
    assert_eq!(later.rows[0][3], "-20.175");
    assert_eq!(later.rows[1][2], "0");
    assert_eq!(p.price_grid(Some(a), None).unwrap().rows.len(), 3);
    assert_eq!(p.rsf().unwrap(), before);
}
#[test]
fn all_history_rows_in_chronological_order_with_typed_excel_fields_and_literal_text() {
    let (p, _, _, _) = sample();
    let history = p.price_grid(None, None).unwrap();
    assert_eq!(history.rows.len(), 5);
    assert_eq!(history.rows[0][2], "97.5");
    assert_eq!(history.rows[2][4], "2026-03-01");
    assert_eq!(history.rows[2][3], "-20.175");
    let tmp = tempfile::tempdir().unwrap();
    for ext in ["csv", "tsv", "xlsx"] {
        let path = tmp.path().join(format!("Цены.{ext}"));
        std::fs::write(&path, history.bytes(ext).unwrap()).unwrap();
        let grid = Grid::open(&path, 0).unwrap();
        assert_eq!(grid.rows.len(), 5);
        assert_eq!(grid.rows[0][0], "00124");
        assert_eq!(grid.rows[0][4], "2025-01-01");
        assert_eq!(grid.rows[2][3], "-20.175");
        assert_eq!(grid.rows[3][2], "0");
        assert_eq!(
            grid.rows.last().unwrap()[0],
            if ext == "xlsx" {
                "=INDIRECT(A1)"
            } else {
                "'=INDIRECT(A1)"
            }
        );
    }
}
#[test]
fn invalid_requests_are_not_empty_successes() {
    let (mut p, _, a, _) = sample();
    let old = p.add_catalog("Примечания").unwrap();
    assert!(p.price_grid(Some(old), None).is_err());
    assert!(p.price_grid(Some(77777), None).is_err());
    assert!(p.price_grid(Some(a), Some("29.02.2026")).is_err());
    let attr = p.add_column(old, "Нет цен", "Price", -1).unwrap();
    assert!(p.price_grid(Some(old), None).is_err());
    let id = p.add_item(old, -1, "Услуга").unwrap();
    assert!(p.price_grid(Some(old), None).is_err());
    assert_eq!(
        p.price_grid(Some(old), Some("2026-12-01")).unwrap().rows[0][2],
        ""
    );
    p.db.set_price(id, attr, "2027-01-01", 415.).unwrap();
    assert_eq!(p.price_grid(Some(old), None).unwrap().rows[0][2], "415");
}
