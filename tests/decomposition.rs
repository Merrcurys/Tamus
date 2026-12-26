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

#[test]
fn night_display_keeps_paths_custom_hues_and_the_entire_original_export() {
    use tamus::render::SheetStyle;
    let mut p = Project::demo();
    let root = p.models[0].root;
    let page = p.page_mut(root).unwrap();
    page.blocks[0].fill = 0x00ff00;
    page.arrows[0].color = 0xff0000;
    page.arrows[1].color = 0x0000ff;
    page.arrows[2].transparent = false;
    let m = &p.models[0];
    let d = &m.pages[&root];
    let raw = p.rsf().unwrap();
    let (original, normal) = render::svg_geometry(m, root).unwrap();
    assert!(original.contains("#ffffeb") && original.contains("#00ff00"));
    let (dark, night) = render::display_sheet(m, d, SheetStyle::Dark).unwrap();
    assert_ne!(dark, original);
    assert!(!dark.contains("#ffffeb") && !dark.contains("#000000"));
    assert!(dark.contains("#1a2738") && dark.contains("#e2edfc"));
    assert!(dark.contains("#115822") && !dark.contains("#00ff00"));
    assert!(dark.contains("#ff9b9b") || dark.contains("#ff9c9c"));
    assert!(dark.contains("#aaaaff") || dark.contains("#ababff"));
    assert_eq!(normal.len(), night.len());
    for (a, b) in normal.iter().zip(night.iter()) {
        assert_eq!((a.id, &a.points, a.label), (b.id, &b.points, b.label));
    }
    let bitmap = render::pixmap(&dark, 1.).unwrap();
    assert!(bitmap.width() > 600);
    assert_eq!(original, render::svg(m, root).unwrap());
    assert_eq!(raw, p.rsf().unwrap());
}

#[test]
fn moving_an_obstacle_detours_only_routes_that_it_blocks() {
    use tamus::routing::crosses;
    let mut p = Project::new("Продажа", Notation::Idef0);
    let id = p.models[0].root;
    let block = p
        .add_block(id, Point::new(390., 100.), "Проверить", 3)
        .unwrap();
    for y in [0.5, 0.87] {
        p.connect(
            id,
            End::Border(Side::Left, y),
            End::Border(Side::Right, y),
            "Поток",
        )
        .unwrap();
    }
    let page = p.page_mut(id).unwrap();
    for i in 0..2 {
        page.arrows[i].points = page.route(&page.arrows[i]);
    }
    let mut session = Session::new(p, true);
    session.select(Some(Selection::Block(block)));
    let original = session.page().unwrap().clone();
    session.shift(Point::default(), None).unwrap();
    assert!(!session.dirty());
    let delta = Point::new(0., original.area().center().y - 100.);
    let mut preview = original.clone();
    preview.shift_selection(session.selection(), delta);
    assert!(preview.arrows[0].points.is_empty());
    assert_eq!(original.arrows[1], preview.arrows[1]);
    let detour = preview.route(&preview.arrows[0]);
    assert!(detour.len() >= 4);
    let bounds = preview.blocks[0].rect;
    assert!(!detour.windows(2).any(|r| crosses(r[0], r[1], bounds)));
    session.shift(delta, None).unwrap();
    assert_eq!(session.page().unwrap(), &preview);
    assert!(session.undo());
    assert_eq!(session.page().unwrap(), &original);
}

