use tamus::{Arrow, Block, End, Id, Notation, Page, Point, Project, Rect, Side, routing};

fn pair(notation: Notation) -> (Project, Id, Id, Id) {
    let mut p = Project::new("Запрос и ответ", notation);
    let id = p.models[0].root;
    let a = p
        .add_block(id, Point::new(120., 120.), "Запрос", 3)
        .unwrap();
    let b = p.add_block(id, Point::new(600., 292.), "Ответ", 3).unwrap();
    (p, id, a, b)
}
fn ports(a: Id, b: Id, t: f64) -> [End; 2] {
    [End::Block(a, Side::Right, t), End::Block(b, Side::Left, t)]
}
fn add(p: &mut Project, id: Id, ends: [End; 2]) -> Id {
    p.connect(id, ends[0], ends[1], "Копия").unwrap()
}
fn overlaps(a: &[Point], b: &[Point]) -> bool {
    a.windows(2).any(|p| {
        b.windows(2).any(|q| {
            let p0 = p[0];
            let p1 = p[1];
            let q0 = q[0];
            let q1 = q[1];
            let shared = |a: f64, b: f64, c: f64, d: f64| {
                a.max(b).min(c.max(d)) - a.min(b).max(c.min(d)) > 0.01
            };
            p0.x == p1.x && q0.x == q1.x && p0.x == q0.x && shared(p0.y, p1.y, q0.y, q1.y)
                || p0.y == p1.y && q0.y == q1.y && p0.y == q0.y && shared(p0.x, p1.x, q0.x, q1.x)
        })
    })
}
fn paths(d: &Page) -> Vec<Vec<Point>> {
    d.arrows.iter().map(|a| d.route(a)).collect()
}
fn verify(d: &Page) {
    let lines = paths(d);
    for (i, (line, a)) in lines.iter().zip(&d.arrows).enumerate() {
        assert_eq!(line[0], d.pos(a.a));
        assert_eq!(line.last(), Some(&d.pos(a.b)));
        assert!(line.iter().all(|&p| d.area().contains(p)));
        for s in line.windows(2) {
            assert_ne!(s[0].x == s[1].x, s[0].y == s[1].y, "{line:?}");
            assert!(
                d.blocks
                    .iter()
                    .all(|b| !routing::crosses(s[0], s[1], b.rect))
            );
        }
        for prev in &lines[..i] {
            assert!(!overlaps(line, prev), "{line:?} {prev:?}");
        }
    }
}
#[test]
fn second_sector_agrees_with_draft_on_all_sheet_types() {
    for notation in [Notation::Idef0, Notation::Dfd, Notation::Dfds] {
        let (mut p, id, a, b) = pair(notation);
        let first = add(&mut p, id, ports(a, b, 0.2));
        let ends = ports(a, b, 0.75);
        let before = p.page(id).unwrap();
        let original = before.arrow(first).unwrap().clone();
        let route = before.route(&original);
        let basic = routing::route(before, ends[0], ends[1]);
        assert!(overlaps(&route, &basic));
        let preview = before.draft_route(ends[0], ends[1], None);
        let second = add(&mut p, id, ends);
        let after = p.page(id).unwrap();
        assert_eq!(after.arrow(first).unwrap(), &original);
        assert_eq!(after.route(after.arrow(second).unwrap()), preview);
        assert_eq!(after.draft_route(ends[0], ends[1], Some(second)), preview);
        verify(after);
        let copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        let saved = copy.page(id).unwrap();
        verify(saved);
        assert_eq!(saved.route(saved.arrow(second).unwrap()), preview);
    }
}
#[test]
fn move_resize_and_center_separate_only_affected_runs() {
    let (mut p, id, a, b) = pair(Notation::Idef0);
    add(&mut p, id, ports(a, b, 0.2));
    add(&mut p, id, ports(a, b, 0.75));
    let d = p.page_mut(id).unwrap();
    let old = d.block(b).unwrap().rect;
    d.place(b, old.moved(Point::new(55., -32.)));
    verify(d);
    let mut bounds = old;
    bounds.h += 44.;
    d.place(b, bounds);
    verify(d);
    assert_eq!(d.center_all_ports(), 4);
    verify(d);
    assert_eq!(d.separate_routes(), 0);
}

