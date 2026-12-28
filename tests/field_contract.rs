//! Control project covering every non-system attribute plugin enumerated
//! by the original FileDatabaseFactory on the pinned version of Ramus.
use tamus::{
    Id, Notation, Point, Project,
    chart::{Chart, Kind, Source},
};

const TEXT: &str = "Мёд, чай & <этап>\nвторая строка";
const HTML: &str = "<p>Проверено &amp; согласовано</p>";
const LONG: i64 = 9_007_199_254_740_993;
const FILE: &[u8] = &[0, 255, 1, 128, 65];
const DATE: &str = "2024-02-29T21:15:40.123Z";

struct Sample {
    a: Id,
    b: Id,
    process: Id,
    chart: Id,
    other: Id,
    q: Id,
    fields: std::collections::BTreeMap<&'static str, Id>,
}
fn sample() -> (Sample, Project) {
    let mut p = Project::new("Заказ", Notation::Dfds);
    let root = p.models[0].root;
    let process = p
        .add_block(root, Point::new(322., 130.), "Проверить", 1)
        .unwrap();
    p.page_mut(root).unwrap().blocks[0].long_name = "Проверить заказ в отделе".into();
    p.materialize().unwrap();
    let mut fields = std::collections::BTreeMap::new();
    fields.insert("DFDSName", p.db.dfds_title(p.models[0].qualifier).unwrap());
    let q = p.add_catalog("Заказы").unwrap();
    let a = p.add_item(q, -1, "Первый").unwrap();
    let b = p.add_item(q, -1, "Второй").unwrap();
    let integer = LONG.to_string();
    for (kind, value) in [
        ("Text", TEXT),
        ("Long", integer.as_str()),
        ("Date", DATE),
        ("Double", "3.125"),
        ("Currency", "17.25"),
        ("Boolean", "Да"),
        ("HTMLText", HTML),
        ("Variant", "Согласовано"),
        ("File", ""),
        ("Price", ""),
        ("Table", ""),
        ("Link", ""),
    ] {
        let col = p.add_column(q, kind, kind, -1).unwrap();
        fields.insert(kind, col);
        if !value.is_empty() {
            p.db.set_cell(a, col, value).unwrap()
        }
    }
    let linked = p.add_column(q, "OtherElement", "OtherElement", q).unwrap();
    fields.insert("OtherElement", linked);
    p.db.set_cell(a, linked, &format!("#{b}")).unwrap();
    p.db.attach_file(a, fields["File"], "План.txt", FILE.to_vec())
        .unwrap();
    p.db.set_price(a, fields["Price"], "2025-01-02", 9.25)
        .unwrap();
    p.db.set_price(a, fields["Price"], "2026-03-04", 10.75)
        .unwrap();
    let table = fields["Table"];
    let rows = p.db.table_group(table);
    let label = p.add_column(rows, "Товар", "Text", -1).unwrap();
    let price = p.add_column(rows, "Сумма", "Double", -1).unwrap();
    for (parent, name, value) in [
        (a, "Масло", "22"),
        (b, "Кофе", "71"),
        (a, "Хлеб", "12"),
        (b, "Чай", "20"),
    ] {
        let line = p.add_table_row(parent, table).unwrap();
        p.db.set_cell(line, label, name).unwrap();
        p.db.set_cell(line, price, value).unwrap();
    }
    let source = Source::table(&p.db, a, table).unwrap();
    let chart = p
        .add_chart(
            "Итого",
            &Chart::new(Kind::Bar, source.clone(), label, vec![price]),
        )
        .unwrap();
    let other = p
        .add_chart("Доли", &Chart::new(Kind::Pie, source, label, vec![price]))
        .unwrap();
    let template = p.add_column(q, "TableChart", "TableChart", chart).unwrap();
    fields.insert("TableChart", template);
    p.db.set_cell(b, fields["Link"], &format!("#{other}"))
        .unwrap();
    (
        Sample {
            a,
            b,
            chart,
            other,
            process,
            q,
            fields,
        },
        p,
    )
}