fn check_live_image(
    cache: &mut render::LiveSheet,
    model: &tamus::Model,
    page: &tamus::Page,
    style: render::SheetStyle,
    scale: f32,
) {
    let (a, paths) = cache.draw(model, page, style, scale).unwrap();
    let (svg, expected) = render::display_sheet(model, page, style).unwrap();
    let b = render::pixmap(&svg, scale).unwrap();
    assert_eq!((a.width(), a.height()), (b.width(), b.height()));
    assert_eq!(paths.len(), expected.len());
    for (p, q) in paths.iter().zip(&expected) {
        assert_eq!(
            (p.id, &p.points, p.label, p.leader),
            (q.id, &q.points, q.label, q.leader)
        );
    }
    // A cached transparent sprite is composited in a separate pass. Rounding
    // of premultiplied components can differ slightly at antialiased edges.
    let mut total = 0usize;
    for (i, (x, y)) in a.data().iter().zip(b.data()).enumerate() {
        let diff = x.abs_diff(*y);
        assert!(diff <= 8, "{style:?} scale={scale} channel {i} {x} != {y}");
        total += diff as usize;
    }
    assert!(
        total < a.data().len() / 40,
        "{style:?} {scale} delta={total}"
    );
}

#[test]
fn live_layers_invalidate_on_drag_resize_content_theme_and_resolution_change() {
    use render::SheetStyle::*;
    let p = Project::demo();
    let m = &p.models[0];
    let child = m.pages[&m.root].blocks[0].id;
    let mut page = m.pages[&child].clone();
    let first = page.blocks[0].clone();
    let mut cache = render::LiveSheet::default();
    check_live_image(&mut cache, m, &page, Original, 1.5);
    page.place(first.id, first.rect.moved(Point::new(52., 43.)));
    check_live_image(&mut cache, m, &page, Original, 1.5);
    page.blocks[0].name = "Новая подпись".into();
    page.arrows[0].hidden = true;
    page.arrows[1].transparent = false;
    page.arrows[2].name = "Ответственный".into();
    page.place(first.id, first.rect.expand(9.));
    check_live_image(&mut cache, m, &page, Original, 1.5);
    check_live_image(&mut cache, m, &page, Dark, 1.5);
    check_live_image(&mut cache, m, &page, Dark, 1.);
    check_live_image(&mut cache, m, &m.pages[&m.root], Dark, 1.);
}

#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn legacy_live_dense_sheet_has_no_stale_marks() {
    let p = Project::open(std::path::Path::new(
        "../ramus/dest/doc/ru/Model example.rsf",
    ))
    .unwrap();
    let m = &p.models[0];
    let sheet = m
        .pages
        .values()
        .filter(|d| !d.blocks.is_empty())
        .max_by_key(|d| d.arrows.len())
        .unwrap();
    assert!(sheet.arrows.len() >= 40);
    let b = &sheet.blocks[0];
    let mut cache = render::LiveSheet::default();
    for style in [render::SheetStyle::Original, render::SheetStyle::Dark] {
        for delta in [0., 13., 27.] {
            let mut page = sheet.clone();
            page.place(b.id, b.rect.moved(Point::new(delta, delta * 1.5)));
            check_live_image(&mut cache, m, &page, style, 1.5);
        }
    }
}

#[test]
fn same_day_readers_keep_their_order_across_ramus_and_tamus() {
    use tamus::model::Reader;
    let mut p = Project::demo();
    let page = p.models[0].root;
    p.page_mut(page).unwrap().readers = (0..1002)
        .map(|index| Reader {
            name: format!("Читатель {index}"),
            date: if index == 1001 {
                "2026-01-14"
            } else {
                "2026-01-17"
            }
            .to_owned(),
        })
        .collect();
    let mut loaded = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(
        loaded.page(page).unwrap().readers,
        p.page(page).unwrap().readers
    );
    loaded
        .page_mut(page)
        .unwrap()
        .readers
        .sort_by_key(|r| r.date.clone());
    assert!(p.compare(&loaded).unwrap().changes.is_empty());
    assert_eq!(
        render::svg(&p.models[0], page).unwrap(),
        render::svg(&loaded.models[0], page).unwrap()
    );
    loaded.page_mut(page).unwrap().readers.swap(1000, 1001);
    assert_eq!(p.compare(&loaded).unwrap().changes.len(), 1);
    assert_ne!(
        render::svg(&p.models[0], page).unwrap(),
        render::svg(&loaded.models[0], page).unwrap()
    );
}
