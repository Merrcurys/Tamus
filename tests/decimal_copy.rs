use std::{fs, process::Command};
use tamus::{Id, Notation, Project, formula::Target};

struct Order {
    id: Id,
    q: Id,
    quantity: Id,
    subtotal: Id,
    total: Id,
    label: Id,
    date: Id,
}

fn sample() -> (Project, Order) {
    let mut p = Project::new("Продажи", Notation::Idef0);
    let q = p.add_catalog("Заказы").unwrap();
    let quantity = p.add_column(q, "Количество", "Long", -1).unwrap();
    let subtotal = p.add_column(q, "Сумма", "Double", -1).unwrap();
    let total = p.add_column(q, "Итого", "Double", -1).unwrap();
    let label = p.add_column(q, "Подпись", "Text", -1).unwrap();
    let date = p.add_column(q, "Дата", "Date", -1).unwrap();
    let id = p.add_item(q, -1, "Чай").unwrap();
    p.db.set_cell(id, quantity, "3").unwrap();
    p.db.set_cell(id, date, "2024-02-29T22:15:40.123Z").unwrap();
    let order = Order {
        id,
        q,
        quantity,
        subtotal,
        total,
        label,
        date,
    };
    p.set_formula(
        Target::Column {
            qualifier: q,
            attribute: subtotal,
        },
        "[Количество]*1,25",
        true,
    )
    .unwrap();
    p.set_formula(
        Target::Cell {
            element: id,
            attribute: total,
        },
        "[Сумма]*2.5",
        true,
    )
    .unwrap();
    p.set_formula(
        Target::Cell {
            element: id,
            attribute: label,
        },
        r#""Цена 1.25, скидка #{0.125}""#,
        false,
    )
    .unwrap();
    (p, order)
}

fn check(p: &Project, o: &Order, protected: bool) {
    let f = |attribute| Target::Cell {
        element: o.id,
        attribute,
    };
    let get = |a| p.db.formula(f(a)).unwrap();
    let subtotal =
        p.db.formula(Target::Column {
            qualifier: o.q,
            attribute: o.subtotal,
        })
        .unwrap();
    assert!(subtotal.automatic && get(o.total).automatic && !get(o.label).automatic);
    assert_eq!(p.db.cell(o.id, o.subtotal), "3.75");
    assert_eq!(p.db.cell(o.id, o.total), "9.375");
    assert_eq!(p.db.cell(o.id, o.label), "Цена 1.25, скидка 0.125");
    assert_eq!(p.db.rows("formula_dependences").len(), 1);
    let review = p.ramus_review().unwrap();
    assert_eq!(review.decimals.unchecked_rules, 0);
    assert_eq!(review.decimals.rules, if protected { 0 } else { 3 });
    assert_eq!(review.decimals.literals, review.decimals.rules);
    if protected {
        assert_eq!(subtotal.source, "[Количество]*N('1.25';'.')");
        assert_eq!(get(o.total).source, "[Сумма]*N('2.5';'.')");
        assert_eq!(
            get(o.label).source,
            r#""Цена 1.25, скидка #{N('0.125';'.')}""#
        );
    } else {
        assert_eq!(subtotal.source, "[Количество]*1.25");
        assert_eq!(get(o.total).source, "[Сумма]*2.5");
    }
}

// Simulate a file from another editor. Writing the field through Tamus
// would already store UTC, so only change the typed source XML in the fixture.
fn source_with_date(bytes: &[u8], date: &str) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
    let mut source = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut copy = ZipWriter::new(Cursor::new(Vec::new()));
    let mut changed = false;
    for i in 0..source.len() {
        let mut f = source.by_index(i).unwrap();
        if f.name() == "data/Core/attribute_dates.xml" {
            let mut s = String::new();
            f.read_to_string(&mut s).unwrap();
            let utc = "2024-02-29T22:15:40.123Z";
            assert_eq!(s.matches(utc).count(), 1);
            copy.start_file(f.name(), SimpleFileOptions::default())
                .unwrap();
            copy.write_all(s.replace(utc, date).as_bytes()).unwrap();
            changed = true;
        } else {
            copy.raw_copy_file(f).unwrap();
        }
    }
    assert!(changed);
    copy.finish().unwrap().into_inner()
}

