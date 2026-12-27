use tamus::{Project, editing::Session, report::Template};

#[test]
fn renaming_a_child_updates_both_kinds_of_template_without_touching_markup_or_numeric_calls() {
    let mut p = Project::demo();
    let leaf = p
        .add_jssp(-1, "Доходы", "<p>Поступления</p>", None, false)
        .unwrap();
    let call = r#"<p>Пример data.getReport("Доходы")</p>
<%-- data.getReport('Доходы') --%>
<%/* data.getReport("Доходы") */ doc.print(data.getReport('Дох\u043eды'));%>
<%= data.getReport( "Доходы" ) %>"#;
    let summary = p.add_jssp(-1, "Сводка", call, None, true).unwrap();
    let source = format!(r##"<%=data.getReport("Сводка")%><%=data.getReport("#{leaf}")%>"##);
    let main = p.add_jssp(-1, "Директору", &source, None, false).unwrap();
    let usage = p.db.report_usage(leaf).unwrap();
    assert_eq!(usage.callers.len(), 2);
    assert_eq!(usage.callers[0].by_name, 2);
    assert_eq!(usage.callers[1].by_id, 1);
    let original = p.rsf().unwrap();
    assert!(
        p.delete_report(leaf)
            .unwrap_err()
            .to_string()
            .contains("Сводка")
    );
    assert_eq!(p.rsf().unwrap(), original);
    let mut s = Session::new(p, true);
    let new = r#"Доходы "О'Брайен" 📊\журнал %>"#;
    s.edit("Переименовать", |p| p.rename_report(leaf, new))
        .unwrap();
    let edited = s.project();
    let text = edited.db.jssp(summary).unwrap();
    assert!(text.starts_with(&call[..call.find("doc.print").unwrap()]));
    assert_eq!(text.matches("Брайен").count(), 2);
    assert_eq!(edited.db.jssp(main).unwrap(), source);
    let html = edited.generate_report(main, &[]).unwrap().html();
    assert_eq!(html.matches("Поступления").count(), 3);
    let bytes = edited.rsf().unwrap();
    let saved = Project::from_rsf(&bytes).unwrap();
    assert_eq!(saved.db.label(leaf), new);
    assert_eq!(saved.db.jssp(summary).unwrap(), text);
    assert_eq!(saved.generate_report(main, &[]).unwrap().html(), html);
    assert!(s.undo());
    assert_eq!(s.project().rsf().unwrap(), original);
    assert!(s.redo());
    assert_eq!(s.project().rsf().unwrap(), bytes);
}

#[test]
fn xml_report_form_uses_the_same_rename_and_duplicate_guard() {
    let mut p = Project::demo();
    let t = p.standard_report(p.models[0].qualifier).unwrap();
    let a = p.add_report(-1, "Схема", &t).unwrap();
    let b = p.add_report(-1, "Второй", &t).unwrap();
    let link = p
        .add_jssp(
            -1,
            "Перечень",
            r#"<%=data.getReport("Схема")%>"#,
            None,
            false,
        )
        .unwrap();
    let old = p.rsf().unwrap();
    assert!(p.set_report(a, "Второй", &Template::default()).is_err());
    assert!(p.set_report(a, "#123", &Template::default()).is_err());
    assert!(p.rename_report(b, "Схема").is_err());
    assert!(p.add_report(-1, "Схема", &t).is_err());
    assert_eq!(p.rsf().unwrap(), old);
    p.set_report(a, "Список", &t).unwrap();
    assert_eq!(p.db.jssp(link).unwrap(), r#"<%=data.getReport("Список")%>"#);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Проект.ramus");
    p.write_directory(&path).unwrap();
    let saved = Project::open(&path).unwrap();
    assert_eq!(saved.db.report_id("Список").unwrap(), a);
    assert_eq!(
        saved.generate_report(link, &[]).unwrap().html(),
        p.generate_report(link, &[]).unwrap().html()
    );
}

#[test]
fn lookup_is_passive_and_marks_dynamic_and_unknown_dependencies() {
    let mut p = Project::demo();
    let a = p
        .add_jssp(-1, "Лист", "<p>Пример</p>", None, false)
        .unwrap();
    let source = r#"<%var ref="Лист";if(false){doc.print(data.getReport(ref));}%>"#;
    let b = p.add_jssp(-1, "Проверить", source, None, true).unwrap();
    let c = p
        .add_jssp(-1, "Неизвестный", "<p>Текст</p>", None, false)
        .unwrap();
    let path =
        p.db.files()
            .find(|(k, _)| k.starts_with(&format!("elements/{c}/")) && k.ends_with("/report.jssp"))
            .unwrap()
            .0
            .to_owned();
    p.db.put_file(&path, b"<% unsupported @ %>".to_vec())
        .unwrap();
    let usage = p.db.report_usage(a).unwrap();
    assert_eq!(usage.callers.len(), 2);
    assert_eq!(usage.callers[0].dynamic, 1);
    assert!(usage.callers[1].unreadable);
    p.rename_report(a, "Лист 2").unwrap();
    assert_eq!(p.db.jssp(b).unwrap(), source);
    assert_eq!(p.db.jssp(c).unwrap(), "<% unsupported @ %>");
}

#[test]
fn numbered_calls_survive_rename_and_protect_deletion_even_in_dead_code() {
    let mut p = Project::empty();
    let a = p.add_jssp(-1, "План", "<p>План</p>", None, false).unwrap();
    let refcode = format!(r##"<%if(false){{doc.print(data.getReport("#{a}"));}}%>"##);
    let b = p.add_jssp(-1, "Сводка", &refcode, None, true).unwrap();
    p.rename_report(a, "Прогноз").unwrap();
    assert_eq!(p.db.jssp(b).unwrap(), refcode);
    assert!(p.delete_report(a).is_err());
    p.delete_report(b).unwrap();
    p.delete_report(a).unwrap();
}

#[test]
fn oversized_second_caller_rolls_back_first_caller_and_title() {
    let mut p = Project::empty();
    let a = p.add_jssp(-1, "А", "<p>Сумма</p>", None, false).unwrap();
    p.add_jssp(-1, "Первый", "<%=data.getReport('А')%>", None, false)
        .unwrap();
    p.add_jssp(
        -1,
        "Второй",
        "<%=data.getReport('А')%><%=data.getReport('А')%>",
        None,
        false,
    )
    .unwrap();
    let original = p.rsf().unwrap();
    let err = p.rename_report(a, &"X".repeat(140_000)).unwrap_err();
    assert!(format!("{err:#}").contains("Второй"));
    assert_eq!(p.rsf().unwrap(), original);
}

#[test]
fn convert_only_static_numeric_calls_preserving_markup_and_references_on_undo() {
    let mut p = Project::demo();
    let a = p
        .add_jssp(-1, "Бланк отдела 'А'", "<p>Итоги марта</p>", None, false)
        .unwrap();
    let b = p
        .add_jssp(-1, "Раздел", "<p>Документы</p>", None, false)
        .unwrap();
    let source = format!(
        r##"<p>Пример data.getReport("#{a}")</p>
<%=data.getReport('#{a}')%><%=data.getReport("#{b}")%><%=data.getReport('#{a}')%>
<%-- data.getReport("#{b}") --%><%=data.getReport("Раздел")%>"##
    );
    let id = p.add_jssp(-1, "Договор", &source, None, false).unwrap();
    let review = p.db.review_report_links().unwrap();
    assert_eq!(
        (
            review.replacements,
            review.named,
            review.warnings,
            review.items.len()
        ),
        (3, 1, 0, 2)
    );
    let before = p.rsf().unwrap();
    let html = p.generate_report(id, &[]).unwrap().html();
    let mut s = Session::new(p, true);
    assert_eq!(s.edit("Ссылки", Project::use_report_names).unwrap(), 3);
    let saved = s.project();
    let code = saved.db.jssp(id).unwrap();
    assert!(code.contains(&format!(r##"<p>Пример data.getReport("#{a}")</p>"##)));
    assert!(code.contains(&format!(r##"<%-- data.getReport("#{b}") --%>"##)));
    assert_eq!(code.matches(r"Бланк отдела \'А\'").count(), 2);
    let mut copy = Project::from_rsf(&saved.rsf().unwrap()).unwrap();
    assert_eq!(copy.generate_report(id, &[]).unwrap().html(), html);
    assert_eq!(copy.use_report_names().unwrap(), 0);
    assert_eq!(copy.db.review_report_links().unwrap().named, 4);
    assert!(s.undo());
    assert_eq!(s.project().rsf().unwrap(), before);
}

#[test]
fn report_link_check_shows_unresolved_dynamic_ambiguous_and_unknown_templates() {
    use tamus::report::LinkState::*;
    let mut p = Project::empty();
    let one = p.add_jssp(-1, "Дубли", "<p>A</p>", None, false).unwrap();
    p.add_jssp(-1, "Дубли", "<p>B</p>", None, false).unwrap();
    let literal = p.add_jssp(-1, "#303", "<p>Х</p>", None, false).unwrap();
    let good = p.add_jssp(-1, "Лист", "<p>C</p>", None, false).unwrap();
    let source = format!(
        r##"<%var ref="Лист";doc.print(data.getReport(ref));%><%= data.getReport("#{one}") %><%=data.getReport("#99999")%><%=data.getReport("#{literal}")%><%=data.getReport("Дубли")%><%=data.getReport("Пропуск")%><%=data.getReport("#{good}")%>"##
    );
    let id = p.add_jssp(-1, "Контроль", &source, None, true).unwrap();
    let broken = p
        .add_jssp(-1, "Нечитаемый", "<p>?</p>", None, false)
        .unwrap();
    let path = p
        .db
        .files()
        .find(|(k, _)| k.starts_with(&format!("elements/{broken}/")) && k.ends_with("report.jssp"))
        .unwrap()
        .0
        .to_owned();
    p.db.put_file(&path, b"<% unsupported @ %>".to_vec())
        .unwrap();
    let review = p.db.review_report_links().unwrap();
    assert_eq!(
        (review.replacements, review.named, review.warnings),
        (1, 0, 7)
    );
    for state in [
        Missing,
        Duplicate,
        Expression,
        NumericName,
        Unreadable,
        Ready,
    ] {
        assert!(review.items.iter().any(|r| r.state == state));
    }
    assert_eq!(p.use_report_names().unwrap(), 1);
    assert_eq!(
        p.db.jssp(id).unwrap(),
        source.replace(&format!("#{good}"), "Лист")
    );
    assert_eq!(p.db.jssp(broken).unwrap(), "<% unsupported @ %>");
    assert_eq!(p.db.review_report_links().unwrap().warnings, 7);
}
