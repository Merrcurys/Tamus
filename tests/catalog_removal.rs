use std::collections::BTreeSet;
use tamus::{
    Id, Project,
    catalog::{CatalogDrop::Inside, Hierarchies, Hierarchy, StreamMember, StreamSource},
    chart::{Chart, Kind, Source},
    formula::Target,
    report::{Section, Template},
};

fn review(p: &Project, q: Id) -> Option<String> {
    p.catalog_removals()
        .into_iter()
        .find(|c| c.entry.qualifier == q)
        .expect("catalog")
        .blocked
}
fn blocked(mut p: Project, q: Id, reason: &str) {
    let before = p.rsf().unwrap();
    let why = review(&p, q).expect("review should explain");
    assert!(why.contains(reason), "{why}, expected {reason}");
    let err = p.delete_catalogs(&BTreeSet::from([q])).unwrap_err();
    assert!(err.to_string().contains(&why), "{err}");
    assert_eq!(before, p.rsf().unwrap());
}
fn reopen(p: &Project) -> Project {
    Project::from_rsf(&p.rsf().unwrap()).unwrap()
}
fn order(p: &Project) -> Vec<Id> {
    p.catalog_tree().iter().map(|e| e.qualifier).collect()
}

#[test]
fn empty_neighbors_retire_atomically_without_removing_shared_attribute_definitions() {
    let mut p = Project::demo();
    let [a, b, c, d, e] =
        ["Цех", "Офис", "Сбыт", "Сервис", "Стройка"].map(|s| p.add_catalog(s).unwrap());
    let x = p.add_column(b, "Затраты", "Double", -1).unwrap();
    let shared = p.add_column(c, "Область", "Text", -1).unwrap();
    p.db.share_attributes(&[shared], &[d]).unwrap();
    let item = p.add_item(d, -1, "Обслуживание").unwrap();
    p.db.set_cell(item, shared, "Север").unwrap();
    let mut p = reopen(&p);
    let old = p.clone();
    let before = p.rsf().unwrap();
    assert_eq!(review(&p, b), None);
    assert_eq!(review(&p, c), None);
    assert_eq!(p.rsf().unwrap(), before);
    for ids in [
        vec![],
        vec![-1],
        vec![a, b, d],
        vec![b, p.models[0].qualifier],
        vec![p.db.system("QualifiersQualifier")],
    ] {
        assert!(p.delete_catalogs(&ids.into_iter().collect()).is_err());
        assert_eq!(p.rsf().unwrap(), before);
    }
    let retired = p
        .catalog_tree()
        .iter()
        .filter(|r| [b, c].contains(&r.qualifier))
        .map(|r| r.node.unwrap())
        .collect::<Vec<_>>();
    p.delete_catalogs(&[b, c].into()).unwrap();
    let mut p = reopen(&p);
    assert_eq!(order(&p), [a, d, e]);
    for node in retired {
        assert!(p.db.element(node).is_none());
        assert!(
            !p.db
                .rows("element_lists")
                .iter()
                .any(|r| r.id("ELEMENT1_ID") == node)
        );
        assert!(
            !p.db
                .rows("hierarchicals")
                .iter()
                .any(|r| r.id("PREVIOUS_ELEMENT_ID") == node)
        );
    }
    assert!(p.db.attribute(x).is_some());
    assert_eq!(p.db.cell(item, shared), "Север");
    assert!(!old.compare(&p).unwrap().changes.is_empty());
    assert_eq!(p.db.share_attributes(&[x], &[a]).unwrap(), 1);
    let path = tempfile::tempdir().unwrap();
    let out = path.path().join("Остаток.ramus");
    p.write_directory(&out).unwrap();
    let read = Project::open_directory(&out).unwrap();
    assert_eq!(order(&read), [a, d, e]);
    assert!(p.compare(&read).unwrap().changes.is_empty());
}

