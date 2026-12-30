use std::{collections::BTreeSet, path::Path};
use tamus::{
    Notation, Project,
    chart::{Chart, Kind, Source, layout},
    web::WebOptions,
};

fn links(html: &str) -> usize {
    let mut ids = BTreeSet::new();
    for tail in html.split(" id=\"").skip(1) {
        let key = tail.split('"').next().unwrap();
        assert!(ids.insert(key), "Повтор {key}");
    }
    assert!(ids.contains("home") && ids.contains("index") && ids.contains("about"));
    let mut count = 0;
    for tail in html.split(" href=\"").skip(1) {
        let url = tail.split('"').next().unwrap();
        if url.starts_with("data:application/octet-stream;base64,") {
            continue;
        }
        assert!(
            url.starts_with('#') && ids.contains(&url[1..]),
            "Нет перехода {url}"
        );
        count += 1;
    }
    count
}

#[test]
fn offline_project_links_are_complete_and_downloads_are_optional() {
    let mut p = Project::demo();
    let root = p.models[0].root;
    let first = p.models[0].pages[&root].blocks[0].id;
    let stream = p.models[0].pages[&root].arrows[0].stream;
    let f = p.add_model_folder(-1, "Документы & поставки").unwrap();
    p.move_model_entry(root, f, 0).unwrap();
    p.add_model("Стоки", Notation::Dfd).unwrap();
    let q = p.add_catalog("Каталог").unwrap();
    let staff = p.add_catalog("Работники").unwrap();
    let owner = p.add_item(staff, -1, "Ирина").unwrap();
    p.page_mut(root).unwrap().blocks[0].owner = owner;
    let parent = p.add_item(q, -1, "Реестр").unwrap();
    let item = p.add_item(q, parent, "Акт получателя").unwrap();
    let file = p.add_column(q, "Приложение", "File", -1).unwrap();
    let price = p.add_column(q, "Сумма", "Double", -1).unwrap();
    p.db.set_cell(item, price, "350.99").unwrap();
    let name = p.db.qualifier(q).unwrap().id("ATTRIBUTE_FOR_NAME");
    let table = p.add_column(q, "Партии", "Table", -1).unwrap();
    let line = p.add_table_row(item, table).unwrap();
    p.db.set_cell(line, name, "Вторая поставка").unwrap();
    let m = p
        .add_column(q, "Исполнители", "ElementList", staff)
        .unwrap();
    p.db.link(m, item, owner, Some("подписывает")).unwrap();
    p.db.attach_file(item, file, "пример.txt", b"xyz!file".to_vec())
        .unwrap();
    p.db.put_file("user/private.txt", b"EXCLUDED_PRIVATE".to_vec())
        .unwrap();
    p.set_stream_items(stream, &[(item, "00|подготовлен".into())], true)
        .unwrap();
    let report = p
        .add_report(-1, "Сводка", &p.standard_report(q).unwrap())
        .unwrap();
    let chart = p
        .add_chart(
            "Суммы",
            &Chart::new(Kind::Bar, Source::new(&p.db, q).unwrap(), name, vec![price]),
        )
        .unwrap();
    let set = p.add_chart_set("Поступления", &layout(&[chart])).unwrap();
    let html = p.web(Default::default()).unwrap();
    assert!(links(&html) > 75);
    assert!(html.contains("Tamus разработали Безридный Илья и Себежко Александр."));
    for target in [
        format!("page-{root}"),
        format!("page-{first}"),
        format!("item-{first}"),
        format!("flow-{stream}"),
        format!("item-{item}"),
        format!("item-{owner}"),
        format!("catalog-{q}"),
        format!("report-{report}"),
        format!("matrix-{m}"),
        format!("chart-{chart}"),
        format!("chart-{set}"),
    ] {
        assert!(html.contains(&format!("href=\"#{target}\"")), "{target}");
    }
    for value in [
        "Документы &amp; поставки",
        "Вторая поставка",
        "подготовлен",
        "подписывает",
        "Ирина",
        "пример.txt",
        "350.99",
        "Открыть декомпозицию",
    ] {
        assert!(html.contains(value), "{value}");
    }
    assert!(!html.contains("<p class=\"alert\""));
    assert!(!html.contains("<a download="));
    let full = p.web(WebOptions { attachments: true }).unwrap();
    assert_eq!(links(&html), links(&full));
    assert_eq!(
        full.matches(
            r#"download="пример.txt" href="data:application/octet-stream;base64,eHl6IWZpbGU=""#
        )
        .count(),
        1
    );
    assert!(!full.contains("EXCLUDED_PRIVATE") && !full.contains("RVhDTFVERURfUFJJVkFURQ=="));
}

