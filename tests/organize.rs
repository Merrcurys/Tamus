use std::collections::BTreeSet;
use tamus::{Notation, Point, Project, editing::Session};

#[test]
fn nested_model_tree_survives_rsf_and_directory() {
    let mut p = Project::demo();
    let first = p.models[0].root;
    let second = p.add_model("Бюджет", Notation::Dfd).unwrap();
    let third = p.add_model("Договоры", Notation::Dfds).unwrap();
    let a = p.add_model_folder(-1, "Коммерческий отдел").unwrap();
    let b = p.add_model_folder(a, "Документы").unwrap();
    p.move_model_entry(third, b, 0).unwrap();
    p.move_model_entry(first, a, 0).unwrap();
    p.move_model_entry(a, -1, 0).unwrap();
    assert!(p.move_model_entry(a, b, 0).is_err());
    assert!(p.move_model_entry(a, second, 0).is_err());
    assert!(p.delete_model_entry(a).is_err());
    assert!(p.delete_model_entry(first).is_err());
    assert!(p.add_model_folder(-1, "Договоры").is_err());
    let keys = |p: &Project| {
        p.model_tree()
            .into_iter()
            .map(|e| (e.key, e.depth))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        keys(&p),
        [(a, 0), (first, 1), (b, 1), (third, 2), (second, 0)]
    );
    assert_eq!(
        p.selected_models("Коммерческий отдел").unwrap(),
        BTreeSet::from([first, third])
    );
    assert_eq!(
        p.selected_models("Документы|Бюджет").unwrap(),
        BTreeSet::from([third, second])
    );
    assert_eq!(p.selected_models("[ALL MODELS]").unwrap().len(), 3);
    assert!(p.selected_models("Упразднён").is_err());
    let before = p.rsf().unwrap();
    let copy = Project::from_rsf(&before).unwrap();
    assert_eq!(before, copy.rsf().unwrap());
    assert_eq!(copy.model_tree(), p.model_tree());
    assert_eq!(
        copy.models.iter().map(|m| m.root).collect::<Vec<_>>(),
        [first, third, second]
    );
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Отделы.ramus");
    copy.write_directory(&path).unwrap();
    let mut copy = Project::open(&path).unwrap();
    assert_eq!(copy.model_tree(), p.model_tree());
    copy.delete_model_entry(third).unwrap();
    copy.delete_model_entry(b).unwrap();
    let copy = Project::from_rsf(&copy.rsf().unwrap()).unwrap();
    assert_eq!(keys(&copy), [(a, 0), (first, 1), (second, 0)]);
    assert!(copy.db.element(third).is_none());
    assert_eq!(copy.catalogs().len(), 0);
}

#[test]
fn transient_model_removal_and_undo() {
    let p = Project::new("Запасная модель", Notation::Dfd);
    let id = p.models[0].root;
    let mut s = Session::new(p, false);
    s.edit("Удалить", |p| p.delete_model_entry(id)).unwrap();
    assert!(s.page().is_none());
    let empty = Project::from_rsf(&s.project().rsf().unwrap()).unwrap();
    assert!(
        empty.model_tree().is_empty() && empty.models.is_empty() && empty.catalogs().is_empty()
    );
    assert!(empty.db.element(id).is_none());
    assert!(s.undo());
    assert_eq!(s.page_id(), id);
    assert_eq!(s.model().unwrap().name, "Запасная модель");
    let other = s
        .edit("Модель", |p| p.add_model("Оставить", Notation::Idef0))
        .unwrap();
    s.edit("Удалить", |p| p.delete_model_entry(id)).unwrap();
    assert_eq!(s.page_id(), other);
    assert!(s.undo() && s.redo());
    assert_eq!(s.page_id(), other);
}

#[test]
fn edits_from_function_grid_and_named_report_groups() {
    let mut p = Project::new("Цех.1", Notation::Idef0);
    let root = p.models[0].root;
    let q = p.models[0].qualifier;
    let folder = p.add_model_folder(-1, "Завод").unwrap();
    p.move_model_entry(root, folder, 0).unwrap();
    let id = p
        .add_block(root, Point::new(300., 200.), "Задание", 3)
        .unwrap();
    p.materialize().unwrap();
    let name = p.db.qualifier(q).unwrap().id("ATTRIBUTE_FOR_NAME");
    let cost = p.add_column(q, "Расходы", "Double", -1).unwrap();
    p.set_user_cell(id, cost, "245,50").unwrap();
    p.set_user_cell(id, name, "Изготовить деталь").unwrap();
    assert_eq!(
        p.page(root).unwrap().block(id).unwrap().name,
        "Изготовить деталь"
    );
    let mut t = p.standard_report(q).unwrap();
    t.props.set("ReportFunction", "Завод");
    let r = p.add_report(-1, "Смета", &t).unwrap();
    let html = p.generate_report(r, &[]).unwrap().html();
    assert!(html.contains("245.5"));
    p.rename_model_entry(folder, "Фабрика").unwrap();
    p.rename_model_entry(root, "Цех [2]").unwrap();
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(
        p.db.report_template(r).unwrap().props.get("ReportFunction"),
        "Фабрика"
    );
    assert_eq!(html, p.generate_report(r, &[]).unwrap().html());
    assert_eq!(p.db.cell(id, cost), "245.5");
    assert_eq!(p.models[0].name, "Цех [2]");
    assert_eq!(
        p.page(root).unwrap().block(id).unwrap().name,
        "Изготовить деталь"
    );
}

#[test]
fn catalog_rename_keeps_template_references() {
    let mut p = Project::empty();
    let q = p.add_catalog("Категории").unwrap();
    p.add_item(q, -1, "Кирпич").unwrap();
    let t = p.standard_report(q).unwrap();
    let id = p.add_report(-1, "Отчёт", &t).unwrap();
    p.rename_catalog(q, "Полка.1").unwrap();
    assert!(
        p.generate_report(id, &[])
            .unwrap()
            .html()
            .contains("Кирпич")
    );
}

#[test]
#[ignore = "Учебный проект из соседнего репозитория Ramus"]
fn legacy_without_model_tree_is_upgraded_on_edit() {
    let mut p = Project::open(std::path::Path::new(
        "../ramus/dest/doc/ru/Model example.rsf",
    ))
    .unwrap();
    let root = p.models[0].root;
    assert_eq!(p.db.system("F_MODEL_TREE"), -1);
    let id = p
        .add_block(root, Point::new(70., 70.), "Другой", 3)
        .unwrap();
    p.materialize().unwrap();
    let tree = p.db.system("F_MODEL_TREE");
    assert!(tree >= 0);
    assert_eq!(p.db.items(tree).len(), 1);
    let new = p.add_model("Бюджет", Notation::Dfd).unwrap();
    assert_ne!(new, id);
    let folder = p.add_model_folder(-1, "Учебные").unwrap();
    p.move_model_entry(root, folder, 0).unwrap();
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(p.models[0].root, new);
    assert_eq!(p.model_tree().len(), 3);
    assert_eq!(p.db.items(tree).len(), 3);
    assert!(p.page(root).unwrap().block(id).is_some());
}