#[test]
fn folders_need_a_separate_action_after_the_last_child_is_gone() {
    let mut p = Project::demo();
    let first = p.add_catalog("Регионы").unwrap();
    let second = p.add_catalog("Районы").unwrap();
    let group = p.group_catalog(first, "Адреса").unwrap();
    p.move_catalog(second, Inside(group)).unwrap();
    let kept = p.add_catalog("Точки").unwrap();
    let mut p = reopen(&p);
    blocked(p.clone(), group, "Вложенных");
    let before = p.rsf().unwrap();
    assert!(p.delete_catalogs(&[first, second, group].into()).is_err());
    assert_eq!(before, p.rsf().unwrap());
    p.delete_catalogs(&[first, second].into()).unwrap();
    let mut p = reopen(&p);
    assert_eq!(order(&p), [group, kept]);
    p.delete_catalogs(&[group].into()).unwrap();
    assert_eq!(order(&reopen(&p)), [kept]);
}

#[test]
fn block_streams_responsibilities_and_empty_matrix_projections() {
    let mut p = Project::demo();
    let q = p.add_catalog("Исполнители").unwrap();
    let b = p.add_catalog("Поставки").unwrap();
    let page = &p.models[0].pages[&p.models[0].root];
    let (stream, seg) = (page.arrows[0].stream, page.arrows[0].id);
    let mut copy = p.clone();
    copy.apply_stream_members(
        stream,
        seg,
        &[StreamMember {
            source: StreamSource::Catalog(q),
            status: "Ожидает".into(),
        }],
        true,
    )
    .unwrap();
    blocked(copy.clone(), q, "поток");
    blocked(reopen(&copy), q, "поток");
    copy.apply_stream_members(stream, seg, &[], true).unwrap();
    copy.delete_catalogs(&[q].into()).unwrap();
    let mut copy = p.clone();
    copy.set_owner_catalogs(&[q].into()).unwrap();
    blocked(reopen(&copy), q, "ответственных");
    let mut copy = p.clone();
    copy.add_column(b, "Ответственный", "OtherElement", q)
        .unwrap();
    blocked(copy, q, "Ответственный");
    p.add_column(q, "Доставка", "ElementList", b).unwrap();
    for q in [q, b] {
        blocked(p.clone(), q, "Доставка");
    }
}

#[test]
fn protect_views_formulas_charts_and_declared_or_static_report_references() {
    let mut p = Project::demo();
    let q = p.add_catalog("Услуги").unwrap();
    let code = p.add_column(q, "Номер", "Long", -1).unwrap();
    let cost = p.add_column(q, "Итог", "Double", -1).unwrap();
    let mut copy = p.clone();
    copy.set_formula(
        Target::Column {
            qualifier: q,
            attribute: cost,
        },
        "[Номер]*2",
        true,
    )
    .unwrap();
    blocked(copy, q, "формул");
    let mut copy = p.clone();
    let key = copy.db.columns(q)[0].attr();
    let chart = Chart::new(
        Kind::Bar,
        Source::new(&copy.db, q).unwrap(),
        key,
        vec![code],
    );
    copy.add_chart("Гистограмма", &chart).unwrap();
    blocked(copy, q, "Гистограмма");
    for (base, txt) in [(q, "Цена"), (-1, "[Услуги.Номер]")] {
        let mut copy = p.clone();
        let mut t = Template::new(base, "");
        t.sections.push(Section::label(txt));
        copy.add_report(-1, "Ведомость", &t).unwrap();
        blocked(copy, q, "Ведомость");
    }
    for (base, txt) in [
        (Some(q), "ок"),
        (None, "<%= data.getQualifier('Услуги') %>"),
    ] {
        let mut copy = p.clone();
        copy.add_jssp(-1, "Из отчёта", txt, base, false).unwrap();
        blocked(copy, q, "Из отчёта");
    }
    let mut t = Template::new(-1, "");
    t.sections.push(Section::label("Услуги в этом месяце"));
    p.add_report(-1, "Подпись", &t).unwrap();
    assert_eq!(review(&p, q), None);
    let h = Hierarchies {
        active: None,
        views: vec![Hierarchy {
            fields: vec![code],
            show_base: false,
        }],
    };
    p.db.set_table_hierarchies(q, &h).unwrap();
    blocked(reopen(&p), q, "иерархии");
    p.db.set_table_hierarchies(q, &Hierarchies::default())
        .unwrap();
    p.delete_catalogs(&[q].into()).unwrap();
    let fresh = p.add_catalog("Новые услуги").unwrap();
    assert!(p.db.table_hierarchies(fresh).unwrap().views.is_empty());
}

