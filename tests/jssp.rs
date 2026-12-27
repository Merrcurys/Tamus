use tamus::{
    Id, Project,
    report::{Block, Document},
};

fn source() -> (Project, Id, Id, Id) {
    let mut p = Project::demo();
    let q = p.add_catalog("Продажи").unwrap();
    let quantity = p.add_column(q, "Штук", "Long", -1).unwrap();
    let a = p.add_item(q, -1, "Сплав <A> & B").unwrap();
    let b = p.add_item(q, -1, "Поставка").unwrap();
    p.db.set_cell(a, quantity, "3").unwrap();
    p.db.set_cell(b, quantity, "8").unwrap();
    (p, q, a, b)
}
const REPORT: &str = r#"<html><head><title>Страница</title></head>
<body><h1>Поставки</h1>
<table><thead><tr><th>Название</th><th>Штук</th></tr></thead><tbody>
<% var rows=data.getRows("Продажи"); var row; var total=0;
   while ((row=rows.next())!=null) {
     var quantity = row.getAttribute("Штук");
     total+=quantity;
%>
<tr><td><%= row.getName() %></td><td><%= quantity %></td></tr>
<% } %></tbody></table>
<p>Итого <%= total %></p></body></html>"#;

fn assert_full(doc: &Document) {
    let [Block::Line(title), Block::Table(t), Block::Line(total)] = doc.blocks.as_slice() else {
        panic!("Неизвестный вид отчета {:?}", doc.blocks)
    };
    assert_eq!(title.text, "Поставки");
    assert_eq!(title.props.style(), 1);
    assert_eq!(t.headers, ["Название", "Штук"]);
    assert_eq!(t.rows.len(), 2);
    assert_eq!(t.rows[0], ["Сплав <A> & B", "3"]);
    assert_eq!(t.rows[1], ["Поставка", "8"]);
    assert_eq!(total.text, "Итого 11");
    let html = doc.html();
    assert!(html.contains("Сплав &lt;A&gt; &amp; B"));
    assert!(!html.contains("<A>"));
}
#[test]
fn jssp_live_data_filtered_output_and_ramus_round_trip() {
    let (mut p, q, a, b) = source();
    assert_full(&p.preview_jssp("Тест", REPORT, Some(q), &[]).unwrap());
    let id = p.add_jssp(-1, "Поставки", REPORT, Some(q), false).unwrap();
    assert_eq!(p.db.report_type(id), "JSSP");
    assert_eq!(p.db.jssp(id).unwrap(), REPORT);
    let mut copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(copy.db.report_type(id), "JSSP");
    let doc = copy.generate_report(id, &[]).unwrap();
    assert_full(&doc);
    assert!(doc.export("xlsx").unwrap().starts_with(b"PK"));
    assert!(doc.export("pdf").unwrap().starts_with(b"%PDF-"));
    let html = copy.generate_report(id, &[b]).unwrap().html();
    assert!(html.contains("Итого 8"));
    assert!(!html.contains("Сплав"));
    let name = copy.db.qualifier(q).unwrap().id("ATTRIBUTE_FOR_NAME");
    copy.db.set_cell(a, name, "Новое имя").unwrap();
    assert!(
        copy.generate_report(id, &[])
            .unwrap()
            .html()
            .contains("Новое имя")
    );
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Документы.ramus");
    p.write_directory(&path).unwrap();
    let copy = Project::open(&path).unwrap();
    let id = copy.db.report_id("Поставки").unwrap();
    assert_eq!(copy.db.jssp(id).unwrap(), REPORT);
    assert_full(&copy.generate_report(id, &[]).unwrap());
}
#[test]
fn iterator_index_qualifier_and_docbook() {
    let (mut p, q, _, _) = source();
    let source = r#"<article><title>Обзор</title><para><% var a=data.getBaseRows(); var i=a.iterator();
    while(i.hasNext()) { var row=i.next(); document.write(row.getAttribute("Штук")); } %></para>
    <informaltable><tgroup cols="2"><thead><row><entry>A</entry><entry>B</entry></row></thead>
    <tbody><row><entry><%=a[0].name%></entry><entry><%=a.getRow(1).getName()%></entry></row></tbody>
    </tgroup></informaltable><para><%= data.getRowsByQuery("Продажи").size() %> / <%=data.getQualifier("Продажи").getName()%></para></article>"#;
    let id = p.add_jssp(-1, "Книга", source, Some(q), true).unwrap();
    assert_eq!(p.db.report_type(id), "DOC_BOOK");
    let doc = p.generate_report(id, &[]).unwrap();
    let [
        Block::Line(title),
        Block::Line(n),
        Block::Table(t),
        Block::Line(last),
    ] = doc.blocks.as_slice()
    else {
        panic!("{:?}", doc.blocks)
    };
    assert_eq!(
        (&title.text[..], &n.text[..], &last.text[..]),
        ("Обзор", "38", "2 / Продажи")
    );
    assert_eq!(t.rows[0], ["Сплав <A> & B", "Поставка"]);
}
#[test]
fn no_active_content_and_no_external_calls_or_writes() {
    let (mut p, q, _, _) = source();
    let source = r#"<h1>Страница</h1><p onclick="alert(1)">Текст</p>
        <script>unwanted()</script><a href="https://invalid.example/">Ссылка</a>
        <img src="file:///not-an-image"><style>#hidden{display:none}</style>"#;
    let id = p.add_jssp(-1, "Тест", source, None, false).unwrap();
    let html = p.generate_report(id, &[]).unwrap().html();
    assert!(html.contains("Текст") && html.contains("Ссылка"));
    for s in [
        "unwanted",
        "onclick",
        "alert(",
        "invalid.example",
        "file:///",
        "#hidden",
    ] {
        assert!(!html.contains(s));
    }
    let before = p.rsf().unwrap();
    for invalid in [
        "<%=data.getEngine()%>",
        "<%doc.write('незакрыто')",
        "<% while(true){} %>",
        "<%data.getRows('Продажи').addRow(1);%>",
        "<% var x='...';out.println(x.constructor());%>",
    ] {
        assert!(
            p.preview_jssp("Bad", invalid, Some(q), &[]).is_err(),
            "{invalid}"
        );
    }
    assert!(p.set_jssp(id, "<%data.getTemplate()%>", Some(q)).is_err());
    assert_eq!(p.rsf().unwrap(), before);
}

