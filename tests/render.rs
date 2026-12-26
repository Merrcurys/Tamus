use tamus::{Notation, Point, Project, render};
#[test]
fn one_scene_supplies_all_exports() {
    let mut p = Project::demo();
    let m = &mut p.models[0];
    m.project = "Данные <&> макет".into();
    let root = m.root;
    let child = m.pages[&root].blocks[0].id;
    let svg = render::svg(m, root).unwrap();
    let doc = roxmltree::Document::parse(&svg).unwrap();
    assert_eq!(doc.root_element().attribute("width"), Some("800"));
    assert!(
        doc.descendants()
            .any(|n| n.text().is_some_and(|s| s.contains("Данные <&>")))
    );
    let bytes = render::export(m, child, "png", 1.).unwrap();
    let img = image::load_from_memory(&bytes).unwrap();
    assert_eq!((img.width(), img.height()), (800, 555));
    assert_ne!(img.get_pixel(27, 27), img.get_pixel(140, 173));
    let jpeg = render::export(m, root, "jpeg", 0.5).unwrap();
    assert_eq!(image::load_from_memory(&jpeg).unwrap().width(), 400);
    let pdf = render::pdf(m, &[root, child]).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    assert!(String::from_utf8_lossy(&pdf).contains("/Count 2"));
    assert!(render::export(m, root, "png", 9999.).is_err());
    assert!(render::export(m, root, "webp", 1.).is_err());
}
use image::GenericImageView;
#[test]
fn dfd_and_sheet_formats() {
    let mut p = Project::new("Продажи", Notation::Dfd);
    let id = p.models[0].root;
    for (x, kind, name) in [
        (150., 1001, "Партнёр"),
        (400., 1, "Продать"),
        (650., 1002, "Заказы"),
    ] {
        p.add_block(id, Point::new(x, 200.), name, kind).unwrap();
    }
    let old = p.page(id).unwrap().blocks[0].rect;
    p.page_mut(id).unwrap().resize_sheet("A3x2");
    let s = render::svg(&p.models[0], id).unwrap();
    for label in ["Партнёр", "Продать", "Заказы", "D1"] {
        assert!(s.contains(label), "{label}");
    }
    assert!(s.contains("width=\"3200\""));
    p.page_mut(id).unwrap().resize_sheet("A4");
    assert!(old.max().distance(p.page(id).unwrap().blocks[0].rect.max()) < 0.0001);
}
#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn classifier_labels_in_legacy_render() {
    let p = Project::open(std::path::Path::new(
        "../ramus/dest/doc/ru/Model example.rsf",
    ))
    .unwrap();
    let m = &p.models[0];
    let child = m.pages[&m.root].blocks[0].id;
    let svg = render::svg(m, child).unwrap();
    for text in ["Устав", "Решения совета", "Транспортные", "Нормативно"]
    {
        assert!(svg.contains(text), "Не найдено {text}");
    }
}

#[test]
fn automatic_captions_avoid_neighbors_and_preserve_manual_bounds() {
    use tamus::{End, Rect, Side, editing::Selection};
    let mut p = Project::new("Контроль", Notation::Idef0);
    let root = p.models[0].root;
    let block = p
        .add_block(root, Point::new(400., 240.), "Компания", 3)
        .unwrap();
    let controls = [
        "Решения совета предприятия",
        "Устав",
        "Нормативно-правовые акты",
    ];
    for (i, name) in controls.into_iter().enumerate() {
        let t = (i as f64 + 0.5) / 3.;
        let x = 328. + t * 144.;
        p.connect(
            root,
            End::Border(Side::Top, x / 800.),
            End::Block(block, Side::Top, t),
            name,
        )
        .unwrap();
    }
    let manual = Rect::new(302., 153., 92., 16.);
    let fixed = p
        .connect(
            root,
            End::Border(Side::Left, 0.5),
            End::Block(block, Side::Left, 0.5),
            "План",
        )
        .unwrap();
    p.page_mut(root)
        .unwrap()
        .arrows
        .iter_mut()
        .find(|e| e.id == fixed)
        .unwrap()
        .label = Some(manual);
    let d = p.page(root).unwrap();
    let lines = d.arrow_geometry();
    for (i, path) in lines.iter().enumerate() {
        let label = path.label;
        if path.id == fixed {
            assert_eq!(label, manual);
            continue;
        }
        assert!(
            lines
                .iter()
                .skip(i + 1)
                .all(|other| !label.overlaps(other.label))
        );
        assert!(lines.iter().all(|other| {
            other
                .points
                .windows(2)
                .all(|s| !tamus::routing::crosses(s[0], s[1], label))
        }));
        assert_eq!(Selection::Arrow(path.id).bounds(d), Some(label));
        assert!(!d.block(block).unwrap().rect.overlaps(label));
    }
    let copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let saved = copy.page(root).unwrap();
    for geo in lines {
        assert_eq!(saved.arrow(geo.id).unwrap().label, Some(geo.label));
    }
    assert_eq!(
        render::svg(&p.models[0], root).unwrap(),
        render::svg(&copy.models[0], root).unwrap()
    );
}

