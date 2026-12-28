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
fn legacy_without_model_tree_is_upgraded_on_edit() {
    let mut p = Project::open(std::path::Path::new(
        "tests/data/models/ru/Model example.rsf",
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

#[test]
fn legacy_model_rename_preserves_tables_and_restores_all_report_bytes() {
    for (sample, affected) in [
        ("ru/Model example.rsf", 3),
        ("ru/Пример модели.rsf", 3),
        ("en/Enterprise activity.rsf", 2),
    ] {
        let path = std::path::Path::new("tests/data/models").join(sample);
        let source = Project::open(&path).unwrap();
        let mut current = source.clone();
        let m = &source.models[0];
        let root = m.root;
        let old = &m.name;
        let streams = source.db.files().collect::<Vec<_>>();
        let names = source.db.table_names().collect::<Vec<_>>();
        for label in ["Цех №2 & Ж <3", "Экспорт — 東京", old] {
            current.rename_model_entry(root, label).unwrap();
            let saved = current.rsf().unwrap();
            current = Project::from_rsf(&saved).unwrap();
            assert_eq!(current.models[0].name, label);
            assert_eq!(current.model_tree()[0].name, label);
            assert_eq!(
                current.db.table_names().collect::<Vec<_>>(),
                names,
                "{sample}"
            );
            for table in &names {
                if label == old || *table != "qualifiers" {
                    assert_eq!(
                        current.db.rows(table),
                        source.db.rows(table),
                        "{sample} {table}"
                    );
                }
            }
            assert_eq!(current.db.files().count(), streams.len());
            let mut changed = 0;
            for (file, before) in &streams {
                let after = current.db.file(file).unwrap();
                if *before != after {
                    assert!(file.ends_with("/report.1.xml"), "{sample} {file}");
                    assert!(label != old, "{sample} {file}");
                    let xml = std::str::from_utf8(after).unwrap();
                    assert!(xml.contains(if label.contains('&') {
                        "Цех №2 &amp; Ж &lt;3"
                    } else {
                        label
                    }));
                    changed += 1;
                }
            }
            assert_eq!(changed, if label == old { 0 } else { affected }, "{sample}");
        }
        let diff = source.compare(&current).unwrap();
        assert!(diff.changes.is_empty(), "{sample} {diff:?}");
    }
}

fn install_original_template(p: &mut Project, xml: &str) -> i64 {
    let template = tamus::report::Template::parse(xml.as_bytes()).unwrap();
    let id = p.add_report(-1, "Проверка", &template).unwrap();
    let path = format!("elements/{id}/{}/report.1.xml", p.db.attr("F_REPORT_NAME"));
    p.db.put_file(&path, xml.as_bytes().to_vec()).unwrap();
    id
}

#[test]
fn rename_rewrites_only_literal_xml_values_even_with_comments_and_cdata() {
    let mut p = Project::new("Склад", Notation::Idef0);
    let root = p.models[0].root;
    let xml = concat!(
        "<?xml version='1.0' encoding='UTF-8'?>\r\n",
        "<Report vendor='x > y'>\r\n",
        "  <attribute type='14' name='ReportFunction'>Склад</attribute>\r\n",
        "  <!-- Склад --><?layout keep?><attribute name='Legacy'>Склад</attribute>\r\n",
        "  <Label><attribute name='Text'><![CDATA[[Склад.Код]]]></attribute></Label>\r\n",
        "  <Table><attribute name='Quary'>Склад.Название</attribute>",
        "<TitleElement><attribute name='Text'>Склад</attribute></TitleElement>",
        "<BodyElement><attribute name='Text' hint='1'>[Склад.Код]</attribute></BodyElement>",
        "</Table>\r\n</Report>\r\n"
    );
    let report = install_original_template(&mut p, xml);
    p.rename_model_entry(root, "Цех & Запад <1>").unwrap();
    let expected = xml
        .replace(
            "'>Склад</attribute>\r\n  <!--",
            "'>Цех &amp; Запад &lt;1&gt;</attribute>\r\n  <!--",
        )
        .replace("CDATA[[Склад.", "CDATA[[Цех & Запад <1>.")
        .replace(">Склад.Название", ">Цех &amp; Запад &lt;1&gt;.Название")
        .replace(">[Склад.Код]", ">[Цех &amp; Запад &lt;1&gt;.Код]");
    let mut p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(
        std::str::from_utf8(p.db.report_xml(report).unwrap()).unwrap(),
        expected
    );
    p.rename_model_entry(root, "Склад").unwrap();
    assert_eq!(p.db.report_xml(report).unwrap(), xml.as_bytes());
}

#[test]
fn a_split_binding_survives_catalog_rename_and_does_not_change_plain_text() {
    let mut p = Project::empty();
    let catalog = p.add_catalog("Склад").unwrap();
    let xml = concat!(
        "<Report><Label><attribute name='Text'>[Ск<![CDATA[лад.Ко]]>д]</attribute></Label>",
        "<Label><attribute name='Text'>[Скл<!--keep-->ад.Код]</attribute></Label>",
        "<Label><attribute name='Text'>Склад &amp; Склад</attribute></Label></Report>"
    );
    let report = install_original_template(&mut p, xml);
    p.rename_catalog(catalog, "Лист > 2").unwrap();
    let expected = xml
        .replace("[Ск<![CDATA[лад.Ко]]>д]", "[Лист &gt; 2.Код]")
        .replace("[Скл<!--keep-->ад.Код]", "[Лист &gt; 2.Код]<!--keep-->");
    assert_eq!(
        std::str::from_utf8(p.db.report_xml(report).unwrap()).unwrap(),
        expected
    );
}

#[test]
fn failed_xml_update_keeps_the_model_name_and_every_report_unchanged() {
    let mut p = Project::new("Склад", Notation::Idef0);
    let root = p.models[0].root;
    let xml = "<Report><attribute name='ReportFunction'><![CDATA[Склад]]></attribute></Report>";
    let report = install_original_template(&mut p, xml);
    let before = p.rsf().unwrap();
    assert!(p.rename_model_entry(root, "Лист\u{1}").is_err());
    assert_eq!(p.rsf().unwrap(), before);
    p.rename_model_entry(root, "Цех ]]>").unwrap();
    let recovered = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let t = recovered.db.report_template(report).unwrap();
    assert_eq!(t.props.get("ReportFunction"), "Цех ]]>");
    assert_eq!(recovered.model_tree()[0].name, "Цех ]]>");
}

#[test]
fn legacy_title_patch_cannot_hide_a_direct_edit_or_an_author_change() {
    let path = std::path::Path::new("tests/data/models/ru/Пример модели.rsf");
    let source = Project::open(path).unwrap();
    let mut direct = source.clone();
    direct.models[0].name = "Прямое изменение".into();
    let reopened = Project::from_rsf(&direct.rsf().unwrap()).unwrap();
    assert_eq!(reopened.models[0].name, "Прямое изменение");

    let mut mixed = source;
    let root = mixed.models[0].root;
    mixed.models[0].author = "Анна".into();
    mixed.rename_model_entry(root, "Цех").unwrap();
    let reopened = Project::from_rsf(&mixed.rsf().unwrap()).unwrap();
    assert_eq!(reopened.models[0].name, "Цех");
    assert_eq!(reopened.models[0].author, "Анна");
}
