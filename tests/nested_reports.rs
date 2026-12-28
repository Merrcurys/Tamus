use std::io::{Cursor, Read};
use tamus::{
    Project,
    report::{Block, Document},
};

fn xml(doc: &Document, kind: &str, part: &str) -> String {
    let bytes = doc.export(kind).unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut result = String::new();
    zip.by_name(part)
        .unwrap()
        .read_to_string(&mut result)
        .unwrap();
    roxmltree::Document::parse(&result).unwrap();
    result
}
fn sample(s: &str) -> Document {
    Project::demo()
        .preview_jssp("Поставка", s, None, &[])
        .unwrap()
}

const DETAIL: &str = r#"<table><tr><th>Товар</th><th>Масса</th></tr>
        <tr><td>Яблоки</td><td>198</td></tr>
        <tr><td>Груши</td><td>572</td></tr>
        <tr><td colspan="2">Итого 770 кг</td></tr></table>"#;
fn invoice() -> String {
    format!(
        r#"<table><thead><tr><th>Партия</th><th>Состав</th><th>Город</th></tr></thead>
        <tbody><tr><td rowspan="2">Коралл</td><td>Проверено{DETAIL}Подпись</td>
        <td>Самара</td></tr><tr><td colspan="2">Получено</td></tr></tbody></table>"#
    )
}

#[test]
fn nested_tables_retain_paragraphs_merges_and_each_value_once_in_every_export() {
    let doc = sample(&invoice());
    let [Block::Table(outer)] = doc.blocks.as_slice() else {
        panic!()
    };
    assert_eq!(outer.header_rows, 1);
    let [Block::Line(first), Block::Table(inner), Block::Line(last)] = outer.cell_blocks(1, 1)
    else {
        panic!()
    };
    assert_eq!(first.text, "Проверено");
    assert_eq!(last.text, "Подпись");
    assert_eq!(inner.rows[1], ["Груши", "572"]);
    assert_eq!(inner.header_rows, 1);
    let html = doc.html();
    assert_eq!(html.matches("<table ").count(), 2);
    assert!(html.find("Проверено").unwrap() < html.find("Яблоки").unwrap());
    assert!(html.find("Подпись").unwrap() > html.find("Груши").unwrap());
    let word = xml(&doc, "docx", "word/document.xml");
    assert_eq!(word.matches("<w:tbl>").count(), 2);
    let tree = roxmltree::Document::parse(&word).unwrap();
    let ns = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let child = tree
        .descendants()
        .filter(|n| n.has_tag_name((ns, "tbl")))
        .nth(1)
        .unwrap();
    let parent = child.parent().unwrap();
    assert!(parent.has_tag_name((ns, "tc")));
    let width = |n: roxmltree::Node<'_, '_>, key: &str| {
        n.descendants()
            .find(|f| f.has_tag_name((ns, key)))
            .unwrap()
            .attribute((ns, "w"))
            .unwrap()
            .parse::<u32>()
            .unwrap()
    };
    assert_eq!(width(child, "tblW") + 180, width(parent, "tcW"));
    assert!(
        parent
            .children()
            .rfind(|e| e.is_element())
            .unwrap()
            .has_tag_name((ns, "p"))
    );
    let grid = doc.grid().unwrap();
    assert_eq!(
        grid.rows,
        [
            ["Партия", "Состав", "", "Город"],
            ["Коралл", "Проверено", "", "Самара"],
            ["", "Товар", "Масса", ""],
            ["", "Яблоки", "198", ""],
            ["", "Груши", "572", ""],
            ["", "Итого 770 кг", "", ""],
            ["", "Подпись", "", ""],
            ["", "Получено", "", ""],
        ]
    );
    let sheet = xml(&doc, "xlsx", "xl/worksheets/sheet1.xml");
    for region in [
        "B2:C2", "A3:A9", "B3:C3", "D3:D8", "B7:C7", "B8:C8", "B9:D9",
    ] {
        assert!(
            sheet.contains(&format!("mergeCell ref=\"{region}\"")),
            "{region}"
        );
    }
    let pages = doc.pages().unwrap().concat();
    let csv = String::from_utf8(doc.export("csv").unwrap()).unwrap();
    for token in [
        "Проверено",
        "Итого",
        "Самара",
        "Груши",
        "Коралл",
        "Получено",
        "Яблоки",
    ] {
        for export in [&word, &html, &pages, &csv] {
            assert_eq!(export.matches(token).count(), 1, "{token}");
        }
    }
    assert!(doc.pdf().unwrap().starts_with(b"%PDF-"));
}

