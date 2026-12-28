use super::*;
const COMPLEX: &str = r#"<html><body onload="forbidden()"><p>Срок <i>три дня</i>.</p><a href="example">Адрес</a><script>hidden</script></body></html>"#;

pub(super) fn setup(text: &str) -> (Editor, Draft) {
    let mut p = Project::demo();
    let q = p.add_catalog("Каталог услуг").unwrap();
    let id = p.add_item(q, -1, "Экспресс-доставка").unwrap();
    let a = p.add_column(q, "Условия", "HTMLText", -1).unwrap();
    if !text.is_empty() {
        p.db.set_cell(id, a, text).unwrap();
    }
    p.db.put_file(
        &format!("elements/{id}/{a}/Core/info.dat"),
        vec![77, 15, 12],
    )
    .unwrap();
    let mut e = Editor::new(Preferences::default());
    e.doc = Session::new(p, true);
    e.switch(View::Catalog);
    e.select_data_source(q);
    e.edit_cell(id, a);
    let Some(Dialog::Description(f)) = e.dialog.take() else {
        panic!()
    };
    (e, *f)
}
#[test]
fn a_complex_page_waits_for_explicit_conversion_and_preserves_every_original_byte_until_an_edit() {
    let (mut e, mut f) = setup(COMPLEX);
    let old = e.project().rsf().unwrap();
    assert_eq!(f.mode, Mode::Preview);
    assert!(!f.field.page().text().contains("hidden"));
    f.change_mode(Mode::Source).unwrap();
    assert_eq!(f.code, COMPLEX);
    f.change_mode(Mode::Edit).unwrap();
    assert_eq!(f.mode, Mode::Preview);
    assert_eq!(f.confirm, Some(Confirm::Convert));
    assert!(f.guard());
    assert!(!f.guard());
    f.converted = true;
    f.change_mode(Mode::Edit).unwrap();
    assert_eq!(f.mode, Mode::Edit);
    assert!(!f.dirty());
    f.apply(&mut e.doc).unwrap();
    assert!(!e.doc.undo());
    assert_eq!(e.project().rsf().unwrap(), old);
    f.change_mode(Mode::Source).unwrap();
    f.code = f.code.replace("три", "два");
    f.change_mode(Mode::Preview).unwrap();
    assert!(f.field.page().text().contains("два дня"));
    assert!(f.dirty() && !f.converted && f.guard());
    assert_eq!(f.confirm, Some(Confirm::Discard));
    assert!(f.guard());
    f.apply(&mut e.doc).unwrap();
    assert_eq!(
        e.project().db.cell(f.id, f.attr),
        COMPLEX.replace("три", "два")
    );
    assert_eq!(
        e.project()
            .db
            .file(&format!("elements/{}/{}/Core/info.dat", f.id, f.attr))
            .unwrap(),
        [77, 15, 12]
    );
    let new = e.project().rsf().unwrap();
    assert!(e.doc.undo());
    assert_eq!(e.project().rsf().unwrap(), old);
    assert!(e.doc.redo());
    assert_eq!(e.project().rsf().unwrap(), new);
}

#[test]
fn invalid_text_and_stale_drafts_never_overwrite_the_project() {
    let (mut e, mut f) = setup("<p>Без изменений</p>");
    f.change_mode(Mode::Source).unwrap();
    f.code = "<em>".repeat(300);
    assert!(f.change_mode(Mode::Preview).is_err());
    assert_eq!(f.mode, Mode::Source);
    assert!(f.apply(&mut e.doc).is_err());
    assert!(!e.doc.undo());
    f.code = "<b>Доставка</b>".to_owned();
    e.doc.edit("Создать", |p| p.add_catalog("Города")).unwrap();
    assert!(f.apply(&mut e.doc).is_err());
    assert_eq!(e.project().db.cell(f.id, f.attr), "<p>Без изменений</p>");
}

