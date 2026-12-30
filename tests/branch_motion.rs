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

#[test]
fn copying_selected_blocks_includes_only_paths_between_them() {
    let (mut p, src, ids, old_joint, side) = branched();
    let dst = p.add_model("Назначение", Notation::Idef0).unwrap();
    let mut doc = Session::new(p, true);
    let source = doc.page().unwrap().clone();
    for count in [1, 2, 3] {
        assert!(doc.navigate(src));
        doc.select_many(ids[..count].iter().copied().map(Selection::Block).collect());
        let f = doc.copy().unwrap();
        assert!(doc.navigate(dst));
        let offset = Point::new(-16., 10.);
        doc.paste(&f, offset).unwrap();
        let d = doc.page().unwrap();
        assert_eq!(d.blocks.len(), count);
        assert_eq!(d.arrows.len(), [0, 0, 2, 3][count]);
        assert!(d.arrows.iter().flat_map(|a| a.ends()).all(|e| {
            match e {
                End::Block(n, ..) => !ids.contains(&n) && d.block(n).is_some(),
                End::Joint(k, ..) => k != old_joint,
                _ => false,
            }
        }));
        routes(d);
        if count == 3 {
            let path = source
                .arrow(side)
                .unwrap()
                .points
                .iter()
                .map(|p| *p + offset)
                .collect::<Vec<_>>();
            assert_eq!(
                d.arrows.iter().find(|e| e.name == "Копия").unwrap().points,
                path
            );
            let fresh = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
            let pasted = fresh.page(dst).unwrap();
            routes(pasted);
            assert_eq!(pasted.arrows.len(), 3);
            assert_eq!(fresh.page(src).unwrap(), &source);
        }
        assert!(doc.undo());
        assert!(!doc.page().unwrap().has_content());
    }
}

#[test]
fn duplicates_keep_local_labels_and_independent_stream_links_only_in_the_same_project() {
    let (mut p, src, ids, _, _) = branched();
    let dst = p.add_model("Назначение", Notation::Dfd).unwrap();
    let q = p.add_catalog("Роли").unwrap();
    let item = p.add_item(q, -1, "Эксперт").unwrap();
    let original = p.page(src).unwrap().arrows[0].stream;
    let branch = p.page_mut(src).unwrap();
    branch.blocks[0].owner = item;
    branch.blocks[2].link = ids[1];
    let other = branch
        .arrows
        .iter_mut()
        .filter(|a| a.stream == original)
        .nth(1)
        .unwrap();
    other.alternative = true;
    other.name = "Локальное имя".into();
    other.hidden = false;
    p.set_stream_items(original, &[(item, "00|согласован".into())], true)
        .unwrap();
    let mut doc = Session::new(p, true);
    doc.select_many(ids.map(Selection::Block).to_vec());
    let f = doc.copy().unwrap();
    doc.navigate(dst);
    doc.paste(&f, Point::new(0., 10.)).unwrap();
    let copy = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
    let d = copy.page(dst).unwrap();
    let stream = d.arrows[0].stream;
    assert_ne!(original, stream);
    assert_eq!(d.blocks[0].owner, item);
    assert_eq!(d.blocks[2].link, d.blocks[1].id);
    assert!(
        d.arrows
            .iter()
            .any(|e| e.name == "Локальное имя" && e.alternative && e.stream == stream)
    );
    assert_eq!(
        copy.db.stream_items(stream),
        vec![(item, "00|согласован".into())]
    );
    assert!(d.arrows[0].name.contains("Эксперт"));
    let mut remote = Session::new(Project::new("Другой файл", Notation::Dfd), true);
    remote.paste(&f, Point::default()).unwrap();
    let page = remote.page().unwrap();
    assert_eq!(page.blocks[0].owner, -1);
    assert_eq!(page.blocks[2].link, page.blocks[1].id);
    assert!(
        page.arrows
            .iter()
            .all(|e| remote.project().db.stream_items(e.stream).is_empty())
    );
    assert_eq!(page.arrows[0].name, d.arrows[0].name);
}

#[test]
fn desktop_paste_finds_an_open_spot_with_one_translation_for_the_whole_group() {
    let mut p = Project::new("Схема", Notation::Dfd);
    let src = p.models[0].root;
    let ids = [
        p.add_block(src, Point::new(480., 293.), "Проверить", 3)
            .unwrap(),
        p.add_block(src, Point::new(715., 391.), "Подписать", 3)
            .unwrap(),
    ];
    p.connect(
        src,
        End::Block(ids[0], Side::Right, 0.5),
        End::Block(ids[1], Side::Left, 0.5),
        "План",
    )
    .unwrap();
    let mut doc = Session::new(p, true);
    doc.select_many(ids.map(Selection::Block).to_vec());
    let f = doc.copy().unwrap();
    let result = doc.paste_near(&f, Point::new(20., 20.)).unwrap();
    assert!(result);
    let d = doc.page().unwrap();
    let delta = d.blocks[2].rect.min() - d.blocks[0].rect.min();
    assert_eq!(delta, d.blocks[3].rect.min() - d.blocks[1].rect.min());
    assert_eq!(d.arrows.len(), 2);
    assert!(
        d.blocks[2..]
            .iter()
            .all(|b| d.blocks[..2].iter().all(|old| !b.rect.overlaps(old.rect)))
    );
    routes(d);
    assert!(doc.undo());
    assert_eq!(doc.page().unwrap().blocks.len(), 2);
}

