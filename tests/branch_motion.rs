use tamus::{
    End, Id, Notation, Page, Point, Project, Rect, Side,
    editing::{Selection, Session},
    routing::crosses,
};

fn branched() -> (Project, Id, [Id; 3], Id, Id) {
    let mut p = Project::new("Разветвление", Notation::Idef0);
    let id = p.models[0].root;
    let a = p
        .add_block(id, Point::new(120., 110.), "Принять", 3)
        .unwrap();
    let b = p
        .add_block(id, Point::new(525., 110.), "Рассмотреть", 3)
        .unwrap();
    let c = p
        .add_block(id, Point::new(525., 260.), "Согласовать", 3)
        .unwrap();
    let path = p
        .connect(
            id,
            End::Block(a, Side::Right, 0.5),
            End::Block(b, Side::Left, 0.5),
            "Заявление",
        )
        .unwrap();
    let joint = p.split(id, path, Point::new(320., 110.)).unwrap();
    let End::Joint(j, _) = joint else { panic!() };
    let side = p
        .connect(id, joint, End::Block(c, Side::Left, 0.5), "Копия")
        .unwrap();
    let mut bends = vec![
        Point::new(320., 110.),
        Point::new(320., 193.),
        Point::new(410., 193.),
        Point::new(410., 260.),
    ];
    bends.push(p.page(id).unwrap().pos(End::Block(c, Side::Left, 0.5)));
    p.page_mut(id)
        .unwrap()
        .arrows
        .iter_mut()
        .find(|e| e.id == side)
        .unwrap()
        .points = bends;
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    (p, id, [a, b, c], j, side)
}

