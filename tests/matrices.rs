use std::collections::{BTreeMap, BTreeSet};
use tamus::{
    Id, Project, Row,
    report::{Section, Template},
    tabular::Grid,
};

fn setup() -> (Project, Id, Id, Id, Id, Id) {
    let mut p = Project::demo();
    let left = p.add_catalog("Роли").unwrap();
    let right = p.add_catalog("Документы").unwrap();
    let x = p.add_item(left, -1, "Эксперт").unwrap();
    let y = p.add_item(right, -1, "Заявка").unwrap();
    let a = p
        .add_column(left, "Согласование", "ElementList", right)
        .unwrap();
    p.db.link(a, x, y, Some("Проверяет")).unwrap();
    (p, left, right, a, x, y)
}
fn save(p: &Project) -> Project {
    Project::from_rsf(&p.rsf().unwrap()).unwrap()
}
fn columns(p: &Project, q: Id) -> Vec<Id> {
    p.db.columns(q).into_iter().map(Row::attr).collect()
}
#[test]
fn different_operations_use_one_checked_batch_and_leave_other_links_alone() {
    let (mut p, left, right, m, x, y) = setup();
    let b = p.add_item(left, -1, "Редактор").unwrap();
    let c = p.add_item(right, -1, "Отчёт").unwrap();
    let other = p
        .add_column(left, "Отправка", "ElementList", right)
        .unwrap();
    p.db.link(other, x, y, Some("Исполняет")).unwrap();
    p.db.link(m, b, y, Some("Владелец")).unwrap();
    p.db.set_matrix_cells(
        m,
        &BTreeMap::from([
            ((x, y), Some("Утверждает".into())),
            ((x, c), Some("".into())),
            ((b, y), None),
            ((b, c), Some("Передаёт".into())),
        ]),
    )
    .unwrap();
    let p = save(&p);
    let g = Grid::matrix(&p.db, m).unwrap();
    assert_eq!(g.rows[0], ["Эксперт", "Утверждает", "×"]);
    assert_eq!(g.rows[1], ["Редактор", "", "Передаёт"]);
    assert_eq!(Grid::matrix(&p.db, other).unwrap().rows[0][1], "Исполняет");
    let info =
        p.db.matrix_info()
            .into_iter()
            .find(|r| r.attribute == m)
            .unwrap();
    assert_eq!(
        (info.left, info.right, info.links, info.tagged),
        (left, right, 3, 2)
    );
}
#[test]
fn invalid_last_endpoint_or_label_keeps_the_whole_matrix_unchanged() {
    let (mut p, _, _, m, x, y) = setup();
    let before = p.rsf().unwrap();
    for change in [
        BTreeMap::from([((x, y), None), ((y, x), Some("Отмена".into()))]),
        BTreeMap::from([((x, y), Some("мусор\0".into()))]),
        BTreeMap::from([((x, y), None), ((x, 99999), Some("".into()))]),
    ] {
        assert!(p.db.set_matrix_cells(m, &change).is_err());
        assert_eq!(before, p.rsf().unwrap());
    }
}

#[test]
fn titles_and_available_roles_survive_a_round_trip_and_do_not_change_cell_values() {
    let (mut p, _, _, a, _, _) = setup();
    let before = save(&p);
    let roles = ["R", "A", "Согласует", "Подписывает"].map(String::from);
    p.db.configure_matrix(a, "Распределение", &roles).unwrap();
    let mut p = save(&p);
    assert_eq!(p.db.matrix_labels(a), roles);
    assert_eq!(Grid::matrix(&p.db, a).unwrap().title, "Распределение");
    assert_eq!(Grid::matrix(&p.db, a).unwrap().rows[0][1], "Проверяет");
    assert!(!before.compare(&p).unwrap().changes.is_empty());
    let with = save(&p);
    p.db.configure_matrix(a, "Распределение", &[]).unwrap();
    let p = save(&p);
    assert!(p.db.matrix_labels(a).is_empty());
    assert!(!with.compare(&p).unwrap().changes.is_empty());
    assert_eq!(
        Grid::matrix(&p.db, a).unwrap().rows,
        Grid::matrix(&with.db, a).unwrap().rows
    );
}
#[test]
fn invalid_preferences_and_unsafe_rename_do_not_change_either_side() {
    let (mut p, left, right, m, ..) = setup();
    p.add_column(left, "Подписи", "ElementList", right).unwrap();
    let mut t = Template::new(left, "");
    t.sections.push(Section::label("[Роли.Согласование]"));
    p.add_report(-1, "Маршрут", &t).unwrap();
    let original = p.rsf().unwrap();
    for (name, roles) in [
        ("", vec![]),
        ("Подписи", vec![]),
        ("Новое имя", vec!["R"]),
        ("Согласование", vec!["a", "A"]),
        ("Согласование", vec!["a\nb"]),
    ] {
        assert!(
            p.db.configure_matrix(
                m,
                name,
                &roles.into_iter().map(String::from).collect::<Vec<_>>()
            )
            .is_err()
        );
        assert_eq!(original, p.rsf().unwrap());
    }
    p.db.configure_matrix(m, "Согласование", &["R".into()])
        .unwrap();
}
#[test]
fn retire_two_definitions_at_once_and_keep_other_fields_catalogs_and_records() {
    let (mut p, left, right, m, x, y) = setup();
    let extra = p.add_column(left, "Стоимость", "Double", -1).unwrap();
    let keep = p
        .add_column(left, "Назначение", "ElementList", right)
        .unwrap();
    let other = p
        .add_column(right, "Проверка", "ElementList", left)
        .unwrap();
    p.db.link(keep, x, y, Some("Готово")).unwrap();
    p.db.link(other, y, x, Some("")).unwrap();
    let original = p.rsf().unwrap();
    let selected = BTreeSet::from([m, other]);
    p.db.check_matrix_removal(&selected).unwrap();
    assert_eq!(original, p.rsf().unwrap());
    let fields = |q| {
        columns(&p, q)
            .into_iter()
            .filter(|id| !selected.contains(id))
            .collect::<Vec<_>>()
    };
    let (l, r) = (fields(left), fields(right));
    p.db.delete_matrices(&selected).unwrap();
    let out = save(&p);
    assert_eq!(columns(&out, left), l);
    assert_eq!(columns(&out, right), r);
    assert!(out.db.attribute(extra).is_some());
    assert_eq!(out.db.label(x), "Эксперт");
    assert_eq!(out.db.label(y), "Заявка");
    for id in selected {
        assert!(out.db.attribute(id).is_none());
    }
    assert_eq!(Grid::matrix(&out.db, keep).unwrap().rows[0][1], "Готово");
    assert_eq!(out.db.matrix_info().len(), 1);
}

