use tamus::{
    Project,
    report::{Column, Section, Template, escape_name},
};

#[test]
fn hints_follow_empty_matrices_in_both_directions_and_escape_fields() {
    let mut p = Project::demo();
    let a = p.add_catalog("Этап.01").unwrap();
    let b = p.add_catalog("Роли [проект]").unwrap();
    p.add_column(a, "Код задачи", "Text", -1).unwrap();
    let price = p.add_column(b, "Ставка.р", "Long", -1).unwrap();
    let link = p.add_column(a, "На этапе", "ElementList", b).unwrap();
    let base = p.report_query_hints(r"Этап\.01").unwrap();
    assert!(!base.fields.iter().any(|f| f == "Ставка.р"));
    assert!(
        base.next
            .iter()
            .any(|v| v.name == "На этапе" && v.target == "Роли [проект]" && !v.extended)
    );
    let detail = p.report_query_hints(r"[Этап\.01.На этапе]").unwrap();
    assert_eq!(detail.prefix(1), base.path);
    assert_eq!(
        detail.placeholder("Ставка.р").unwrap(),
        r"[Этап\.01.На этапе.Ставка\.р]"
    );
    assert!(detail.placeholder("Код задачи").is_err());
    let reverse = p.report_query_hints(r"Роли \[проект\].На этапе").unwrap();
    assert_eq!(reverse.target, "Этап.01");
    assert_eq!(reverse.prefix(1), r"Роли \[проект\]");
    assert!(reverse.fields.iter().any(|f| f == "Код задачи"));
    assert!(p.report_query_hints(r"Этап\.01.Код задачи").is_err());
    assert!(p.report_query_hints("Этап.01.На этапе").is_err());
    assert!(p.report_query_hints("Не существует").is_err());
    let x = p.add_item(a, -1, "Сборка").unwrap();
    let y = p.add_item(b, -1, "Технолог").unwrap();
    p.db.set_cell(y, price, "350").unwrap();
    p.db.link(link, x, y, Some("R")).unwrap();
    let mut t = Template::new(a, "[ALL MODELS]");
    t.sections.push(Section::table(
        &detail.path,
        vec![Column::new(
            "Ставка",
            detail.placeholder("Ставка.р").unwrap(),
        )],
    ));
    let id = p.add_report(-1, "Команда", &t).unwrap();
    let read = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert!(
        read.generate_report(id, &[])
            .unwrap()
            .html()
            .contains(">350<")
    );
    assert_eq!(read.report_query_hints(&detail.path).unwrap(), detail);
}

#[test]
fn references_and_tables_have_distinct_columns_and_a_compatibility_hint() {
    let mut p = Project::demo();
    let q = p.add_catalog("Договоры").unwrap();
    let b = p.add_catalog("Агенты").unwrap();
    p.add_column(b, "Телефон", "Text", -1).unwrap();
    let price = p.add_column(q, "Цена", "Double", -1).unwrap();
    p.add_column(q, "Исполнитель", "OtherElement", b).unwrap();
    let subtable = p.add_table(q, "Платежи", &[price]).unwrap();
    let target = p.report_query_hints("Договоры.Исполнитель").unwrap();
    assert!(target.extended());
    assert_eq!(target.target, "Агенты");
    assert!(target.fields.contains(&"Телефон".to_string()));
    assert!(!target.fields.contains(&"Цена".to_string()));
    let details = p.report_query_hints("Договоры.Платежи").unwrap();
    assert!(details.extended());
    assert_eq!(details.target, "Платежи");
    assert!(details.fields.contains(&"Цена".to_string()));
    assert!(!details.fields.contains(&"Исполнитель".to_string()));
    assert!(
        p.report_query_hints(&format!("TableQualifier_{subtable}"))
            .is_err()
    );
}

#[test]
fn directions_distinguish_the_process_the_stream_and_its_contents() {
    let mut p = Project::demo();
    let q = p.models[0].qualifier;
    let base = escape_name(p.db.qualifier(q).unwrap().get("QUALIFIER_NAME"));
    let a = p.add_catalog("Накладные").unwrap();
    p.add_column(a, "Номер документа", "Long", -1).unwrap();
    let f = p.report_query_hints(&base).unwrap();
    assert!(f.fields.contains(&"КодIDEF0".to_string()));
    assert!(
        f.next
            .iter()
            .any(|v| v.name == "Входы" && v.target == "Потоки")
    );
    let hints = p
        .report_query_hints(&format!("{base}.Inputs.Накладные"))
        .unwrap();
    assert!(!hints.extended());
    assert_eq!(hints.target, "Накладные");
    assert!(hints.fields.contains(&"Номер документа".to_string()));
    assert_eq!(hints.steps[1].target, "Потоки");
    assert_eq!(hints.prefix(2), format!("{base}.Inputs"));
    let many = p
        .report_query_hints(&format!("{base}.Входы.Классификаторы"))
        .unwrap();
    assert!(many.fields.contains(&"НазваниеКлассификатора".to_owned()));
    assert!(
        p.report_query_hints(&(base + ".Входы".repeat(34).as_str()))
            .is_err()
    );
}