fn joint(page: &Page, n: Id) -> Point {
    let ends = page
        .arrows
        .iter()
        .flat_map(|e| e.ends())
        .filter_map(|a| {
            if let End::Joint(j, p) = a
                && j == n
            {
                Some(p)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(ends.len(), 3);
    assert!(ends.iter().all(|p| p == &ends[0]));
    ends[0]
}

fn routes(page: &Page) {
    for a in &page.arrows {
        let points = page.route(a);
        assert!(points.len() >= 2);
        assert!(page.pos(a.a).distance(points[0]) < 0.0001);
        assert!(page.pos(a.b).distance(*points.last().unwrap()) < 0.0001);
        for p in points.windows(2) {
            assert!(page.area().contains(p[0]) && page.area().contains(p[1]));
            assert!(p[0].x == p[1].x || p[0].y == p[1].y, "{points:?}");
            assert!(
                page.blocks.iter().all(|b| !crosses(p[0], p[1], b.rect)),
                "{points:?}"
            );
        }
    }
}

#[test]
fn whole_branch_keeps_its_bends_during_preview_commit_undo_and_save() {
    let (p, id, ids, j, side) = branched();
    let mut doc = Session::new(p, true);
    let before = doc.page().unwrap().clone();
    let selected = ids.map(Selection::Block);
    let delta = Point::new(48., 62.);
    doc.select_many(selected.to_vec());
    let mut preview = before.clone();
    preview.shift_selection(&selected, delta);
    let expected = joint(&before, j) + delta;
    assert_eq!(joint(&preview, j), expected);
    let path = before
        .arrow(side)
        .unwrap()
        .points
        .iter()
        .map(|p| *p + delta)
        .collect::<Vec<_>>();
    assert_eq!(preview.arrow(side).unwrap().points, path);
    routes(&preview);
    doc.shift(delta, None).unwrap();
    assert_eq!(doc.page().unwrap(), &preview);
    assert!(doc.undo());
    assert_eq!(doc.page().unwrap(), &before);
    assert!(doc.redo());
    let saved = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
    let page = saved.page(id).unwrap();
    assert_eq!(joint(page, j), expected);
    assert_eq!(page.arrow(side).unwrap().points, path);
    routes(page);
}

#[test]
fn moving_one_terminal_keeps_the_shared_junction_and_untouched_bends() {
    let (mut p, id, [a, _, _], j, side) = branched();
    let page = p.page_mut(id).unwrap();
    let before = page.clone();
    page.shift_selection(&[Selection::Block(a)], Point::new(28., 38.));
    assert_eq!(joint(page, j), joint(&before, j));
    assert_eq!(page.arrow(side), before.arrow(side));
    routes(page);
}

#[test]
fn moving_over_a_junction_relocates_it_once_for_all_three_segments() {
    let (mut p, id, _, j, _) = branched();
    let barrier = p
        .add_block(id, Point::new(178., 286.), "Проверить", 3)
        .unwrap();
    let page = p.page_mut(id).unwrap();
    let old = joint(page, j);
    let moved = Rect::at(old, 100., 70.);
    page.place(barrier, moved);
    assert!(!moved.contains(joint(page, j)));
    routes(page);
    let saved = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    routes(saved.page(id).unwrap());
}

#[test]
fn stationary_obstacle_reroutes_only_the_covered_paths_of_a_translated_group() {
    let (mut p, id, ids, j, side) = branched();
    let barrier = p
        .add_block(id, Point::new(500., 405.), "Справочник", 3)
        .unwrap();
    let page = p.page_mut(id).unwrap();
    page.place(barrier, Rect::new(390., 292., 46., 26.));
    let before = page.clone();
    let delta = Point::new(0., 90.);
    page.shift_selection(&ids.map(Selection::Block), delta);
    assert_eq!(joint(page, j), joint(&before, j) + delta);
    assert!(page.arrow(side).unwrap().points.is_empty());
    routes(page);
}

#[test]
fn two_junctions_move_together_until_a_terminal_is_left_out() {
    let (mut p, page, ids, j, _) = branched();
    let terminal = p
        .add_block(page, Point::new(575., 395.), "Записать", 3)
        .unwrap();
    let outgoing = p
        .page(page)
        .unwrap()
        .arrows
        .iter()
        .find(|e| e.b.block() == Some(ids[1]))
        .unwrap()
        .id;
    let second = p.split(page, outgoing, Point::new(390., 110.)).unwrap();
    let End::Joint(k, _) = second else { panic!() };
    p.connect(
        page,
        second,
        End::Block(terminal, Side::Left, 0.5),
        "Приложение",
    )
    .unwrap();
    let mut group = ids.map(Selection::Block).to_vec();
    let d = p.page_mut(page).unwrap();
    let delta = Point::new(-15., 12.);
    let (first, last) = (joint(d, j), joint(d, k));
    d.shift_selection(&group, delta);
    assert_eq!(joint(d, j), first);
    assert_eq!(joint(d, k), last);
    group.push(Selection::Block(terminal));
    let before = d.block(terminal).unwrap().rect;
    d.shift_selection(&group, delta);
    let offset = d.block(terminal).unwrap().rect.min() - before.min();
    assert!(offset.y > 0. && offset.y < delta.y);
    assert_eq!(joint(d, j), first + offset);
    assert_eq!(joint(d, k), last + offset);
    routes(d);
}

#[test]
fn feedback_follows_a_single_block_and_rebuilds_at_the_frame() {
    let mut p = Project::new("Контур", Notation::Idef0);
    let id = p.models[0].root;
    let n = p
        .add_block(id, Point::new(380., 165.), "Обработка", 3)
        .unwrap();
    let edge = p
        .connect(
            id,
            End::Block(n, Side::Right, 0.5),
            End::Block(n, Side::Left, 0.5),
            "Проверка",
        )
        .unwrap();
    let page = p.page_mut(id).unwrap();
    let a = page.arrows[0].clone();
    let (s, t) = (page.pos(a.a), page.pos(a.b));
    page.arrows[0].points = vec![
        s,
        s + Point::new(50., 0.),
        Point::new(s.x + 50., 70.),
        Point::new(t.x - 50., 70.),
        t - Point::new(50., 0.),
        t,
    ];
    let path = page.arrow(edge).unwrap().points.clone();
    let delta = Point::new(20., 51.);
    page.shift_selection(&[Selection::Block(n)], delta);
    assert_eq!(
        page.arrow(edge).unwrap().points,
        path.iter().map(|p| *p + delta).collect::<Vec<_>>()
    );
    routes(page);
    page.shift_selection(&[Selection::Block(n)], Point::new(0., -220.));
    assert!(page.arrow(edge).unwrap().points.is_empty());
    routes(page);
}
