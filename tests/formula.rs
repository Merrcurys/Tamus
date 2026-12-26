use tamus::{
    Project,
    formula::{Expression, Target, evaluate},
};
fn text(s: &str) -> String {
    evaluate(s).unwrap().as_text()
}

#[test]
fn language_examples() {
    for (expr, result) in [
        ("2+2*2", "6"),
        ("2.4*3", "7.2"),
        ("1/3", "0.333"),
        ("1/1000000", "0.000001"),
        ("(2+2)*2", "8"),
        ("2^3^2", "64"),
        ("-2^2", "-4"),
        ("NULL + 7", "7"),
        ("NULL = 0", "0"),
        ("NULL=NULL", "1"),
        ("'ABC'+NULL", "ABC"),
        ("2 + '2'", "22"),
        ("N('2')+NUMBER('2')", "4"),
        ("S(2)+STRING(2)", "22"),
        ("'#{2+2}'", "#{2+2}"),
        (r#""Итог #{2+2*2} и #{'да'}""#, "Итог 6 и да"),
        (r" 'Бухгалтер\'s' ", "Бухгалтер's"),
        ("1>=0 & !0 | 0", "1"),
        ("(3>2)?'Да':1/0", "Да"),
        ("1|1/0", "1"),
        ("(2<=1)?1:(2!=1)?2:3", "2"),
        ("LENGTH('Я😀')", "3"),
        ("SUBSTRING('перебрасывать';4;7)", "бра"),
        ("ABS(10-20*ROUND(3,4))", "50"),
        ("3.14*3", "9.42"),
        ("MAX(ABS(-15);CEIL(2,8);SQRT(9))", "15"),
        ("MIN(-2;ROUND(-2.5);FLOOR(-1.5))", "-2"),
        ("NUMBER('1 234,56 руб.';',')", "1234.56"),
    ] {
        assert_eq!(text(expr), result, "{expr}")
    }
    assert!((0.0..1.0).contains(&evaluate("RANDOM()").unwrap().as_number().unwrap()));
    for invalid in [
        "",
        " (1+2",
        "'abc",
        "[ошибка",
        "1/0",
        "NOW(1)",
        "1..2",
        "1.2.3",
        "SUBSTRING('abc';-1;2)",
        "2?4",
        "SYS('a')",
        "2^99999",
        "-",
    ] {
        assert!(evaluate(invalid).is_err(), "{invalid}");
    }
    assert!(Expression::parse(&format!("{}0", "(".repeat(500))).is_err());
    assert!(Expression::parse(&"1+".repeat(20000)).is_err());
}
#[test]
fn formulas_persist_and_follow_ids() {
    let mut p = Project::empty();
    let q = p.add_catalog("Продажи").unwrap();
    let count = p.add_column(q, "Кол-во", "Long", -1).unwrap();
    let rate = p.add_column(q, "Цена", "Double", -1).unwrap();
    let total = p.add_column(q, "Сумма", "Double", -1).unwrap();
    let summary = p.add_column(q, "Подпись", "Text", -1).unwrap();
    let first = p.add_item(q, -1, "Первая").unwrap();
    let second = p.add_item(q, -1, "Вторая").unwrap();
    let col = |attribute| Target::Column {
        qualifier: q,
        attribute,
    };
    let cell = |element, attribute| Target::Cell { element, attribute };
    p.db.set_cell(first, count, "3").unwrap();
    p.db.set_cell(first, rate, "4.25").unwrap();
    assert_eq!(
        p.set_formula(col(total), "[Кол-во]*[Цена]", true).unwrap(),
        2
    );
    assert_eq!(p.db.cell(first, total), "12.75");
    p.set_formula(col(summary), r#""Итого #{[Сумма]} руб.""#, true)
        .unwrap();
    p.set_formula(cell(second, total), "[Первая.Сумма]+1", true)
        .unwrap();
    assert_eq!(p.db.cell(second, summary), "Итого 13.75 руб.");
    p.db.rename_attribute(rate, "Цена, р.").unwrap();
    let changed = p.db.formula(col(total)).unwrap().source;
    assert_eq!(changed, r"[Кол-во]*[Цена, р\.]");
    assert_eq!(
        p.db.preview_formula(col(total), &changed, Some(first))
            .unwrap(),
        "12.75"
    );
    let mut p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    p.db.set_cell(first, rate, "5").unwrap();
    assert_eq!(p.db.cell(first, total), "15");
    assert_eq!(p.db.cell(second, summary), "Итого 16 руб.");
    assert_eq!(p.db.rows("formula_dependences").len(), 1);
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("Формулы.ramus");
    p.write_directory(&dir).unwrap();
    let mut p = Project::open(&dir).unwrap();
    assert_eq!(p.db.formula_targets().len(), 3);
    assert_eq!(p.db.rows("formula_dependences").len(), 1);
    p.recalculate().unwrap();
    assert_eq!(p.db.cell(second, summary), "Итого 16 руб.");
    let bytes = p.rsf().unwrap();
    assert!(
        p.set_formula(cell(first, total), "[Вторая.Сумма]", true)
            .is_err()
    );
    assert_eq!(p.rsf().unwrap(), bytes);
    p.set_formula(cell(first, summary), "10/[Кол-во]", true)
        .unwrap();
    assert!(p.db.set_cell(first, count, "0").is_err());
    assert_eq!(p.db.cell(first, count), "3");
    p.set_formula(cell(first, summary), "", false).unwrap();
    p.db.set_cell(first, count, "0").unwrap();
    assert_eq!(p.db.cell(first, summary), "Итого 0 руб.");
    let extra = p.add_item(q, -1, "Ещё").unwrap();
    assert_eq!(p.db.cell(extra, summary), "Итого 0 руб.");
}
#[test]
fn nested_and_cross_catalog() {
    let mut p = Project::empty();
    let q = p.add_catalog("Заказы").unwrap();
    let t = p.add_column(q, "Работы", "Table", -1).unwrap();
    let r = p.add_column(q, "Тариф", "Double", -1).unwrap();
    let cost = p.add_column(q, "Стоимость", "Double", -1).unwrap();
    let hrs = p.add_column(q, "Часы", "Long", -1).unwrap();
    let sub = p.db.table_group(t);
    p.db.attach_column(sub, cost).unwrap();
    p.db.attach_column(sub, hrs).unwrap();
    let record = p.add_item(q, -1, "Заказ").unwrap();
    let row = p.add_table_row(record, t).unwrap();
    let parameters = p.add_catalog("Параметры").unwrap();
    let price = p.add_column(parameters, "Курс", "Double", -1).unwrap();
    let usd = p.add_item(parameters, -1, "Доллар").unwrap();
    p.db.set_cell(usd, price, "90").unwrap();
    p.db.set_cell(record, r, "2").unwrap();
    p.db.set_cell(row, hrs, "5").unwrap();
    let target = Target::Table {
        qualifier: q,
        table: t,
        attribute: cost,
    };
    let expr = "[Работы.Часы]*[Тариф]*[Параметры.Доллар.Курс]";
    p.set_formula(target, expr, true).unwrap();
    assert_eq!(p.db.cell(row, cost), "900");
    let saved = p.rsf().unwrap();
    let mut p = Project::from_rsf(&saved).unwrap();
    assert_eq!(p.db.formula(target).unwrap().source, expr);
    p.db.set_cell(usd, price, "80").unwrap();
    assert_eq!(p.db.cell(row, cost), "800");
    p.set_formula(target, expr, false).unwrap();
    p.db.set_cell(record, r, "3").unwrap();
    assert_eq!(p.db.cell(row, cost), "800");
    p.recalculate().unwrap();
    assert_eq!(p.db.cell(row, cost), "1200");
}
#[test]
fn cannot_create_cycle_before_first_item() {
    let mut p = Project::empty();
    let q = p.add_catalog("Цикл").unwrap();
    let target = |attribute| Target::Column {
        qualifier: q,
        attribute,
    };
    let a = p.add_column(q, "A", "Long", -1).unwrap();
    let b = p.add_column(q, "B", "Long", -1).unwrap();
    p.set_formula(target(b), "[A]+1", true).unwrap();
    assert!(p.set_formula(target(a), "[B]+1", true).is_err());
    assert!(p.db.formula(target(a)).is_none());
}
#[test]
fn short_display_keeps_the_unrounded_value() {
    let mut p = Project::empty();
    let q = p.add_catalog("Заказы").unwrap();
    let a = p.add_column(q, "Итог", "Double", -1).unwrap();
    let e = p.add_item(q, -1, "Монтаж").unwrap();
    let target = Target::Column {
        qualifier: q,
        attribute: a,
    };
    let expr = "2,4 * 3";
    assert_eq!(p.db.preview_formula(target, expr, None).unwrap(), "7.2");
    p.set_formula(target, expr, true).unwrap();
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(p.db.display_cell(e, a), "7.2");
    assert_eq!(p.db.cell(e, a), (2.4_f64 * 3.).to_string());
    let mut p = p;
    p.set_formula(target, "1/3", true).unwrap();
    assert_eq!(p.db.display_cell(e, a), (1_f64 / 3.).to_string());
}