#[test]
fn entrytbl_keeps_parent_cals_column_names_and_supports_nested_rowspans() {
    let cals = r#"<informaltable><tgroup cols="3"><colspec colname="aa"/><colspec colname="outer"/><colspec colname="cc"/>
    <tbody><row><entry>A</entry>
     <entrytbl cols="2" colname="outer"><colspec colname="cc"/><colspec colname="outer"/><tbody>
       <row><entry colname="cc" morerows="1">B</entry><entry>C</entry></row>
       <row><entry colname="outer">D</entry></row>
     </tbody></entrytbl>
     <entry colname="cc">E</entry></row></tbody></tgroup></informaltable>"#;
    let html = r#"<table><tr><td>A</td><td><table>
     <tr><td rowspan="2">B</td><td>C</td></tr><tr><td>D</td></tr>
    </table></td><td>E</td></tr></table>"#;
    let a = sample(cals);
    let b = sample(html);
    assert_eq!(a.html(), b.html());
    assert_eq!(a.pages().unwrap(), b.pages().unwrap());
    assert_eq!(
        a.grid().unwrap().rows,
        [["A", "B", "C", "E"], ["", "", "D", ""]]
    );
    let word = xml(&a, "docx", "word/document.xml");
    assert_eq!(word, xml(&b, "docx", "word/document.xml"));
    assert!(word.contains("</w:tbl><w:p/></w:tc>"));
}

#[test]
fn inserted_reports_inside_a_cell_do_not_turn_catalog_text_into_markup() {
    let mut p = Project::demo();
    p.add_jssp(-1, "Партия", DETAIL, None, false).unwrap();
    p.add_jssp(
        -1,
        "Заметка",
        "<p>&lt;script&gt;проверка&lt;/script&gt; &amp; склад</p>",
        None,
        false,
    )
    .unwrap();
    let code = r#"<table><tr><td>А</td><td>Начало<%=data.getReport("Заметка")%>
    <%=data.getReport("Партия")%><%=data.getReport("Партия")%>Конец</td></tr></table>"#;
    let id = p.add_jssp(-1, "Сводка", code, None, false).unwrap();
    let before = p.rsf().unwrap();
    let doc = p.generate_report(id, &[]).unwrap();
    assert_eq!(doc.html().matches("Итого 770").count(), 2);
    assert!(!doc.html().contains("<script>"));
    let word = xml(&doc, "docx", "word/document.xml");
    assert_eq!(word.matches("Яблоки").count(), 2);
    assert!(word.contains("</w:tbl><w:p/><w:tbl>"));
    let rows = doc.grid().unwrap().rows;
    assert_eq!(rows[0], ["А", "Начало", ""]);
    assert_eq!(rows[1], ["", "<script>проверка</script> & склад", ""]);
    assert_eq!(rows.last().unwrap(), &["", "Конец", ""]);
    assert_eq!(p.rsf().unwrap(), before);
}

#[test]
fn nested_tables_reject_crossed_boundaries_and_budget_exhaustion_before_export() {
    let p = Project::demo();
    let nested = |n| {
        format!(
            "{}Значение{}",
            "<table><tr><td>".repeat(n),
            "</td></tr></table>".repeat(n)
        )
    };
    assert!(sample(&nested(8)).html().contains("Значение"));
    for input in [
        nested(9),
        "<table><tr><table><tr><td>Не ячейка</td></tr></table></tr></table>".into(),
        "<table><tr><td><table><tr><td>Нет конца".into(),
        "<table><tr><td><entrytbl cols='2'><row><entry>A</entry></row></table></table>".into(),
        "<entrytbl cols='2'><row><entry>A</entry></row></entrytbl>".into(),
    ] {
        assert!(
            p.preview_jssp("Ошибка", &input, None, &[]).is_err(),
            "{input}"
        );
    }
    let wide = format!(
        "<table><tr><td>A</td><td><table><tr>{}</tr></table></td></tr></table>",
        "<td>Б</td>".repeat(128)
    );
    let doc = sample(&wide);
    assert_eq!(doc.html().matches(">Б</td>").count(), 128);
    assert!(doc.grid().unwrap_err().to_string().contains("128"));
    let many = format!(
        "<table><tr><td><table>{}</table></td><td><table><tr>{}</tr></table></td></tr></table>",
        "<tr><td>А</td></tr>".repeat(4000),
        "<td>Б</td>".repeat(64)
    );
    let doc = sample(&many);
    assert!(
        doc.export("xlsx")
            .unwrap_err()
            .to_string()
            .contains("200 000")
    );
}
