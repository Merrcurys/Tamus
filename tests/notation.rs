use tamus::{Notation, Point, Project, render};

#[test]
fn the_toolbar_offers_only_objects_available_in_the_current_notation() {
    assert!(Notation::Idef0.objects().is_empty());
    assert_eq!(
        Notation::Dfd.objects(),
        [(1001, "Внешняя сущность"), (1002, "Хранилище")]
    );
    assert_eq!(Notation::Dfds.objects(), [(1003, "Роль")]);
}

#[test]
fn dfd_renders_local_process_numbers_and_preserves_global_navigation() {
    let mut p = Project::new("Регистрация", Notation::Dfd);
    let root = p.models[0].root;
    for (n, (kind, label)) in [
        (1001, "Автор"),
        (1, "Принять"),
        (1002, "Дела"),
        (1, "Закрыть"),
    ]
    .into_iter()
    .enumerate()
    {
        p.add_block(root, Point::new(110. + n as f64 * 176., 143.), label, kind)
            .unwrap();
    }
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let m = &p.models[0];
    assert_eq!(
        m.tree().into_iter().map(|n| n.code).collect::<Vec<_>>(),
        ["A-0", "A1", "A2"]
    );
    let svg = render::svg(m, root).unwrap();
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let number_labels = doc
        .descendants()
        .filter(|n| n.has_tag_name("text") && n.attribute("text-anchor") == Some("end"))
        .filter(|n| {
            n.ancestors()
                .any(|a| a.has_tag_name("g") && a.attribute("transform").is_some())
        })
        .filter_map(|n| n.text())
        .collect::<Vec<_>>();
    assert_eq!(number_labels, ["1", "2"]);
    assert!(svg.contains(">D1</text>"));
    assert!(svg.contains("rx=\"10\""));
}

#[test]
fn dfds_role_is_centred_but_process_has_a_heading_and_diagonal_right_corner() {
    let mut p = Project::new("Обработка", Notation::Dfds);
    let root = p.models[0].root;
    p.add_block(root, Point::new(130., 140.), "Заказчик", 1003)
        .unwrap();
    let process = p
        .add_block(root, Point::new(340., 140.), "Внести заявку", 1)
        .unwrap();
    let m = &p.models[0];
    let svg = render::svg(m, root).unwrap();
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let label_y = |title: &str| {
        doc.descendants()
            .find(|n| n.has_tag_name("text") && n.text() == Some(title))
            .unwrap()
            .attribute("y")
            .unwrap()
            .parse::<f64>()
            .unwrap()
    };
    assert!(label_y("Внести заявку") < 120.);
    assert!(label_y("Заказчик") > 140.);
    assert!(!svg.contains(">A1</text>"));
    assert!(svg.contains("rx=\"2\""));
    assert!(svg.contains("M408 100L412 104"));
    p.decompose(root, process, Notation::Dfds).unwrap();
    p.add_block(process, Point::new(190., 140.), "Исполнитель", 1003)
        .unwrap();
    assert!(
        render::svg(&p.models[0], root)
            .unwrap()
            .contains("M408 100L412 104")
    );
    p.add_block(process, Point::new(490., 140.), "Назначить", 1)
        .unwrap();
    assert!(
        !render::svg(&p.models[0], root)
            .unwrap()
            .contains("M408 100L412 104")
    );
    assert_eq!(p.models[0].tree().last().unwrap().code, "A1.1");
}