#[test]
fn java_locale_roundtrip_preserves_formulas_values_and_date() {
    let (p, o) = sample();
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("Обычная.rsf");
    let safe = tmp.path().join("Копия.rsf");
    let repeat = tmp.path().join("Повтор.rsf");
    let original = p.rsf().unwrap();
    check(&p, &o, false);
    p.write_ramus_copy(&base).unwrap();
    assert_eq!(fs::read(&base).unwrap(), p.desktop_rsf().unwrap());
    check(&Project::open(&base).unwrap(), &o, false);
    assert!(p.write_ramus_decimal_copy(&base).is_err());
    let local = "2024-03-01T01:15:40.123+03:00";
    let offset = Project::from_rsf(&source_with_date(&original, local)).unwrap();
    let before = offset.rsf().unwrap();
    assert_eq!(offset.ramus_review().unwrap().timestamps.converted, 1);
    offset.write_ramus_decimal_copy(&safe).unwrap();
    assert_eq!(offset.rsf().unwrap(), before);
    assert_eq!(p.rsf().unwrap(), original);
    let mut next = Project::open(&safe).unwrap();
    check(&next, &o, true);
    assert_eq!(
        next.db.rows("dates")[0].get("VALUE"),
        "2024-02-29T22:15:40.123Z"
    );
    next.write_ramus_decimal_copy(&repeat).unwrap();
    assert_eq!(fs::read(&safe).unwrap(), fs::read(&repeat).unwrap());
    next.recalculate().unwrap();
    check(&next, &o, true);
    next.db.set_cell(o.id, o.quantity, "5").unwrap();
    assert_eq!(next.db.cell(o.id, o.subtotal), "6.25");
    assert_eq!(next.db.cell(o.id, o.total), "15.625");
    if std::env::var("TAMUS_TEST_JAVA_LOCALES").as_deref() != Ok("1") {
        return;
    }
    let output = tmp.path().join("Java.rsf");
    let row =
        p.db.rows("functions")
            .iter()
            .find(|r| r.id("QUALIFIER_ATTRIBUTE_ID") == o.subtotal)
            .unwrap();
    let status = Command::new("java")
        .args([
            "-Djava.awt.headless=true",
            "-Duser.timezone=UTC",
            "checks/LocaleContract.java",
        ])
        .arg(&safe)
        .arg(&output)
        .args(
            [
                o.id,
                o.subtotal,
                o.total,
                o.label,
                o.date,
                row.element(),
                row.attr(),
            ]
            .map(|id| id.to_string()),
        )
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(fs::read(&safe).unwrap(), fs::read(&repeat).unwrap());
    let mut returned = Project::open(&output).unwrap();
    check(&returned, &o, true);
    assert_eq!(
        returned.db.rows("dates")[0].get("VALUE"),
        "2024-02-29T22:15:40.123Z"
    );
    returned.recalculate().unwrap();
    check(&returned, &o, true);
}

