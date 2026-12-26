use tamus::{
    End, Notation, Point, Project, Side,
    decomposition::{Layout, MAX, MIN},
    editing::{Selection, Session},
    render,
};

#[test]
fn count_preview_and_created_blocks_match_without_overlapping_or_hiding_ports() {
    for layout in [Layout::Stairs, Layout::Grid] {
        for notation in [Notation::Idef0, Notation::Dfd, Notation::Dfds] {
            let mut p = Project::new("Согласование", notation);
            let root = p.models[0].root;
            let block = p
                .add_block(root, Point::new(380., 210.), "Заказ", 3)
                .unwrap();
            p.connect(
                root,
                End::Border(Side::Left, 0.5),
                End::Block(block, Side::Left, 0.5),
                "Заявка",
            )
            .unwrap();
            for n in MIN..=MAX {
                let mut copy = p.clone();
                let mut names = vec![String::new(); n];
                names[0] = "Первое действие".to_string();
                let ids = copy
                    .decompose_blocks(root, block, notation, layout, &names)
                    .unwrap();
                let d = copy.page(block).unwrap();
                assert_eq!(d.arrows.len(), 1);
                assert_eq!(d.blocks.len(), n);
                assert_eq!(d.blocks[0].name, "Первое действие");
                assert_eq!(d.blocks[1].name, "Процесс 2");
                let preview = layout.boxes(d.area(), n).unwrap();
                for (i, b) in d.blocks.iter().enumerate() {
                    assert_eq!(b.rect, preview[i]);
                    assert_eq!(b.id, ids[i]);
                    assert!(d.area().expand(-70.).contains(b.rect.min()));
                    assert!(d.area().expand(-70.).contains(b.rect.max()));
                    assert!(
                        d.blocks[i + 1..]
                            .iter()
                            .all(|other| !other.rect.expand(3.).overlaps(b.rect))
                    );
                }
                let paired = copy.page(root).unwrap().arrows[0].cross[1];
                assert!(paired >= 0);
                assert_eq!(d.arrows[0].cross[0], paired);
                assert!(
                    copy.decompose_blocks(root, block, notation, layout, &names)
                        .is_err()
                );
                if n == 20 {
                    let loaded = Project::from_rsf(&copy.rsf().unwrap()).unwrap();
                    let d = loaded.page(block).unwrap();
                    assert_eq!(
                        (d.notation, d.blocks.len(), d.arrows.len()),
                        (notation, n, 1)
                    );
                }
            }
            for n in [0, 1, 21] {
                let before = p.rsf().unwrap();
                assert!(
                    p.decompose_blocks(root, block, notation, layout, &vec![String::new(); n])
                        .is_err()
                );
                assert_eq!(before, p.rsf().unwrap());
            }
        }
    }
}
#[test]
fn readers_have_three_complete_rows_including_on_wide_sheets() {
    let mut p = Project::demo();
    let m = &mut p.models[0];
    for size in ["A4", "A3", "A4x3"] {
        let d = m.pages.get_mut(&m.root).unwrap();
        d.size = size.to_string();
        let k = d.area().w / 800.;
        let svg = render::svg(m, m.root).unwrap();
        for row in 1..=3 {
            let y = tamus::model::TOP / 4. * row as f64;
            assert!(
                svg.contains(&format!("M{} {y}L{} {y}", 400. * k, 686. * k)),
                "{size} row {row}"
            );
        }
    }
}
#[test]
fn temporary_page_moves_actual_arrow_ports_and_matches_the_saved_edit() {
    let p = Project::demo();
    let mut doc = Session::new(p, true);
    let id = doc.page().unwrap().blocks[0].id;
    let delta = Point::new(35., -50.);
    doc.select(Some(Selection::Block(id)));
    let before = doc.page().unwrap().clone();
    let mut during = before.clone();
    during.shift_selection(doc.selection(), delta);
    assert_eq!(doc.page().unwrap(), &before);
    assert!(!doc.dirty());
    assert_eq!(before.arrows.len(), 4);
    for arrow in &during.arrows {
        let path = during.route(arrow);
        assert!(
            path.windows(2)
                .all(|p| p[0].x == p[1].x || p[0].y == p[1].y)
        );
        for (i, end) in arrow.ends().iter().enumerate() {
            let expected = if end.block() == Some(id) {
                before.pos(*end) + delta
            } else {
                before.pos(*end)
            };
            assert_eq!(during.pos(*end), expected);
            assert_eq!(
                if i == 0 {
                    path[0]
                } else {
                    *path.last().unwrap()
                },
                expected
            );
        }
    }
    let scene = render::sheet_geometry(doc.model().unwrap(), &during)
        .unwrap()
        .0;
    doc.shift(delta, None).unwrap();
    assert_eq!(doc.page().unwrap(), &during);
    assert_eq!(
        render::svg(doc.model().unwrap(), doc.page_id()).unwrap(),
        scene
    );
    doc.undo();
    assert_eq!(doc.page().unwrap(), &before);
    assert!(!doc.dirty());
}
