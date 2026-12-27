use super::*;
fn sample() -> (Session, Id, Id, Id, Id) {
    let mut p = Project::demo();
    let arrow = &p.page(p.models[0].root).unwrap().arrows[0];
    let (a, s) = (arrow.id, arrow.stream);
    let invoices = p.add_catalog("Реестр счетов").unwrap();
    let buyer = p.add_item(invoices, -1, "Заказ").unwrap();
    let first = p.add_item(invoices, buyer, "Счёт").unwrap();
    let second = p.add_item(invoices, -1, "Счёт").unwrap();
    let no = p.add_column(invoices, "Номер", "Text", -1).unwrap();
    p.db.set_cell(first, no, "АВ-73").unwrap();
    p.db.set_cell(second, no, "БВ-17").unwrap();
    let clients = p.add_catalog("Клиенты").unwrap();
    let one = p.add_item(clients, -1, "ЗАО «Гранит»").unwrap();
    p.set_stream_items(s, &[(second, "03|В работе".into()), (one, "".into())], true)
        .unwrap();
    (Session::new(p, true), a, invoices, first, second)
}
fn search(d: &mut Draft, text: &str) -> Vec<StreamSource> {
    d.query = text.into();
    d.filter();
    d.visible
        .iter()
        .map(|&i| d.entries[i].source.clone())
        .collect()
}
#[test]
fn identify_homonyms_by_number_parent_and_column_while_filters_keep_the_selection() {
    use StreamSource::Record;
    let (doc, sector, q, first, second) = sample();
    let mut d = Draft::new(&doc, sector).unwrap();
    assert_eq!(
        search(&mut d, "Счет"),
        [
            StreamSource::Catalog(q),
            Record(doc.project().db.parent(first)),
            Record(first),
            Record(second)
        ]
    );
    assert_eq!(search(&mut d, "СчЁт АВ-73"), [Record(first)]);
    assert_eq!(search(&mut d, "БВ-17"), [Record(second)]);
    assert_eq!(search(&mut d, "Заказ АВ-73"), [Record(first)]);
    assert_eq!(search(&mut d, &format!("#{second}")), [Record(second)]);
    d.group = Some(q);
    assert!(search(&mut d, "Гранит").is_empty());
    assert_eq!(d.lines.len(), 2);
    assert!(!d.guard());
    assert!(!doc.dirty());
}
#[test]
fn creation_and_links_are_one_undo_without_reserving_an_element_on_cancel() {
    let (mut doc, sector, q, first, second) = sample();
    let before = doc.project().rsf().unwrap();
    let mut d = Draft::new(&doc, sector).unwrap();
    assert_eq!(d.preview(), "Счёт (В работе);\nЗАО «Гранит»");
    d.group = Some(q);
    assert!(search(&mut d, "Платёжное поручение").is_empty());
    d.begin_create();
    assert!(d.guard());
    assert!(d.apply(&mut doc).is_err());
    d.create.as_mut().unwrap().parent = first;
    d.insert_new();
    d.lines[2].status = "Выполнено".into();
    assert_eq!(doc.project().rsf().unwrap(), before);
    d.toggle(d.lines[0].entry);
    search(&mut d, &format!("#{second}"));
    d.toggle(d.visible[0]);
    d.order();
    let expected = "Счёт (В работе);\nЗАО «Гранит»;\nПлатёжное поручение (Выполнено)";
    assert_eq!(d.preview(), expected);
    d.apply(&mut doc).unwrap();
    let modified = doc.project().rsf().unwrap();
    let saved = Project::from_rsf(&modified).unwrap();
    let new_id = saved.db.children(q, first)[0];
    assert_eq!(saved.db.label(new_id), "Платёжное поручение");
    assert_eq!(saved.db.stream_items(d.stream)[0].1, "03|В работе");
    assert_eq!(
        saved.page(d.page).unwrap().arrow(sector).unwrap().name,
        expected
    );
    assert!(doc.undo());
    assert_eq!(doc.project().rsf().unwrap(), before);
    assert!(!doc.dirty());
    assert!(doc.redo());
    assert_eq!(doc.project().rsf().unwrap(), modified);
    assert!(d.apply(&mut doc).is_err());
}
#[test]
fn segment_specific_name_does_not_replace_the_shared_caption() {
    let (mut doc, sector, _, _, _) = sample();
    let page = doc.page_id();
    doc.edit("Локальная подпись", |p| {
        let a = p
            .page_mut(page)
            .unwrap()
            .arrows
            .iter_mut()
            .find(|r| r.id == sector)
            .unwrap();
        a.derived = false;
        a.alternative = true;
        a.name = "Локальный текст".into();
        Ok(())
    })
    .unwrap();
    let mut d = Draft::new(&doc, sector).unwrap();
    assert!(d.local && d.auto);
    d.lines[0].status = "Оплачен".into();
    d.apply(&mut doc).unwrap();
    let saved = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
    let a = saved.page(page).unwrap().arrow(sector).unwrap();
    assert_eq!(a.name, "Локальный текст");
    assert!(a.alternative && !a.derived);
    let b = saved.models[0]
        .pages
        .values()
        .flat_map(|d| &d.arrows)
        .find(|r| r.stream == a.stream && !r.alternative)
        .unwrap();
    assert_eq!(b.name, d.preview());
    assert!(b.derived);
}
#[test]
fn disabled_automatic_caption_freezes_the_displayed_name_without_deleting_rows() {
    let (mut doc, sector, q, _, _) = sample();
    let mut d = Draft::new(&doc, sector).unwrap();
    let title = d.preview();
    d.auto = false;
    d.lines.clear();
    assert_eq!(d.preview(), title);
    d.apply(&mut doc).unwrap();
    let p = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
    let a = p.page(doc.page_id()).unwrap().arrow(sector).unwrap();
    assert_eq!(a.name, title);
    assert!(!a.derived);
    assert!(p.db.stream_items(a.stream).is_empty());
    assert_eq!(p.db.items(q).len(), 3);
}

