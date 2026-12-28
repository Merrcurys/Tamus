use std::io::{Cursor, Read};
use tamus::{
    Project,
    report::{Block, Document, MergedCell},
};

fn report(markup: &str) -> Document {
    Project::demo()
        .preview_jssp("Ведомость", markup, None, &[])
        .unwrap()
}

fn part(data: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).unwrap();
    let mut content = String::new();
    zip.by_name(name)
        .unwrap()
        .read_to_string(&mut content)
        .unwrap();
    roxmltree::Document::parse(&content).unwrap();
    content
}
fn sheet(data: &[u8]) -> String {
    part(data, "xl/worksheets/sheet1.xml")
}

const ORDERS: &str = r#"<table>
<thead><tr><th rowspan="2">Регион</th><th colspan="2">Распределение</th></tr>
<tr><th>Отдел</th><th>Масса</th></tr></thead>
<tbody><tr><td rowspan="2">Север</td><td>База</td><td>198</td></tr>
<tr><td>Филиал</td><td>572</td></tr>
<tr><td colspan="3"><b>Итого</b> <i>770</i> кг</td></tr></tbody></table>"#;

#[test]
fn report_workbook_repeats_the_entire_heading_preserves_styles_and_merged_cells() {
    let mut doc = report(ORDERS);
    let Block::Table(sub) = &mut doc.blocks[0] else {
        panic!()
    };
    sub.columns[2].body.set("Style","text-align:right;color:#183852;background-color:#f0ffda;text-decoration:underline;font-family:serif");
    let bytes = doc.export("xlsx").unwrap();
    let xml = sheet(&bytes);
    assert!(!xml.contains("autoFilter"));
    assert!(xml.contains(r#"showGridLines="0""#));
    assert!(xml.contains(r#"ySplit="3""#));
    assert!(!xml.contains("xSplit="));
    for r in ["A1:C1", "A2:A3", "B2:C2", "A4:A5", "A6:C6"] {
        assert!(xml.contains(&format!("mergeCell ref=\"{r}\"")), "{r}");
    }
    let book = part(&bytes, "xl/workbook.xml");
    assert!(book.contains("Print_Titles") && book.contains("$1:$3"));
    let styles = part(&bytes, "xl/styles.xml");
    for token in [
        "FF183852",
        "FFF0FFDA",
        "FFBCCADA",
        "FFE8EFF9",
        "Times New Roman",
        r#"horizontal="right""#,
    ] {
        assert!(styles.contains(token), "отсутствует {token}");
    }
    let shared = part(&bytes, "xl/sharedStrings.xml");
    assert!(shared.contains("<b/>") && shared.contains("<i/>"));
    assert_eq!(shared.matches("Итого").count(), 1);
    assert_eq!(shared.matches("770").count(), 1);
}

#[test]
fn report_workbook_wraps_paragraphs_and_never_uses_unrelated_or_active_content() {
    let body = format!(
        "<p>Второй раздел</p>{ORDERS}<p>{}</p><table><tr><th>Номер</th><th>Текст</th></tr><tr><td>0004</td><td>=1+1</td></tr><tr><td>@имя</td><td>https://example.org/</td></tr></table>",
        "Длинное пояснение к таблице. ".repeat(17)
    );
    let doc = report(&body);
    let bytes = doc.export("xlsx").unwrap();
    let xml = sheet(&bytes);
    assert!(xml.contains(r#"ySplit="1""#));
    assert!(xml.contains(r#"ref="A2:C2""#) && xml.contains(r#"ref="A8:C8""#));
    assert!(!xml.contains("<f>") && !xml.contains("hyperlink") && !xml.contains("autoFilter"));
    let parsed = roxmltree::Document::parse(&xml).unwrap();
    let long = parsed
        .descendants()
        .find(|n| n.has_tag_name("row") && n.attribute("r") == Some("8"))
        .unwrap();
    assert!(long.attribute("ht").unwrap().parse::<f64>().unwrap() > 60.);
    let shared = part(&bytes, "xl/sharedStrings.xml");
    for text in ["=1+1", "0004", "@имя", "https://example.org/"] {
        assert_eq!(shared.matches(text).count(), 1);
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    assert!(zip.by_name("xl/worksheets/_rels/sheet1.xml.rels").is_err());
    let titles = part(&bytes, "xl/workbook.xml");
    assert!(titles.contains("$1:$1"));
}

#[test]
fn malformed_report_ranges_stop_before_the_sheet_is_written() {
    for area in [
        MergedCell {
            row: 0,
            column: 0,
            rows: 2,
            columns: 1,
        },
        MergedCell {
            row: 3,
            column: 0,
            rows: 4,
            columns: 1,
        },
        MergedCell {
            row: 4,
            column: 1,
            rows: 1,
            columns: usize::MAX,
        },
        MergedCell {
            row: 4,
            column: 1,
            rows: 0,
            columns: 1,
        },
    ] {
        let mut doc = report(ORDERS);
        let Block::Table(t) = &mut doc.blocks[0] else {
            panic!()
        };
        t.merged.push(area);
        assert!(doc.export("xlsx").is_err());
    }
}

#[test]
fn report_markup_keeps_inline_emphasis_on_exact_runs_through_nested_cells_and_lists() {
    let doc = report(
        r#"<p>  <b>Дата</b> и текст</p>
        <ol start="4"><li><em>Новый</em> пункт</li></ol>
        <table><caption>Отчёт <del>старый</del></caption>
        <tr><th>Текст</th><th>Далее</th></tr>
        <tr><td>   <strong>Вес <i>кг</i></strong> <u>нетто</u> &lt;s&gt; как текст </td>
            <td><i>Черновик</td></tr>
        <tr><td>Без выделения</td>
            <td>Перед <b>таблицей</b><table><tr><td>Цена <i>12</i></td></tr></table>После <s>правки</s></td></tr></table>"#,
    );
    let html = doc.html();
    for span in [
        "<b>Дата</b> и текст",
        "4. <i>Новый</i> пункт",
        "Отчёт <s>старый</s>",
        "<b>Вес </b><b><i>кг</i></b> <u>нетто</u> &lt;s&gt; как текст",
        "<i>Черновик</i>",
        "Перед <b>таблицей</b>",
        "Цена <i>12</i>",
        "После <s>правки</s>",
    ] {
        assert!(html.contains(span), "пропуск {span} в {html}");
    }
    assert!(html.contains("Без выделения") && !html.contains("<i>Без выделения"));
    let word = part(&doc.export("docx").unwrap(), "word/document.xml");
    for flag in ["<w:b/>", "<w:i/>", "<w:u ", "<w:strike/>"] {
        assert!(word.contains(flag), "{flag}");
    }
    let book = doc.export("xlsx").unwrap();
    let shared = part(&book, "xl/sharedStrings.xml");
    for token in ["<b/>", "<i/>", "<strike/>", "<u/>", "Черновик", "нетто"] {
        assert!(shared.contains(token), "{token}");
    }
    let csv = String::from_utf8(doc.export("csv").unwrap()).unwrap();
    assert!(csv.contains("Вес кг нетто <s> как текст"));
    assert!(!csv.contains("<i>") && !csv.contains("<b>"));
    assert!(!doc.pages().unwrap().is_empty());
}

#[test]
fn excel_refuses_overlong_cells_including_supplementary_characters() {
    for s in ["Я".repeat(32_768), "🚚".repeat(16_384)] {
        let doc = report(&format!("<p>{s}</p>"));
        let err = doc.export("xlsx").unwrap_err().to_string();
        assert!(err.contains("32 767"), "{err}");
    }
    let doc = report(&format!("<p>{}</p>", "<i>а</i>б".repeat(2050)));
    let err = doc.export("xlsx").unwrap_err().to_string();
    assert!(err.contains("смен оформления"), "{err}");
}
