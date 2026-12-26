use tamus::{
    Arrow, End, Id, Model, Notation, Point, Project, Side,
    trace::{Direction, Graph, Segment, Stop},
};
fn arrow(m: &Model, page: Id, title: &str) -> Id {
    m.pages[&page]
        .arrows
        .iter()
        .find(|a| a.name == title)
        .unwrap()
        .id
}
#[test]
fn parent_child_even_when_names_and_streams_differ() {
    let mut p = Project::demo();
    let m = &mut p.models[0];
    let root = m.root;
    let page = m.pages[&root].blocks[0].id;
    let first = arrow(m, root, "Заказ");
    let child = m
        .pages
        .get_mut(&page)
        .unwrap()
        .arrows
        .iter_mut()
        .find(|a| a.name == "Заказ")
        .unwrap();
    child.name = "Письмо с заказом".into();
    child.stream = 50000;
    let second = child.id;
    let trace = m.trace(root, first).unwrap();
    assert_eq!(trace.pages(), 2);
    assert_eq!(trace.sources[0].stop, Stop::Boundary);
    assert_eq!(trace.sources[0].name, "Граница");
    assert_eq!(trace.destinations[0].name, "Принять заказ");
    assert_eq!(trace.destinations[0].block_code, "A1");
    assert_eq!(trace.destinations[0].role, "вход");
    assert_eq!(trace.steps.len(), 2);
    assert_eq!(trace.steps[1].segment.arrow, second);
    assert_eq!(trace.steps[1].direction, Direction::Downstream);
    assert_eq!(trace.steps[1].name, "Письмо с заказом");
    let from_child = m.trace(page, second).unwrap();
    assert_eq!(from_child.sources, trace.sources);
    assert_eq!(from_child.destinations, trace.destinations);
    assert_eq!(from_child.steps[0].direction, Direction::Upstream);
    assert_eq!(from_child.steps[1].direction, Direction::Selected);
    assert!(!trace.cycle);
    assert_eq!(trace.unfinished(), 0);
    assert!(m.trace(-1, first).is_err());
    assert!(m.trace(root, second).is_err());
    let last = m.trace(page, arrow(m, page, "Готовый заказ")).unwrap();
    assert_eq!(last.sources[0].name, "Выдать заказ");
    assert_eq!(last.destinations[0].code, "A-0");
    assert_eq!(last.destinations[0].role, "выход");
}
#[test]
fn local_tunnels_and_missing_continuations_are_distinct() {
    let mut p = Project::demo();
    let m = &mut p.models[0];
    let root = m.root;
    let page = m.pages[&root].blocks[0].id;
    let a = m.pages[&page]
        .arrows
        .iter()
        .find(|a| a.tunnel[0] == 3)
        .unwrap();
    let id = a.id;
    let cross = m.pages[&root].arrows[0].id;
    for (flag, stop) in [(3, Stop::Tunnel), (1, Stop::Inherited), (0, Stop::Missing)] {
        let d = m.pages.get_mut(&page).unwrap();
        let other = d.arrows[0].stream;
        let a = d.arrows.iter_mut().find(|a| a.id == id).unwrap();
        a.tunnel[0] = flag;
        a.stream = other;
        a.name = "Заказ".into();
        let t = m.trace(page, id).unwrap();
        assert_eq!(t.sources[0].stop, stop);
        assert_eq!(t.unfinished(), usize::from(flag == 0));
        assert_eq!(t.steps.len(), 1);
        assert_eq!(m.trace(root, cross).unwrap().steps.len(), 2);
    }
}
#[test]
fn reserved_leaf_stubs_stop_at_the_process() {
    let mut p = Project::demo();
    let root = p.models[0].root;
    let page = p.page(root).unwrap().blocks[0].id;
    let leaf = p.page(page).unwrap().blocks[0].id;
    p.decompose(page, leaf, Notation::Idef0).unwrap();
    assert!(!p.page(leaf).unwrap().arrows.is_empty());
    let reopened = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let m = &reopened.models[0];
    let t = m.trace(root, arrow(m, root, "Заказ")).unwrap();
    assert_eq!(t.destinations[0].block, Some(leaf));
    assert_eq!(t.unfinished(), 0);
}
fn graph(pairs: &[(i64, i64)]) -> Model {
    let mut m = Model::new(1, 1, "Документы", Notation::Dfd);
    let port = |id: i64| match id {
        0 => End::Border(Side::Left, 0.5),
        99 => End::Border(Side::Right, 0.5),
        -1 => End::Free(Point::new(190., 170.)),
        _ => End::Joint(id, Point::new(100., 100.)),
    };
    for (i, &(u, v)) in pairs.iter().enumerate() {
        let a = Arrow::new(i as i64 + 1, 19, port(u), port(v), "Один поток");
        m.pages.get_mut(&1).unwrap().arrows.push(a);
    }
    m
}
#[test]
fn forks_and_merges_follow_the_selected_direction() {
    let m = graph(&[(0, 1), (1, 2), (1, 2), (2, 99), (1, -1), (0, 99)]);
    let t = m.trace(1, 1).unwrap();
    assert_eq!(t.destinations.len(), 2);
    assert_eq!(t.steps.len(), 5);
    assert_eq!(
        t.path_to(Segment::new(1, 4))
            .unwrap()
            .iter()
            .map(|s| s.arrow)
            .collect::<Vec<_>>(),
        [1, 2, 4]
    );
    assert!(t.path_to(Segment::new(1, 6)).is_none());
    assert_eq!(t.unfinished(), 1);
    assert!(!t.cycle);
    let branch = m.trace(1, 3).unwrap();
    assert_eq!(
        branch
            .steps
            .iter()
            .map(|s| s.segment.arrow)
            .collect::<Vec<_>>(),
        [1, 3, 4]
    );
    assert_eq!(branch.unfinished(), 0);
    assert_eq!(branch.sources[0].role, "источник");
    assert_eq!(branch.destinations[0].role, "получатель");
    let merged = m.trace(1, 4).unwrap();
    assert_eq!(merged.sources.len(), 1);
    assert_eq!(merged.steps.len(), 4);
    assert_eq!(m.trace(1, 6).unwrap().steps.len(), 1);
}
#[test]
fn loops_disconnected_joints_and_long_chains() {
    let m = graph(&[(0, 1), (1, 2), (2, 3), (3, 1), (3, 99), (4, 5)]);
    let t = m.trace(1, 2).unwrap();
    assert!(t.cycle);
    assert_eq!(
        t.steps
            .iter()
            .filter(|x| x.direction == Direction::Both)
            .count(),
        2
    );
    assert_eq!(t.steps.len(), 5);
    assert_eq!(t.sources.len(), 1);
    assert_eq!(t.destinations.len(), 1);
    let dangling = m.trace(1, 6).unwrap();
    assert_eq!(dangling.unfinished(), 2);
    assert_eq!(dangling.sources[0].stop, Stop::OpenJoint);
    let cycle = graph(&[(1, 2), (2, 1)]).trace(1, 1).unwrap();
    assert!(cycle.cycle && cycle.sources.is_empty() && cycle.destinations.is_empty());
    let m = graph(&(100..10100).map(|id| (id, id + 1)).collect::<Vec<_>>());
    assert_eq!(m.trace(1, 5000).unwrap().steps.len(), 10000);
}
#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn all_legacy_flows_reach_only_real_arrows() {
    for file in [
        "ru/Model example.rsf",
        "ru/Пример модели.rsf",
        "en/Enterprise activity.rsf",
    ] {
        let p = Project::open(&std::path::Path::new("../ramus/dest/doc").join(file)).unwrap();
        let m = &p.models[0];
        let graph = Graph::new(m);
        let mut widest = 0;
        let mut arrows = 0;
        let mut across = 0;
        for d in m.pages.values() {
            for a in &d.arrows {
                arrows += 1;
                let t = graph.trace(Segment::new(d.id, a.id)).unwrap();
                assert!(t.cycle || (!t.sources.is_empty() && !t.destinations.is_empty()));
                assert_eq!(
                    t.steps
                        .iter()
                        .filter(|s| s.direction == Direction::Selected)
                        .count(),
                    1
                );
                for s in &t.steps {
                    let path = t.path_to(s.segment).unwrap();
                    assert_eq!(path.len(), s.distance + 1);
                    assert_eq!(path[0], t.selected);
                    assert_eq!(path.last(), Some(&s.segment));
                    assert!(m.pages[&s.segment.page].arrow(s.segment.arrow).is_some());
                }
                widest = widest.max(t.pages());
                if t.pages() >= 2 {
                    across += 1;
                }
            }
        }
        println!("{file} · {arrows} sectors · {across} across sheets · {widest} max sheets");
        assert!(across > 120 && widest >= 3);
    }
}