#[test]
fn keep_all_selected_matrices_if_a_report_needs_the_last_one() {
    let (mut p, left, right, m, ..) = setup();
    let second = p
        .add_column(left, "Ответственность", "ElementList", right)
        .unwrap();
    let mut report = Template::new(left, "");
    report
        .sections
        .push(Section::label("[Роли.Ответственность]"));
    p.add_report(-1, "Маршрут", &report).unwrap();
    let before = p.rsf().unwrap();
    let err =
        p.db.delete_matrices(&BTreeSet::from([m, second]))
            .unwrap_err();
    assert!(format!("{err:#}").contains("Маршрут"), "{err:#}");
    assert!(
        p.db.delete_matrices(&BTreeSet::from([m, p.db.attr("QualifierAttributes")]))
            .is_err()
    );
    assert_eq!(p.rsf().unwrap(), before);
}
#[test]
fn jssp_width_and_comments_are_not_references_but_code_and_escaped_names_are() {
    let (mut p, _, _, m, ..) = setup();
    let selection = BTreeSet::from([m]);
    for source in [
        format!("<%=data.getAttribute({m})%>"),
        r#"<%=data.getAttribute('\u0421огласование')%>"#.into(),
        format!("<%=data.getAttribute('#{m}')%>"),
    ] {
        let mut copy = p.clone();
        copy.add_jssp(-1, "Маршрут", &source, None, false).unwrap();
        assert!(copy.db.check_matrix_removal(&selection).is_err());
    }
    let html = format!(
        r#"<th width="{m}%">Согласование</th><%-- {m} --%><% // Согласование
        /* номер {m} */ var title='Отчёт'; %><%=title%>"#
    );
    p.add_jssp(-1, "Разметка", &html, None, false).unwrap();
    p.db.delete_matrices(&selection).unwrap();
}
#[test]
fn comparison_distinguishes_an_untagged_relation_from_a_literal_role() {
    let (mut p, _, _, m, x, y) = setup();
    p.db.link(m, x, y, Some("")).unwrap();
    let before = save(&p);
    p.db.link(m, x, y, Some("Связь")).unwrap();
    assert!(!before.compare(&save(&p)).unwrap().changes.is_empty());
}

#[test]
#[ignore = "uses the original RSF samples from ../ramus"]
fn legacy_matrix_properties_labels_and_deletion_keep_the_project_readable() {
    let path = std::path::Path::new("../ramus/dest/doc/ru/Model example.rsf");
    let mut p = Project::open(path).unwrap();
    let m = p.db.matrix_info()[0].clone();
    assert_eq!(m.attribute, 45);
    let before = save(&p);
    p.db.link(m.attribute, 20, 43, Some("Проверяет")).unwrap();
    p.db.configure_matrix(m.attribute, &m.name, &["R".into(), "Проверяет".into()])
        .unwrap();
    let p = save(&p);
    assert_eq!(p.db.matrix_labels(45), ["R", "Проверяет"]);
    assert!(
        Grid::matrix(&p.db, 45)
            .unwrap()
            .rows
            .iter()
            .flatten()
            .any(|s| s == "Проверяет")
    );
    let mut out = before.clone();
    out.db.delete_matrices(&BTreeSet::from([45])).unwrap();
    let out = save(&out);
    assert!(out.db.matrix_info().is_empty());
    for model in &before.models {
        for &id in model.pages.keys() {
            assert_eq!(
                tamus::render::svg(model, id).unwrap(),
                tamus::render::svg(out.model(model.root).unwrap(), id).unwrap()
            );
        }
    }
}
