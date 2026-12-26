use tamus::{
    End, Model, Notation, Point, Project, Rect, Side,
    editing::Session,
    validate::{Issue, Rule},
};

fn issue(m: &Model, rule: Rule) -> Issue {
    let list = m.page_issues(m.root);
    list.iter()
        .find(|i| i.rule == rule)
        .unwrap_or_else(|| panic!("{rule:?} in {list:?}"))
        .clone()
}

#[test]
fn distinguishes_both_ends_even_when_caption_is_elsewhere() {
    let mut p = Project::new("Разрывы", Notation::Dfd);
    let id = p.models[0].root;
    let (a, b) = (Point::new(72., 65.), Point::new(700., 210.));
    let arrow = p.connect(id, End::Free(a), End::Free(b), "Заказ").unwrap();
    p.page_mut(id).unwrap().arrows[0].label = Some(Rect::new(551., 355., 75., 23.));
    let issues = p.models[0]
        .issues()
        .into_iter()
        .filter(|i| i.rule == Rule::FreeEnd)
        .collect::<Vec<_>>();
    assert_eq!(issues.len(), 2);
    for (n, item) in issues.iter().enumerate() {
        assert_eq!(item.object, Some(arrow));
        assert_eq!(item.end, Some(n));
        assert_eq!(
            item.location(p.page(id).unwrap()).unwrap().center(),
            [a, b][n]
        );
        let value = serde_json::to_value(item).unwrap();
        assert_eq!(value["rule"], "free_end");
        assert_eq!(value["end"], n);
        assert!(
            item.location(&tamus::Page::new(-8, Notation::Dfd))
                .is_none()
        );
    }
}

#[test]
fn locates_missing_control_and_output_ports_without_changing_data() {
    let mut p = Project::new("Правила", Notation::Idef0);
    let id = p.models[0].root;
    let b = p
        .add_block(id, Point::new(410., 203.), "Согласовать", 3)
        .unwrap();
    let m = &mut p.models[0];
    let saved = m.clone();
    for (r, side) in [
        (Rule::MissingControl, Side::Top),
        (Rule::MissingOutput, Side::Right),
    ] {
        let i = issue(m, r);
        let d = &m.pages[&id];
        assert_eq!(
            i.location(d).unwrap().center(),
            d.pos(End::Block(b, side, 0.5))
        );
        assert!(serde_json::to_value(&i).unwrap().get("end").is_none());
        assert!(m.repair(&i).is_err());
        assert_eq!(*m, saved);
    }
}

#[test]
fn repair_respects_obstacles_and_is_a_single_undo() {
    let mut p = Project::new("Маршрут", Notation::Dfd);
    let page = p.models[0].root;
    let ids =
        [159., 397., 634.].map(|x| p.add_block(page, Point::new(x, 207.), "Этап", 3).unwrap());
    let a = End::Block(ids[0], Side::Right, 0.5);
    let b = End::Block(ids[2], Side::Left, 0.5);
    p.connect(page, a, b, "Накладная").unwrap();
    let d = p.page_mut(page).unwrap();
    d.arrows[0].points = vec![d.pos(a), d.pos(b)];
    let bad = issue(&p.models[0], Rule::BlockCrossing);
    let d = p.page(page).unwrap();
    assert!(
        d.block(ids[1])
            .unwrap()
            .rect
            .contains(bad.location(d).unwrap().center())
    );
    let mut doc = Session::new(p, true);
    let prior = doc.model().unwrap().clone();
    let apply = |p: &mut Project| p.models[0].repair(&bad);
    doc.edit("Исправление", apply).unwrap();
    let d = doc.page().unwrap();
    assert!(d.route(&d.arrows[0]).len() > 2);
    assert!(!doc.model().unwrap().issues().contains(&bad));
    assert!(doc.edit("Уже исправлено", apply).is_err());
    assert!(doc.undo() && !doc.dirty());
    assert_eq!(doc.model().unwrap(), &prior);
    assert!(!doc.undo());
    assert!(doc.redo());
    assert!(!doc.model().unwrap().issues().contains(&bad));
}

#[test]
fn diagonal_points_are_fixed_without_reconnecting_either_end() {
    let mut p = Project::new("Диагональ", Notation::Idef0);
    let page = p.models[0].root;
    let a = End::Border(Side::Left, 0.3);
    let b = End::Border(Side::Right, 0.7);
    p.connect(page, a, b, "Документ").unwrap();
    let d = p.page_mut(page).unwrap();
    d.arrows[0].points = vec![d.pos(a), d.pos(b)];
    let bad = issue(&p.models[0], Rule::Diagonal);
    let d = p.page(page).unwrap();
    assert_eq!(
        bad.location(d).unwrap().center(),
        (d.pos(a) + d.pos(b)) * 0.5
    );
    p.models[0].repair(&bad).unwrap();
    assert!(!p.models[0].issues().contains(&bad));
    assert_eq!(p.page(page).unwrap().arrows[0].ends(), [a, b]);
}

#[test]
fn a_clamp_can_never_trade_a_boundary_error_for_an_overlap() {
    let mut p = Project::new("Граница", Notation::Idef0);
    let page = p.models[0].root;
    p.add_block(page, Point::new(105., 207.), "Первый", 3)
        .unwrap();
    let d = p.page_mut(page).unwrap();
    d.blocks[0].rect.x = -175.;
    let outside = issue(&p.models[0], Rule::BlockOutside);
    let mut safe = p.models[0].clone();
    safe.repair(&outside).unwrap();
    let d = &safe.pages[&page];
    assert!(d.area().contains(d.blocks[0].rect.min()));
    p.add_block(page, Point::new(100., 207.), "Второй", 3)
        .unwrap();
    let m = &mut p.models[0];
    let saved = m.clone();
    assert!(m.repair(&outside).is_err());
    assert_eq!(*m, saved);
}