#[test]
fn explicit_cleanup_is_stable_and_preserves_a_manual_caption_and_link() {
    let (mut p, id, a, b) = pair(Notation::Idef0);
    let first = add(&mut p, id, ports(a, b, 0.2));
    let second = add(&mut p, id, ports(a, b, 0.75));
    let d = p.page_mut(id).unwrap();
    let ea = d.arrow(second).unwrap();
    let straight = routing::route(d, ea.a, ea.b);
    let e = d.arrows.iter_mut().find(|e| e.id == second).unwrap();
    e.points = straight;
    e.fix_label(Rect::new(237., 56., 92., 26.), Some(0.33));
    e.cross = [78, 79];
    e.tunnel = [3, 0];
    let saved = d.clone();
    let mut reversed = saved.clone();
    reversed.arrows.reverse();
    assert_eq!(d.separate_routes(), 1);
    assert_eq!(reversed.separate_routes(), 1);
    reversed.arrows.reverse();
    assert_eq!(&reversed, d);
    verify(d);
    assert_eq!(saved.arrow(first), d.arrow(first));
    let mut expected = saved.arrow(second).unwrap().clone();
    let actual = d.arrow(second).unwrap();
    expected.points.clone_from(&actual.points);
    assert_eq!(&expected, actual);
    assert_eq!(d.separate_routes(), 0);
}

#[test]
fn legacy_partial_border_sectors_and_true_forks_stay_put() {
    let mut p = Page::new(1, Notation::Idef0);
    let joint = End::Joint(77, Point::new(270., 130.));
    let border = End::Border(Side::Left, 0.25);
    let free = End::Free(p.pos(border) + Point::new(30., 0.));
    p.arrows = vec![
        Arrow::new(1, 11, border, free, "Черновик"),
        Arrow::new(2, 12, border, free, "Второй"),
        Arrow::new(3, 13, End::Free(Point::new(200., 130.)), joint, "Ствол"),
        Arrow::new(4, 13, joint, End::Free(Point::new(270., 260.)), "Вниз"),
        Arrow::new(5, 13, joint, End::Free(Point::new(370., 130.)), "Дальше"),
    ];
    let original = p.clone();
    assert_eq!(p.separate_routes(), 0);
    assert_eq!(p, original);
}
#[test]
fn narrow_exits_do_not_double_back_between_two_ports_or_next_to_a_joint() {
    let mut d = Page::new(1, Notation::Idef0);
    d.blocks.push(Block::new(2, "Вход", Point::new(120., 120.)));
    d.blocks
        .push(Block::new(3, "Выход", Point::new(284., 120.)));
    let [a, b] = ports(2, 3, 0.5);
    assert_eq!(routing::route(&d, a, b), vec![d.pos(a), d.pos(b)]);
    let j = End::Joint(4, Point::new(d.pos(a).x + 13.8, 226.));
    d.blocks.pop();
    let turn = Point::new(d.pos(j).x, d.pos(a).y);
    assert_eq!(routing::route(&d, a, j), vec![d.pos(a), turn, d.pos(j)]);
    assert_eq!(routing::route(&d, j, a), vec![d.pos(j), turn, d.pos(a)]);
}

#[test]
fn three_parallel_flows_need_only_one_command() {
    let (mut p, id, a, b) = pair(Notation::Dfd);
    for t in [0.23, 0.5, 0.77] {
        add(&mut p, id, ports(a, b, t));
    }
    let d = p.page_mut(id).unwrap();
    // Simulate overlapping legacy routes which were calculated in isolation.
    for a in &mut d.arrows {
        a.reroute();
    }
    let original = paths(d);
    for (a, path) in d.arrows.iter_mut().zip(original) {
        a.points = path;
    }
    let mut p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let d = p.page_mut(id).unwrap();
    let lines = paths(d);
    assert!(overlaps(&lines[0], &lines[1]) && overlaps(&lines[1], &lines[2]));
    assert!(d.separate_routes() >= 2);
    verify(d);
    let aligned = d.clone();
    assert_eq!(d.separate_routes(), 0);
    assert_eq!(&aligned, d);
}

