use std::path::Path;
use tamus::{
    End, Notation, Point, Project,
    Side::*,
    report::{Block, Column, Document, Section, Template},
};

fn rows(doc: &Document) -> Vec<Vec<String>> {
    doc.blocks
        .iter()
        .flat_map(|b| match b {
            Block::Table(t) => t.rows.clone(),
            _ => vec![],
        })
        .collect()
}
#[test]
fn template_exchange_selector_and_sorting() {
    let mut p = Project::empty();
    let q = p.add_catalog("Этапы").unwrap();
    let rate = p.add_column(q, "Тариф, р.", "Double", -1).unwrap();
    for (name, value) in [("Один", "20"), ("Два", "3")] {
        let id = p.add_item(q, -1, name).unwrap();
        p.db.set_cell(id, rate, value).unwrap();
    }
    let mut t = p.standard_report(q).unwrap();
    let Section::Table { columns, .. } = &mut t.sections[1] else {
        unreachable!()
    };
    columns[0] = Column::new("№", "[Этапы.НПП]");
    columns[2].title.set("ColumnOrderNumber", 1);
    let id = p.add_report(-1, "План & цены", &t).unwrap();
    let sub = p.add_report(id, "Раздел", &t).unwrap();
    assert!(p.delete_report(id).is_err());
    let mut p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(p.db.reports().len(), 2);
    assert_eq!(p.db.reports()[1].depth, 1);
    assert_eq!(p.db.report_id("План & цены").unwrap(), id);
    assert_eq!(p.db.report_template(id).unwrap(), t);
    let doc = p.generate_report(id, &[]).unwrap();
    assert_eq!(rows(&doc), [["1", "Два", "3"], ["2", "Один", "20"]]);
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("Отчёты.ramus");
    p.write_directory(&dir).unwrap();
    let copy = Project::open(&dir).unwrap();
    assert_eq!(
        copy.db.report_xml(id).unwrap(),
        p.db.report_xml(id).unwrap()
    );
    assert_eq!(rows(&copy.generate_report(id, &[]).unwrap()), rows(&doc));
    assert!(doc.export("xlsx").unwrap().starts_with(b"PK"));
    assert!(doc.export("pdf").unwrap().starts_with(b"%PDF-"));
    assert!(doc.html().contains("План &amp; цены"));
    p.delete_report(sub).unwrap();
    p.delete_report(id).unwrap();
    assert!(p.db.reports().is_empty());
    assert!(!p.db.files().any(|(s, _)| s.ends_with("/report.1.xml")));
}

