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
