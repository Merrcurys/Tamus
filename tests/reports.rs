use std::path::Path;
use tamus::{
    End, Notation, Point, Project,
    Side::*,
    report::{Block, Column, Document, Section, Template},
};

fn word_body(doc: &Document) -> String {
    use std::io::{Cursor, Read};
    let mut archive = zip::ZipArchive::new(Cursor::new(doc.docx().unwrap())).unwrap();
    let mut body = String::new();
    archive
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut body)
        .unwrap();
    roxmltree::Document::parse(&body).unwrap();
    body
}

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
fn legacy_standard_reports() {
    for input in ["ru/Model example.rsf", "en/Enterprise activity.rsf"] {
        let p = Project::open(&Path::new("tests/data/models").join(input)).unwrap();
        let data = p.db.reports();
        assert!(data.len() >= 2);
        for report in data {
            let form = p.generate_report(report.id, &[]).unwrap();
            let word = word_body(&form);
            assert!(word.contains("<w:sectPr>"));
            assert!(word.contains("<w:t xml:space="));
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

#[test]
fn report_font_metrics_alignment_and_colors_survive_storage_and_print() {
    let mut p = Project::empty();
    let q = p.add_catalog("Этапы").unwrap();
    for title in ["Проверить срок", "Проверить документы", "Выдать заказ"]
    {
        p.add_item(q, -1, title).unwrap();
    }
    let mut t = p.standard_report(q).unwrap();
    let title = t.sections[0].props_mut();
    title.set("Font", "Times New Roman");
    title.set("FontSize", 19);
    title.set("Text", "План работ");
    title.set("Style","text-align: center; color:#274B7D; background-color:#def; font-style:italic; text-decoration:underline;");
    let Section::Table { props, columns } = &mut t.sections[1] else {
        unreachable!()
    };
    props.set("Border", 2);
    columns[0].title.set("Font", "Times New Roman");
    columns[0].title.set("FontType", 1);
    columns[0]
        .title
        .set("Style", "color:#ffffff;background-color:#275991;");
    columns[0].body.set("Font", "Courier New");
    columns[0].body.set("Text", "[Этапы.НПП]");
    columns[0].body.set("TextAlign", "center");
    columns[1]
        .title
        .set("Style", "color:#fff;background-color:#275991;");
    columns[1].body.set("Style", "color:#243; font-size:16px;");
    let id = p.add_report(-1, "План", &t).unwrap();
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let doc = p.generate_report(id, &[]).unwrap();
    assert_eq!(p.db.report_template(id).unwrap(), t);
    let html = doc.html();
    let svg = &doc.pages().unwrap()[0];
    for check in [
        "Liberation Serif",
        "Liberation Mono",
        "#274b7d",
        "#ddeeff",
        "#275991",
        "#224433",
    ] {
        assert!(html.contains(check), "{check}");
        assert!(svg.contains(check), "{check}");
    }
    assert!(html.contains("font-size:12pt"));
    assert!(svg.contains("text-anchor=\"middle\""));
    assert!(svg.contains("text-decoration=\"underline\""));
    assert!(svg.contains("stroke-width=\"1.5\""));
    assert!(doc.pdf().unwrap().starts_with(b"%PDF-"));
    let word = word_body(&doc);
    for token in [
        r#"w:ascii="Times New Roman""#,
        r#"w:ascii="Courier New""#,
        r#"w:fill="DDEEFF""#,
        r#"w:fill="275991""#,
        r#"w:val="274B7D""#,
        r#"w:val="224433""#,
        r#"<w:sz w:val="38"/>"#,
        r#"<w:jc w:val="center"/>"#,
        r#"<w:u w:val="single"/>"#,
        r#"w:sz="12""#,
    ] {
        assert!(word.contains(token), "{token}");
    }
    let bad = t.sections[0].props_mut();
    let original = bad.clone();
    assert_eq!(bad.size(), 19.);
    assert_eq!(bad, &original);
    bad.set("FontSize", 21);
    assert_eq!(bad.size(), 21.);
    bad.set("Font", "Arial\"><img src=bad>");
    bad.set("Style","font-family:url(bad);text-decoration:bad; color:#eee;background-color:bad; font-size:NaN; font-weight:normal; text-align:center;");
    let safe = p.generate("Безопасный", &t, &[]).unwrap();
    assert!(!safe.html().contains("bad"));
    assert!(!safe.pages().unwrap()[0].contains("bad"));
    assert!(safe.html().contains("color:#eeeeee;"));
}

#[test]
fn template_tags_are_distinct_from_values_and_numbering_survives_sorting() {
    let mut p = Project::empty();
    let q = p.add_catalog("Этапы").unwrap();
    for title in ["Январь", "Второй", "<b>Обычные данные</b>"] {
        p.add_item(q, -1, title).unwrap();
    }
    let mut t = p.standard_report(q).unwrap();
    let title = t.sections[0].props_mut();
    title.set("FontType", 0);
    title.set("FontSize", 17);
    title.set(
        "Text",
        r"План <b>проверки <i>отчёта</i></b><br>Дата <u>сдачи</u> и \<b\>пример\</b\>",
    );
    let Section::Table { columns, .. } = &mut t.sections[1] else {
        unreachable!()
    };
    columns[0].title.set("Text", "<i>Номер</i>");
    columns[0]
        .body
        .set("Text", "№ <b>[Этапы.НПП]</b> · <i>[Этапы.НПП]</i>");
    columns[1].title.set("Text", "<u>Описание</u>");
    columns[1].title.set("ColumnOrderNumber", 1);
    columns[1]
        .body
        .set("Text", "<em>[Этапы.Название]</em> — <s>черновик</s>");
    let id = p.add_report(-1, "План", &t).unwrap();
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let doc = p.generate_report(id, &[]).unwrap();
    assert_eq!(p.db.report_template(id).unwrap(), t);
    let Block::Line(line) = &doc.blocks[0] else {
        panic!()
    };
    assert_eq!(
        line.text,
        "План проверки отчёта\nДата сдачи и <b>пример</b>"
    );
    assert_eq!(
        rows(&doc)[0],
        ["№ 1 · 1", "<b>Обычные данные</b> — черновик"]
    );
    assert_eq!(rows(&doc)[2], ["№ 3 · 3", "Январь — черновик"]);
    let html = doc.html();
    for tag in [
        "<b>проверки </b><b><i>отчёта</i></b>",
        "<u>сдачи</u>",
        "&lt;b&gt;пример&lt;/b&gt;",
        "<i>&lt;b&gt;Обычные данные&lt;/b&gt;</i>",
        "№ <b>2</b> · <i>2</i>",
        "<s>черновик</s>",
    ] {
        assert!(html.contains(tag), "{tag} · {html}");
    }
    let pdf = doc.pdf().unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    let svg = &doc.pages().unwrap()[0];
    assert!(svg.contains("text-decoration=\"underline\""));
    assert!(svg.contains("text-decoration=\"line-through\""));
    assert!(svg.contains("font-weight=\"bold\" font-style=\"italic\""));
    assert!(!svg.contains("&lt;u&gt;"));
    let csv = String::from_utf8(doc.export("csv").unwrap()).unwrap();
    assert!(csv.contains("План проверки отчёта"));
    assert!(!csv.contains("<em>"));
    assert!(csv.contains("<b>Обычные данные</b>"));
    let word = word_body(&doc);
    assert!(word.contains("&lt;b&gt;Обычные данные&lt;/b&gt;"));
    assert!(word.contains("<w:b/><w:i/>"));
    assert!(word.contains("<w:br/>"));
    assert_eq!(word.matches("<w:strike/>").count(), 3);
    assert!(word.contains(r#"<w:u w:val="single"/>"#));
}

#[test]
fn report_detail_uses_the_table_rows_and_their_own_fields_without_exposing_system_sources() {
    let mut p = Project::demo();
    let q = p.add_catalog("Заявки").unwrap();
    let x = p.add_item(q, -1, "Монтаж").unwrap();
    let y = p.add_item(q, -1, "Приёмка").unwrap();
    let n = p.add_column(q, "Число", "Long", -1).unwrap();
    let cost = p.add_column(q, "Цена", "Double", -1).unwrap();
    let table = p.add_table(q, "Состав", &[n, cost]).unwrap();
    p.db.set_cell(x, n, "999").unwrap();
    for (owner, amount, price) in [(x, "5", "12.5"), (x, "7", "16"), (y, "1", "750")] {
        let item = p.add_table_row(owner, table).unwrap();
        p.db.set_cell(item, n, amount).unwrap();
        p.db.set_cell(item, cost, price).unwrap();
    }
    let mut t = Template::new(q, "[ALL MODELS]");
    t.sections.push(Section::table(
        "Заявки.Состав",
        vec![
            Column::new("Этап", "[Заявки.Название]"),
            Column::new("Источник", "[Заявки.Состав.НазваниеКлассификатора]"),
            Column::new("Число", "[Заявки.Состав.Число]"),
            Column::new("Цена", "[Заявки.Состав.Цена]"),
        ],
    ));
    let id = p.add_report(-1, "План", &t).unwrap();
    let expected = [
        ["Монтаж", "Состав", "5", "12.5"],
        ["Монтаж", "Состав", "7", "16"],
        ["Приёмка", "Состав", "1", "750"],
    ];
    let bytes = p.rsf().unwrap();
    let copy = Project::from_rsf(&bytes).unwrap();
    for project in [&p, &copy] {
        let result = project.generate_report(id, &[]).unwrap();
        assert_eq!(rows(&result), expected);
        assert!(word_body(&result).contains("12.5"));
        assert!(!result.html().contains("999"));
        assert_eq!(
            rows(&project.generate_report(id, &[y]).unwrap()),
            expected[2..]
        );
    }
    assert_eq!(p.rsf().unwrap(), bytes);
    let Section::Table { props, .. } = &mut t.sections[0] else {
        panic!()
    };
    props.set("Quary", format!("TableQualifier_{table}"));
    p.set_report(id, "План", &t).unwrap();
    assert!(p.generate_report(id, &[]).is_err());
}

#[test]
fn report_names_a_catalog_attached_to_a_stream_without_expanding_its_records() {
    use tamus::catalog::{StreamMember, StreamSource};
    let mut p = Project::new("Работы", Notation::Idef0);
    let root = p.models[0].root;
    let q = p.models[0].qualifier;
    let before = p
        .add_block(root, Point::new(155., 120.), "Изготовить", 3)
        .unwrap();
    let after = p
        .add_block(root, Point::new(410., 220.), "Сдать", 3)
        .unwrap();
    let a = p
        .connect(
            root,
            End::Block(before, Right, 0.5),
            End::Block(after, Left, 0.5),
            "Поставка",
        )
        .unwrap();
    let catalog = p.add_catalog("Материалы").unwrap();
    p.add_item(catalog, -1, "Сталь").unwrap();
    p.add_item(catalog, -1, "Медь").unwrap();
    let stream = p.page(root).unwrap().arrow(a).unwrap().stream;
    p.apply_stream_members(
        stream,
        a,
        &[StreamMember {
            source: StreamSource::Catalog(catalog),
            status: "На складе".into(),
        }],
        true,
    )
    .unwrap();
    let mut form = Template::new(q, "Работы");
    form.sections.push(Section::table(
        "[Работы.Входы.Классификаторы]",
        vec![
            Column::new("Вход", "[Работы.Входы.Название]"),
            Column::new("Состав", "[Работы.Входы.Классификаторы.Название]"),
        ],
    ));
    let id = p.add_report(-1, "Состав поставки", &form).unwrap();
    for title in ["Материалы", "Сырьё"] {
        p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        let doc = p.generate_report(id, &[]).unwrap();
        let cell = format!("{title} (На складе)");
        assert_eq!(rows(&doc), [[cell.as_str(), cell.as_str()]]);
        assert!(!doc.html().contains("Сталь"));
        assert!(!doc.html().contains("Медь"));
        if title == "Материалы" {
            p.rename_catalog(catalog, "Сырьё").unwrap();
        }
    }
}

#[test]
fn enterprise_activity_reports_six_material_resources_links_in_their_own_rows() {
    let path = Path::new("tests/data/models/en/Enterprise activity.rsf");
    let p = Project::open(path).unwrap();
    let report = p.generate_report(767, &[]).unwrap();
    let items = rows(&report);
    let linked: Vec<_> = items
        .iter()
        .filter(|row| row.get(1).is_some_and(|item| item == "Material resources"))
        .map(|row| row[2].as_str())
        .collect();
    assert_eq!(linked.len(), 6);
    // XMLReportEngine on the teaching example with Java's Catalogs alias.
    // 810 and 777 are in the same stream bucket. Sector 271 is missing.
    let positions = items
        .iter()
        .enumerate()
        .filter_map(|(i, row)| {
            (row.get(1)?.as_str() == "Material resources").then_some((i, row[0].as_str()))
        })
        .collect::<Vec<_>>();
    assert_eq!(items.len(), 151);
    assert_eq!(
        positions,
        [
            (118, "1"),
            (123, "1"),
            (124, "2"),
            (141, "1"),
            (142, "1"),
            (143, "2")
        ]
    );
    for responsible in [
        "Department of purchases",
        "Industrial staff",
        "Department of purchases; Industrial staff",
    ] {
        assert_eq!(linked.iter().filter(|s| **s == responsible).count(), 2);
    }
    assert_eq!(p.db.stream_catalog(12), Some(17));
}
