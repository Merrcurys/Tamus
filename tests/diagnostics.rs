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
fn ramus_leaf_stubs_are_not_unfinished_diagrams_but_an_unpaired_arrow_is() {
    let mut p = Project::new("Модель", Notation::Idef0);
    let root = p.models[0].root;
    let b = p
        .add_block(root, Point::new(280., 210.), "Первый слой", 3)
        .unwrap();
    p.connect(
        root,
        End::Border(Side::Left, 0.5),
        End::Block(b, Side::Left, 0.5),
        "Заявка",
    )
    .unwrap();
    p.decompose(root, b, Notation::Idef0).unwrap();
    let m = &mut p.models[0];
    assert!(m.issues().iter().all(|i| i.page != b));
    assert!(m.page_issues(b).iter().any(|i| i.rule == Rule::FreeEnd));
    assert!(issue(m, Rule::ActionName).message.contains("инфинитив"));
    m.pages.get_mut(&root).unwrap().blocks[0].name = "1".into();
    assert!(issue(m, Rule::ActionName).message.contains("Номер"));
    m.pages.get_mut(&b).unwrap().arrows[0].cross = [-1, -1];
    assert!(
        m.issues()
            .iter()
            .any(|i| i.page == b && i.rule == Rule::FreeEnd)
    );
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

#[test]
fn idef_hints_explain_roles_and_propose_russian_names_without_mutating_the_project() {
    let mut p = Project::demo();
    let page = p.models[0].root;
    let d = p.page_mut(page).unwrap();
    d.blocks[0].name = "Обработка заказа".into();
    for a in &mut d.arrows {
        a.name = "Передать данные".into();
    }
    let m = &p.models[0];
    let saved = m.clone();
    let issues = m.page_issues(page);
    assert_eq!(issues.len(), 5, "{issues:#?}");
    assert!(
        issues
            .iter()
            .all(|i| serde_json::to_value(i).unwrap()["severity"] == "hint")
    );
    let hint = issue(m, Rule::ActionName);
    assert!(hint.message.contains("Обработать заказ"));
    for a in &m.pages[&page].arrows {
        let row = issues
            .iter()
            .find(|i| i.object == Some(a.id) && i.rule == Rule::FlowForm)
            .unwrap();
        let role = match a.b.side().unwrap() {
            Side::Left => "что обрабатывают",
            Side::Top => "на основании чего",
            Side::Bottom => "кто выполняет",
            Side::Right => "что получено",
        };
        assert!(
            row.message.contains(role) && row.message.contains("«Данные»"),
            "{row:?}"
        );
        assert!(!row.rule.can_repair());
    }
    assert_eq!(m, &saved);
}

#[test]
fn idef_style_and_role_names_are_independent_of_missing_inputs() {
    let mut p = Project::demo();
    let page = p.models[0].root;
    let d = p.page_mut(page).unwrap();
    d.arrows.retain(|a| a.b.side() != Some(Side::Left));
    let a = d
        .arrows
        .iter_mut()
        .find(|a| a.b.side() == Some(Side::Top))
        .unwrap();
    a.name = " УПРАВЛЕНИЕ ".into();
    a.dash = "4, 3".into();
    a.b = End::Block(d.blocks[0].id, Side::Top, 1.);
    let m = &p.models[0];
    for rule in [Rule::GenericLabel, Rule::BrokenLine, Rule::Corner] {
        let row = issue(m, rule);
        assert_eq!(row.severity, tamus::validate::Severity::Error);
        assert!(row.rule.advice().contains("50.1.028"));
    }
    let corner = issue(m, Rule::Corner);
    assert_eq!(corner.end, Some(1));
    assert!(corner.location(&m.pages[&page]).is_some());
    assert_eq!(
        issue(m, Rule::ReviewInput).severity,
        tamus::validate::Severity::Hint
    );
    assert!(
        !m.page_issues(page)
            .iter()
            .any(|r| r.rule == Rule::MissingControl)
    );
}

#[test]
fn child_diagrams_distinguish_the_two_idef_ranges() {
    use tamus::validate::Severity::*;
    let mut p = Project::demo();
    let root = p.models[0].root;
    let child = p.page(root).unwrap().blocks[0].id;
    for (count, level) in [
        (1, Some(Error)),
        (2, Some(Hint)),
        (3, None),
        (6, None),
        (7, Some(Hint)),
        (9, Some(Hint)),
        (10, Some(Error)),
    ] {
        let d = p.page_mut(child).unwrap();
        d.arrows.clear();
        d.blocks = (0..count)
            .map(|k| {
                tamus::Block::new(
                    700 + k,
                    format!("Выполнить шаг {k}"),
                    Point::new(150., 160.),
                )
            })
            .collect();
        let issues = p.models[0].page_issues(child);
        let counts = issues
            .iter()
            .filter(|i| matches!(i.rule, Rule::DecompositionLimit | Rule::DecompositionCount))
            .map(|i| i.severity)
            .collect::<Vec<_>>();
        assert_eq!(counts, level.into_iter().collect::<Vec<_>>(), "{count}");
    }
}

fn data_flow() -> Project {
    let mut p = Project::new("Запрос", Notation::Dfd);
    let page = p.models[0].root;
    let d = p.page_mut(page).unwrap();
    for (id, kind, name, x) in [
        (10, 1001, "Клиент", 109.),
        (11, 1, "Проверить заявку", 390.),
        (12, 1002, "Журнал заявок", 680.),
    ] {
        let mut b = tamus::Block::new(id, name, Point::new(x, 224.));
        b.kind = kind;
        d.blocks.push(b);
    }
    let pin = |id, side| End::Block(id, side, 0.5);
    d.arrows.push(tamus::Arrow::new(
        20,
        30,
        pin(10, Side::Right),
        pin(11, Side::Top),
        "Заявка",
    ));
    d.arrows.push(tamus::Arrow::new(
        21,
        31,
        pin(11, Side::Bottom),
        pin(12, Side::Left),
        "Карточка",
    ));
    p
}

#[test]
fn gane_sarson_requires_data_in_and_out_of_processes_only_and_does_not_use_icom_sides() {
    let mut p = data_flow();
    let m = &mut p.models[0];
    assert!(m.issues().is_empty(), "{:?}", m.issues());
    let saved = m.pages[&m.root].clone();
    for (index, rule) in [(0, Rule::DfdInput), (1, Rule::DfdOutput)] {
        m.pages.get_mut(&m.root).unwrap().arrows.remove(index);
        let row = issue(m, rule);
        assert_eq!(row.object, Some(11));
        assert_eq!(row.severity, tamus::validate::Severity::Error);
        m.pages.insert(m.root, saved.clone());
    }
    let d = m.pages.get_mut(&m.root).unwrap();
    d.arrows[1].name = "  зАяВкА  ".into();
    d.blocks[0].name = "Отправить заказ".into();
    d.blocks[1].name = "Приём заявки".into();
    d.blocks[2].name = "Получить данные".into();
    assert_eq!(
        issue(m, Rule::DfdSameData).severity,
        tamus::validate::Severity::Hint
    );
    assert_eq!(issue(m, Rule::ActionName).object, Some(11));
    assert_eq!(
        m.issues()
            .iter()
            .filter(|i| i.rule == Rule::ObjectName)
            .count(),
        2
    );
    m.pages.get_mut(&m.root).unwrap().arrows[0].a = End::Block(11, Side::Left, 0.5);
    assert_eq!(issue(m, Rule::DfdSelfFlow).object, Some(20));
}

#[test]
fn joint_carries_a_shared_name_but_does_not_replace_a_process() {
    let mut p = data_flow();
    let m = &mut p.models[0];
    let d = m.pages.get_mut(&m.root).unwrap();
    let joint = End::Joint(100, Point::new(260., 160.));
    let target = d.arrows[0].b;
    d.arrows[0].b = joint;
    d.arrows.push(tamus::Arrow::new(22, 32, joint, target, ""));
    d.arrows.push(tamus::Arrow::new(
        23,
        33,
        joint,
        End::Block(12, Side::Top, 0.5),
        "",
    ));
    assert_eq!(issue(m, Rule::MissingProcess).object, Some(23));
    assert!(!m.issues().iter().any(|i| i.rule == Rule::FlowName));
    let d = m.pages.get_mut(&m.root).unwrap();
    d.arrows[0].name.clear();
    d.arrows[2].name = "Заказ".into();
    assert_eq!(issue(m, Rule::FlowName).object, Some(23));
    // A damaged cycle of joints must not hang the live checker.
    let other = End::Joint(101, Point::new(280., 155.));
    let d = m.pages.get_mut(&m.root).unwrap();
    d.arrows.push(tamus::Arrow::new(24, 34, joint, other, ""));
    d.arrows.push(tamus::Arrow::new(25, 35, other, joint, ""));
    assert_eq!(issue(m, Rule::MissingProcess).object, Some(23));
}

#[test]
fn dfd_crossing_is_a_navigable_hint_and_never_joins_the_lines() {
    let mut p = Project::new("Потоки", Notation::Dfd);
    let page = p.models[0].root;
    let d = p.page_mut(page).unwrap();
    let border = |s| End::Border(s, 0.5);
    for (id, a, b) in [(10, Side::Left, Side::Right), (11, Side::Top, Side::Bottom)] {
        let mut arrow = tamus::Arrow::new(id, id + 20, border(a), border(b), "Документ");
        arrow.points = vec![d.pos(arrow.a), d.pos(arrow.b)];
        d.arrows.push(arrow);
    }
    let m = &p.models[0];
    let row = issue(m, Rule::DfdCrossing);
    assert_eq!(row.object, Some(11));
    assert_eq!(
        row.location(&m.pages[&page]).unwrap().center(),
        m.pages[&page].area().center()
    );
    assert!(row.rule.advice().contains("19.701"));
    assert_eq!(row.severity, tamus::validate::Severity::Hint);
}

#[test]
fn dfd_joints_never_turn_a_return_flow_into_a_second_process() {
    let mut p = data_flow();
    let m = &mut p.models[0];
    let d = m.pages.get_mut(&m.root).unwrap();
    d.arrows.clear();
    let joint = End::Joint(101, Point::new(280., 155.));
    d.arrows.push(tamus::Arrow::new(
        40,
        50,
        End::Block(11, Side::Left, 0.5),
        joint,
        "Документ",
    ));
    d.arrows.push(tamus::Arrow::new(
        41,
        51,
        joint,
        End::Block(11, Side::Top, 0.5),
        "",
    ));
    d.arrows.push(tamus::Arrow::new(
        42,
        52,
        joint,
        End::Block(12, Side::Top, 0.5),
        "",
    ));
    assert_eq!(issue(m, Rule::DfdSelfFlow).object, Some(41));
    let d = m.pages.get_mut(&m.root).unwrap();
    d.blocks.truncate(1);
    d.arrows.truncate(1);
    d.arrows[0].a = End::Block(10, Side::Right, 0.5);
    d.arrows[0].b = End::Border(Side::Right, 0.5);
    d.arrows[0].hidden = true;
    assert_eq!(issue(m, Rule::DfdNoProcess).object, None);
    assert_eq!(issue(m, Rule::HiddenLabel).object, Some(40));
}

#[test]
fn russian_hints_do_not_leak_into_dfds_or_apply_to_the_wrong_object() {
    let mut p = data_flow();
    let m = &mut p.models[0];
    let d = m.pages.get_mut(&m.root).unwrap();
    d.blocks[0].name = "Сформировать отчёт".into();
    d.blocks[1].name = "Сборка заказа".into();
    d.blocks[2].name = "Получить письмо".into();
    assert!(issue(m, Rule::ObjectName).message.contains("Клиент"));
    assert!(issue(m, Rule::ActionName).message.contains("Собрать заказ"));
    m.pages.get_mut(&m.root).unwrap().notation = Notation::Dfds;
    assert!(
        !m.issues()
            .iter()
            .any(|i| matches!(i.rule, Rule::ObjectName | Rule::ActionName))
    );
}