#[test]
fn ordered_bundle_is_separated_on_every_side_without_new_crossings() {
    for (out, input) in [
        (Side::Right, Side::Left),
        (Side::Bottom, Side::Top),
        (Side::Left, Side::Right),
        (Side::Top, Side::Bottom),
    ] {
        for sign in [-1., 1.] {
            let main = out.normal();
            let offset = Point::new(main.y.abs(), main.x.abs()) * sign * 164.;
            let c = Point::new(400., 220.);
            let mut d = Page::new(1, Notation::Dfd);
            let delta = main * 252. + offset;
            for (id, mult) in [(2, -0.5), (3, 0.5)] {
                let mut block = Block::new(id, "Блок", c + delta * mult);
                block.rect = Rect::at(block.rect.center(), 98., 85.);
                d.blocks.push(block);
            }
            for i in 1..=12 {
                let t = i as f64 / 13.;
                d.arrows.push(Arrow::new(
                    30 + i,
                    80 + i,
                    End::Block(2, out, t),
                    End::Block(3, input, t),
                    "Поток",
                ));
            }
            assert!(d.separate_routes() >= 11);
            verify(&d);
            let paths = paths(&d);
            for (i, p) in paths.iter().enumerate() {
                assert_eq!(p.len(), 4);
                let advance = |p: Point| p.x * main.x + p.y * main.y;
                if i > 0 {
                    let neighbor = &paths[i - 1];
                    assert!((advance(neighbor[1]) - advance(p[1])) * sign >= 6.);
                }
            }
            assert_eq!(d.separate_routes(), 0);
        }
    }
}

#[test]
fn cannot_swing_a_bundle_across_a_note_or_new_obstacle() {
    let (mut p, id, a, b) = pair(Notation::Dfd);
    for t in [0.2, 0.5, 0.8] {
        add(&mut p, id, ports(a, b, t));
    }
    let d = p.page_mut(id).unwrap();
    for a in &mut d.arrows {
        a.reroute();
    }
    let obstacle = Rect::new(305., 160., 96., 87.);
    d.notes.push(tamus::model::Note {
        text: "Примечание".into(),
        rect: obstacle,
        color: 0,
        font: Default::default(),
    });
    let _ = d.separate_routes();
    verify(d);
    for line in paths(d) {
        assert!(
            line.windows(2)
                .all(|s| !routing::crosses(s[0], s[1], obstacle))
        );
    }
}

#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn feedback_sectors_separate_and_reopen_in_all_three_teaching_models() {
    fn shared(d: &Page) -> usize {
        let routes = paths(d);
        routes
            .iter()
            .enumerate()
            .map(|(i, a)| routes[..i].iter().filter(|b| overlaps(a, b)).count())
            .sum()
    }
    for file in [
        "ru/Пример модели.rsf",
        "ru/Model example.rsf",
        "en/Enterprise activity.rsf",
    ] {
        let mut p = Project::open(&std::path::Path::new("../ramus/dest/doc").join(file)).unwrap();
        let mut before = 0;
        let mut after = 0;
        for d in p.models[0].pages.values_mut() {
            let original = d.clone();
            assert_eq!(d.separate_routes(), 0);
            assert_eq!(d, &original);
            // Simulate resetting every route, leaving text and every
            // branch point in the original author's chosen position.
            for a in &mut d.arrows {
                a.points.clear();
            }
            before += shared(d);
            d.separate_routes();
            after += shared(d);
            assert_eq!(d.separate_routes(), 0);
            for (a, b) in d.arrows.iter().zip(&original.arrows) {
                assert_eq!((a.a, a.b, a.cross, a.tunnel), (b.a, b.b, b.cross, b.tunnel));
            }
        }
        // Two partial border sectors have identical fixed endpoints.
        assert!(after <= 1 && before > after, "{file}: {before} -> {after}");
        let copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        for d in p.models[0].pages.values() {
            let new = copy.page(d.id).unwrap();
            for a in &d.arrows {
                let r = d.route(a);
                let actual = new.route(new.arrow(a.id).unwrap());
                assert_eq!(r.len(), actual.len());
                assert!(r.iter().zip(actual).all(|(p, q)| p.distance(q) < 0.01));
            }
        }
    }
}
