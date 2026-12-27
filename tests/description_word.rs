use std::io::{Cursor, Write};
use tamus::{
    description::{BOLD, Description, ITALIC, STRIKE, UNDERLINE},
    report::Document,
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};
const NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const STRICT: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";

fn package(document: &str, styles: Option<&str>) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let opt = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    writer.start_file("word/document.xml", opt).unwrap();
    writer.write_all(document.as_bytes()).unwrap();
    if let Some(styles) = styles {
        writer.start_file("word/styles.xml", opt).unwrap();
        writer.write_all(styles.as_bytes()).unwrap();
    }
    for path in [
        "word/header1.xml",
        "word/media/attachment.xml",
        "word/_rels/document.xml.rels",
    ] {
        writer.start_file(path, opt).unwrap();
        writer.write_all(b"not part of the text").unwrap();
    }
    writer.finish().unwrap().into_inner()
}
fn body(xml: &str) -> String {
    format!(r#"<w:document xmlns:w="{NS}"><w:body>{xml}</w:body></w:document>"#)
}

#[test]
fn the_application_round_trips_newlines_tabs_and_all_combinations_of_marks() {
    let mut page = Description::plain("Срок < 5 🍎\tШтук\n\n  Строка & дата.");
    for i in 0..16 {
        page.toggle(i..i + 1, i as u8);
    }
    let doc = Document::from_description("Проверка", &page);
    let bytes = doc.docx().unwrap();
    assert!(doc.pages().unwrap()[0].contains("underline line-through"));
    let actual = Description::from_docx(&bytes).unwrap();
    assert_eq!(actual, page);
    assert_eq!(Description::parse(&actual.html()).unwrap(), page);
}

#[test]
fn read_the_final_document_without_instructions_hidden_text_deleted_rows_or_active_content() {
    let source = body(
        r#"
        <w:p><w:r><w:t>Открыт </w:t></w:r>
        <w:del><w:r><w:delText>старая редакция</w:delText><w:t>скрыть</w:t></w:r></w:del>
        <w:ins><w:r><w:t>приём</w:t></w:r></w:ins>
        <w:r><w:rPr><w:vanish/></w:rPr><w:t>скрытый</w:t></w:r>
        <w:r><w:instrText>секрет</w:instrText><w:br/><w:t>A</w:t><w:tab/><w:t>Б</w:t></w:r>
        <w:hyperlink w:anchor="не переносить"><w:r><w:t> &lt;ссылка&gt;</w:t></w:r></w:hyperlink>
        <w:r><w:drawing><w:txbxContent><w:p><w:r><w:t>старый рисунок</w:t></w:r></w:p></w:txbxContent></w:drawing></w:r>
        <w:moveFrom><w:r><w:t>Не включать</w:t></w:r></w:moveFrom></w:p>
        <w:p/><w:tbl><w:tr>
          <w:tc><w:p><w:r><w:t>Наименование</w:t></w:r></w:p></w:tc>
          <w:tc><w:p><w:r><w:t>Сумма</w:t></w:r></w:p></w:tc>
        </w:tr><w:tr>
          <w:tc><w:p><w:r><w:t>Ручка</w:t></w:r></w:p></w:tc>
          <w:tc><w:p><w:r><w:t>45,40</w:t></w:r></w:p></w:tc>
        </w:tr></w:tbl>
        <w:p><w:r><w:cr/><w:t>Итого</w:t></w:r></w:p>"#,
    );
    for xml in [&source, &source.replace(NS, STRICT)] {
        let d = Description::from_docx(&package(xml, None)).unwrap();
        assert_eq!(
            d.text(),
            "Открыт приём\nA\tБ <ссылка>\n\nНаименование\tСумма\nРучка\t45,40\n\nИтого"
        );
        assert!(!d.html().contains("anchor"));
        assert!(d.html().contains("&lt;ссылка&gt;"));
    }
}

#[test]
fn paragraph_and_character_styles_inherit_and_can_be_turned_off_locally() {
    let xml = body(
        r#"<w:p><w:pPr><w:pStyle w:val="Heading"/></w:pPr>
        <w:r><w:t>А</w:t></w:r>
        <w:r><w:rPr><w:rStyle w:val="Comment"/><w:b w:val="0"/><w:u w:val="none"/></w:rPr><w:t>Б</w:t></w:r>
        </w:p><w:p><w:r><w:t>В</w:t></w:r>
        <w:r><w:rPr><w:rStyle w:val="Hidden"/></w:rPr><w:t>служебная запись</w:t></w:r></w:p>"#,
    );
    let styles = format!(
        r#"<w:styles xmlns:w="{NS}">
         <w:style w:type="paragraph" w:styleId="Heading"><w:basedOn w:val="Normal"/><w:rPr><w:i/></w:rPr></w:style>
         <w:style w:type="paragraph" w:styleId="Normal" w:default="true"><w:rPr><w:b/></w:rPr></w:style>
         <w:style w:type="character" w:styleId="Comment"><w:rPr><w:strike/><w:u w:val="single"/></w:rPr></w:style>
         <w:style w:type="character" w:styleId="Hidden"><w:rPr><w:vanish/></w:rPr></w:style>
        </w:styles>"#
    );
    let p = Description::from_docx(&package(&xml, Some(&styles))).unwrap();
    assert_eq!(p.text(), "АБ\nВ");
    assert_eq!(p.common_style(0..1), BOLD | ITALIC);
    assert_eq!(p.common_style(1..2), ITALIC | STRIKE);
    assert_eq!(p.common_style(3..4), BOLD);
    assert_eq!(p.common_style(0..4) & UNDERLINE, 0);
}

#[test]
fn broken_documents_excessive_sizes_and_cycles_return_errors() {
    assert!(Description::from_docx(b"not a zip").is_err());
    let xml = body("<w:p><w:r><w:t>Текст</w:t></w:r></w:p>");
    for s in [
        &body(""),
        &body("<w:p>"),
        &xml.replace(NS, "bad"),
        &format!(r#"<!DOCTYPE doc [<!ENTITY x "xx">]>{xml}"#),
        &body(&"<w:sdt>".repeat(100)),
        &body(&"<w:sdt></w:sdt>".repeat(241_000)),
    ] {
        assert!(Description::from_docx(&package(s, None)).is_err());
    }
    let nested = format!(
        "{}{}{}",
        "<w:ins>".repeat(60),
        "<w:p><w:r><w:t>Слово</w:t></w:r></w:p>",
        "</w:ins>".repeat(60)
    );
    assert!(Description::from_docx(&package(&body(&nested), None)).is_err());
    let cycle = format!(
        r#"<w:styles xmlns:w="{NS}"><w:style w:type="character" w:styleId="A"><w:basedOn w:val="A"/></w:style></w:styles>"#
    );
    assert!(Description::from_docx(&package(&xml, Some(&cycle))).is_err());
    let large = package(&"a".repeat(8 * 1024 * 1024 + 1), None);
    assert!(large.len() < 1_000_000);
    assert!(Description::from_docx(&large).is_err());
}
