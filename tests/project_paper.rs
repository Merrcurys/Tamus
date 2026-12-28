use tamus::{
    End, Id, Notation, Project,
    decomposition::Layout,
    editing::Session,
    paper::{self, Resize},
    render,
};

fn overrides(p: &Project) -> Vec<(Id, String)> {
    let a = p.db.attr("F_PAGE_SIZE");
    let mut list =
        p.db.rows("texts")
            .iter()
            .filter(|r| r.attr() == a)
            .map(|r| (r.element(), r.get("VALUE").to_owned()))
            .collect::<Vec<_>>();
    list.sort();
    list
}

fn reopen(p: &Project) -> Project {
    Project::from_rsf(&p.rsf().unwrap()).unwrap()
}

#[test]
fn the_default_is_independent_of_context_and_new_sheets_inherit_it_after_reopening() {
    let mut p = Project::demo();
    let m = &mut p.models[0];
    let root = m.root;
    let child = m.pages[&root].blocks[0].id;
    m.set_default_paper("A3x2", Resize::default()).unwrap();
    // Only the context page is a local exception.
    m.pages.get_mut(&root).unwrap().resize_paper("A4");
    let mut p = reopen(&p);
    assert_eq!(p.models[0].default_size, "A3x2");
    assert_eq!(p.page(root).unwrap().size, "A4");
    assert_eq!(p.page(child).unwrap().size, "A3x2");
    assert_eq!(overrides(&p), vec![(root, "A4".to_owned())]);
    let low = p.page(child).unwrap().blocks[0].id;
    p.decompose_blocks(
        child,
        low,
        Notation::Idef0,
        Layout::Grid,
        &["Запрос".into(), "Ответ".into()],
    )
    .unwrap();
    let low_sheet = p.page(low).unwrap();
    assert_eq!(low_sheet.size, "A3x2");
    let expected = Layout::Grid.boxes(low_sheet.area(), 2).unwrap();
    assert_eq!(low_sheet.blocks[1].rect, expected[1]);
    let mut p = reopen(&p);
    assert_eq!(p.page(low).unwrap().size, "A3x2");
    assert_eq!(overrides(&p), vec![(root, "A4".to_owned())]);
    let summary = p.models[0]
        .set_default_paper("A4x2", Resize::default())
        .unwrap();
    assert_eq!((summary.changed, summary.preserved), (2, 1));
    let mut p = reopen(&p);
    assert_eq!(p.page(root).unwrap().size, "A4");
    assert_eq!(p.page(low).unwrap().size, "A4x2");
    p.models[0]
        .set_default_paper(
            "A4",
            Resize {
                include_custom: true,
                ..Resize::default()
            },
        )
        .unwrap();
    let p = reopen(&p);
    assert!(p.models[0].pages.values().all(|d| d.size == "A4"));
    assert!(overrides(&p).is_empty());
}

#[test]
fn drawing_and_type_size_are_independent_and_resizing_the_model_is_one_undo_step() {
    let p = Project::demo();
    let m = &p.models[0];
    let root = m.root;
    let child = m.pages[&root].blocks[0].id;
    for drawings in [false, true] {
        for fonts in [false, true] {
            let mut session = Session::new(p.clone(), true);
            let summary = session
                .edit("Формат", |p| {
                    p.models[0].set_default_paper(
                        "A3",
                        Resize {
                            drawings,
                            fonts,
                            include_custom: false,
                        },
                    )
                })
                .unwrap();
            assert_eq!(summary.changed, 2);
            assert_eq!(summary.fonts > 0, fonts);
            let expected_scale = if drawings { 2. } else { 1. };
            let text = if fonts { 2 } else { 1 };
            let saved = reopen(session.project());
            assert!(overrides(&saved).is_empty());
            for id in [root, child] {
                let d = saved.page(id).unwrap();
                let old = p.page(id).unwrap();
                assert_eq!(d.size, "A3");
                for b in &old.blocks {
                    let resized = d.block(b.id).unwrap();
                    assert_eq!(resized.rect.x, b.rect.x * expected_scale);
                    assert_eq!(resized.rect.h, b.rect.h * expected_scale);
                    assert_eq!(resized.font.size, b.font.size * text);
                }
                for a in &old.arrows {
                    let resized = d.arrow(a.id).unwrap();
                    assert_eq!(resized.font.size, a.font.size * text);
                    for (before, after) in a.ends().into_iter().zip(resized.ends()) {
                        if let End::Border(side, _) = before {
                            let old_pos = old.pos(before);
                            let pos = d.pos(after);
                            let (before, after) = if side.vertical() {
                                (old_pos.x, pos.x)
                            } else {
                                (old_pos.y, pos.y)
                            };
                            assert!((before * expected_scale - after).abs() < 0.01);
                        }
                    }
                }
                let svg = render::svg(&saved.models[0], id).unwrap();
                assert!(svg.contains("width=\"1600\"") && svg.contains("height=\"1110\""));
            }
            assert!(session.undo());
            assert!(!session.dirty());
            assert_eq!(session.project().models, p.models);
            assert!(session.redo());
            assert_eq!(session.project().models[0].default_size, "A3");
        }
    }
}

#[test]
fn invalid_options_never_change_a_model_and_smaller_paper_keeps_the_content_inside() {
    let mut p = Project::demo();
    let m = &mut p.models[0];
    for wrong in ["A1", "A3x0", "A4x1", "A3x02", "A3x11", "A3x3x2", "A4 "] {
        let before = m.clone();
        assert!(!paper::valid(wrong));
        assert!(m.set_default_paper(wrong, Resize::default()).is_err());
        assert_eq!(*m, before);
    }
    for base in ["A4", "A3"] {
        assert!(paper::valid(base));
        for n in 2..=10 {
            assert!(paper::valid(&format!("{base}x{n}")));
        }
    }
    m.set_default_paper(
        "A3x3",
        Resize {
            drawings: true,
            ..Resize::default()
        },
    )
    .unwrap();
    m.pages.get_mut(&m.root).unwrap().blocks[0].rect.x = 4000.;
    let summary = m.set_default_paper("A4", Resize::default()).unwrap();
    assert!(summary.compressed > 0);
    for d in m.pages.values() {
        for b in &d.blocks {
            assert!(d.area().contains(b.rect.max()));
        }
    }
}
