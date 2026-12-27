use super::*;
fn setup() -> (Editor, Draft, Id, Id) {
    let mut p = Project::demo();
    let q = p.add_catalog("Каталог услуг").unwrap();
    let id = p.add_item(q, -1, "Экспресс-доставка").unwrap();
    let a = p.add_column(q, "Тариф", "Price", -1).unwrap();
    let total = p.add_column(q, "Сумма", "Double", -1).unwrap();
    p.db.set_price(id, a, "2026-03-19", 1500.).unwrap();
    p.db.set_price(id, a, "2024-01-03", 1021.).unwrap();
    p.set_formula(
        tamus::formula::Target::Cell {
            element: id,
            attribute: total,
        },
        "[Тариф]*2",
        true,
    )
    .unwrap();
    let mut e = Editor::new(Preferences::default());
    e.doc = Session::new(p, true);
    e.switch(View::Catalog);
    e.select_data_source(q);
    e.edit_cell(id, a);
    let Some(Dialog::Prices(f)) = e.dialog.take() else {
        panic!()
    };
    (e, *f, id, total)
}

#[test]
fn mixed_history_edits_apply_in_one_undo_without_changing_the_date_on_an_amount_edit() {
    let (mut e, mut f, id, total) = setup();
    let old = e.project().rsf().unwrap();
    assert_eq!(f.selected, Some(1));
    assert_eq!(f.fields.day, "19.03.2026");
    assert_eq!(f.fields.amount, "1500");
    assert!(f.chart.available());
    f.fields.amount = "1 750,50".into();
    f.choose(Some(0));
    assert!(!f.error.is_empty());
    assert_eq!(f.selected, Some(1));
    f.record().unwrap();
    assert_eq!(f.history.on("19.03.2026").unwrap(), Some("1750.5"));
    f.choose(Some(0));
    assert!(f.delete().is_err());
    f.remove = true;
    f.delete().unwrap();
    assert_eq!(f.history.rows().len(), 1);
    f.choose(None);
    f.fields.day = "27.12.2026".into();
    f.fields.amount = "1 890".into();
    assert!(f.guard());
    assert_eq!(e.project().rsf().unwrap(), old);
    f.apply(&mut e.doc).unwrap();
    assert_eq!(e.project().db.cell(id, total), "3780");
    let new = e.project().rsf().unwrap();
    assert_ne!(old, new);
    assert!(e.doc.undo());
    assert_eq!(e.project().rsf().unwrap(), old);
    assert!(e.doc.redo());
    assert_eq!(e.project().rsf().unwrap(), new);
}

#[test]
fn invalid_drafts_are_editable_and_the_previous_document_is_not_replaced() {
    let (mut e, mut f, id, total) = setup();
    assert!(!f.guard());
    f.apply(&mut e.doc).unwrap();
    assert!(!e.doc.undo());
    f.fields.day = "02.15.2026".into();
    assert!(f.apply(&mut e.doc).is_err());
    assert!(f.guard());
    assert_eq!(f.fields.day, "02.15.2026");
    f.reset(f.selected);
    assert!(!f.guard());
    f.fields.amount = "".into();
    assert!(f.apply(&mut e.doc).is_err());
    assert!(!e.doc.undo());
    assert_eq!(e.project().db.cell(id, total), "3000");
    f.fields.amount = "2590".into();
    e.doc.edit("Создать", |p| p.add_catalog("Кассы")).unwrap();
    assert!(f.apply(&mut e.doc).is_err());
    assert_eq!(e.project().db.cell(id, total), "3000");
}

#[test]
fn format_ruble_or_unitless_prices_without_assuming_the_currency() {
    assert_eq!(amount("-12000.75"), "−12\u{a0}000,75");
    assert_eq!(amount("1450.0"), "1\u{a0}450,00");
    assert_eq!(amount("20071.260000000002"), "20\u{a0}071,26");
    assert_eq!(amount("1e8"), "1e8");
}
