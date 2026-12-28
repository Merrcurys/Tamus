use tamus::{
    Id, Project,
    catalog::{MovePolicy, currency},
    merge::{Choices, reconcile},
    transfer::Options,
};

fn fixture() -> (Project, Id, Id, Id) {
    let mut p = Project::demo();
    let q = p.add_catalog("Услуги").unwrap();
    let a = p.add_column(q, "Бюджет", "Currency", -1).unwrap();
    let id = p.add_item(q, -1, "Монтаж").unwrap();
    p.db.set_cell(id, a, "12600,25").unwrap();
    (p, q, a, id)
}
#[test]
fn currency_is_column_metadata_with_distinct_display_and_numeric_values() {
    let (mut p, q, a, id) = fixture();
    assert_eq!(p.db.currency_code(a), Some("RUB"));
    assert_eq!(p.db.display_cell(id, a), "12 600,25 RUB");
    let other = p.add_item(q, -1, "Доставка").unwrap();
    let qty = p.add_column(q, "Количество", "Long", -1).unwrap();
    let original = p.rsf().unwrap();
    assert!(p.db.set_currency_code(qty, "JPY").is_err());
    assert!(p.db.set_currency_code(a, "ABC").is_err());
    assert!(p.db.set_currency_code(a, "руб.").is_err());
    assert_eq!(original, p.rsf().unwrap());
    let base = p.clone();
    p.db.set_currency_code(a, " kwd ").unwrap();
    let diff = base.compare(&p).unwrap();
    assert_eq!(diff.changes.len(), 1);
    assert_eq!(diff.changes[0].fields.len(), 1);
    let restored = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(restored.db.currency_code(a), Some("KWD"));
    assert_eq!(restored.db.cell(id, a), "12600.25");
    assert_eq!(restored.db.display_cell(id, a), "12 600,250 KWD");
    assert_eq!(restored.db.display_cell(other, a), "");
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Валюты.ramus");
    p.write_directory(&path).unwrap();
    let again = Project::open(&path.join("project.ramus")).unwrap();
    assert_eq!(again.db.currency_code(a), Some("KWD"));
    let mut remote = base.clone();
    remote.db.set_cell(id, a, "800").unwrap();
    assert!(reconcile(&base, &p, &remote, &Choices::new()).is_err());
}
#[test]
fn placement_and_precision_do_not_hide_an_extra_digit_or_convert_an_amount() {
    for code in currency::CODES {
        assert!(currency::available(code));
    }
    assert!(currency::CODES.windows(2).all(|c| c[0] < c[1]));
    for (value, code, expected) in [
        ("-105.00", "JPY", "−105 JPY"),
        ("1234.56078", "USD", "1 234,56078 USD"),
        ("0.0", "EUR", "0,00 EUR"),
        ("800.50", "JPY", "800,5 JPY"),
        ("1.5E3", "KWD", "1 500,000 KWD"),
        ("1234.5", "CLF", "1 234,5000 CLF"),
        ("9007199254740993", "RUB", "9 007 199 254 740 993,00 RUB"),
    ] {
        assert_eq!(currency::display(value, code), expected);
    }
}
#[test]
fn branch_and_item_transfer_never_relabel_a_value_with_another_unit() {
    let (mut p, q, a, id) = fixture();
    p.db.set_currency_code(a, "EUR").unwrap();
    let root = p.models[0].root;
    let options = Options {
        all_catalogs: true,
        ..Default::default()
    };
    let (mut copy, _) = p.copy_branch(root, options).unwrap();
    let group = copy
        .catalogs()
        .into_iter()
        .find(|r| r.get("QUALIFIER_NAME") == "Услуги")
        .unwrap()
        .qualifier();
    let attr = copy
        .db
        .columns(group)
        .into_iter()
        .find(|r| r.get("ATTRIBUTE_NAME") == "Бюджет")
        .unwrap()
        .attr();
    assert_eq!(copy.db.currency_code(attr), Some("EUR"));
    copy.db.set_currency_code(attr, "USD").unwrap();
    let saved = copy.rsf().unwrap();
    assert!(
        copy.import_model(
            &p,
            root,
            None,
            Options {
                reuse: true,
                ..options
            }
        )
        .is_err()
    );
    assert_eq!(saved, copy.rsf().unwrap());
    let t = p.add_catalog("Получатели").unwrap();
    let b = p.add_column(t, "Бюджет", "Currency", -1).unwrap();
    assert!(
        p.plan_item_move(&[id], t, -1, MovePolicy::Preserve)
            .is_err()
    );
    p.db.set_currency_code(b, "EUR").unwrap();
    let plan = p
        .plan_item_move(&[id], t, -1, MovePolicy::Preserve)
        .unwrap();
    p.db.set_currency_code(b, "USD").unwrap();
    assert!(plan.apply(&mut p, false).is_err());
    assert_eq!(p.db.element(id).unwrap().qualifier(), q);
    p.db.set_currency_code(b, "EUR").unwrap();
    plan.apply(&mut p, false).unwrap();
    assert_eq!(p.db.display_cell(id, b), "12 600,25 EUR");
}

#[test]
fn currency_workbook_preserves_numbers_formats_and_levels_for_both_export_paths() {
    use std::io::{Cursor, Read};
    use tamus::tabular::Grid;
    let (mut p, q, a, id) = fixture();
    p.db.set_currency_code(a, "KWD").unwrap();
    let child = p.add_item(q, id, "Доставка").unwrap();
    let yen = p.add_column(q, "Расходы", "Currency", -1).unwrap();
    p.db.set_currency_code(yen, "JPY").unwrap();
    p.db.set_cell(id, yen, "12345").unwrap();
    p.db.set_cell(child, yen, "25.812").unwrap();
    for data in [
        p.export_catalogs(Some(q), "xlsx").unwrap(),
        Grid::export_catalog(&p.db, q, "xlsx").unwrap().1,
    ] {
        let mut archive = zip::ZipArchive::new(Cursor::new(&data)).unwrap();
        let mut styles = String::new();
        archive
            .by_name("xl/styles.xml")
            .unwrap()
            .read_to_string(&mut styles)
            .unwrap();
        for code in [
            "#,##0.000 &quot;KWD&quot;",
            "#,##0 &quot;JPY&quot;",
            "#,##0.000 &quot;JPY&quot;",
        ] {
            assert!(styles.contains(code), "{code}");
        }
        let mut sheet = String::new();
        archive
            .by_name("xl/worksheets/sheet1.xml")
            .unwrap()
            .read_to_string(&mut sheet)
            .unwrap();
        assert!(sheet.contains("<v>12600.25</v>") && sheet.contains("<v>25.812</v>"));
        let file = tempfile::Builder::new().suffix(".xlsx").tempfile().unwrap();
        std::fs::write(file.path(), data).unwrap();
        let grid = Grid::open(file.path(), 0).unwrap();
        assert_eq!(grid.rows[1][0], "1");
        assert_eq!(grid.rows[0][2], "12600.25");
        assert_eq!(grid.rows[1][3], "25.812");
    }
}
