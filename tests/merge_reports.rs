use tamus::{
    Id, Project,
    merge::{Choices, Outcome, Pick, Plan, prepare},
    report::Template,
};

fn saved(p: &Project) -> Project {
    Project::from_rsf(&p.rsf().unwrap()).unwrap()
}
fn base() -> (Project, Id) {
    let mut p = Project::demo();
    let id = p
        .add_jssp(-1, "Бюджет", "<p>План закупок</p>", None, false)
        .unwrap();
    (saved(&p), id)
}
fn ready(plan: Plan) -> Project {
    match plan.outcome {
        Outcome::Ready(p) => saved(&p),
        Outcome::Review(c) => panic!("Лишний вопрос {c:?}"),
    }
}

#[test]
fn a_new_caller_follows_concurrent_rename_in_both_directions() {
    let (b, id) = base();
    let (mut me, mut other) = (b.clone(), b.clone());
    me.rename_report(id, "Мой 'отчёт'").unwrap();
    let caller = other
        .add_jssp(
            -1,
            "Сводка",
            r#"<p>Бюджет</p><%= data.getReport('Бюджет') %>"#,
            None,
            false,
        )
        .unwrap();
    for (x, y) in [(&me, &other), (&other, &me)] {
        let p = ready(prepare(&b, x, y, &Choices::new()).unwrap());
        assert_eq!(p.db.label(id), "Мой 'отчёт'");
        assert_eq!(
            p.db.jssp(caller).unwrap(),
            r#"<p>Бюджет</p><%= data.getReport('Мой \'отчёт\'') %>"#
        );
        assert!(
            p.generate_report(caller, &[])
                .unwrap()
                .html()
                .contains("План закупок")
        );
    }
}
#[test]
fn colliding_report_ids_reassign_local_template_paths_and_literal_number_links() {
    let (b, parent) = base();
    let (mut me, mut other) = (b.clone(), b.clone());
    let a = me
        .add_jssp(parent, "В цеху", "<p>Закупка</p>", None, false)
        .unwrap();
    let xml = me
        .add_report(
            a,
            "Операции",
            &me.standard_report(me.models[0].qualifier).unwrap(),
        )
        .unwrap();
    let call=me.add_jssp(-1,"Акты",&format!(r##"<article><title>Пример #{a}</title><%/* data.getReport("#{a}") */ doc.print(data.getReport('#{a}')); %></article>"##),None,true).unwrap();
    let other_a = other
        .add_report(-1, "Сводка", &Template::default())
        .unwrap();
    let other_xml = other
        .add_jssp(other_a, "Рабочие", "<p>На складе</p>", None, false)
        .unwrap();
    let other_call = other
        .add_jssp(
            -1,
            "Акты склада",
            &format!(r##"<%=data.getReport("#{other_xml}")%>"##),
            None,
            false,
        )
        .unwrap();
    assert_eq!([a, xml, call], [other_a, other_xml, other_call]);
    let mine = me.rsf().unwrap();
    let theirs = other.rsf().unwrap();
    let plan = prepare(&b, &me, &other, &Choices::new()).unwrap();
    let na = plan.reassigned[&a];
    let nx = plan.reassigned[&xml];
    let nc = plan.reassigned[&call];
    assert_eq!(plan.reassigned.len(), 3);
    let normalized = plan.normalized.as_ref().unwrap();
    assert!(
        normalized
            .generate_report(nc, &[])
            .unwrap()
            .html()
            .contains("Закупка")
    );
    assert!(normalized.db.element(a).is_none());
    let p = ready(plan);
    assert_eq!(p.db.reports().len(), 7);
    assert_eq!(p.db.parent(nx), na);
    assert_eq!(p.db.parent(na), parent);
    assert_eq!(p.db.report_xml(nx).unwrap(), me.db.report_xml(xml).unwrap());
    assert_eq!(
        p.db.jssp(nc).unwrap(),
        format!(
            r##"<article><title>Пример #{a}</title><%/* data.getReport("#{a}") */ doc.print(data.getReport('#{na}')); %></article>"##
        )
    );
    assert_eq!(
        p.db.jssp(other_call).unwrap(),
        other.db.jssp(other_call).unwrap()
    );
    assert_eq!(
        p.db.report_xml(other_a).unwrap(),
        other.db.report_xml(other_a).unwrap()
    );
    assert!(
        p.generate_report(nc, &[])
            .unwrap()
            .html()
            .contains("Закупка")
    );
    assert!(
        p.generate_report(other_call, &[])
            .unwrap()
            .html()
            .contains("На складе")
    );
    assert!(p.generate_report(nx, &[]).is_ok());
    assert_eq!(me.rsf().unwrap(), mine);
    assert_eq!(other.rsf().unwrap(), theirs);
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().join("Отчёты.ramus");
    p.write_directory(&dir).unwrap();
    let copy = Project::open_directory(&dir).unwrap();
    assert!(p.compare(&copy).unwrap().changes.is_empty());
    assert!(
        copy.generate_report(nc, &[])
            .unwrap()
            .html()
            .contains("Закупка")
    );
}
#[test]
fn a_picked_file_and_a_picked_name_cannot_point_to_different_objects() {
    let (mut b, id) = base();
    let caller = b
        .add_jssp(-1, "Проверка", "<p>Ещё нет</p>", None, false)
        .unwrap();
    let (mut me, mut other) = (b.clone(), b.clone());
    me.rename_report(id, "Для меня").unwrap();
    other.rename_report(id, "Для всех").unwrap();
    me.set_jssp(caller, "<p>Один</p><%= data.getReport('Для меня') %>", None)
        .unwrap();
    other
        .set_jssp(caller, "<p>Два</p><%= data.getReport('Для всех') %>", None)
        .unwrap();
    let Outcome::Review(needed) = prepare(&b, &me, &other, &Choices::new()).unwrap().outcome else {
        panic!()
    };
    assert_eq!(needed.len(), 2);
    let choices = needed
        .iter()
        .map(|c| {
            (
                c.key.clone(),
                if c.key.starts_with("name/") {
                    Pick::Local
                } else {
                    Pick::Remote
                },
            )
        })
        .collect();
    let p = ready(prepare(&b, &me, &other, &choices).unwrap());
    assert_eq!(p.db.label(id), "Для меня");
    let html = p.generate_report(caller, &[]).unwrap().html();
    assert!(html.contains("План закупок") && html.contains("Два"));
}

#[test]
fn dynamic_numeric_call_or_unrecognized_file_keeps_both_edits_for_review() {
    let (b, parent) = base();
    let (mut me, mut other) = (b.clone(), b.clone());
    let id = me
        .add_jssp(parent, "Первые", "<p>Печать</p>", None, false)
        .unwrap();
    other
        .add_report(parent, "Вторые", &Template::default())
        .unwrap();
    let mut indirect = me.clone();
    indirect
        .add_jssp(
            -1,
            "Шаблон с выражением",
            &format!(r##"<%var ref="#{id}";%><%=data.getReport(ref)%>"##),
            None,
            false,
        )
        .unwrap();
    let before = indirect.rsf().unwrap();
    let error = prepare(&b, &indirect, &other, &Choices::new())
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("Шаблон с выражением"), "{error}");
    assert_eq!(indirect.rsf().unwrap(), before);
    me.db
        .put_file(&format!("elements/{id}/97/plugin.xml"), b"extra".to_vec())
        .unwrap();
    let error = prepare(&b, &me, &other, &Choices::new())
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("plugin.xml"), "{error}");
}

#[test]
fn a_concurrent_duplicate_name_cannot_capture_another_call() {
    let (b, _) = base();
    let (mut me, mut other) = (b.clone(), b.clone());
    me.add_jssp(-1, "Список", "<p>Мой</p>", None, false)
        .unwrap();
    other
        .add_jssp(-1, "Список", "<p>С сервера</p>", None, false)
        .unwrap();
    other
        .add_jssp(-1, "Связь", r#"<%=data.getReport("Список")%>"#, None, false)
        .unwrap();
    let msg = prepare(&b, &me, &other, &Choices::new())
        .err()
        .unwrap()
        .to_string();
    assert!(msg.contains("Список") && msg.contains("Связь"), "{msg}");
}

#[test]
fn existing_template_relinks_two_new_numbers_without_rewriting_example_strings() {
    let (b, parent) = base();
    let (mut me, mut other) = (b.clone(), b.clone());
    let a = me
        .add_jssp(-1, "Принято", "<p>Принято 53</p>", None, false)
        .unwrap();
    let b2 = me
        .add_jssp(-1, "Выдано", "<p>Выдано 19</p>", None, false)
        .unwrap();
    let tpl = format!(
        r##"<p>#{a} #{b2}</p><%= data.getReport("#{a}") %><%=data.getReport('#{b2}')%><%=data.getReport("#{a}")%>"##
    );
    me.set_jssp(parent, &tpl, None).unwrap();
    other
        .add_report(-1, "Справка", &Template::default())
        .unwrap();
    other
        .add_report(-1, "Перечень", &Template::default())
        .unwrap();
    let plan = prepare(&b, &me, &other, &Choices::new()).unwrap();
    let x = plan.reassigned[&a];
    let y = plan.reassigned[&b2];
    let p = ready(plan);
    assert_eq!(
        p.db.jssp(parent).unwrap(),
        format!(
            r##"<p>#{a} #{b2}</p><%= data.getReport("#{x}") %><%=data.getReport('#{y}')%><%=data.getReport("#{x}")%>"##
        )
    );
    let html = p.generate_report(parent, &[]).unwrap().html();
    assert!(html.contains("Выдано 19"));
    assert_eq!(html.matches("Принято 53").count(), 2);
}

#[test]
fn concurrent_new_report_and_catalog_row_keep_distinct_types() {
    let (mut b, _) = base();
    let q = b.add_catalog("Регионы").unwrap();
    let (mut me, mut other) = (b.clone(), b.clone());
    let id = me
        .add_jssp(-1, "Регионы", "<p>Список</p>", Some(q), false)
        .unwrap();
    assert_eq!(other.add_item(q, -1, "Пермь").unwrap(), id);
    for (x, y) in [(&me, &other), (&other, &me)] {
        let plan = prepare(&b, x, y, &Choices::new()).unwrap();
        let new = plan.reassigned[&id];
        let p = ready(plan);
        let report = p.db.report_id("Регионы").unwrap();
        let item = p.db.items(q)[0].element();
        assert_ne!(item, report);
        assert!(report == new || item == new);
        assert_eq!(p.db.label(item), "Пермь");
        assert_eq!(p.db.report_base(report), Some(q));
        assert_eq!(p.db.jssp(report).unwrap(), "<p>Список</p>");
    }
}

#[test]
fn an_automatic_rename_does_not_conflict_with_actual_template_edits() {
    let (mut b, id) = base();
    let code = r#"<p>Сводка</p><%= data.getReport('Бюджет') %>"#;
    let caller = b.add_jssp(-1, "План", code, None, false).unwrap();
    let (mut me, mut other) = (b.clone(), b.clone());
    me.rename_report(id, "Смета").unwrap();
    other
        .set_jssp(caller, &code.replace("Сводка", "За квартал"), None)
        .unwrap();
    for (x, y) in [(&me, &other), (&other, &me)] {
        let p = ready(prepare(&b, x, y, &Choices::new()).unwrap());
        assert_eq!(
            p.db.jssp(caller).unwrap(),
            "<p>За квартал</p><%= data.getReport('Смета') %>"
        );
        assert!(
            p.generate_report(caller, &[])
                .unwrap()
                .html()
                .contains("План закупок")
        );
    }
}

#[test]
fn independent_renames_in_one_caller_are_both_preserved() {
    let (mut b, first) = base();
    let second = b
        .add_jssp(-1, "Работы", "<p>Задачи</p>", None, false)
        .unwrap();
    let caller = b
        .add_jssp(
            -1,
            "Итог",
            r#"<%=data.getReport("Работы")%><%=data.getReport('Бюджет')%>"#,
            None,
            false,
        )
        .unwrap();
    let (mut me, mut other) = (b.clone(), b.clone());
    me.rename_report(first, "Цены").unwrap();
    other.rename_report(second, "План").unwrap();
    let p = ready(prepare(&b, &me, &other, &Choices::new()).unwrap());
    assert_eq!(
        p.db.jssp(caller).unwrap(),
        r#"<%=data.getReport("План")%><%=data.getReport('Цены')%>"#
    );
    assert_eq!(
        p.generate_report(caller, &[]).unwrap().html(),
        b.generate_report(caller, &[]).unwrap().html()
    );
}

#[test]
fn two_authors_changing_code_get_a_named_conflict_with_a_unicode_excerpt() {
    let (mut b, _) = base();
    let text = format!("<p>{}</p>\n<p>Кондитерская</p>", "Годовой отчёт".repeat(55));
    let caller = b.add_jssp(-1, "Итоги года", &text, None, false).unwrap();
    let (mut me, mut other) = (b.clone(), b.clone());
    me.set_jssp(caller, &text.replace("Кондитерская", "Шоколад"), None)
        .unwrap();
    other
        .set_jssp(caller, &text.replace("Кондитерская", "Конфеты"), None)
        .unwrap();
    let Outcome::Review(items) = prepare(&b, &me, &other, &Choices::new()).unwrap().outcome else {
        panic!()
    };
    assert_eq!(items.len(), 1);
    let issue = &items[0];
    assert!(issue.title.contains("Итоги года"), "{}", issue.title);
    for (label, word) in [
        (&issue.original, "Кондитерская"),
        (&issue.local, "Шоколад"),
        (&issue.remote, "Конфеты"),
    ] {
        assert!(
            label.contains(word) && label.contains("Строка 2"),
            "{label}"
        );
    }
}

#[test]
fn an_unreadable_or_calculated_caller_still_needs_review() {
    let (mut b, id) = base();
    let caller = b
        .add_jssp(-1, "План", r#"<%=data.getReport("Бюджет")%>"#, None, false)
        .unwrap();
    let (mut me, mut other) = (b.clone(), b.clone());
    me.rename_report(id, "Смета").unwrap();
    let path = other
        .db
        .files()
        .find(|(k, _)| k.starts_with(&format!("elements/{caller}/")) && k.ends_with("report.jssp"))
        .unwrap()
        .0
        .to_owned();
    for code in [
        Some(r#"<%var ref="Бюджет";%><%=data.getReport(ref)%>"#),
        Some("<%@%>"),
        None,
    ] {
        if let Some(text) = code {
            other.db.put_file(&path, text.as_bytes().to_vec()).unwrap();
        } else {
            other.db.remove_file(&path).unwrap();
        }
        let Outcome::Review(items) = prepare(&b, &me, &other, &Choices::new()).unwrap().outcome
        else {
            panic!()
        };
        assert_eq!(items.len(), 1);
    }
}
