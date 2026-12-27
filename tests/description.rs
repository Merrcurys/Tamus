use tamus::{
    Project,
    description::{BOLD, Description, ITALIC, STRIKE, UNDERLINE, decode, visible},
    search::{Index, Target},
    tabular::Grid,
    web::WebOptions,
};

#[test]
fn editor_styles_and_character_offsets_round_trip_with_whitespace_and_entities() {
    let mut d = Description::plain("Срок < 5 🍎\nОтправить & проверить\n\n  O'Брайен\t ");
    d.toggle(0..4, BOLD);
    d.toggle(2..7, UNDERLINE);
    d.toggle(9..10, ITALIC | BOLD);
    assert_eq!(d.common_style(0..4), BOLD);
    assert_eq!(d.common_style(2..4), BOLD | UNDERLINE);
    assert_eq!(d.common_style(0..9), 0);
    assert!(d.fragment().contains("&lt;"));
    assert!(d.fragment().contains("<b><i>🍎</i></b>"));
    let html = d.html();
    let loaded = Description::parse(&html).unwrap();
    assert_eq!(loaded, d);
    assert!(!loaded.needs_conversion());
    d.toggle(2..7, UNDERLINE);
    assert_eq!(d.common_style(0..4), BOLD);
    d.replace(0..4, "Платёж", STRIKE);
    assert_eq!(d.common_style(0..6), STRIKE);
    assert_eq!(d.style_at(6), STRIKE);
    d.replace(9..11, "", 0);
    d.toggle(0..usize::MAX, 0);
    assert_eq!(d.runs().count(), 1);
    assert_eq!(Description::parse(&d.html()).unwrap(), d);
}
#[test]
fn forgiving_html_with_browser_only_features_is_previewed_as_content() {
    let source = r#"<html><head><title>не показывать</title><style>body{color:red}</style></head>
        <body onload="bad()"><p>Сумма <b>186</b>&nbsp;руб.<br>Итого &amp; НДС</p>
        <p><span style="font-style: italic; text-decoration: underline;">Закрыто</span></p>
        <ol start="4"><li>Первый<li>Второй</ol><table><tr><th>Товар</th><th>Срок</th></tr>
        <tr><td>Ручка</td><td>Май</td></tr></table><img src="https://invalid.invalid" alt="Фото">
        <script>bad()</script><object>eek</object></body></html>"#;
    let d = Description::parse(source).unwrap();
    assert!(d.needs_conversion());
    assert_eq!(
        d.text(),
        "Сумма 186\u{a0}руб.\nИтого & НДС\nЗакрыто\n4. Первый\n5. Второй\nТовар\tСрок\nРучка\tМай\nФото"
    );
    assert!(
        d.runs()
            .any(|(s, t)| s == ITALIC | UNDERLINE && t.contains("Закрыто"))
    );
    let out = d.html();
    for dangerous in [
        "onload",
        "bad()",
        "eek",
        "invalid.invalid",
        "не показывать",
        "color:red",
        "<script",
        "<object",
        "<img",
    ] {
        assert!(!out.contains(dangerous), "{out}");
    }
    assert_eq!(Description::parse(&out).unwrap().text(), d.text());
}
#[test]
fn malformed_or_huge_input_never_leaks_source_into_the_readable_text() {
    assert_eq!(visible("Текст\nс новой строки"), "Текст\nс новой строки");
    assert_eq!(
        visible("<p>Заявка <B>номер 3<br>на завтра<script>SECRET</script>"),
        "Заявка номер 3\nна завтра"
    );
    assert_eq!(visible("<p>A<script>SECRET<a>tail</a>"), "A");
    assert!(Description::parse(&"<span style='font-weight:bold'>".repeat(300)).is_err());
    assert!(!visible(&"<script>secret".repeat(700000)).contains("secret"));
}
#[test]
fn handle_legacy_pages_without_replacing_unknown_octets() {
    let source = r#"<meta http-equiv="Content-Type" content="text/html; charset=windows-1251"><p>Кириллица</p>"#;
    let (page, _, err) = encoding_rs::WINDOWS_1251.encode(source);
    assert!(!err);
    assert_eq!(visible(&decode(&page).unwrap()), "Кириллица");
    assert_eq!(
        decode(&page).unwrap(),
        source.replace("windows-1251", "utf-8")
    );
    assert_eq!(decode(source.as_bytes()).unwrap(), source);
    let nested = "<META name='value'><meta CHARSET = 'UTF-16LE'><p>utf-16le</p>";
    let bytes = ("\u{feff}".to_owned() + nested)
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    assert_eq!(decode(&bytes).unwrap(), nested.replace("UTF-16LE", "utf-8"));
    let wide = "\u{FEFF}<p>Срок</p>"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    assert_eq!(visible(&decode(&wide).unwrap()), "Срок");
    assert!(decode(&[0xFF, 0x12, 128]).is_err());
}
#[test]
fn visible_description_is_searchable_and_reportable_but_raw_page_is_untouched() {
    let mut p = Project::demo();
    let q = p.add_catalog("Отправления").unwrap();
    let id = p.add_item(q, -1, "МК-16").unwrap();
    let a = p.add_column(q, "О товаре", "HTMLText", -1).unwrap();
    let raw = r#"<html><body onload="neverRun()"><b>Термобумага</b><br>Срок &amp; объём<script>hiddenCode()</script><img src="https://invalid.invalid"></body></html>"#;
    p.db.set_cell(id, a, raw).unwrap();
    let template = p.standard_report(q).unwrap();
    let report = p.add_report(-1, "Партия", &template).unwrap();
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let before = p.rsf().unwrap();
    let text = "Термобумага\nСрок & объём";
    assert_eq!(p.db.cell(id, a), raw);
    assert_eq!(p.db.display_cell(id, a), text);
    assert_eq!(Grid::catalog(&p.db, q).unwrap().rows[0][1], text);
    let search = Index::new(&p);
    let hits = search.search("Термобумага", None);
    assert_eq!(
        search.entries[hits[0].index].target,
        Target::Item {
            qualifier: q,
            item: id
        }
    );
    assert!(search.search("hiddenCode", None).is_empty());
    let web = p.web(WebOptions::default()).unwrap();
    assert!(web.contains("<b>Термобумага</b><br>Срок &amp; объём"));
    for html in [web, p.generate_report(report, &[]).unwrap().html()] {
        assert!(html.contains("Термобумага"));
        for code in ["neverRun", "hiddenCode", "invalid.invalid"] {
            assert!(!html.contains(code));
        }
    }
    assert_eq!(p.rsf().unwrap(), before);
}

#[test]
fn revision_mentions_text_and_still_sees_style_only_changes() {
    let mut p = Project::demo();
    let q = p.add_catalog("Отправления").unwrap();
    let id = p.add_item(q, -1, "МК-16").unwrap();
    let a = p.add_column(q, "О товаре", "HTMLText", -1).unwrap();
    p.db.set_cell(id, a, "<b>Утро</b>").unwrap();
    let mut other = p.clone();
    other.db.set_cell(id, a, "<i>Вечер</i>").unwrap();
    let diff = p.compare(&other).unwrap();
    let note = &diff.changes[0];
    assert_eq!(note.title, "Описание · О товаре");
    let field = note.fields.iter().find(|f| f.name == "Текст").unwrap();
    assert_eq!(field.before.as_deref(), Some("Утро"));
    assert_eq!(field.after.as_deref(), Some("Вечер"));
    other.db.set_cell(id, a, "<i>Утро</i>").unwrap();
    let diff = p.compare(&other).unwrap();
    assert_eq!(diff.changes.len(), 1);
    assert_eq!(diff.changes[0].fields.len(), 1);
}
