use tamus::{Id, Project, formula::Target};

fn setup() -> (Project, Id, Id, Id) {
    let mut p = Project::demo();
    let q = p.add_catalog("Каталог услуг").unwrap();
    let price = p.add_column(q, "Тариф", "Price", -1).unwrap();
    let total = p.add_column(q, "Сумма", "Double", -1).unwrap();
    let item = p.add_item(q, -1, "Экспресс-доставка").unwrap();
    for (date, v) in [
        ("2026-03-01", 1800.),
        ("2024-01-01", 1374.50),
        ("2025-08-03", 1450.10),
    ] {
        p.db.set_price(item, price, date, v).unwrap();
    }
    p.set_formula(
        Target::Cell {
            element: item,
            attribute: total,
        },
        "[Тариф]*2",
        true,
    )
    .unwrap();
    (p, item, price, total)
}
#[test]
fn chronology_lookup_and_edits_keep_history_and_update_dependents() {
    let (mut p, id, price, total) = setup();
    let mut history = p.db.price_history(id, price).unwrap();
    assert_eq!(history.rows().len(), 3);
    assert_eq!(history.on("31.12.2023").unwrap(), None);
    assert_eq!(history.on("2024-01-01").unwrap(), Some("1374.5"));
    assert_eq!(history.on("28.02.2026").unwrap(), Some("1450.1"));
    assert_eq!(history.on("29.02.2024").unwrap(), Some("1374.5"));
    assert!(history.on("29.02.2025").is_err());
    assert_eq!(history.latest(), Some("1800"));
    assert_eq!(p.db.cell(id, total), "3600");
    assert_eq!(history.change(None, "2025-05-01", "1 610,37").unwrap(), 1);
    assert_eq!(history.change(Some(1), "2026-04-04", "2010,5").unwrap(), 3);
    assert_eq!(history.latest(), Some("2010.5"));
    assert_eq!(p.db.cell(id, price), "1800");
    history.apply(&mut p.db).unwrap();
    assert_eq!(p.db.cell(id, price), "2010.5");
    assert_eq!(p.db.cell(id, total), "4021");
    assert!(history.apply(&mut p.db).is_err());
    let mut copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let mut list = copy.db.price_history(id, price).unwrap();
    assert_eq!(
        list.rows()
            .iter()
            .map(|r| r.id("POSITION"))
            .collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
    list.remove(3).unwrap();
    list.apply(&mut copy.db).unwrap();
    assert_eq!(copy.db.cell(id, price), "1800");
    assert_eq!(copy.db.cell(id, total), "3600");
    assert_eq!(copy.db.price_history(id, price).unwrap().rows().len(), 3);
    assert_eq!(p.db.cell(id, total), "4021");
}

#[test]
fn stale_invalid_and_duplicate_dates_are_non_destructive() {
    let (mut p, id, price, total) = setup();
    let before = p.rsf().unwrap();
    let mut h = p.db.price_history(id, price).unwrap();
    let before_rows = h.rows().to_vec();
    for (i, d, v) in [
        (Some(2), "01.01.2024", "7"),
        (None, "01.01.2024", "4"),
        (None, "29.02.2025", "1"),
        (None, "", "2"),
        (Some(0), "09.04.2000", ""),
        (Some(1), "02.01.1990", "NaN"),
        (Some(1), "01.01.1999", "-inf"),
        (Some(999), "30.10.2020", "45"),
    ] {
        assert!(h.change(i, d, v).is_err(), "{i:?}, {d}, {v}");
        assert_eq!(h.rows(), before_rows);
    }
    for invalid in ["1 2", "1234 567,80", "2,01 4", "- 3", "1e-990"] {
        assert!(h.change(Some(1), "2025-01-03", invalid).is_err());
    }
    assert!(h.remove(9).is_err());
    assert!(p.db.price_history(99999, price).is_err());
    assert!(p.db.price_history(id, total).is_err());
    assert!(p.db.set_price(99999, price, "2022-05-01", 3.).is_err());
    assert!(p.db.set_cell(id, price, "").is_err());
    assert_eq!(p.rsf().unwrap(), before);
    h.change(Some(0), "2024-01-01", "123,45").unwrap();
    p.db.set_price(id, price, "2026-03-01", 13.).unwrap();
    let now = p.rsf().unwrap();
    assert!(h.apply(&mut p.db).is_err());
    assert_eq!(p.rsf().unwrap(), now);
}

#[test]
fn zero_or_deleted_rate_never_leaves_a_half_calculated_project() {
    let (mut p, id, price, total) = setup();
    let target = Target::Cell {
        element: id,
        attribute: total,
    };
    p.set_formula(target, "1800/[Тариф]", true).unwrap();
    let before = p.rsf().unwrap();
    let mut h = p.db.price_history(id, price).unwrap();
    h.change(Some(2), "2026-03-01", "0").unwrap();
    assert!(h.apply(&mut p.db).is_err());
    assert_eq!(p.rsf().unwrap(), before);
    for i in (0..3).rev() {
        h.remove(i).unwrap();
    }
    assert!(h.apply(&mut p.db).is_err());
    assert_eq!(p.rsf().unwrap(), before);
}

#[test]
fn differences_use_exact_decimal_digits_for_amounts_with_unlike_precision() {
    let mut p = Project::empty();
    let q = p.add_catalog("Каталог услуг").unwrap();
    let a = p.add_column(q, "Цена", "Price", -1).unwrap();
    let id = p.add_item(q, -1, "Услуга").unwrap();
    for (i, cost) in [2300.45, 1850.76, 1799.90, 1799.90125, 1799.9, 1799.9, -1.23]
        .into_iter()
        .enumerate()
    {
        p.db.set_price(id, a, &format!("2026-01-0{}", i + 1), cost)
            .unwrap();
    }
    let history = p.db.price_history(id, a).unwrap();
    assert!(history.delta(0).is_none());
    assert!(history.delta(7).is_none());
    for (i, expected) in ["-449.69", "-50.86", "0.00125", "-0.00125", "0", "-1801.13"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(history.delta(i + 1).as_deref(), Some(expected));
    }
}