#[test]
fn report_queries_follow_real_process_connections_and_owners() {
    let mut p = Project::new("Работы", Notation::Idef0);
    let root = p.models[0].root;
    let q = p.models[0].qualifier;
    let before = p
        .add_block(root, Point::new(155., 120.), "Составить", 3)
        .unwrap();
    let after = p
        .add_block(root, Point::new(410., 220.), "Подписать", 3)
        .unwrap();
    let a = p
        .connect(
            root,
            End::Block(before, Right, 0.5),
            End::Block(after, Left, 0.5),
            "План",
        )
        .unwrap();
    let docs = p.add_catalog("Документы").unwrap();
    let plan = p.add_item(docs, -1, "Акт").unwrap();
    let people = p.add_catalog("Сотрудники").unwrap();
    let owner = p.add_item(people, -1, "Иван").unwrap();
    let stream = p.page(root).unwrap().arrow(a).unwrap().stream;
    p.set_stream_items(stream, &[(plan, String::new())], true)
        .unwrap();
    p.page_mut(root).unwrap().blocks[0].owner = owner;
    let mut t = Template::new(q, "Работы");
    let mut label = Section::label("[Работы.Название]");
    label.props_mut().set("ConnectWithNextTable", true);
    t.sections.push(label);
    t.sections.push(Section::table(
        "[Работы.Входы.Классификаторы]",
        vec![
            Column::new("Код", "[Работы.КодIDEF0]"),
            Column::new("Документ", "[Работы.Входы.Классификаторы.Название]"),
            Column::new(
                "Автор",
                "[Работы.Входы.Классификаторы.Выходы.Собственники.Название]",
            ),
        ],
    ));
    let id = p.add_report(-1, "Входы", &t).unwrap();
    let doc = p.generate_report(id, &[]).unwrap();
    assert!(p.generate_report(id, &[before]).unwrap().blocks.is_empty());
    assert!(doc.html().contains("Подписать") && !doc.html().contains("Составить"));
    assert_eq!(rows(&doc), [["A2", "Акт", "Иван"]]);
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(rows(&doc), rows(&p.generate_report(id, &[after]).unwrap()));
}
#[test]
fn xml_style_and_untrusted_values_are_inert() {
    let mut p = Project::empty();
    let q = p.add_catalog("Отделы").unwrap();
    p.add_item(q, -1, "<script>alert(1)</script>").unwrap();
    let mut t = Template::new(q, "");
    let mut line = Section::label(r"\[отдел\] [Отделы.Название]");
    line.props_mut().set(
        "Style",
        "text-align:right;background-image:url(https://example.invalid);color:#0065dd;",
    );
    t.sections.push(line);
    let doc = p.generate("Проверка", &t, &[]).unwrap();
    assert!(doc.html().contains("[отдел] &lt;script&gt;"));
    assert!(!doc.html().contains("<script>"));
    assert!(!doc.html().contains("example.invalid"));
    assert!(doc.html().contains("color:#0065dd;"));
    for xml in [
        "<report/>",
        "<Report><Table/></Report>",
        "<Report><Script/></Report>",
        "<!DOCTYPE Report [<!ENTITY ent 'x'>]><Report>&ent;</Report>",
    ] {
        assert!(Template::parse(xml.as_bytes()).is_err(), "{xml}");
    }
    t.sections.push(Section::label("[Несуществующая.Название]"));
    assert!(p.generate("Ошибка", &t, &[]).is_err());
}

#[test]
fn multi_page_headers_repeat_on_split_rows() {
    let mut p = Project::empty();
    let q = p.add_catalog("Позиции").unwrap();
    p.add_item(
        q,
        -1,
        &format!("{}Завершение", "Протяжённое название ".repeat(600)),
    )
    .unwrap();
    let doc = p
        .generate("Список", &p.standard_report(q).unwrap(), &[])
        .unwrap();
    let pages = doc.pages().unwrap();
    assert!(pages.len() >= 3);
    for page in &pages {
        assert!(page.contains(">Название</text>"));
    }
    assert!(pages.last().unwrap().contains("Завершение"));
}

