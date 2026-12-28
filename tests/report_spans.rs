use std::io::{Cursor, Read};
use tamus::{
    Project,
    report::{Block, Document, Table},
};

const SALES: &str = r#"<p>Итоги года</p><table>
  <thead>
  <tr><th rowspan="2">Отдел</th><th colspan="2">Заявки</th><th rowspan="2">Выдано</th></tr>
  <tr><th>Зима</th><th>Весна</th></tr>
  </thead>
  <tbody>
  <tr><td rowspan="2">Север</td><td>12</td><td>18</td><td>30</td></tr>
  <tr><td colspan="2">Всего</td><td>30</td></tr>
  <tr><td colspan="3">Юг</td><td>11</td></tr>
  </tbody></table>"#;
const CALS: &str = r#"<para>Итоги года</para><informaltable><tgroup cols="4">
  <colspec colname="unit"/><colspec colname="q1"/>
  <colspec colname="q2"/><colspec colname="total"/>
  <spanspec spanname="quarters" namest="q1" nameend="q2"/>
  <thead>
  <row><entry morerows="1">Отдел</entry><entry spanname="quarters">Заявки</entry><entry morerows="1">Выдано</entry></row>
  <row><entry>Зима</entry><entry>Весна</entry></row>
  </thead>
  <tbody>
  <row><entry morerows="1">Север</entry><entry>12</entry><entry>18</entry><entry>30</entry></row>
  <row><entry namest="q1" nameend="q2">Всего</entry><entry colname="total">30</entry></row>
  <row><entry namest="unit" nameend="q2">Юг</entry><entry>11</entry></row>
  </tbody></tgroup></informaltable>"#;

fn sheets(d: &Document) -> Vec<&Table> {
    d.blocks
        .iter()
        .filter_map(|b| match b {
            Block::Table(t) => Some(t),
            _ => None,
        })
        .collect()
}
fn sample(s: &str) -> Document {
    Project::demo()
        .preview_jssp("Продажи", s, None, &[])
        .unwrap()
}
#[test]
fn cals_and_html_agree_in_headers_spans_text_and_spreadsheet_ranges() {
    let a = sample(SALES);
    let b = sample(CALS);
    assert_eq!(a.html(), b.html());
    assert_eq!(a.pages().unwrap(), b.pages().unwrap());
    let t = sheets(&a)[0];
    assert_eq!(t.header_rows, 2);
    assert_eq!(t.merged.len(), 6);
    let rows = a.grid().unwrap().rows;
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[1], ["Отдел", "Заявки", "", "Выдано"]);
    assert_eq!(rows[2], ["", "Зима", "Весна", ""]);
    assert_eq!(rows[3], ["Север", "12", "18", "30"]);
    assert_eq!(rows[4], ["", "Всего", "", "30"]);
    assert_eq!(rows[5], ["Юг", "", "", "11"]);
    let html = a.html();
    assert_eq!(html.matches("rowspan=").count(), 3);
    assert_eq!(html.matches("colspan=").count(), 3);
    assert_eq!(html.matches("<th ").count(), 5);
    assert_eq!(html.matches("<td ").count(), 8);
    let xl = b.export("xlsx").unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(xl)).unwrap();
    let mut s = String::new();
    zip.by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut s)
        .unwrap();
    for span in ["A3:A4", "B3:C3", "D3:D4", "A5:A6", "B6:C6", "A7:C7"] {
        assert!(s.contains(&format!("mergeCell ref=\"{span}\"")), "{span}");
    }
}

#[test]
fn no_blank_header_or_lost_rows_and_zero_span_ends_at_group_boundary() {
    let doc = sample(
        r#"<table><tbody><tr><td rowspan="0">А</td><td>Б</td></tr>
     <tr><td>В</td></tr><tr><td>Г</td></tr></tbody>
     <tbody><tr><td>Д</td><td>Е</td></tr></tbody></table>"#,
    );
    let t = sheets(&doc)[0];
    assert_eq!(t.header_rows, 0);
    assert_eq!(t.merged[0].rows, 3);
    assert_eq!(t.rows[3], ["Д", "Е"]);
    assert!(!doc.html().contains("<thead>"));
    assert_eq!(doc.grid().unwrap().rows.len(), 4);
}