#[test]
fn import_is_staged_and_text_files_keep_literal_tags_and_line_endings() {
    let (mut e, mut f) = setup(COMPLEX);
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("Мой документ.TXT");
    std::fs::write(&path, "\u{feff}<b>Описание</b> &\r\nСтрока\r\n").unwrap();
    f.load(exchange::read(&path).unwrap()).unwrap();
    assert_eq!(f.mode, Mode::Edit);
    assert_eq!(f.field.page().text(), "<b>Описание</b> &\nСтрока\n");
    assert_eq!(f.field.page().style_at(0), 0);
    assert_eq!(e.project().db.cell(f.id, f.attr), COMPLEX);
    assert!(f.guard());
    assert!(f.guard());
    assert!(exchange::read(&path.with_extension("exe")).is_err());
    std::fs::write(&path, b"foo\0bar").unwrap();
    assert!(exchange::read(&path).is_err());
    let path = path.with_extension("html");
    std::fs::write(&path, "<p><b>Готово</b></p>").unwrap();
    f.load(exchange::read(&path).unwrap()).unwrap();
    assert_eq!(f.field.page().style_at(0), BOLD);
    f.apply(&mut e.doc).unwrap();
    assert_eq!(e.project().db.cell(f.id, f.attr), "<p><b>Готово</b></p>");
}

#[test]
fn export_is_passive_and_never_uses_an_outdated_view() {
    let (e, mut f) = setup(COMPLEX);
    let markup = String::from_utf8(f.export_data("html").unwrap()).unwrap();
    assert!(markup.contains("<i>три дня</i>"));
    for active in ["onload", "href", "example", "hidden", "forbidden", "script"] {
        assert!(!markup.contains(active));
    }
    f.change_mode(Mode::Source).unwrap();
    f.code = "<p>Условия <b>поставки</b><br>Цена</p>".into();
    assert_eq!(
        f.export_data("txt").unwrap(),
        "Условия поставки\nЦена".as_bytes()
    );
    assert!(f.export_data("docx").unwrap().starts_with(b"PK"));
    assert!(f.export_data("pdf").unwrap().starts_with(b"%PDF-"));
    f.code.clear();
    assert!(f.export_data("txt").is_err());
    assert!(!e.doc.dirty());
}

fn run(e: &mut Editor, ctx: &Context, events: Vec<egui::Event>) {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(820., 560.))),
        focused: true,
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| e.frame(ctx));
}
fn command(key: Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    }
}
fn page(e: &Editor) -> &Description {
    let Some(Dialog::Description(f)) = &e.dialog else {
        panic!()
    };
    f.field.page()
}
#[test]
fn rich_text_shortcuts_undo_and_redo_styles_without_affecting_the_project_until_submit() {
    let (mut e, f) = setup("");
    let (id, attr) = (f.id, f.attr);
    e.dialog = Some(Dialog::Description(Box::new(f)));
    let ctx = Context::default();
    theme::install(&ctx);
    run(&mut e, &ctx, vec![]);
    run(&mut e, &ctx, vec![]);
    run(
        &mut e,
        &ctx,
        vec![egui::Event::Text("Условия поставки".into())],
    );
    assert_eq!(page(&e).text(), "Условия поставки");
    run(&mut e, &ctx, vec![command(Key::A)]);
    run(&mut e, &ctx, vec![command(Key::B)]);
    assert_eq!(page(&e).common_style(0..16), BOLD);
    run(&mut e, &ctx, vec![command(Key::I)]);
    assert_eq!(page(&e).common_style(0..16), BOLD | ITALIC);
    run(&mut e, &ctx, vec![command(Key::Z)]);
    assert_eq!(page(&e).common_style(0..16), BOLD);
    run(&mut e, &ctx, vec![command(Key::Y)]);
    assert_eq!(page(&e).common_style(0..16), BOLD | ITALIC);
    assert!(!e.doc.dirty());
    run(&mut e, &ctx, vec![command(Key::Enter)]);
    assert!(e.dialog.is_none());
    let saved = Description::parse(&e.project().db.cell(id, attr)).unwrap();
    assert_eq!(saved.text(), "Условия поставки");
    assert_eq!(saved.common_style(0..16), BOLD | ITALIC);
    assert!(e.doc.undo());
    assert_eq!(e.project().db.cell(id, attr), "");
    assert!(!e.doc.dirty());
}

