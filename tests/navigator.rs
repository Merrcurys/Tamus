use tamus::{
    Project,
    navigator::{Navigator, Relation},
    search::Target,
    templates::Example,
};

fn object(n: &Navigator, q: &str) -> Target {
    let hits = n.index.search(q, None);
    n.index.entries[hits.first().unwrap_or_else(|| panic!("{q}")).index].target
}
#[test]
fn responsible_person_process_and_document_are_connected_in_both_directions() {
    let p = Example::Order.build().unwrap();
    let n = Navigator::new(&p);
    let owner = object(&n, "Оператор");
    let block = object(&n, "Принять заказ");
    let doc = object(&n, "Заявка на сборку");
    assert!(matches!(owner, Target::Item { .. }));
    assert!(
        n.links(owner)
            .any(|l| l.target == block && l.role == "Отвечает за блок")
    );
    let path = n.path(owner, doc, false).unwrap();
    assert_eq!(
        path.iter().map(|l| l.relation).collect::<Vec<_>>(),
        [Relation::Owner, Relation::Flow, Relation::Document]
    );
    assert!(path[0].inbound && !path[2].inbound);
    assert_eq!(path[0].target, block);
    assert_eq!(path[2].target, doc);
    assert_eq!(n.path(doc, owner, false).unwrap().len(), 3);
    assert!(n.path(owner, owner, false).unwrap().is_empty());
    assert!(
        n.path(
            owner,
            Target::Item {
                item: -1,
                qualifier: 0
            },
            true
        )
        .is_none()
    );
    let report = object(&n, "Этапы обработки заказа");
    let root = object(&n, "A-0");
    assert!(
        n.links(root)
            .any(|l| l.target == report && l.relation == Relation::Source)
    );
    let context = object(&n, "A0");
    assert!(
        n.links(context)
            .any(|l| l.target == block && l.relation == Relation::Placement)
    );
}
#[test]
fn short_paths_never_confuse_shared_container_with_business_relation() {
    let mut p = Project::empty();
    let q = p.add_catalog("Регионы").unwrap();
    let a = p.add_item(q, -1, "Уфа").unwrap();
    let b = p.add_item(q, -1, "Казань").unwrap();
    let _ = p.add_item(q, a, "Банк").unwrap();
    let n = Navigator::new(&p);
    let x = object(&n, "Уфа");
    let y = object(&n, "Казань");
    assert!(n.path(x, y, false).is_none());
    assert_eq!(n.path(x, y, true).unwrap().len(), 2);
    assert!(
        n.links(x)
            .any(|l| l.target == object(&n, "Банк") && l.relation == Relation::Hierarchy)
    );
    let attr = p.add_column(q, "Филиал", "OtherElement", q).unwrap();
    p.db.set_cell(a, attr, &format!("#{b}")).unwrap();
    let n = Navigator::new(&p);
    let path = n.path(x, y, false).unwrap();
    assert_eq!(path.len(), 1);
    assert_eq!(path[0].role, "Филиал");
}
#[test]
fn raci_and_chart_sources_survive_serializing() {
    for which in [Example::Team, Example::Cost] {
        let p = Example::build(which).unwrap();
        let data = p.rsf().unwrap();
        let p = Project::from_rsf(&data).unwrap();
        let n = Navigator::new(&p);
        if which == Example::Team {
            let analyst = object(&n, "Аналитик");
            let matrix = object(&n, "RACI");
            let block = object(&n, "A1");
            assert!(n.links(analyst).any(|l| l.target == block
                && l.relation == Relation::Matrix
                && l.role.ends_with("· R")));
            assert!(n.links(matrix).any(|l| l.target == analyst));
            assert!(n.links(block).any(|l| l.target == matrix));
        } else {
            let chart = object(&n, "Затраты по этапам");
            let item = object(&n, "Вёрстка");
            assert!(n.links(item).any(|l| l.target == chart));
            assert!(n.links(chart).any(|l| l.target == item));
        }
        assert_eq!(p.rsf().unwrap(), data);
    }
}
#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn legacy_connections_are_reciprocal_and_resolvable() {
    let p = Project::open(std::path::Path::new(
        "../ramus/dest/doc/ru/Model example.rsf",
    ))
    .unwrap();
    let n = Navigator::new(&p);
    let mut count = 0;
    for entry in &n.index.entries {
        for link in n.links(entry.target) {
            assert!(n.entry(link.target).is_some());
            assert!(n.links(link.target).any(|l| l.inbound != link.inbound
                && l.target == entry.target
                && l.relation == link.relation));
            count += 1;
        }
    }
    println!("{count} links");
    assert!(count > 1000);
}

#[test]
fn branches_require_opposite_ends_and_preserve_ambiguous_names() {
    use tamus::{Arrow, End, Notation, Point, Side};
    let mut p = Project::new("Платежи", Notation::Dfd);
    let page = p.models[0].root;
    let d = p.page_mut(page).unwrap();
    let joint = End::Joint(77, Point::new(230., 245.));
    let end = End::Border(Side::Right, 0.6);
    for (id, from, to) in [
        (200, End::Border(Side::Left, 0.6), joint),
        (201, joint, end),
        (202, joint, end),
        (203, End::Joint(78, Point::new(230., 245.)), end),
    ] {
        d.arrows.push(Arrow::new(id, 199, from, to, "Одно имя"));
    }
    let n = Navigator::new(&p);
    assert!(
        n.resolve("Одно имя")
            .unwrap_err()
            .to_string()
            .contains("несколько совпадений")
    );
    assert!(n.resolve("  ").is_err());
    let t = |arrow| Target::Arrow { page, arrow };
    assert_eq!(n.resolve("#202").unwrap(), t(202));
    for id in [201, 202] {
        let path = n.path(t(200), t(id), false).unwrap();
        assert_eq!(path.len(), 1);
        assert_eq!(path[0].relation, Relation::Continuation);
        assert!(!path[0].inbound);
        assert!(n.path(t(id), t(200), false).unwrap()[0].inbound);
    }
    assert_eq!(n.path(t(201), t(202), false).unwrap().len(), 2);
    assert!(n.path(t(200), t(203), false).is_none());
}
