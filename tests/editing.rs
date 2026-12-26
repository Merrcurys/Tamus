use tamus::{
    Point, Project,
    editing::{Alignment, Selection, Session},
};
#[test]
fn edit_undo_and_save_boundary() {
    let mut s = Session::new(Project::demo(), true);
    let id = s.page().unwrap().blocks[0].id;
    let pos = s.page().unwrap().blocks[0].rect;
    s.select(Some(Selection::Block(id)));
    for _ in 0..10 {
        s.shift(Point::new(1., 0.), Some(1)).unwrap();
    }
    s.mark_saved();
    s.shift(Point::new(0., 1.), Some(1)).unwrap();
    assert!(s.dirty() && s.undo() && !s.dirty());
    assert_eq!(
        s.page().unwrap().blocks[0].rect,
        pos.moved(Point::new(10., 0.))
    );
    assert!(s.undo() && s.dirty());
    assert_eq!(s.page().unwrap().blocks[0].rect, pos);
    assert!(!s.undo() && s.redo() && !s.dirty());
    s.remove().unwrap();
    assert!(s.dirty() && !s.redo());
    assert!(s.project().page(id).is_none());
    assert!(s.undo() && s.project().page(id).is_some());
}

#[test]
fn clipboard_remaps_edges_and_failed_edit_is_atomic() {
    let mut s = Session::new(Project::demo(), true);
    assert!(s.navigate(s.page().unwrap().blocks[0].id));
    let ids = s
        .page()
        .unwrap()
        .blocks
        .iter()
        .map(|b| b.id)
        .collect::<Vec<_>>();
    s.select_many(ids.iter().map(|&id| Selection::Block(id)).collect());
    let f = s.copy().unwrap();
    s.paste(&f, Point::new(0., 65.)).unwrap();
    assert_eq!(s.page().unwrap().blocks.len(), 6);
    assert_eq!(s.page().unwrap().arrows.len(), 10);
    for a in &s.page().unwrap().arrows[8..] {
        assert!(a.ends().iter().all(|e| !ids.contains(&e.block().unwrap())));
    }
    s.align(Alignment::Left).unwrap();
    assert_eq!(
        s.page().unwrap().blocks[3].rect.x,
        s.page().unwrap().blocks[5].rect.x
    );
    let data = s.project().rsf().unwrap();
    let rev = s.revision();
    assert!(
        s.edit::<()>("Ошибка", |p| {
            p.models.clear();
            anyhow::bail!("отказ")
        })
        .is_err()
    );
    assert_eq!(s.revision(), rev);
    assert_eq!(data, s.project().rsf().unwrap());
    assert!(s.undo() && s.undo() && !s.dirty());
}

#[test]
fn blocks_never_pile_up_on_the_frame_and_repeated_moves_do_not_pollute_undo() {
    let mut s = Session::new(Project::demo(), true);
    let id = s.page().unwrap().blocks[0].id;
    assert!(s.navigate(id));
    let before = s.page().unwrap().clone();
    let selected = before
        .blocks
        .iter()
        .map(|b| Selection::Block(b.id))
        .collect::<Vec<_>>();
    s.select_many(selected.clone());
    for direction in [-1., 1.] {
        let delta = Point::new(1999. * direction, 2000. * direction);
        let mut preview = before.clone();
        preview.shift_selection(&selected, delta);
        s.shift(delta, None).unwrap();
        let d = s.page().unwrap();
        assert_eq!(d, &preview);
        let offset = d.blocks[0].rect.min() - before.blocks[0].rect.min();
        assert!(offset.x * direction > 0. && offset.y * direction > 0.);
        for (i, b) in d.blocks.iter().enumerate() {
            assert_eq!(b.rect, before.blocks[i].rect.moved(offset));
            assert!(d.area().contains(b.rect.min()) && d.area().contains(b.rect.max()));
            assert!(
                !d.blocks[(i + 1)..]
                    .iter()
                    .any(|other| b.rect.overlaps(other.rect))
            );
        }
        let rev = s.revision();
        s.shift(delta, None).unwrap();
        assert_eq!(s.revision(), rev);
        assert!(s.undo() && !s.dirty());
        assert_eq!(s.page().unwrap(), &before);
    }
}

#[test]
fn selecting_everything_does_not_pin_automatic_captions_after_reopen() {
    let mut p = Project::from_rsf(&Project::demo().rsf().unwrap()).unwrap();
    let page = p.models[0].root;
    let d = p.page_mut(page).unwrap();
    assert!(d.arrows.iter().all(|a| a.label.is_some()));
    let mut ordering = Selection::all(d);
    let mut reverse = d.clone();
    d.shift_selection(&ordering, Point::new(-65., 22.));
    ordering.reverse();
    reverse.shift_selection(&ordering, Point::new(-65., 22.));
    assert_eq!(d, &reverse);
    assert!(d.arrows.iter().all(|a| a.label.is_none()));
    let first = d.arrow_geometry();
    let id = d.blocks[0].id;
    d.shift_selection(&[Selection::Block(id)], Point::new(40., -16.));
    let after = d.arrow_geometry();
    for (a, b) in first.iter().zip(after) {
        assert_ne!(a.label, b.label);
    }
}

#[test]
fn mixed_selection_keeps_the_manual_caption_at_a_fixed_distance() {
    let mut p = Project::demo();
    let page = p.models[0].root;
    let d = p.page_mut(page).unwrap();
    let rect = tamus::Rect::new(18., 72., 65., 18.);
    d.arrows[0].fix_label(rect, None);
    let old = d.blocks[0].rect;
    let items = [
        Selection::Arrow(d.arrows[0].id),
        Selection::Block(d.blocks[0].id),
    ];
    d.shift_selection(&items, Point::new(-132., 5.));
    let applied = Point::new(-18., 5.);
    assert_eq!(d.arrows[0].label, Some(rect.moved(applied)));
    assert_eq!(d.blocks[0].rect, old.moved(applied));
}

#[test]
fn dragged_blocks_do_not_swallow_inset_interface_ports_on_any_edge() {
    use tamus::validate::Rule;
    let seed = Project::demo();
    let mut p = Project::from_rsf(&seed.rsf().unwrap()).unwrap();
    let root = p.models[0].root;
    let id = p.page(root).unwrap().blocks[0].id;
    for delta in [
        Point::new(-900., 25.),
        Point::new(900., -26.),
        Point::new(25., -900.),
        Point::new(-25., 900.),
    ] {
        let d = p.page_mut(root).unwrap();
        let original = d.clone();
        d.shift_selection(&[Selection::Block(id)], delta);
        let b = &d.blocks[0];
        for a in &d.arrows {
            let path = d.route(a);
            for end in a.ends() {
                if matches!(end, tamus::End::Border(..)) {
                    assert!(!b.rect.contains(d.pos(end)));
                }
            }
            assert!(
                path.windows(2)
                    .all(|pair| !tamus::routing::crosses(pair[0], pair[1], b.rect)),
                "{path:?}"
            );
        }
        *d = original;
    }
    let d = p.page_mut(id).unwrap();
    let ids = d
        .blocks
        .iter()
        .take(2)
        .map(|b| Selection::Block(b.id))
        .collect::<Vec<_>>();
    d.shift_selection(&ids, Point::new(-305., 25.));
    let offset = d.blocks[2].rect.y - d.blocks[1].rect.y;
    d.shift_selection(&ids[1..], Point::new(0., offset));
    let copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert!(
        !copy.models[0]
            .issues()
            .iter()
            .any(|e| e.rule == Rule::BlockCrossing)
    );
}