#[test]
fn reject_overlaps_unknown_spans_and_excessive_or_invalid_ranges() {
    let p = Project::demo();
    for problem in [
        r#"<tr><td colspan="0">А</td></tr>"#,
        r#"<tr><td rowspan="2">Б</td></tr>"#,
        r#"<tr><td rowspan="2147483648">Б</td></tr>"#,
        r#"<tr><td colspan="129">Б</td></tr>"#,
        r#"<tr><td>А</td><td rowspan="2">Б</td></tr><tr><td colspan="2">В</td></tr>"#,
        r#"<thead><tr><th rowspan="2">Б</th></tr></thead><tr><td>В</td></tr>"#,
        r#"<row><entry spanname="нет">Б</entry></row>"#,
        r#"<tgroup cols="2"><row><entry namest="нет" nameend="тоже">В</entry></row></tgroup>"#,
        r#"<tr><td rowspan="-1" colspan="1">Г</td></tr>"#,
    ] {
        let source = format!("<table>{problem}</table>");
        assert!(
            p.preview_jssp("Форма", &source, None, &[]).is_err(),
            "{problem}"
        );
    }
}

#[test]
fn repeated_headers_and_vertical_groups_continue_on_pages_without_duplicating_content() {
    let source = SALES.split_once("<tbody>").unwrap().0;
    let mut long = format!("{source}<tbody>");
    for n in 0..55 {
        long.push_str(&format!(
            r#"<tr><td rowspan="3">Отдел{n:02}</td><td>12</td><td>18</td><td>30</td></tr>
          <tr><td colspan="3">Работа{n:02}</td></tr>
          <tr><td colspan="2">Резерв{n:02}</td><td>10</td></tr>"#
        ));
    }
    long.push_str("</tbody></table>");
    let doc = sample(&long);
    let pages = doc.pages().unwrap();
    assert!(pages.len() >= 4);
    let all = pages.join("");
    for page in &pages {
        let xml = roxmltree::Document::parse(page).unwrap();
        for n in xml
            .descendants()
            .filter(|n| n.has_tag_name("rect") && n.attribute("y").is_some())
        {
            let y = n.attribute("y").unwrap().parse::<f64>().unwrap();
            let h = n.attribute("height").unwrap().parse::<f64>().unwrap();
            assert!(y + h <= 802.1, "{y}+{h}");
        }
        assert_eq!(page.matches(">Заявки<").count(), 1);
        assert_eq!(page.matches(">Весна<").count(), 1);
        for n in 0..55 {
            let here = page.contains(&format!(">Отдел{n:02}<"));
            assert_eq!(here, page.contains(&format!(">Работа{n:02}<")));
            assert_eq!(here, page.contains(&format!(">Резерв{n:02}<")));
        }
    }
    for n in 0..55 {
        assert_eq!(all.matches(&format!(">Отдел{n:02}<")).count(), 1);
    }
    assert!(doc.pdf().unwrap().starts_with(b"%PDF-"));
}

#[test]
fn single_tall_vertical_cell_preserves_every_line_once_and_ends_on_last_page() {
    let items = (0..180)
        .map(|i| format!("Строка{i:03}"))
        .collect::<Vec<_>>()
        .join("<br>");
    let markup = format!(
        r#"<table><tr><th>Текст</th><th>Код</th></tr>
        <tr><td rowspan="2">{items}</td><td>Первый</td></tr>
        <tr><td>Последний</td></tr></table>"#
    );
    let doc = sample(&markup);
    let pages = doc.pages().unwrap();
    assert!(pages.len() > 2);
    assert!(pages.last().unwrap().contains(">Строка179<"));
    let all = pages.join("");
    for i in 0..180 {
        assert_eq!(all.matches(&format!(">Строка{i:03}<")).count(), 1);
    }
    for label in ["Первый", "Последний"] {
        assert_eq!(all.matches(&format!(">{label}<")).count(), 1);
    }
}