#[test]
fn cli_safe_decimals_is_explicit_and_never_replaces_any_file() {
    let (p, o) = sample();
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("Оригинал.rsf");
    let safe = tmp.path().join("Результат.rsf");
    fs::write(&base, p.rsf().unwrap()).unwrap();
    let command = || {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tamus"));
        c.arg("ramus-copy").arg(&base).arg("--json");
        c
    };
    let inspect = command().output().unwrap();
    let review: serde_json::Value = serde_json::from_slice(&inspect.stdout).unwrap();
    assert_eq!(
        review["decimals"],
        serde_json::json!({"literals":3,"rules":3,"unchecked_rules":0})
    );
    assert_eq!(
        review["timestamps"],
        serde_json::json!({"converted":0,"legacy":0,"blocked":0})
    );
    assert!(!String::from_utf8_lossy(&inspect.stdout).contains("скидка"));
    assert!(
        !command()
            .arg("--safe-decimals")
            .output()
            .unwrap()
            .status
            .success()
    );
    let run = |path: &std::path::Path| {
        command()
            .args(["--safe-decimals", "--output"])
            .arg(path)
            .output()
            .unwrap()
    };
    assert!(run(&safe).status.success());
    assert!(!run(&safe).status.success());
    assert!(!run(&base).status.success());
    assert_eq!(fs::read(&base).unwrap(), p.rsf().unwrap());
    check(&Project::open(&safe).unwrap(), &o, true);
}

#[test]
fn nested_column_keeps_all_three_kinds_of_references_and_manual_calculation() {
    let (mut p, o) = sample();
    let t = p.add_column(o.q, "Работы", "Table", -1).unwrap();
    let hours = p.add_column(o.q, "Часы", "Long", -1).unwrap();
    let cost = p.add_column(o.q, "Стоимость", "Double", -1).unwrap();
    let sub = p.db.table_group(t);
    p.db.attach_column(sub, hours).unwrap();
    p.db.attach_column(sub, cost).unwrap();
    let record = p.add_table_row(o.id, t).unwrap();
    p.db.set_cell(record, hours, "4").unwrap();
    let q = p.add_catalog("Тарифы").unwrap();
    let rate = p.add_column(q, "Цена", "Double", -1).unwrap();
    let item = p.add_item(q, -1, "Тариф").unwrap();
    p.db.set_cell(item, rate, "2").unwrap();
    let target = Target::Table {
        qualifier: o.q,
        table: t,
        attribute: cost,
    };
    p.set_formula(
        target,
        "[Работы.Часы]*[Количество]*[Тарифы.Тариф.Цена]*1.25-0.5",
        false,
    )
    .unwrap();
    assert_eq!(p.db.cell(record, cost), "29.5");
    p.db.set_cell(item, rate, "3").unwrap();
    let counts = p.ramus_review().unwrap().decimals;
    assert_eq!(
        (counts.rules, counts.literals, counts.unchecked_rules),
        (4, 5, 0)
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Вложение.rsf");
    p.write_ramus_decimal_copy(&path).unwrap();
    let mut copy = Project::open(&path).unwrap();
    assert_eq!(copy.db.cell(record, cost), "29.5");
    let rule = copy.db.formula(target).unwrap();
    assert!(!rule.automatic);
    assert_eq!(
        rule.source,
        "[Работы.Часы]*[Количество]*[Тарифы.Тариф.Цена]*N('1.25';'.')-N('0.5';'.')"
    );
    copy.recalculate().unwrap();
    assert_eq!(copy.db.cell(record, cost), "44.5");
}

#[test]
fn cli_reports_unsafe_dates_without_printing_the_cell_or_creating_partial_output() {
    let (p, _) = sample();
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("Источник.rsf");
    let target = tmp.path().join("Для Ramus.rsf");
    let raw = "2024-03-01T01:15:40.123456+03:00";
    let bytes = source_with_date(&p.rsf().unwrap(), raw);
    fs::write(&source, &bytes).unwrap();
    for switches in [
        vec![],
        vec!["--output"],
        vec!["--safe-decimals", "--output"],
    ] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_tamus"));
        cmd.arg("ramus-copy").arg(&source).arg("--json");
        if !switches.is_empty() {
            cmd.args(&switches).arg(&target);
        }
        let out = cmd.output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!text.contains(raw) && !err.contains(raw));
        if switches.is_empty() {
            let summary: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
            assert_eq!(summary["timestamps"]["blocked"], 1);
        } else {
            assert!(!out.status.success());
        }
        assert!(!target.exists());
        assert_eq!(fs::read(&source).unwrap(), bytes);
    }
}