#[test]
fn duplicating_a_fork_in_place_keeps_both_junctions_clear_and_both_paths_connected() {
    let (mut p, root, _, j, _) = branched();
    // A multi-process root is allowed in DFD.
    p.page_mut(root).unwrap().notation = Notation::Dfd;
    let mut doc = Session::new(p, true);
    let original = doc.page().unwrap().clone();
    let selected = Selection::all(&original);
    doc.select_many(selected);
    let f = doc.copy().unwrap();
    assert!(doc.paste_near(&f, Point::new(20., 20.)).unwrap());
    let copy = doc.page().unwrap();
    assert_eq!(copy.blocks.len(), 6);
    assert_eq!(copy.arrows.len(), 6);
    assert_eq!(joint(copy, j), joint(&original, j));
    let offset = copy.blocks[3].rect.min() - original.blocks[0].rect.min();
    let new = copy
        .arrows
        .iter()
        .flat_map(|e| e.ends())
        .find_map(|e| {
            if let End::Joint(k, _) = e
                && k != j
            {
                Some(k)
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(joint(copy, new), joint(&original, j) + offset);
    routes(copy);
    let next = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
    routes(next.page(doc.page_id()).unwrap());
}

#[test]
fn exact_paste_keeps_the_block_offset_even_when_a_junction_has_to_move() {
    let (p, _, ids, _, _) = branched();
    let mut doc = Session::new(p, true);
    doc.select_many(ids.map(Selection::Block).to_vec());
    let f = doc.copy().unwrap();
    let offset = Point::new(158., 20.);
    doc.paste(&f, offset).unwrap();
    let copy = doc.page().unwrap();
    assert_eq!(copy.blocks[3].rect, copy.blocks[0].rect.moved(offset));
    routes(copy);
}

#[test]
fn inserting_over_a_junction_moves_it_and_the_drag_tool_respects_its_final_size() {
    let (mut p, page, _, j, _) = branched();
    let before = p.page(page).unwrap().clone();
    let fork = joint(&before, j);
    let at = fork + Point::new(0., 36.);
    p.add_block_sized(page, at, "Малый блок", 3, Some(Rect::at(at, 62., 22.)))
        .unwrap();
    assert_eq!(joint(p.page(page).unwrap(), j), fork);
    routes(p.page(page).unwrap());
    let id = p
        .add_block_sized(page, fork, "Рядом", 3, Some(Rect::at(fork, 72., 30.)))
        .unwrap();
    let d = p.page(page).unwrap();
    assert!(!d.block(id).unwrap().rect.contains(joint(d, j)));
    routes(d);
}

#[test]
fn standalone_segment_labels_remain_distinct_without_the_original_stream_head() {
    let (mut p, src, _, _, _) = branched();
    let dst = p.add_model("Получатель", Notation::Dfd).unwrap();
    let branch = p.page_mut(src).unwrap();
    let common = branch.arrows[0].stream;
    for (i, a) in branch.arrows.iter_mut().enumerate() {
        a.stream = common;
        a.alternative = i != 0;
        a.name = format!("Ветка {i}");
        a.hidden = false;
    }
    let edges = branch.arrows[1..]
        .iter()
        .map(|a| Selection::Arrow(a.id))
        .collect();
    let mut doc = Session::new(p, true);
    doc.select_many(edges);
    let f = doc.copy().unwrap();
    doc.navigate(dst);
    doc.paste(&f, Point::default()).unwrap();
    let copy = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
    let labels = copy
        .page(dst)
        .unwrap()
        .arrows
        .iter()
        .map(|a| a.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(labels, ["Ветка 1", "Ветка 2"]);
}

#[test]
fn moving_part_of_a_branch_between_levels_keeps_the_fork_and_external_destination() {
    use tamus::hierarchy::{Interface, Interfaces, Port};
    let (mut p, root, [a, b, c], joint, external) = branched();
    let dest = p
        .add_block(root, Point::new(560., 355.), "Новый уровень", 3)
        .unwrap();
    p.decompose(root, dest, Notation::Idef0).unwrap();
    p.add_block(dest, Point::new(115., 342.), "Начало", 3)
        .unwrap();
    let mut doc = Session::new(p, true);
    doc.select_many(vec![Selection::Block(a), Selection::Block(b)]);
    let cut = doc.prepare_move().unwrap();
    doc.navigate(dest);
    let r = doc.move_here(&cut).unwrap();
    assert_eq!((r.moved, r.continued), (2, 1));
    let p = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
    let parent = p.page(root).unwrap();
    let child = p.page(dest).unwrap();
    assert_eq!(child.arrows.len(), 3);
    assert_eq!(parent.arrows.len(), 1);
    let arrow = parent.arrow(external).unwrap();
    assert_eq!(arrow.a.block(), Some(dest));
    assert_eq!(arrow.b.block(), Some(c));
    let index = Interfaces::new(p.model(root).unwrap());
    let Interface::Linked(port) = index.state(Port::new(root, external, 0)) else {
        panic!()
    };
    let tip = child.arrow(port.arrow).unwrap();
    assert_eq!(tip.name, "Копия");
    assert_eq!(tip.stream, arrow.stream);
    let pts = child
        .arrows
        .iter()
        .flat_map(|e| e.ends())
        .filter_map(|anchor| match anchor {
            End::Joint(id, pos) if id == joint => Some(pos),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(pts.len(), 3);
    assert!(pts.iter().all(|pt| pt.distance(pts[0]) < 0.0001));
    assert!(child.block(a).is_some() && child.block(b).is_some());
}
