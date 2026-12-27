use super::*;
use egui::{Event, Modifiers, RawInput};
struct Demo {
    e: Editor,
    q: Id,
    item: Id,
    second: Id,
    third: Id,
    link: Id,
    fields: [Id; 8],
}
fn demo() -> Demo {
    let mut p = Project::demo();
    let q = p.add_catalog("Каталог услуг").unwrap();
    let district = p.add_catalog("Регионы").unwrap();
    let link = p.add_item(district, -1, "Уральский округ").unwrap();
    let item = p.add_item(q, -1, "Стандартный заказ").unwrap();
    let second = p.add_item(q, -1, "Возврат").unwrap();
    let third = p.add_item(q, -1, "Срочный заказ").unwrap();
    let a = p.add_column(q, "Условия", "HTMLText", -1).unwrap();
    let b = p.add_column(q, "Тариф", "Price", -1).unwrap();
    let c = p.add_column(q, "Примечание", "Text", -1).unwrap();
    let d = p.add_column(q, "Доставка", "Boolean", -1).unwrap();
    let l = p
        .add_column(q, "Территория", "OtherElement", district)
        .unwrap();
    let f = p.add_column(q, "Бланк", "File", -1).unwrap();
    let t = p.add_column(q, "Пункты отправки", "Table", -1).unwrap();
    let g = p.add_column(q, "Со скидкой", "Double", -1).unwrap();
    p.db.set_cell(item, a, "<b>Приём</b> с 9 часов").unwrap();
    p.db.set_price(item, b, "2025-11-24", 450.).unwrap();
    p.db.set_cell(item, d, "Нет").unwrap();
    p.db.set_cell(item, l, &format!("#{link}")).unwrap();
    p.db.attach_file(item, f, "Письмо.txt", b"doc".to_vec())
        .unwrap();
    p.set_formula(
        Target::Column {
            qualifier: q,
            attribute: g,
        },
        "[Тариф]*0.9",
        true,
    )
    .unwrap();
    let mut e = Editor::new(Preferences::default());
    e.doc = Session::new(p, true);
    e.switch(View::Catalog);
    e.select_data_source(q);
    e.catalog.item = item;
    Demo {
        e,
        q,
        item,
        second,
        third,
        link,
        fields: [a, b, c, d, l, f, t, g],
    }
}
fn key(e: &mut Editor, ctx: &Context, key: Key) {
    for pressed in [true, false] {
        let data = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(840., 590.))),
            focused: true,
            events: vec![Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(data, |ctx| e.frame(ctx));
    }
}
#[test]
fn view_uses_cell_display_values_and_counts_missing_table_rows_but_not_false_as_empty() {
    let Demo {
        mut e,
        q,
        item,
        link,
        fields: [a, b, c, d, l, f, t, g],
        ..
    } = demo();
    let old = e.project().rsf().unwrap();
    e.open_card(item);
    let card = e.catalog.card.as_mut().unwrap();
    let data = card.refresh(&e.doc.project().db, e.doc.revision(), q, item);
    let field = |id| data.rows.iter().find(|r| r.attr == id).unwrap();
    assert_eq!(field(a).value, "Приём с 9 часов");
    assert_eq!(field(b).value, "450");
    assert!(field(c).empty && field(t).empty);
    assert!(!field(d).empty);
    assert_eq!(field(l).linked, Some(link));
    assert_eq!(field(f).value, "Письмо.txt");
    assert_eq!(field(g).value, "405");
    assert!(matches!(field(g).formula, Some((Target::Column { .. }, _))));
    assert_eq!(data.count, 7);
    card.place.search = "ПРИЁМ".into();
    card.refresh(&e.doc.project().db, e.doc.revision(), q, item);
    assert_eq!(card.place.field, Some(a));
    card.place.search.clear();
    card.place.filter = Filter::Empty;
    let data = card.refresh(&e.doc.project().db, e.doc.revision(), q, item);
    assert_eq!(data.shown.len(), 2);
    assert_eq!(card.place.field, Some(c));
    e.card_action(Action::Close);
    assert!(e.catalog.card.is_none() && !e.doc.dirty() && !e.doc.undo());
    assert_eq!(e.project().rsf().unwrap(), old);
}
#[test]
fn keyboard_stays_in_the_visible_order_and_keeps_table_search_when_the_card_closes() {
    let Demo {
        mut e, item, third, ..
    } = demo();
    let ctx = Context::default();
    theme::install(&ctx);
    e.catalog.filter = "заказ".into();
    key(&mut e, &ctx, Key::F3);
    assert!(e.catalog.card.is_some());
    key(&mut e, &ctx, Key::PageDown);
    assert_eq!(e.catalog.item, third);
    key(&mut e, &ctx, Key::PageDown);
    assert_eq!(e.catalog.item, third);
    key(&mut e, &ctx, Key::PageUp);
    assert_eq!(e.catalog.item, item);
    key(&mut e, &ctx, Key::ArrowDown);
    key(&mut e, &ctx, Key::Enter);
    assert!(matches!(e.dialog, Some(Dialog::Description(_))));
    key(&mut e, &ctx, Key::Escape);
    assert!(e.dialog.is_none() && e.catalog.card.is_some());
    key(&mut e, &ctx, Key::ArrowDown);
    key(&mut e, &ctx, Key::F2);
    assert!(matches!(e.dialog, Some(Dialog::Prices(_))));
    e.dialog = None;
    key(&mut e, &ctx, Key::Escape);
    assert!(e.catalog.card.is_none());
    assert_eq!(e.catalog.filter, "заказ");
    assert_eq!(e.catalog.item, item);
    assert!(!e.doc.dirty());
}
#[test]
fn following_a_link_and_visiting_a_nested_table_keeps_a_return_path() {
    let Demo {
        mut e,
        q,
        item,
        fields: [_, _, _, _, l, _, t, _],
        link,
        ..
    } = demo();
    e.catalog.filter = "заказ".into();
    e.open_card(item);
    let state = &mut e.catalog.card.as_mut().unwrap().place;
    state.field = Some(l);
    state.search = "территория".into();
    e.card_action(Action::Link(link));
    assert_eq!(e.catalog.item, link);
    assert_ne!(e.catalog.q, q);
    assert!(e.catalog.card.is_some());
    e.navigate_history(false);
    assert_eq!(e.catalog.item, item);
    assert_eq!(e.catalog.filter, "заказ");
    assert_eq!(e.catalog.record_place().unwrap().search, "территория");
    e.card_action(Action::Cell(t));
    assert_eq!(e.catalog.nested, Some((item, t)));
    e.navigate_history(false);
    assert!(e.catalog.nested.is_none());
    assert_eq!(e.catalog.record_place().unwrap().field, Some(l));
    assert_eq!(e.catalog.item, item);
    assert!(!e.doc.dirty());
}
#[test]
fn the_card_reloads_after_undo_and_cannot_edit_an_item_hidden_by_a_filter() {
    let Demo {
        mut e,
        item,
        q,
        fields: [_, _, note, _, _, _, _, _],
        second,
        ..
    } = demo();
    e.catalog.item = second;
    e.catalog.filter = "заказ".into();
    let items = e.record_items();
    e.card_key(Key::F3, &items);
    assert_eq!(e.catalog.item, item);
    e.doc
        .edit("Примечание", |p| {
            p.set_user_cell(item, note, "Подтверждено")
        })
        .unwrap();
    for expected in [false, true] {
        let card = e.catalog.card.as_mut().unwrap();
        let data = card.refresh(&e.doc.project().db, e.doc.revision(), q, item);
        assert_eq!(
            data.rows.iter().find(|f| f.attr == note).unwrap().empty,
            expected
        );
        if !expected {
            e.history(false);
        }
    }
    assert!(e.catalog.card.is_some() && !e.doc.dirty());
}
#[test]
fn opening_a_block_card_and_editing_its_name_refreshes_the_diagram_in_the_same_undo() {
    let mut e = Editor::new(Preferences::default());
    e.request(Request::Demo);
    let page = e.doc.page_id();
    let block = e.doc.page().unwrap().blocks[0].id;
    let old = e.doc.page().unwrap().blocks[0].name.clone();
    e.doc.select(Some(Selection::Block(block)));
    e.open_block_card(page, block);
    assert_eq!(e.view, View::Catalog);
    assert!(e.catalog.card.is_some());
    assert_eq!(e.catalog.item, block);
    let a = e
        .project()
        .db
        .qualifier(e.catalog.q)
        .unwrap()
        .id("ATTRIBUTE_FOR_NAME");
    e.apply_data(&Form::Cell {
        id: block,
        a,
        text: "Новое название".into(),
    });
    assert_eq!(
        e.project().page(page).unwrap().block(block).unwrap().name,
        "Новое название"
    );
    e.navigate_history(false);
    assert_eq!(e.view, View::Diagram);
    assert_eq!(e.doc.selected(), Some(Selection::Block(block)));
    e.history(false);
    assert_eq!(
        e.project().page(page).unwrap().block(block).unwrap().name,
        old
    );
    assert!(!e.doc.dirty());
}
#[test]
fn short_command_enter_commits_the_whole_note_without_an_extra_line() {
    let Demo {
        mut e,
        item,
        fields: [_, _, note, ..],
        ..
    } = demo();
    let ctx = Context::default();
    theme::install(&ctx);
    e.open_card(item);
    e.card_action(Action::Cell(note));
    let value = "Первая\nВторая";
    let Some(Dialog::Data(Form::Cell { text, .. })) = &mut e.dialog else {
        panic!()
    };
    *text = value.into();
    for events in [
        vec![],
        vec![],
        vec![Event::Key {
            key: Key::Enter,
            physical_key: Some(Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }],
    ] {
        let data = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(840., 590.))),
            focused: true,
            events,
            ..Default::default()
        };
        let _ = ctx.run(data, |ctx| e.frame(ctx));
    }
    assert!(e.dialog.is_none() && e.catalog.card.is_some());
    assert_eq!(e.project().db.cell(item, note), value);
    e.history(false);
    assert!(!e.doc.dirty() && e.project().db.cell(item, note).is_empty());
}
