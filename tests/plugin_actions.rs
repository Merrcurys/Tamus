//! Small, repeatable behavioral checks for the action inventory. These go
//! through Tamus' real project, history, file exchange and rendering paths.
use tamus::{
    Id, Notation, Point, Project,
    editing::Session,
    report::{Column, Section, Template},
};

#[test]
fn report_component_editing_survives_save_undo_and_template_exchange() {
    let mut p = Project::empty();
    let q = p.add_catalog("Этапы").unwrap();
    let cost = p.add_column(q, "Стоимость", "Long", -1).unwrap();
    let item = p.add_item(q, -1, "Раскрой").unwrap();
    p.db.set_cell(item, cost, "247").unwrap();
    let mut t = Template::new(q, "[ALL MODELS]");
    t.sections.push(Section::label("Согласование"));
    t.sections.push(Section::table(
        "Этапы",
        vec![Column::new("Название", "[Этапы.Название]")],
    ));
    let r = p.add_report(-1, "Заказ", &t).unwrap();
    let mut doc = Session::new(p, true);
    let Section::Table { columns, .. } = &mut t.sections[1] else {
        unreachable!()
    };
    columns.push(Column::new("Сумма", "[Этапы.Стоимость]"));
    doc.edit("Добавить столбец", |p| {
        p.set_report(r, "Заказ", &t)
    })
    .unwrap();
    let full = doc.project().generate_report(r, &[]).unwrap().html();
    assert!(full.contains("Согласование") && full.contains("Раскрой") && full.contains("247"));
    let mut compact = t.clone();
    compact.sections.remove(0);
    let Section::Table { columns, .. } = &mut compact.sections[0] else {
        unreachable!()
    };
    columns.remove(1);
    doc.edit("Убрать надпись и столбец", |p| {
        p.set_report(r, "Заказ", &compact)
    })
    .unwrap();
    let saved = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
    let markup = saved.generate_report(r, &[]).unwrap().html();
    assert!(
        markup.contains("Раскрой") && !markup.contains("Согласование") && !markup.contains(">247<")
    );
    assert_eq!(
        Template::parse(saved.db.report_xml(r).unwrap()).unwrap(),
        compact
    );
    assert!(doc.undo());
    assert_eq!(doc.project().db.report_template(r).unwrap(), t);
    assert!(doc.redo());
    assert_eq!(doc.project().db.report_template(r).unwrap(), compact);
}

#[test]
fn report_source_exchange_preserves_unicode_and_escaped_values() {
    let mut p = Project::empty();
    let q = p.add_catalog("Заявки").unwrap();
    p.add_item(q, -1, "Счёт <А> & Б").unwrap();
    let src = "<p>Получено</p>\n<%= data.getRows(\"Заявки\").next().getName() %>\n";
    let r = p.add_jssp(-1, "Входящие", src, Some(q), false).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Заявки.jssp");
    std::fs::write(&path, p.db.jssp(r).unwrap().as_bytes()).unwrap();
    let body = std::fs::read_to_string(path).unwrap();
    let new = p.add_jssp(-1, "Копия", &body, Some(q), false).unwrap();
    p.delete_report(r).unwrap();
    let restored = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(restored.db.jssp(new).unwrap(), src);
    let html = restored.generate_report(new, &[]).unwrap().html();
    assert!(
        html.contains("Получено") && html.contains("Счёт &lt;А&gt; &amp; Б"),
        "{html}"
    );
}

#[test]
fn switch_models_and_edit_both_without_losing_their_original_diagrams() {
    let mut p = Project::new("Склад", Notation::Idef0);
    let one = p.models[0].root;
    let two = p.add_model("Бюджет", Notation::Dfd).unwrap();
    let mut doc = Session::new(p, true);
    let mut originals = Vec::new();
    for (sheet, label) in [(two, "Распределить"), (one, "Принять")] {
        assert!(doc.navigate(sheet));
        assert_eq!(doc.model().unwrap().root, sheet);
        let id = doc
            .edit("Процесс", |p| {
                p.add_block(sheet, Point::new(280., 185.), label, 3)
            })
            .unwrap();
        originals.push((sheet, id, label));
    }
    assert!(!doc.navigate(-1));
    assert_eq!(doc.page_id(), one);
    let saved = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
    for (sheet, id, label) in originals {
        assert!(doc.navigate(sheet));
        assert_eq!(doc.page().unwrap().block(id).unwrap().name, label);
        assert_eq!(saved.page(sheet).unwrap().block(id).unwrap().name, label);
    }
}

#[test]
fn reordering_fields_changes_only_the_chosen_classifier_and_survives_reload() {
    let mut p = Project::empty();
    let qa = p.add_catalog("Заказы").unwrap();
    let qb = p.add_catalog("Входящие").unwrap();
    let ids = ["Вес", "Длина", "Ширина"].map(|s| p.add_column(qa, s, "Long", -1).unwrap());
    assert_eq!(p.db.share_attributes(&ids, &[qb]).unwrap(), 3);
    let row = p.add_item(qa, -1, "Товар").unwrap();
    p.db.set_cell(row, ids[1], "35").unwrap();
    fn fields(p: &Project, q: Id) -> Vec<Id> {
        p.db.columns(q).iter().map(|r| r.attr()).collect()
    }
    let old = fields(&p, qa);
    let shared = fields(&p, qb);
    let mut new = old.clone();
    let i = new.iter().position(|a| *a == ids[1]).unwrap();
    new.swap(i, i - 1);
    p.db.set_column_order(qa, &new).unwrap();
    let mut copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(fields(&copy, qa), new);
    assert_eq!(fields(&copy, qb), shared);
    assert_eq!(copy.db.cell(row, ids[1]), "35");
    assert!(copy.db.set_column_order(qa, &new[..i]).is_err());
    assert_eq!(fields(&copy, qa), new);
    copy.db.set_column_order(qa, &old).unwrap();
    assert_eq!(fields(&copy, qa), old);
    assert_eq!(fields(&copy, qb), shared);
}