#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn legacy_standard_reports() {
    for input in ["ru/Model example.rsf", "en/Enterprise activity.rsf"] {
        let p = Project::open(&Path::new("../ramus/dest/doc").join(input)).unwrap();
        let data = p.db.reports();
        assert!(data.len() >= 2);
        for report in data {
            if report.kind == "JSSP" {
                assert_eq!(report.name, "Паспорт процессов (JSSP)");
                assert!(p.db.report_xml(report.id).is_err());
                let d = p.generate_report(report.id, &[]).unwrap();
                let content = rows(&d);
                // Reference values from Ramus ReportQueryImpl on this exact file.
                assert_eq!(content.len(), 67);
                assert_eq!(content.iter().map(Vec::len).sum::<usize>(), 201);
                assert_eq!(
                    content[0],
                    [
                        "1",
                        "Данные о условиях кредитования",
                        "Поставщики отсутствуют"
                    ]
                );
                assert_eq!(
                    content[66],
                    ["2", "Сопроводительные документы", "Потребители отсутствуют"]
                );
                let headers = d
                    .blocks
                    .iter()
                    .filter_map(|block| match block {
                        Block::Table(t) => Some(t.headers.len()),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert_eq!(headers, vec![3; 34]);
                assert!(d.pages().unwrap().len() > 1);
                continue;
            }
            assert_eq!(report.kind, "XML");
            let t = p.db.report_template(report.id).unwrap();
            let xml = t.xml().unwrap();
            assert_eq!(Template::parse(&xml).unwrap(), t);
            let d = p.generate_report(report.id, &[]).unwrap();
            assert!(!d.blocks.is_empty());
            if report.name == "Паспорт процессов" {
                let r = rows(&d);
                assert_eq!(r.len(), 120);
                assert_eq!(r.iter().map(Vec::len).sum::<usize>(), 274);
                assert_eq!(r[0], ["Стратегический комитет"]);
                assert_eq!(r[4], ["1", "Данные о условиях кредитования", ""]);
                assert!(d.pages().unwrap().len() > 1);
            }
        }
    }
}
#[test]
fn report_on_new_model_does_not_invent_legacy_attributes() {
    let mut p = Project::demo();
    let t = p.standard_report(p.models[0].qualifier).unwrap();
    let id = p.add_report(-1, "Паспорт", &t).unwrap();
    assert!(p.db.rows("longs").iter().all(|r| r.attr() >= 0));
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("Отчёт модели.ramus");
    p.write_directory(&dir).unwrap();
    let copy = Project::open(&dir).unwrap();
    assert_eq!(copy.db.report_template(id).unwrap(), t);
    assert_eq!(rows(&copy.generate_report(id, &[]).unwrap()).len(), 4);
}

#[test]
fn stream_names_match_java_and_keep_status_per_link() {
    let mut p = Project::demo();
    let root = p.models[0].root;
    let q = p.models[0].qualifier;
    let t = p.standard_report(q).unwrap();
    let docs = p.add_catalog("Документы").unwrap();
    let tag = p.add_item(docs, -1, "Ярлык").unwrap();
    let act = p.add_item(docs, -1, "Акт").unwrap();
    let d = p.page(root).unwrap();
    let input = d.arrows.iter().find(|e| e.name == "Заказ").unwrap().stream;
    let out = d
        .arrows
        .iter()
        .find(|e| e.name == "Готовый заказ")
        .unwrap()
        .stream;
    let inner = p
        .page(d.blocks[0].id)
        .unwrap()
        .arrows
        .iter()
        .find(|e| e.name == "Заявка")
        .unwrap()
        .stream;
    let raw = rows(&p.generate("Пример", &t, &[]).unwrap());
    assert_eq!(raw[0], ["1", "A0", "Выполнить заказ", "", ""]);
    p.set_stream_items(
        input,
        &[(tag, String::new()), (act, "2|выдан".into())],
        false,
    )
    .unwrap();
    for stream in [out, inner] {
        p.set_stream_items(stream, &[(act, "архив".into())], false)
            .unwrap();
    }
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let data = rows(&p.generate("Пример", &t, &[]).unwrap());
    assert_eq!(
        data,
        [
            [
                "1",
                "A0",
                "Выполнить заказ",
                "Акт (выдан); Ярлык",
                "Акт (архив)"
            ],
            [
                "1.1",
                "A1",
                "Принять заказ",
                "Акт (выдан); Ярлык",
                "Акт (архив)"
            ],
            ["1.2", "A2", "Собрать заказ", "Акт (архив)", ""],
            ["1.3", "A3", "Выдать заказ", "", "Акт (архив)"]
        ]
    );
    let mut links = Template::new(q, "[ALL MODELS]");
    links.props.set("SameBaseQualifier", true);
    links.sections.push(Section::table(
        "Выполнить заказ.Входы.Документы",
        vec![
            Column::new("Этап", "[Выполнить заказ.КодIDEF0]"),
            Column::new("Документ", "[Выполнить заказ.Входы.Документы.Название]"),
        ],
    ));
    let data = rows(&p.generate("Связи", &links, &[]).unwrap());
    assert!(data.contains(&vec!["A0".into(), "Акт (выдан)".into()]));
    assert!(data.contains(&vec!["A2".into(), "Акт (архив)".into()]));
    assert_eq!(p.db.label(act), "Акт");
}