#[test]
fn html_never_activates_content_or_links_from_the_source() {
    let payload = r##"</title><script>1</script><img src="https://invalid.invalid" onerror="exec()"><a href="#bad">"##;
    let mut p = Project::new(payload, Notation::Idef0);
    p.models[0].description = payload.to_string();
    let q = p.add_catalog("Проверка HTML").unwrap();
    let a = p.add_column(q, "Описание", "HTMLText", -1).unwrap();
    let f = p.add_column(q, "Скачать", "File", -1).unwrap();
    let i = p.add_item(q, -1, payload).unwrap();
    p.db.set_cell(
        i,
        a,
        "<body><p>Запись &amp; текст</p><script>forbidden()</script></body>",
    )
    .unwrap();
    p.db.attach_file(i, f, "x\" onclick=\"bad()\".bin", vec![34, 59, 39])
        .unwrap();
    let t = p.standard_report(q).unwrap();
    p.add_report(-1, payload, &t).unwrap();
    let copy = p.web(WebOptions { attachments: true }).unwrap();
    assert!(links(&copy) > 5);
    assert!(copy.contains("script-src 'none'") && copy.contains("default-src 'none'"));
    assert!(copy.contains("Запись &amp; текст"));
    assert!(!copy.contains("forbidden()"));
    for s in [
        "<script",
        "<img",
        "<iframe",
        "<base ",
        "<object",
        " onerror=\"",
        " onclick=\"",
        "<form",
        "javascript:",
        "href=\"#bad\"",
    ] {
        assert!(!copy.contains(s), "{s}");
    }
    assert!(copy.contains("&lt;/title&gt;"));
}

#[test]
fn no_model_or_broken_report_can_still_be_browsed() {
    let mut p = Project::empty();
    assert!(links(&p.web(Default::default()).unwrap()) > 0);
    let q = p.add_catalog("Справочник").unwrap();
    let mut t = p.standard_report(q).unwrap();
    t.props.set("ReportFunction", "Неизвестная модель");
    p.add_report(-1, "Устаревший шаблон", &t).unwrap();
    let html = p.web(Default::default()).unwrap();
    assert!(links(&html) > 5);
    assert!(html.contains("Отчёт недоступен") && html.contains("Справочник"));
}

#[test]
fn original_projects_have_no_missing_links() {
    for file in [
        "ru/Model example.rsf",
        "ru/Пример модели.rsf",
        "en/Enterprise activity.rsf",
    ] {
        let p = Project::open(&Path::new("tests/data/models").join(file)).unwrap();
        let data = p.web(Default::default()).unwrap();
        assert!(links(&data) > 1000);
        let sectors = p.models[0]
            .pages
            .values()
            .map(|d| d.arrows.len())
            .sum::<usize>();
        assert_eq!(data.matches("<polyline class=\"route\"").count(), sectors);
        let blocks = p.models[0]
            .pages
            .values()
            .map(|d| d.blocks.len())
            .sum::<usize>();
        assert_eq!(data.matches("aria-label=\"Блок · ").count(), blocks);
    }
}

#[test]
fn internal_reader_shares_the_offline_export_directory_without_leaking_attachments_or_markup() {
    let mut p = Project::demo();
    p.models[0].project = r#"<article id="index">Тест</article>"#.into();
    let q = p.add_catalog("Руководства").unwrap();
    let i = p.add_item(q, -1, "Образец").unwrap();
    let col = p.add_column(q, "Архив", "File", -1).unwrap();
    p.db.attach_file(i, col, "test.bin", b"1234onlyprivate".to_vec())
        .unwrap();
    let book = p.articles().unwrap();
    let page = format!("page-{}", p.models[0].root);
    assert!(book.get("home").unwrap().contains("&lt;article"));
    assert!(book.get("index").unwrap().contains("Алфавитный указатель"));
    assert!(book.get(&page).unwrap().contains("<svg "));
    assert!(book.get("absent").is_none());
    let html = p.web(Default::default()).unwrap();
    for key in book.keys() {
        let text = book.get(key).unwrap();
        assert_eq!(text.matches("<article ").count(), 1, "{key}");
        assert_eq!(text.matches("</article>").count(), 1, "{key}");
        if key != "home" {
            assert!(html.contains(text), "{key}");
        }
        assert!(!text.contains("data:application") && !text.contains("MTIzNG9ubHlw"));
        for tail in text.split("href=\"#").skip(1) {
            let target = tail.split('"').next().unwrap();
            assert!(book.get(target).is_some(), "broken {key} → {target}");
        }
    }
}