#[test]
fn recheck_selection_after_preview_and_preserve_unrecognized_attached_data() {
    let mut p = Project::demo();
    let q = p.add_catalog("Архив").unwrap();
    let other = p.add_catalog("В архив").unwrap();
    let row = p
        .catalog_removals()
        .into_iter()
        .find(|r| r.entry.qualifier == q)
        .unwrap();
    assert_eq!(row.fields, 1);
    assert!(row.blocked.is_none());
    let key = format!("elements/{}/custom.bin", row.entry.node.unwrap());
    p.db.put_file(&key, vec![1, 2, 3]).unwrap();
    blocked(p.clone(), q, "вложения");
    p.db.remove_file(&key).unwrap();
    p.add_item(q, -1, "Новая запись").unwrap();
    let bytes = p.rsf().unwrap();
    assert!(p.delete_catalogs(&[q, other].into()).is_err());
    assert_eq!(p.rsf().unwrap(), bytes);
}

#[test]
#[ignore = "uses the original RSF samples from ../ramus"]
fn legacy_empty_classifier_removal_keeps_each_drawing_and_surviving_shortcuts() {
    for (name, eligible) in [
        // The value 12 in the JSSP stylesheet is the font size.
        ("ru/Model example.rsf", vec![11, 12, 13, 17]),
        ("ru/Пример модели.rsf", vec![11, 12, 13, 17]),
        ("en/Enterprise activity.rsf", vec![11, 12, 13]),
    ] {
        let path = std::path::Path::new("../ramus/dest/doc").join(name);
        let mut p = Project::open(&path).unwrap();
        let old = p.clone();
        let before = p.rsf().unwrap();
        let ids = p
            .catalog_removals()
            .into_iter()
            .filter(|v| v.blocked.is_none())
            .map(|v| v.entry.qualifier)
            .collect::<BTreeSet<_>>();
        assert_eq!(ids, eligible.into_iter().collect(), "{name}");
        assert_eq!(before, p.rsf().unwrap());
        let kept = order(&p)
            .into_iter()
            .filter(|q| !ids.contains(q))
            .collect::<Vec<_>>();
        p.delete_catalogs(&ids).unwrap();
        let read = reopen(&p);
        assert_eq!(order(&read), kept);
        assert_eq!(read.models.len(), old.models.len());
        for r in old.db.reports() {
            assert_eq!(read.db.report_base(r.id), old.db.report_base(r.id));
            if r.kind == "JSSP" {
                assert_eq!(read.db.jssp(r.id).unwrap(), old.db.jssp(r.id).unwrap());
            }
        }
        for model in &old.models {
            let after = read.model(model.root).unwrap();
            for id in model.pages.keys() {
                assert!(
                    tamus::render::svg(model, *id).unwrap()
                        == tamus::render::svg(after, *id).unwrap(),
                    "{name} page {id}"
                );
            }
        }
    }
}

#[test]
fn jssp_font_sizes_leave_an_empty_catalog_free_and_real_references_keep_it() {
    let mut p = Project::demo();
    let q = p.add_catalog("Техника").unwrap();
    let style = format!("<style>p {{font-size: {q}pt}}</style><p>Техника</p>");
    let r = p.add_jssp(-1, "Оформление", &style, None, false).unwrap();
    assert_eq!(review(&p, q), None);
    for code in [
        format!("<%=data.getQualifier({q})%>"),
        format!("<%=data.getQualifier('#{q}')%>"),
        r#"<%=data.getQualifier('\u0422ехника')%>"#.into(),
    ] {
        let mut copy = p.clone();
        copy.add_jssp(-1, "Ссылка", &code, None, false).unwrap();
        blocked(copy, q, "Ссылка");
    }
    p.delete_catalogs(&BTreeSet::from([q])).unwrap();
    assert_eq!(reopen(&p).db.jssp(r).unwrap(), style);
}
