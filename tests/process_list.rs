use tamus::{
    End, Notation, Point, Project, Rect,
    decomposition::{Layout, Order},
    editing::Session,
    model::Note,
};

#[test]
fn preview_matches_decomposition_and_committed_rectangles_in_every_notation() {
    for notation in [Notation::Idef0, Notation::Dfd, Notation::Dfds] {
        let p = Project::new("Запуск", notation);
        let id = p.models[0].root;
        let page = p.page(id).unwrap();
        for order in [Order::Rows, Order::Columns] {
            for mode in [Layout::Grid, Layout::Stairs] {
                for n in 1..=20 {
                    let rects = page.plan_processes(n, mode, order).unwrap();
                    assert_eq!(rects.len(), n);
                    if n >= 2 {
                        let expected = mode.boxes_in(page.area(), n, order).unwrap();
                        for (a, b) in rects.iter().zip(expected) {
                            assert!(a.center().distance(b.center()) < 0.0001);
                        }
                    }
                    for (i, b) in rects.iter().enumerate() {
                        assert!(page.area().contains(b.min()) && page.area().contains(b.max()));
                        assert!(rects[..i].iter().all(|other| !other.overlaps(*b)));
                    }
                }
            }
        }
        let mut copy = p.clone();
        let names = (0..12).map(|i| format!("Действие {i}")).collect::<Vec<_>>();
        let rects = page
            .plan_processes(names.len(), Layout::Grid, Order::Rows)
            .unwrap();
        let ids = copy
            .insert_processes(id, &names, Layout::Grid, Order::Rows)
            .unwrap();
        let read = Project::from_rsf(&copy.rsf().unwrap()).unwrap();
        for ((target, name), rect) in ids.into_iter().zip(names).zip(rects) {
            let b = read.page(id).unwrap().block(target).unwrap();
            assert_eq!(b.name, name);
            assert!(b.rect.center().distance(rect.center()) < 0.01);
        }
    }
}

#[test]
fn avoid_existing_blocks_labels_notes_and_forks_and_undo_the_whole_list_once() {
    let mut p = Project::demo();
    let id = p.models[0].root;
    let page = p.page(id).unwrap();
    let edge = &page.arrows[0];
    let route = page.route(edge);
    let at = (route[0] + route[1]) * 0.5;
    let joint = p.split(id, edge.id, at).unwrap();
    p.connect(id, joint, End::Free(Point::new(171., 113.)), "Копия")
        .unwrap();
    let page = p.page_mut(id).unwrap();
    let note = Rect::new(143., 83., 183., 64.);
    page.notes.push(Note {
        rect: note,
        text: "Контроль".into(),
        font: Default::default(),
        color: 0,
    });
    let label = Rect::new(470., 250., 129., 44.);
    page.arrows[0].label = Some(label);
    let fixed = page.blocks[0].clone();
    let pos = page.pos(joint);
    let names = ["Подготовка", "Сборка", "Выпуск", "Оценка"].map(str::to_owned);
    let mut doc = Session::new(p, true);
    let preview = doc
        .page()
        .unwrap()
        .plan_processes(names.len(), Layout::Grid, Order::Columns)
        .unwrap();
    let routes = doc.page().unwrap().routes_with_processes(&preview);
    doc.edit("Вставка", |p| {
        p.insert_processes(id, &names, Layout::Grid, Order::Columns)
    })
    .unwrap();
    let result = doc.page().unwrap();
    assert_eq!(result.blocks[0], fixed);
    assert_eq!(
        routes,
        result
            .arrows
            .iter()
            .map(|edge| result.route(edge))
            .collect::<Vec<_>>()
    );
    for (rect, entity) in preview.iter().zip(&result.blocks[1..]) {
        assert_eq!(*rect, entity.rect);
        assert!(
            !rect.overlaps(note)
                && !rect.overlaps(label)
                && !rect.overlaps(fixed.rect)
                && !rect.contains(pos)
        );
    }
    assert_eq!(result.arrows[0].label, Some(label));
    assert!(doc.undo());
    assert_eq!(doc.page().unwrap().blocks.len(), 1);
    assert!(!doc.dirty() && !doc.undo());
}

#[test]
fn incomplete_or_oversized_lists_and_full_sheets_are_atomic() {
    let mut p = Project::demo();
    let id = p.models[0].root;
    let page = p.page_mut(id).unwrap();
    page.blocks[0].rect = page.area().expand(-3.);
    let before = p.models.clone();
    let next = p.clone().allocate();
    for list in [
        vec![],
        vec!["Пункт".into(), "  ".into()],
        vec!["Отдел".into(); 21],
        vec!["Нет места".into()],
    ] {
        assert!(
            p.insert_processes(id, &list, Layout::Grid, Order::Rows)
                .is_err()
        );
    }
    assert_eq!(before, p.models);
    assert_eq!(p.allocate(), next);
}

#[test]
fn keep_a_saved_route_if_the_new_block_can_fit_on_either_side() {
    let mut p = Project::new("Позиции", Notation::Dfd);
    let id = p.models[0].root;
    let mid = p.page(id).unwrap().area().center();
    let route = vec![
        Point::new(mid.x - 190., mid.y),
        Point::new(mid.x + 190., mid.y),
    ];
    p.connect(
        id,
        End::Free(route[0]),
        End::Free(route[1]),
        "Ручной маршрут",
    )
    .unwrap();
    p.page_mut(id).unwrap().arrows[0].points.clone_from(&route);
    p.insert_processes(id, &["Проверка".into()], Layout::Grid, Order::Rows)
        .unwrap();
    let page = p.page(id).unwrap();
    assert_eq!(page.arrows[0].points, route);
    assert!(!page.blocks[0].rect.expand(5.).contains(mid));
}