fn check(s: &Sample, p: &Project, from_java: bool) {
    let db = &p.db;
    let f = &s.fields;
    let a = s.a;
    assert_eq!(f.len(), 15);
    let mut registered = std::collections::BTreeSet::new();
    for (kind, attr) in f {
        let row = db.attribute(*attr).unwrap();
        assert_eq!(db.kind(*attr), *kind);
        registered.insert(format!(
            "{}.{}",
            row.get("ATTRIBUTE_TYPE_PLUGIN_NAME"),
            kind
        ));
        if *kind != "DFDSName" {
            assert!(db.columns(s.q).iter().any(|r| r.attr() == *attr));
        }
    }
    let expected: std::collections::BTreeSet<_> = include_str!("../checks/ramus_fields.tsv")
        .lines()
        .filter_map(|s| s.strip_prefix("user\t"))
        .map(str::to_owned)
        .collect();
    assert_eq!(registered, expected);
    assert_eq!(
        db.cell(a, f["Text"]),
        if from_java { "Правка Java" } else { TEXT }
    );
    assert_eq!(db.cell(a, f["Long"]), LONG.to_string());
    assert_eq!(db.cell(a, f["Double"]), "3.125");
    assert_eq!(db.cell(a, f["Currency"]), "17.25");
    assert_eq!(db.cell(a, f["Boolean"]), "Да");
    assert_eq!(db.cell(a, f["Date"]), DATE);
    assert_eq!(db.cell(a, f["Variant"]), "Согласовано");
    assert_eq!(db.cell(a, f["HTMLText"]), HTML);
    assert_eq!(db.cell(a, f["File"]), "План.txt");
    assert_eq!(db.attachment(a, f["File"]), Some(FILE));
    assert_eq!(db.reference_id(a, f["OtherElement"]), Some(s.b));
    assert_eq!(db.cell(a, f["Price"]), "10.75");
    assert_eq!(db.table_rows(a, f["Table"]).len(), 2);
    assert_eq!(
        db.cell_chart_id(if from_java { a } else { s.b }, f["Link"]),
        Some(s.other)
    );
    assert_eq!(
        db.cell_chart_id(if from_java { s.b } else { a }, f["Link"]),
        None
    );
    assert_eq!(
        db.table_chart_id(f["TableChart"]),
        Some(if from_java { s.other } else { s.chart })
    );
    assert_eq!(
        db.cell_chart(s.b, f["TableChart"]).unwrap().1.categories,
        ["Кофе", "Чай"]
    );
    let name = db.value("dfds_names", s.process, f["DFDSName"]).unwrap();
    assert_eq!(name.get("SHORT_NAME"), "Проверить");
    assert_eq!(name.get("LONG_NAME"), "Проверить заказ в отделе");
}

#[test]
fn registered_user_fields_exchange_values_with_ramus() {
    let (s, p) = sample();
    let bytes = p.rsf().unwrap();
    check(&s, &Project::from_rsf(&bytes).unwrap(), false);
    if std::env::var("TAMUS_TEST_JAVA_FIELDS").as_deref() != Ok("1") {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("source.rsf");
    let output = tmp.path().join("java.rsf");
    std::fs::write(&input, &bytes).unwrap();
    let result = std::process::Command::new("java")
        .args([
            "-Djava.awt.headless=true",
            "-Duser.timezone=UTC",
            "checks/FieldContract.java",
        ])
        .arg(&input)
        .arg(&output)
        .args(
            [s.a, s.b, s.process, s.fields["DFDSName"], s.chart, s.other].map(|id| id.to_string()),
        )
        .status()
        .unwrap();
    assert!(result.success());
    assert_eq!(std::fs::read(input).unwrap(), bytes);
    check(
        &s,
        &Project::from_rsf(&std::fs::read(output).unwrap()).unwrap(),
        true,
    );
}