#[test]
fn list_indentation_survives_paragraphs_and_export() {
    let doc = sample(r#"<ol><li>Отдел<ul><li><p>Группа</p></li></ul></li><li>Итог</li></ol>"#);
    let html = doc.html();
    assert_eq!(html.matches("margin-left:14pt").count(), 1);
    let p = doc.pages().unwrap();
    let xml = roxmltree::Document::parse(&p[0]).unwrap();
    let x = |text: &str| {
        xml.descendants()
            .find(|n| n.has_tag_name("text") && n.text() == Some(text))
            .unwrap()
            .attribute("x")
            .unwrap()
            .parse::<f64>()
            .unwrap()
    };
    assert_eq!(x("1. Отдел"), x("2. Итог"));
    assert_eq!(x("• Группа") - x("1. Отдел"), 14.);
}

#[test]
fn a_mixed_row_is_not_a_column_heading_and_the_table_keeps_its_title() {
    let doc = sample(
        r#"<table><caption>Филиалы &amp; склад</caption>
        <tr><th scope="row">Отдел</th><td>Север</td></tr>
        <tr><th>Отдел</th><td>Юг</td></tr></table>"#,
    );
    let Block::Line(line) = &doc.blocks[0] else {
        panic!()
    };
    assert_eq!(line.text, "Филиалы & склад");
    assert_eq!(sheets(&doc)[0].header_rows, 0);
    assert_eq!(sheets(&doc)[0].rows.len(), 2);
    assert!(doc.pages().unwrap()[0].contains("Филиалы &amp; склад"));
}

fn word(doc: &Document) -> String {
    let data = doc.export("docx").unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).unwrap();
    for file in [
        "[Content_Types].xml",
        "_rels/.rels",
        "word/_rels/document.xml.rels",
        "word/styles.xml",
        "word/header1.xml",
        "word/footer1.xml",
        "docProps/core.xml",
        "word/document.xml",
    ] {
        let mut xml = String::new();
        zip.by_name(file).unwrap().read_to_string(&mut xml).unwrap();
        let tree = roxmltree::Document::parse(&xml).unwrap();
        assert!(
            !tree
                .descendants()
                .any(|e| e.attribute("TargetMode") == Some("External"))
        );
        if file == "word/footer1.xml" {
            assert!(xml.contains("> PAGE <"));
        }
        if file == "word/document.xml" {
            return xml;
        }
    }
    unreachable!()
}

#[test]
fn word_has_real_repeating_headers_and_restarts_each_merged_group_once() {
    let xml = word(&sample(SALES));
    assert_eq!(xml, word(&sample(CALS)));
    assert_eq!(xml.matches("<w:tblHeader/>").count(), 2);
    assert_eq!(xml.matches("<w:tr>").count(), 5);
    assert_eq!(xml.matches("<w:tc>").count(), 16);
    assert_eq!(xml.matches("<w:gridSpan ").count(), 3);
    assert_eq!(xml.matches("w:vMerge w:val=\"restart\"").count(), 3);
    assert_eq!(xml.matches("w:vMerge w:val=\"continue\"").count(), 3);
    assert_eq!(xml.matches("Север").count(), 1);
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let w = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    for row in doc.descendants().filter(|n| n.has_tag_name((w, "tr"))) {
        let width: u32 = row
            .descendants()
            .filter(|n| n.has_tag_name((w, "tcW")))
            .map(|n| n.attribute((w, "w")).unwrap().parse::<u32>().unwrap())
            .sum();
        assert_eq!(width, 10540);
    }
}

#[test]
fn word_preserves_two_dimensional_spans_and_separates_adjacent_tables() {
    let source = r#"<table><tr><td rowspan="2" colspan="2">Регион А</td><td>12</td></tr>
    <tr><td>34</td></tr></table><table><tr><td>Итог</td></tr></table>"#;
    let xml = word(&sample(source));
    assert_eq!(xml.matches(r#"<w:gridSpan w:val="2"/>"#).count(), 2);
    assert_eq!(xml.matches("<w:tbl>").count(), 2);
    assert!(xml.contains("</w:tbl><w:p>"));
    assert!(!xml.contains("<w:tblHeader/>"));
    assert_eq!(xml.matches("Регион А").count(), 1);
}

#[test]
fn word_rejects_tables_wider_than_the_file_format() {
    let make = |n| {
        sample(&format!(
            "<table><tr>{}</tr></table>",
            "<td>1</td>".repeat(n)
        ))
    };
    assert_eq!(word(&make(63)).matches("<w:gridCol ").count(), 63);
    assert!(make(64).docx().unwrap_err().to_string().contains("63"));
}