#[test]
fn hiding_a_picker_column_preserves_search_and_does_not_change_the_document() {
    let (mut doc, sector, q, first, _) = sample();
    let mut d = Draft::new(&doc, sector).unwrap();
    d.group = Some(q);
    assert_eq!(search(&mut d, "ав-73"), [StreamSource::Record(first)]);
    assert!(d.hint(&d.entries[d.visible[0]]).contains("АВ-73"));
    d.fields.get_mut(&q).unwrap()[0].visible = false;
    assert!(!d.hint(&d.entries[d.visible[0]]).contains("АВ-73"));
    assert_eq!(search(&mut d, "ав-73"), [StreamSource::Record(first)]);
    assert!(!d.guard());
    d.apply(&mut doc).unwrap();
    assert!(!doc.dirty());
    let mut fresh = Draft::new(&doc, sector).unwrap();
    search(&mut fresh, "ав-73");
    assert!(
        fresh
            .hint(&fresh.entries[fresh.visible[0]])
            .contains("АВ-73")
    );
}

#[test]
fn role_picker_cancel_and_undo_preserve_link_and_stream_allocation() {
    let mut p = Project::new("Счета", Notation::Dfds);
    let root = p.models[0].root;
    let process = p
        .add_block(root, Point::new(220., 150.), "Проверка", 1)
        .unwrap();
    let role = p
        .add_block(root, Point::new(430., 250.), "Автор", 1003)
        .unwrap();
    p.set_role_process(root, role, Some(process)).unwrap();
    let q = p.add_catalog("Роли").unwrap();
    let who = p.add_item(q, -1, "Инженер").unwrap();
    let mut doc = Session::new(p, true);
    let mut draft = Draft::for_target(&doc, Target::Role(role)).unwrap();
    assert!(draft.automatic());
    assert_eq!(
        search(&mut draft, "Инженер"),
        vec![StreamSource::Record(who)]
    );
    draft.toggle(draft.visible[0]);
    assert!(draft.guard());
    assert!(!doc.dirty());
    assert_eq!(doc.page().unwrap().block(role).unwrap().link, -1);
    draft.apply(&mut doc).unwrap();
    let link = doc.page().unwrap().block(role).unwrap().link;
    assert!(link >= 0);
    assert_eq!(doc.project().db.stream_items(link), [(who, String::new())]);
    assert!(draft.apply(&mut doc).is_err());
    let saved = Draft::for_target(&doc, Target::Role(role)).unwrap();
    assert_eq!(saved.preview(), "Инженер");
    assert!(!saved.changed());
    assert!(doc.undo());
    assert!(!doc.dirty());
    assert_eq!(doc.page().unwrap().block(role).unwrap().owner, process);
    assert_eq!(doc.page().unwrap().block(role).unwrap().link, -1);
    assert!(doc.project().db.element(link).is_none());
}