#[test]
fn short_port_auto_leader_is_saved_and_can_be_edited_and_undone() {
    use tamus::{
        Rect, Side,
        editing::{Selection, Session},
        templates::Example,
    };
    let p = Example::Team.build().unwrap();
    let m = &p.models[0];
    let child = m.pages[&m.root].blocks[0].id;
    let d = &m.pages[&child];
    let geo = d
        .arrow_geometry()
        .into_iter()
        .find(|g| g.leader.is_some())
        .unwrap();
    let at = geo.leader.unwrap();
    let anchor = geo.points[0] + (geo.points[1] - geo.points[0]) * at;
    let (side, _, dist) = geo.label.nearest(anchor);
    assert_eq!(side, Side::Bottom);
    assert!(dist > 10. && (0.1..0.9).contains(&at));
    let copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let arrow = copy.page(child).unwrap().arrow(geo.id).unwrap();
    assert_eq!(arrow.label, Some(geo.label));
    assert!(arrow.leader && (arrow.leader_at - at).abs() < 0.001);
    let mut reversed = arrow.clone();
    reversed.leader_at = 0.25;
    reversed.reversed();
    assert_eq!(reversed.leader_at, 0.75);
    let mut editor = Session::new(p, true);
    editor.navigate(child);
    editor.select(Some(Selection::Arrow(geo.id)));
    editor.shift(Point::new(0., -13.), None).unwrap();
    let moved = editor.page().unwrap().arrow(geo.id).unwrap();
    assert!(moved.leader);
    let fixed: Rect = moved.label.unwrap();
    editor
        .edit("Повторная расстановка", |p| {
            p.page_mut(child).unwrap().reflow_captions();
            Ok(())
        })
        .unwrap();
    assert_eq!(
        editor.page().unwrap().arrow(geo.id).unwrap().label,
        Some(geo.label)
    );
    assert!(editor.undo());
    assert_eq!(
        editor.page().unwrap().arrow(geo.id).unwrap().label,
        Some(fixed)
    );
}

#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn reflow_dense_upstream_projects_without_overlapping_flow_text() {
    for name in [
        "ru/Model example",
        "ru/Пример модели",
        "en/Enterprise activity",
    ] {
        let path = format!("../ramus/dest/doc/{name}.rsf");
        let mut p = Project::open(std::path::Path::new(&path)).unwrap();
        let mut count = 0;
        for d in p.models[0].pages.values_mut() {
            let routes = d.arrows.iter().map(|a| d.route(a)).collect::<Vec<_>>();
            d.reflow_captions();
            let paths = d.arrow_geometry();
            let mut placed = Vec::<tamus::Rect>::new();
            for ((a, g), route) in d.arrows.iter().zip(&paths).zip(&routes) {
                assert_eq!(&g.points, route);
                if a.hidden || a.name.trim().is_empty() {
                    continue;
                }
                let r = g.label;
                assert!(
                    d.blocks.iter().all(|b| !b.rect.overlaps(r)),
                    "{name} {} {}",
                    d.id,
                    a.name
                );
                assert!(d.notes.iter().all(|n| !n.rect.overlaps(r)));
                assert!(
                    placed.iter().all(|other| !r.overlaps(*other)),
                    "{name} {} {}",
                    d.id,
                    a.name
                );
                assert!(
                    routes.iter().all(|line| line
                        .windows(2)
                        .all(|s| !tamus::routing::crosses(s[0], s[1], r))),
                    "{name} {} {}",
                    d.id,
                    a.name
                );
                if let Some((from, to)) = g.callout() {
                    assert!(
                        d.blocks
                            .iter()
                            .all(|b| !tamus::routing::crosses(from, to, b.rect)),
                        "{name} {} {}",
                        d.id,
                        a.name
                    );
                    assert!(
                        paths
                            .iter()
                            .zip(&d.arrows)
                            .filter(|(other, b)| other.id != a.id
                                && !b.hidden
                                && !b.name.trim().is_empty())
                            .all(|(other, _)| !tamus::routing::crosses(from, to, other.label)),
                        "{name} {} {}",
                        d.id,
                        a.name
                    );
                }
                placed.push(r);
                count += 1;
            }
        }
        assert!(count >= 250);
        let copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        for d in p.models[0].pages.values() {
            let saved = copy.page(d.id).unwrap();
            for (a, g) in d.arrows.iter().zip(d.arrow_geometry()) {
                if a.hidden || a.name.trim().is_empty() {
                    continue;
                }
                let written = saved.arrow(g.id).unwrap();
                assert_eq!(written.label, Some(g.label), "{name} {} {}", d.id, a.name);
                assert_eq!(written.leader, g.leader.is_some());
            }
        }
    }
}