#[test]
fn project_website_renders_jssp_without_embedding_the_source_or_markup_in_values() {
    let (mut p, q, _, _) = source();
    let id = p
        .add_jssp(-1, "Страница поставок", REPORT, Some(q), false)
        .unwrap();
    let page = p.web(Default::default()).unwrap();
    let (_, body) = page
        .split_once(&format!("article id=\"report-{id}\""))
        .unwrap();
    let snippet = body.split_once("</article>").unwrap().0;
    assert!(snippet.contains("Сплав &lt;A&gt; &amp; B"));
    assert!(snippet.contains("Итого 11"));
    assert!(!snippet.contains("data.getRows") && !snippet.contains("<%"));
}

fn lines(d: &Document) -> Vec<&str> {
    d.blocks
        .iter()
        .filter_map(|b| match b {
            Block::Line(l) => Some(l.text.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn three_column_path_keeps_branch_positions_through_cursor_sort_and_reuse() {
    let mut p = Project::demo();
    let groups = p.add_catalog("Отделы").unwrap();
    let docs = p.add_catalog("Документы").unwrap();
    let persons = p.add_catalog("Люди").unwrap();
    let projection = p.add_column(groups, "Выпуск", "ElementList", docs).unwrap();
    let owners = p
        .add_column(docs, "Владелец", "ElementList", persons)
        .unwrap();
    let rank = p.add_column(docs, "Приоритет", "Long", -1).unwrap();
    let _empty = p.add_item(groups, -1, "Пропуск").unwrap();
    let g1 = p.add_item(groups, -1, "Б").unwrap();
    let g2 = p.add_item(groups, -1, "А").unwrap();
    let d1 = p.add_item(docs, -1, "План").unwrap();
    let d2 = p.add_item(docs, -1, "Заявка").unwrap();
    let owner = p.add_item(persons, -1, "Ирина").unwrap();
    p.db.set_cell(d1, rank, "10").unwrap();
    p.db.set_cell(d2, rank, "2").unwrap();
    for (attr, a, b) in [
        (projection, g1, d1),
        (projection, g1, d2),
        (projection, g2, d1),
        (owners, d1, owner),
        (owners, d2, owner),
    ] {
        p.db.link(attr, a, b, Some("R")).unwrap();
    }
    let template = r#"<%
        var rows=data.getRowsByQuery("Отделы.Выпуск.Владелец");
        var docs=rows.getParent();
        var groups=docs.getParent();
        rows.next();
        var t=rows.toTable();
        t.removeDublicates();
        t.sort(1,"Приоритет");
        %><p><%=t.getColumnCount()%>/<%=t.getRowCount()%> · <%=rows.getUniqueRows().size()%></p>
        <p><%=rows.getCurrent()%> / <%=docs.getCurrent()%> / <%=groups.getCurrent()%></p>
        <% rows.first();while(rows.next()!=null) { %>
        <p><%=groups.getCurrent()%>.<%=docs.getCurrent()%>.<%=rows.getCurrent()%></p>
        <% } for(var i=0;i<t.getRowCount();i++){%>
        <p><%=t.getCellAt(i,0)%>-<%=t.getCell(i,1)%>-<%=t.getCell(i,2).getName()%></p>
        <% } %><p><%=docs.getUniqueRows().sort()%></p>
        <p><%=docs.indexOf(docs.get(0))%> / <%=groups.get(1).getRowsByQuery("Выпуск.Владелец").asTable().getColumnCount()%></p>"#;
    let original = p.rsf().unwrap();
    let report = p.preview_jssp("Пути", template, Some(groups), &[]).unwrap();
    assert_eq!(
        lines(&report),
        [
            "3/3 · 1",
            "Ирина / План / Б",
            "Б.План.Ирина",
            "Б.Заявка.Ирина",
            "А.План.Ирина",
            "Б-Заявка-Ирина",
            "Б-План-Ирина",
            "А-План-Ирина",
            "Заявка; План",
            "0 / 2"
        ]
    );
    assert_eq!(p.rsf().unwrap(), original);
    let filtered = p
        .preview_jssp(
            "Только А",
            r#"<%=data.getRowsByQuery("Отделы.Выпуск.Владелец").toTable().getRowCount()%>"#,
            Some(groups),
            &[g2],
        )
        .unwrap();
    assert_eq!(lines(&filtered), ["1"]);
}

#[test]
fn guide_style_functions_can_read_the_current_model_its_fields_and_its_children() {
    let (mut p, q, a, _) = source();
    p.add_item(q, a, "Первая").unwrap();
    p.add_item(q, a, "Вторая").unwrap();
    let active = p.models[0].name.clone();
    let source=r#"<%
        const field="Штук";
        var n=0;
        var model="MODEL";
        data.setModelName(model);
        var all=data.getRows("Продажи");
        all.setDefaultAttribute(field);
        all.next();
        var head=all.getCurrent();
        var cols=head.getAttributeNames();
        function name(item){return item.getName();}
        function emit(item){
            if(item.isLeaf() && cols.indexOf(field)>=0) {
                n++; tmp=name(item);
                %><p><%=n%>. <%=tmp%> <%=item.getLevel()%> (<%=item.getParent()%>)</p><%
            }
        }
        for(var i=0;i<head.getChildCount();i++){emit(head.getChildAt(i));}
        %><p><%=head.getLevel()%>/<%=n%>/<%=all.getCurrentAttribute()%>/<%=cols.get(cols.indexOf(field))%></p>"#.replace("MODEL",&active);
    let d = p
        .preview_jssp("Дочерние строки", &source, Some(q), &[])
        .unwrap();
    assert_eq!(
        lines(&d),
        [
            "1. Первая 2 (Сплав <A> & B)",
            "2. Вторая 2 (Сплав <A> & B)",
            "1/2/3/Штук"
        ]
    );
    assert_eq!(
        lines(&p.preview_jssp("Повтор", &source, Some(q), &[]).unwrap()),
        lines(&d)
    );
    for invalid in [
        r#"<% data.setModelName('Нет такой модели'); %>"#,
        r#"<% const q=1;function f(){q++;}f(); %>"#,
        r#"<% var t=data.getRows('Продажи').toTable(); t.sort(2); %>"#,
        r#"<%=data.getRows('Продажи').toTable().getCell(-1,0)%>"#,
        r#"<%=data.getRows('Продажи').toTable().getCell(0,1)%>"#,
        r#"<%=data.getRows('Продажи').toTable().getCell(0,0).getClass()%>"#,
        r#"<% var a=data.getRows('Продажи');for(var i=0;i<100;i++){a=a.getConnection('Входы');} %>"#,
    ] {
        assert!(
            p.preview_jssp("Ошибки", invalid, None, &[]).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn html_and_docbook_lists_keep_numbers_and_independent_nested_sequences() {
    let p = Project::demo();
    let source = r#"<ol start="4"><li>План<ul><li>Срок</li></ul></li><li>Отчёт</li>
       <li value="8"><p>Сводка</p></li><li>Архив</li></ol>
       <orderedlist startingnumber="7"><listitem><para>Приём</para></listitem><listitem>Выпуск</listitem></orderedlist>
       <table><tr><td><ol><li>А</li><li>Б</li></ol></td></tr></table>"#;
    let doc = p.preview_jssp("Списки", source, None, &[]).unwrap();
    assert_eq!(
        lines(&doc),
        [
            "4. План",
            "• Срок",
            "5. Отчёт",
            "8. Сводка",
            "9. Архив",
            "7. Приём",
            "8. Выпуск"
        ]
    );
    let Block::Table(t) = doc.blocks.last().unwrap() else {
        panic!()
    };
    assert_eq!(t.rows[0][0], "1. А\n2. Б");
    assert!(
        p.preview_jssp("Лимит", &"<ol>".repeat(33), None, &[])
            .is_err()
    );
}

#[test]
fn included_reports_use_their_own_base_and_preserve_typed_content() {
    let (mut p, q, a, _) = source();
    let t = p.standard_report(p.models[0].qualifier).unwrap();
    let xml = p.add_report(-1, "Структура", &t).unwrap();
    p.add_jssp(-1, "Товары", REPORT, Some(q), false).unwrap();
    let intro = r#"<article><title>Отгрузки</title><%out.println(data.getReport("Товары"));%>
      <style>bad CSS</style><script>external()</script></article>"#;
    p.add_jssp(-1, "Раздел", intro, None, true).unwrap();
    let body = r#"<h1>Сводка</h1><p>Выбрано <%=data.getBaseRows().size()%></p>
        <%=data.getReport("Раздел")%><%=data.getReport("Структура")%><p>Конец</p>"#;
    let id = p.add_jssp(-1, "Сводка", body, Some(q), false).unwrap();
    let doc = p.generate_report(id, &[a]).unwrap();
    assert_eq!(
        &lines(&doc)[..5],
        &["Сводка", "Выбрано 1", "Отгрузки", "Поставки", "Итого 11"]
    );
    assert_eq!(lines(&doc).last().unwrap(), &"Конец");
    assert_eq!(
        doc.blocks.len(),
        7 + p.generate_report(xml, &[]).unwrap().blocks.len()
    );
    let Block::Table(t) = &doc.blocks[4] else {
        panic!()
    };
    assert_eq!(t.rows[0][0], "Сплав <A> & B");
    let html = doc.html();
    assert!(html.contains("Сплав &lt;A&gt; &amp; B"));
    assert!(!html.contains("external()") && !html.contains("bad CSS"));
    assert!(doc.pdf().unwrap().starts_with(b"%PDF-"));
    let saved = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(saved.generate_report(id, &[a]).unwrap().html(), html);
    let repeat = r#"<%var r=data.getReport("Раздел");%><%=r%><%doc.print(r);%>"#;
    let result = p.preview_jssp("Дважды", repeat, None, &[]).unwrap();
    assert_eq!(
        lines(&result),
        [
            "Отгрузки",
            "Поставки",
            "Итого 11",
            "Отгрузки",
            "Поставки",
            "Итого 11"
        ]
    );
}

#[test]
fn report_inclusion_is_local_bounded_lazy_and_detects_cycles() {
    let mut p = Project::demo();
    let first = p
        .add_jssp(
            -1,
            "Первый",
            r#"<%=data.getReport("Второй")%>"#,
            None,
            false,
        )
        .unwrap();
    assert!(
        p.generate_report(first, &[])
            .unwrap_err()
            .root_cause()
            .to_string()
            .contains("Второй")
    );
    p.add_jssp(
        -1,
        "Второй",
        r#"<%=data.getReport("Первый")%>"#,
        None,
        false,
    )
    .unwrap();
    assert!(
        p.generate_report(first, &[])
            .unwrap_err()
            .to_string()
            .contains("Циклическая")
    );
    let lazy = r#"<%if(false){doc.print(data.getReport("Первый"));}%><p>Отдельно</p>"#;
    let doc = p.preview_jssp("Заголовок", lazy, None, &[]).unwrap();
    assert_eq!(lines(&doc), ["Отдельно"]);
    p.add_jssp(-1, "Текст", "<p>Запись</p>", None, false)
        .unwrap();
    let before = p.rsf().unwrap();
    for invalid in [
        r#"<%=data.getReport("https://invalid.example/")%>"#,
        r#"<table><tr><%=data.getReport("Текст")%></tr></table>"#,
        r#"<%var r=data.getReport("Текст");for(var i=0;i<5000;i++){doc.print(r);}%>"#,
    ] {
        assert!(p.preview_jssp("Проверка", invalid, None, &[]).is_err());
    }
    assert_eq!(before, p.rsf().unwrap());
}

#[test]
fn guide_sections_combine_in_project_order_without_resetting_process_codes() {
    let p = Project::open(std::path::Path::new(
        "tests/data/models/ru/Model example.rsf",
    ))
    .unwrap();
    let source = r#"<html><head><style>p{font-size:11pt;}</style></head><body>
      <h1>Единая проверка</h1>
      <%=data.getReport("Паспорт процессов (JSSP)")%>
      <h2>Обязанности</h2>
      <%doc.print(data.getReport("Функциональные обязаности персонала"));%>
      <p>Завершено</p></body></html>"#;
    let combined = p.preview_jssp("Общий паспорт", source, None, &[]).unwrap();
    let tables = combined
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Table(t) => Some(t),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(tables.len(), 47);
    assert_eq!(tables.iter().map(|t| t.rows.len()).sum::<usize>(), 91);
    assert_eq!(tables.iter().map(|t| t.headers.len()).sum::<usize>(), 128);
    let all = tables.iter().flat_map(|t| &t.rows).collect::<Vec<_>>();
    assert_eq!(all[67][0], "A111 Стратегическое планирование");
    assert_eq!(all[67][1], "Устав");
    assert_eq!(lines(&combined).last(), Some(&"Завершено"));
}

#[test]
fn boolean_accessors_keep_true_false_and_missing_distinct_in_a_reopened_project() {
    let mut p = Project::demo();
    let q = p.add_catalog("Продажи").unwrap();
    let a = p.add_column(q, "Доставка", "Boolean", -1).unwrap();
    for (name, value) in [("Первый", "Да"), ("Второй", "Нет"), ("Третий", "")]
    {
        let id = p.add_item(q, -1, name).unwrap();
        if !value.is_empty() {
            p.db.set_cell(id, a, value).unwrap();
        }
    }
    // Same visible lines as the reference JSSP engine on the exported RSF.
    let script = r#"<% var rows=data.getRows("Продажи"); var row;
    while ((row=rows.next())!=null){ var v=row.getAttribute("Доставка"); %>
    <p><%=row.getName()%> <%=v == null ? "пусто" : v ? "да" : "нет"%></p>
    <% } %>"#;
    let id = p.add_jssp(-1, "Признак", script, Some(q), false).unwrap();
    for project in [&p, &Project::from_rsf(&p.rsf().unwrap()).unwrap()] {
        let result = project.generate_report(id, &[]).unwrap();
        let lines = result
            .blocks
            .iter()
            .map(|b| match b {
                Block::Line(l) => l.text.as_str(),
                _ => panic!(),
            })
            .collect::<Vec<_>>();
        assert_eq!(lines, ["Первый да", "Второй нет", "Третий пусто"]);
    }
}

#[test]
fn guide_contract_for_all_34_jssp_signatures() {
    let mut p = Project::demo();
    let model = p.models[0].name.clone();
    let sales = p.add_catalog("Продажи").unwrap();
    let docs = p.add_catalog("Акты").unwrap();
    let value = p.add_column(sales, "Штук", "Long", -1).unwrap();
    let link = p.add_column(sales, "Выпуск", "ElementList", docs).unwrap();
    let item = p.add_item(sales, -1, "Отдел").unwrap();
    let child = p.add_item(sales, item, "Секция").unwrap();
    let d = p.add_item(docs, -1, "Заявка").unwrap();
    p.db.set_cell(item, value, "8").unwrap();
    p.db.link(link, item, d, Some("R")).unwrap();
    p.add_jssp(-1, "Шапка", "<p>Вложенный отчёт</p>", Some(sales), false)
        .unwrap();
    let template=r#"
    <%=data.getReport("Шапка")%>
    <% data.setModelName("MODEL");
       var rs=data.getRows("Продажи");
       var items=data.getRowsByQuery("Продажи.Выпуск");
       var r=rs.getRow("Отдел");
       var child=r.getChildAt(0);
       var names=r.getAttributeNames();
       var t=items.toTable();
    %>
    <p>row <%=r.getAttribute("Штук")%> / <%=r.getChildCount()%> / <%=r.getCode()%> / <%=r.getConnection("Выпуск").size()%> / <%=child.getLevel()%> / <%=r.getName()%> / <%=child.getParent()%> / <%=r.getRowsByQuery("Выпуск").getRow(0)%> / <%=child.isLeaf()%> / <%=r.toString()%></p>
    <p>rows <%=rs.get(0)%> / <%=items.getParent().size()%> / <%=rs.getRow(0)%> / <%=rs.size()%> / <%=rs.getRowCount()%> / <%=items.getUniqueRows().size()%></p>
    <% t.sort(0); t.sort(0,"Штук"); t.removeDublicates(); %>
    <p>table <%=t.getCell(0,1)%> / <%=t.getColumnCount()%> / <%=t.getRowCount()%></p>
    <p>list <%=names.get(names.indexOf("Штук"))%> / <%=names.isEmpty()%> / <%=names.size()%></p>
    "#.replace("MODEL",&model);
    let doc = p
        .preview_jssp("Контракт", &template, Some(sales), &[])
        .unwrap();
    assert_eq!(
        lines(&doc),
        [
            "Вложенный отчёт",
            "row 8 / 1 / 1 / 1 / 2 / Отдел / Отдел / Заявка / true / Отдел",
            "rows Отдел / 2 / Отдел / 2 / 2 / 1",
            "table Заявка / 2 / 1",
            "list Штук / false / 3",
        ]
    );
    let fixed = tamus::script::portable_row_indices(&template).unwrap();
    assert_eq!((fixed.replaced, fixed.expressions), (2, 0));
    let portable = p
        .preview_jssp("Позиции", &fixed.source, Some(sales), &[])
        .unwrap();
    assert_eq!(lines(&doc), lines(&portable));

    let ids = r#"<% var rs=data.getRows("Продажи"); var r=rs.getRow("Отдел");
       var child=r.getChildAt(0); var items=data.getRowsByQuery("Продажи.Выпуск"); %>
    <p>ids <%=r.getId()%> / <%=r.getElementId()%> / <%=child.getId()%> / <%=child.getElementId()%> / <%=child.getCode()%> / <%=r.getElement().getId()%> / <%=child.getElement().getId()%></p>
    <p>choice <%=rs.getRow(r.getElementId())%> / <%=rs.getRow(child.getElement().getId())%> / <%=rs.get(1)%> / <%=items.get(0)%> / <%=r.getRowsByQuery("Выпуск").get(0)%></p>"#;
    let numbers = p.preview_jssp("Номера", ids, Some(sales), &[]).unwrap();
    assert_eq!(
        lines(&numbers),
        [
            format!("ids 1 / {item} / 1 / {child} / 1.1 / {item} / {child}"),
            "choice Отдел / Секция / Секция / Заявка / Заявка".into()
        ]
    );
    if std::env::var("TAMUS_TEST_JAVA_JSSP").as_deref() != Ok("1") {
        return;
    }
    for (name, body) in [
        ("Контракт", template.as_str()),
        ("Позиции", &fixed.source),
        ("Номера", ids),
    ] {
        p.add_jssp(-1, name, body, Some(sales), false).unwrap();
    }
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("fixture.rsf");
    let expected = tmp.path().join("expected.txt");
    let choices = tmp.path().join("numbers.txt");
    let bytes = p.rsf().unwrap();
    std::fs::write(&input, &bytes).unwrap();
    std::fs::write(&expected, lines(&doc).join("\n")).unwrap();
    std::fs::write(&choices, lines(&numbers).join("\n")).unwrap();
    let status = std::process::Command::new("java")
        .args([
            "-Djava.awt.headless=true",
            "-Duser.timezone=UTC",
            "checks/JsspContract.java",
        ])
        .arg(&input)
        .arg(expected)
        .arg(choices)
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(std::fs::read(input).unwrap(), bytes);
}

#[test]
fn export_docbook_writes_evaluated_xml_for_selected_rows_and_keeps_source() {
    let (mut p, q, a, b) = source();
    let part = r#"<section xml:id="end"><title>Конец</title><para><%= 7+3 %></para></section>"#;
    p.add_jssp(-1, "Примечание", part, None, true).unwrap();
    let body = r#"<?xml version="1.0" encoding="UTF-8"?>
<article xmlns="http://docbook.org/ns/docbook" version="5.0"><title>Заказы</title>
<% var rows=data.getBaseRows(); for(var i=0;i<rows.size();i++){ %>
<para><%= rows.getRow(i).getName() %></para>
<% } %><%=data.getReport("Примечание")%></article>"#;
    let id = p.add_jssp(-1, "Книга", body, Some(q), true).unwrap();
    let other = p
        .add_report(-1, "Справка", &p.standard_report(q).unwrap())
        .unwrap();
    let before = p.rsf().unwrap();
    let actual = String::from_utf8(p.report_xml_output(id, &[a]).unwrap()).unwrap();
    assert!(actual.contains("Сплав &lt;A&gt; &amp; B"));
    assert!(!actual.contains("Поставка") && !actual.contains("<%"));
    let doc = roxmltree::Document::parse(&actual).unwrap();
    assert_eq!(
        doc.root_element().tag_name().namespace(),
        Some("http://docbook.org/ns/docbook")
    );
    let values = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "para")
        .map(|n| n.text().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(values, ["Сплав <A> & B", "10"]);
    assert_eq!(p.db.jssp(id).unwrap(), body);
    assert_eq!(
        p.report_xml_output(other, &[]).unwrap(),
        p.db.report_xml(other).unwrap()
    );
    assert_eq!(p.rsf().unwrap(), before);
    assert!(p.report_xml_output(id, &[9999999]).is_err());
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("Заказы.rsf");
    std::fs::write(&src, &before).unwrap();
    let out = dir.path().join("Книга.xml");
    let run = || {
        std::process::Command::new(env!("CARGO_BIN_EXE_tamus"))
            .arg("report")
            .arg(&src)
            .arg(&out)
            .args(["--name", "Книга", "--elements", &b.to_string()])
            .output()
            .unwrap()
    };
    let result = run();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let bytes = std::fs::read_to_string(&out).unwrap();
    assert!(bytes.contains("<para>Поставка</para>") && !bytes.contains("Сплав"));
    assert!(!run().status.success());
    assert_eq!(std::fs::read_to_string(out).unwrap(), bytes);
    assert_eq!(std::fs::read(src).unwrap(), before);
}

#[test]
fn docbook_rejects_malformed_results_and_never_resolves_external_entities() {
    let (mut p, _, _, _) = source();
    for (i, s) in [
        "<book><title>Пример</title>",
        "<book/><book/>",
        r#"<!DOCTYPE book [<!ENTITY file SYSTEM "file:///missing.txt">]><book>&file;</book>"#,
        r#"<?xml-stylesheet type="text/xsl" href="https://invalid.example/"?><book/>"#,
        r#"<book><xi:include xmlns:xi="http://www.w3.org/2001/XInclude" href="readme"/></book>"#,
        r#"<article><script>1</script></article>"#,
        r#"<article><link href="jAvA&#9;Script:bad">Ссылка</link></article>"#,
        "<article><%doc.print('x&y');%></article>",
        "<html><body>Не DocBook</body></html>",
    ]
    .into_iter()
    .enumerate()
    {
        let id = p
            .add_jssp(-1, &format!("Неверная книга {i}"), s, None, true)
            .unwrap();
        assert!(p.report_xml_output(id, &[]).is_err(), "{s}");
    }
    let id = p
        .add_jssp(-1, "Только HTML", "<article/>", None, false)
        .unwrap();
    assert!(p.report_xml_output(id, &[]).is_err());
}

#[test]
fn saved_time_report_keeps_the_millisecond_and_the_previous_utc_day() {
    let source = r#"<html><body>
<% var d = "2024-03-01T00:00:00.001+05:45".dateValue(); %>
<p><%= d.toJSON() %></p>
<p><%= d.toUTCString() %></p>
<p><%= d.getUTCMilliseconds() %> ms</p>
</body></html>"#;
    let mut p = Project::empty();
    let id = p.add_jssp(-1, "Отгрузка", source, None, false).unwrap();
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let doc = p.generate_report(id, &[]).unwrap();
    let html = doc.html();
    assert!(html.contains("2024-02-29T18:15:00.001Z"));
    assert!(html.contains("Thu, 29 Feb 2024 18:15:00 GMT"));
    assert!(html.contains("1 ms"));
    assert_eq!(p.db.jssp(id).unwrap(), source);
}

#[test]
fn sibling_positions_and_element_ids_keep_their_distinct_meanings_when_rows_move() {
    let mut p = Project::demo();
    let q = p.add_catalog("Этапы").unwrap();
    let group = p.add_item(q, -1, "Отдел").unwrap();
    let first = p.add_item(q, group, "А").unwrap();
    let second = p.add_item(q, group, "Б").unwrap();
    let other = p.add_item(q, -1, "Склад").unwrap();
    let code = p.add_column(q, "Code", "Text", -1).unwrap();
    p.db.set_cell(second, code, "Пользовательская метка")
        .unwrap();
    let template = r#"<%
        var rows=data.getRows("Этапы");
        var b=rows.getRow("Б");
        var target=b.getElementId();
        var last=rows.getRow("Склад");
    %>
    <p><%=b.getId()%> / <%=b.id%> / <%=b.getCode()%> / <%=b.getNativeCode()%> / <%=b.getAttribute("Code")%></p>
    <p><%=b.elementId%> / <%=target%> / <%=rows.getRow(target)%> / <%=rows.getRowById(target)%> / <%=data.findRow(target)%></p>
    <p><%=rows.get(1)%> / <%=rows.getRow(1)%> / <%=last.getId()%> / <%=last.getElementId()%></p>
    <p><%=target === (target+0)%> / <%=target.toFixed(1)%> / <%=typeof target%></p>"#;
    let check = |p: &Project, number, item| {
        let doc = p.preview_jssp("Порядок", template, Some(q), &[]).unwrap();
        assert_eq!(
            lines(&doc),
            [
                format!("{number} / {number} / 1.{number} / 1.{number} / Пользовательская метка"),
                format!("{second} / {second} / Б / Б / Б"),
                format!("{item} / {item} / 2 / {other}"),
                format!("true / {second}.0 / number"),
            ]
        );
    };
    check(&p, 2, "А");
    p.db.move_item(second, group, 0).unwrap();
    check(&p, 1, "Б");
    let loaded = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    check(&loaded, 1, "Б");
    assert_ne!(first, second);
    // A reference obtained in another collection never bypasses a row filter.
    let limited = r#"<%var all=data.getRows("Этапы");%><%=all.getRow(data.findRow(ID).getElementId()) == null%>"#.replace("ID",&first.to_string());
    let doc = loaded
        .preview_jssp("Фильтр", &limited, Some(q), &[second])
        .unwrap();
    assert_eq!(lines(&doc), ["true"]);
}

#[test]
fn portable_row_access_rewrites_only_literal_indices_inside_code() {
    let source = r#"<p>Пример r.getRow(2) · ¼</p><%-- r.getRow(4) --%>
    <% var rs=data.getRows("Продажи"); var r=rs.get(0);
    var text="rs.getRow(3)"; // rs.getRow(1)
    var id = r.getElementId(); %>
    <p><%=rs.getRow((0))%> / <%=rs. getRow /* комментарий */ ( 1 )%></p>
    <p><%=rs.getRow("0")%> / <%=rs.getRow('А')%> / <%=rs.getRow(r.getElementId())%></p>
    <p><%=rs.getRow(id)%> / <%=rs.getRow(1+1)%> / <%=rs.getRow(1.5)%></p>"#;
    let fix = tamus::script::portable_row_indices(source).unwrap();
    assert_eq!((fix.replaced, fix.expressions), (2, 3));
    assert_eq!(
        fix.source,
        source
            .replace("rs.getRow((0))", "rs.get((0))")
            .replace("rs. getRow /*", "rs. get /*")
    );
    // Older JS environments can interpret leading zeroes as octal.
    let uncertain = "<%var r=data.getBaseRows();%><%=r.getRow(010)%><%=r.getRow(0x10)%><%=r.getRow(1.0)%><%=r.getRow(2147483648)%>";
    let unchanged = tamus::script::portable_row_indices(uncertain).unwrap();
    assert_eq!((unchanged.replaced, unchanged.expressions), (0, 4));
    assert_eq!(unchanged.source, uncertain);
    let twice = tamus::script::portable_row_indices(&fix.source).unwrap();
    assert_eq!((twice.replaced, twice.expressions), (0, 3));
    assert_eq!(twice.source, fix.source);
    assert!(tamus::script::portable_row_indices("<% var r = rs.getRow(0);").is_err());
    let mut p = Project::demo();
    let id = p.add_jssp(-1, "Пример", source, None, false).unwrap();
    let before = p.rsf().unwrap();
    let review = p.db.review_report_links().unwrap();
    let mut entries = review.items.iter().filter(|e| e.caller == id);
    let first = entries.next().unwrap();
    assert_eq!(
        (first.state, first.count),
        (tamus::report::LinkState::RowIndex, 2)
    );
    let second = entries.next().unwrap();
    assert_eq!(
        (second.state, second.count),
        (tamus::report::LinkState::RowExpression, 3)
    );
    assert!(entries.next().is_none());
    assert_eq!(p.use_report_names().unwrap(), 0);
    assert_eq!(p.rsf().unwrap(), before);
}

#[test]
fn copy_review_counts_ambiguous_template_access_without_running_or_disclosing_scripts() {
    let mut p = Project::new("Проверка", tamus::Notation::Idef0);
    let public = p.add_jssp(-1, "Таблица", "<p>А</p>", None, false).unwrap();
    let body = format!(
        r#"<%=data.getReport('#{public}')%>
    <% var rs=data.getBaseRows(); var row=rs.getRow(0); while(true) {{ }} %>
    <p>Закрытые данные <%=row.getId()%> / <%=row.id%> / <%=rs.getRow(row.getElement().getId())%></p>
    <p><%=row.getQualifier().getId()%></p>"#
    );
    let id = p.add_jssp(-1, "Зарплаты", &body, None, false).unwrap();
    let before = p.rsf().unwrap();
    let review = p.db.review_report_links().unwrap();
    assert_eq!((review.replacements, review.warnings), (1, 2));
    let entry = review
        .items
        .iter()
        .find(|e| e.state == tamus::report::LinkState::PossibleRowId)
        .unwrap();
    assert_eq!((entry.caller, entry.count), (id, 2));
    let result = p.ramus_review().unwrap();
    assert_eq!(
        (
            result.report_checks.numeric_links,
            result.report_checks.warnings
        ),
        (1, 2)
    );
    assert!(result.summary().contains("Ссылки для Ramus"));
    let trial = p.check_copy().unwrap();
    assert!(trial.intact());
    assert_eq!(trial.report_checks, Some(result.report_checks));
    let summary = trial.summary();
    assert!(summary.contains("предупреждений 2"));
    let json = serde_json::to_string(&trial).unwrap();
    for secret in ["Зарплаты", "Закрытые данные", "while", "getElement"] {
        assert!(!summary.contains(secret) && !json.contains(secret));
    }
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("transfer.rsf");
    p.write_ramus_copy(&path).unwrap();
    let loaded = Project::from_rsf(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(loaded.db.jssp(id).unwrap(), body);
    assert_eq!(p.rsf().unwrap(), before);

    let input = folder.path().join("Импорт.rsf");
    let output = folder.path().join("Ссылки.rsf");
    std::fs::write(&input, &before).unwrap();
    let run = || {
        std::process::Command::new(env!("CARGO_BIN_EXE_tamus"))
            .arg("report-links")
            .arg(&input)
            .arg("--output")
            .arg(&output)
            .output()
            .unwrap()
    };
    let result = run();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let stdout = String::from_utf8(result.stdout).unwrap();
    for word in [
        "Проверьте вручную 2",
        "Индексы для Ramus",
        "getElementId()",
        "Заменено ссылок в копии 1",
    ] {
        assert!(stdout.contains(word), "{stdout}");
    }
    let bytes = std::fs::read(&output).unwrap();
    let copy = Project::from_rsf(&bytes).unwrap();
    let wanted = body.replace(&format!("'#{public}'"), "'Таблица'");
    assert_eq!(copy.db.jssp(id).unwrap(), wanted);
    assert!(!run().status.success());
    assert_eq!(std::fs::read(&output).unwrap(), bytes);
    assert_eq!(std::fs::read(&input).unwrap(), before);
}
