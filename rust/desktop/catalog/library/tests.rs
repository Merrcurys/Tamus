use super::*;
fn sample() -> (Editor, Id, Id, [Id; 3]) {
    let mut p = Project::demo();
    let a = p.add_catalog("Реестр").unwrap();
    let b = p.add_catalog("Склады").unwrap();
    let row = p.add_item(a, -1, "Образец").unwrap();
    let code = p.add_column(a, "Код", "Text", -1).unwrap();
    p.db.set_cell(row, code, "П1").unwrap();
    let note = p.add_attribute("Примечание", "HTMLText", -1).unwrap();
    let matrix = p.add_column(a, "Места", "ElementList", b).unwrap();
    let mut e = Editor::new(Preferences::default());
    e.doc = Session::new(p, true);
    e.switch(View::Catalog);
    e.select_data_source(a);
    (e, a, b, [code, note, matrix])
}
fn open(e: &mut Editor) -> Box<Draft> {
    e.open_attribute_library();
    match e.dialog.take() {
        Some(Dialog::Attributes(f)) => f,
        _ => panic!(),
    }
}
#[test]
fn filter_sort_and_selection_keep_ids_and_order() {
    let (mut e, a, b, [code, note, matrix]) = sample();
    let mut d = open(&mut e);
    assert_eq!(d.current, a);
    assert_eq!(d.tables.first().unwrap().id, a);
    assert_eq!(d.fields[&matrix].usage.columns.len(), 2);
    d.filter = Filter::Free;
    assert!(d.matches(note, "описание"));
    assert!(!d.matches(code, "код"));
    d.toggle(&e.project().db, note);
    d.toggle(&e.project().db, matrix);
    d.filter = Filter::Attached;
    assert!(d.matches(code, &format!("#{code}")));
    assert!(!d.matches(note, ""));
    d.toggle(&e.project().db, code);
    d.targets.extend([b, a]);
    d.sort(false);
    d.preview(&e.project().db);
    assert_eq!(d.selected, [note, code]);
    assert_eq!(d.preview, Ok(3));
    assert!(d.guard());
    assert!(d.selected.is_empty() && d.targets.is_empty());
    assert!(!d.guard());
    assert!(!e.doc.dirty());
}
#[test]
fn apply_batch_and_undo_work_as_one_action() {
    let (mut e, a, b, [code, note, _]) = sample();
    let mut d = open(&mut e);
    let before = e.project().rsf().unwrap();
    d.targets.extend([a, b]);
    d.toggle(&e.project().db, note);
    d.toggle(&e.project().db, code);
    d.apply(&mut e.doc).unwrap();
    assert_eq!(d.fields[&note].usage.columns.len(), 2);
    assert_eq!(d.fields[&code].usage.columns[&b], 0);
    assert_eq!(d.fields[&code].usage.columns[&a], 1);
    let cols = e.project().db.columns(b);
    assert_eq!(cols[1].get("ATTRIBUTE_TYPE_NAME"), "ElementList");
    assert_eq!([cols[2].attr(), cols[3].attr()], [note, code]);
    assert!(e.doc.undo());
    assert_eq!(e.project().rsf().unwrap(), before);
    assert!(d.request(&e.doc, Action::Detach(b)).is_err());
    assert!(e.doc.redo());
    assert_eq!(e.project().db.columns(b).len(), 4);
}
#[test]
fn free_definition_can_be_created_edited_shared_detached_and_restored() {
    let (mut e, a, _, _) = sample();
    let before = e.project().rsf().unwrap();
    e.new_column(-1, 0);
    let Some(Dialog::Data(mut form)) = e.dialog.take() else {
        panic!()
    };
    let Form::Column { name, .. } = &mut form else {
        panic!()
    };
    *name = "  Адрес  ".into();
    e.apply_data(&form);
    let mut d = open(&mut e);
    let free = *d.fields.iter().find(|(_, f)| f.name == "Адрес").unwrap().0;
    assert!(d.fields[&free].usage.columns.is_empty());
    d.focus = free;
    d.settings(&e.project().db);
    let mut form = d.form.take().unwrap();
    let Form::Attribute { name, .. } = &mut *form else {
        panic!()
    };
    *name = "Адрес склада".into();
    e.apply_data(&form);
    d.reload(&e.doc, free);
    assert_eq!(d.fields[&free].name, "Адрес склада");
    d.toggle(&e.project().db, free);
    d.targets.insert(a);
    d.apply(&mut e.doc).unwrap();
    assert!(d.request(&e.doc, Action::Delete).is_err());
    d.request(&e.doc, Action::Detach(a)).unwrap();
    assert!(d.guard());
    assert!(d.confirm.is_none());
    d.request(&e.doc, Action::Detach(a)).unwrap();
    d.remove(&mut e.doc).unwrap();
    assert!(d.fields.contains_key(&free));
    d.request(&e.doc, Action::Delete).unwrap();
    d.remove(&mut e.doc).unwrap();
    assert!(!d.fields.contains_key(&free));
    for _ in 0..5 {
        assert!(e.doc.undo());
    }
    assert_eq!(e.project().rsf().unwrap(), before);
}
#[test]
fn controls_reject_conflicts_and_protect_values() {
    let (mut e, a, b, [code, note, _]) = sample();
    let mut d = open(&mut e);
    d.focus = code;
    assert!(d.request(&e.doc, Action::Detach(a)).is_err());
    assert!(d.confirm.is_none());
    d.targets.insert(b);
    d.toggle(&e.project().db, note);
    e.doc
        .edit("Создать другое поле", |p| {
            p.add_column(b, "Примечание", "Text", -1)
        })
        .unwrap();
    assert!(d.apply(&mut e.doc).is_err());
    let mut d = open(&mut e);
    d.targets.extend([a, b]);
    d.toggle(&e.project().db, note);
    assert!(d.preview.as_ref().unwrap_err().contains("совпадают"));
    let before = e.project().rsf().unwrap();
    assert!(d.apply(&mut e.doc).is_err());
    assert_eq!(before, e.project().rsf().unwrap());
}