#[test]
fn saved_captions_move_with_their_path_in_both_ramus_formats() {
    let source = Project::demo();
    let root = source.models[0].root;
    let original = source.page(root).unwrap();
    let block = &original.blocks[0];
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("Подписи.ramus");
    source.write_directory(&dest).unwrap();
    for mut saved in [
        Project::from_rsf(&source.rsf().unwrap()).unwrap(),
        Project::open(&dest).unwrap(),
    ] {
        for delta in [Point::new(-95., 40.), Point::new(115., -60.)] {
            let rect = block.rect.moved(delta);
            let d = saved.page_mut(root).unwrap();
            assert!(d.arrows.iter().all(|a| a.label.is_some()));
            d.place(block.id, rect);
            let mut fresh = original.clone();
            fresh.place(block.id, rect);
            let paths = d.arrow_geometry();
            for expected in fresh.arrow_geometry() {
                let actual = paths.iter().find(|g| g.id == expected.id).unwrap();
                assert_eq!(actual.label, expected.label, "{}", expected.id);
                assert_eq!(actual.leader, expected.leader);
            }
            saved = Project::from_rsf(&saved.rsf().unwrap()).unwrap();
        }
    }
}

#[test]
fn pinned_caption_and_leader_survive_rerouting_and_import() {
    let mut p = Project::demo();
    let root = p.models[0].root;
    let d = p.page_mut(root).unwrap();
    d.reflow_captions();
    let first = &mut d.arrows[0];
    let id = first.id;
    let fixed = first.label.unwrap().moved(Point::new(1.0, 3.5));
    first.fix_label(fixed, Some(0.27));
    let mut copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    for editable in [&mut p, &mut copy] {
        let d = editable.page_mut(root).unwrap();
        d.place(
            d.blocks[0].id,
            d.blocks[0].rect.moved(Point::new(-110., 50.)),
        );
        let arrow = d.arrow(id).unwrap();
        assert_eq!(arrow.label, Some(fixed));
        assert!(arrow.leader);
        assert_eq!(arrow.leader_at, 0.27);
        assert!(
            d.arrows
                .iter()
                .filter(|a| a.id != id)
                .all(|a| a.label.is_none())
        );
    }
}

#[test]
fn short_last_legs_keep_the_ramus_arrowhead_without_a_reverse_stroke() {
    use tamus::{End, Side};
    let mut p = Project::new("У рамки", Notation::Idef0);
    let id = p.models[0].root;
    let b = p
        .add_block(id, Point::new(93., 135.), "Принять", 3)
        .unwrap();
    let a = End::Border(Side::Left, 110. / 444.);
    let z = End::Block(b, Side::Left, 0.5);
    p.connect(id, a, z, "Заказ").unwrap();
    let d = p.page_mut(id).unwrap();
    let route = d.route(&d.arrows[0]);
    assert!(route[route.len() - 2].distance(d.pos(z)) >= 8., "{route:?}");
    // A one-unit approach stored by an older editor must be shown as-is.
    d.arrows[0].points = vec![
        d.pos(a),
        Point::new(20., 110.),
        Point::new(20., 135.),
        d.pos(z),
    ];
    let s = render::svg(&p.models[0], id).unwrap();
    assert!(s.contains("M21 135L13 132L13 138Z"));
    assert!(!s.contains("L20 135L13 135"));
    assert!(!s.contains("NaN"));
}