fn click(pos: Pos2) -> Vec<egui::Event> {
    let mut events = vec![egui::Event::PointerMoved(pos)];
    for pressed in [true, false] {
        events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
    }
    events
}
#[test]
fn the_html_tab_takes_focus_on_a_short_click_and_keeps_the_draft_on_cancel() {
    let (mut e, f) = setup(COMPLEX);
    let ctx = Context::default();
    theme::install(&ctx);
    e.dialog = Some(Dialog::Description(Box::new(f)));
    for _ in 0..3 {
        run(&mut e, &ctx, vec![]);
    }
    run(&mut e, &ctx, click(pos2(237., 74.)));
    run(&mut e, &ctx, vec![command(Key::A)]);
    run(
        &mut e,
        &ctx,
        vec![egui::Event::Text("<p>Новые условия</p>".into())],
    );
    run(
        &mut e,
        &ctx,
        vec![egui::Event::Key {
            key: Key::Escape,
            physical_key: Some(Key::Escape),
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }],
    );
    let Some(Dialog::Description(f)) = &e.dialog else {
        panic!("Не удалось сохранить черновик")
    };
    assert_eq!(f.mode, Mode::Source);
    assert_eq!(f.code, "<p>Новые условия</p>");
    assert_eq!(f.confirm, Some(Confirm::Discard));
    assert!(!e.doc.dirty());
}
#[test]
fn a_toolbar_button_styles_pasted_text_and_returns_focus_to_the_editor() {
    let (mut e, f) = setup("");
    let ctx = Context::default();
    theme::install(&ctx);
    e.dialog = Some(Dialog::Description(Box::new(f)));
    for _ in 0..3 {
        run(&mut e, &ctx, vec![]);
    }
    run(&mut e, &ctx, click(pos2(60., 108.)));
    run(&mut e, &ctx, vec![egui::Event::Paste("А\r\nБ".into())]);
    assert_eq!(page(&e).text(), "А\nБ");
    assert_eq!(page(&e).common_style(0..3), BOLD);
    run(&mut e, &ctx, vec![command(Key::A)]);
    run(&mut e, &ctx, vec![egui::Event::Cut]);
    assert!(page(&e).text().is_empty());
    run(&mut e, &ctx, vec![command(Key::Z)]);
    assert_eq!(page(&e).common_style(0..3), BOLD);
    assert!(!e.doc.dirty());
}

#[test]
fn importing_a_word_document_replaces_the_draft_only_after_parsing_and_can_be_undone() {
    let (mut e, mut f) = setup(COMPLEX);
    let old = e.project().rsf().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Условия.DOCX");
    let page = Description::parse("<p>Заявки <b>до 14:00</b></p><p>Копия</p>").unwrap();
    let bytes = tamus::report::Document::from_description("Приём", &page)
        .docx()
        .unwrap();
    std::fs::write(&file, b"broken").unwrap();
    assert!(exchange::read(&file).and_then(|s| f.load(s)).is_err());
    assert_eq!(f.value(), COMPLEX);
    std::fs::write(&file, &bytes).unwrap();
    f.load(exchange::read(&file).unwrap()).unwrap();
    assert!(f.dirty());
    assert_eq!(f.field.page().as_ref(), &page);
    assert_eq!(e.project().rsf().unwrap(), old);
    f.apply(&mut e.doc).unwrap();
    assert_eq!(
        Description::parse(&e.project().db.cell(f.id, f.attr)).unwrap(),
        page
    );
    assert!(e.doc.undo());
    assert_eq!(e.project().rsf().unwrap(), old);
}
