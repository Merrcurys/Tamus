use tamus::{
    End, Id, Notation, Page, Point, Project, Side,
    editing::Session,
    hierarchy::{Interface, Interfaces, Port},
    model::Note,
};
fn example() -> (Project, Id, Id) {
    let p = Project::demo();
    let root = p.models[0].root;
    let context = p.page(root).unwrap().blocks[0].id;
    (p, root, context)
}
fn states(p: &Project, root: Id) -> (usize, usize, usize) {
    let m = p.model(root).unwrap();
    let index = Interfaces::new(m);
    let mut counter = (0, 0, 0);
    for d in m.pages.values() {
        for e in &d.arrows {
            for i in 0..2 {
                let port = Port::new(d.id, e.id, i);
                match index.state(port) {
                    Interface::Linked(other) => {
                        assert_eq!(index.state(other), Interface::Linked(port));
                        counter.0 += 1;
                    }
                    Interface::Hidden | Interface::Inherited => counter.1 += 1,
                    Interface::Missing => counter.2 += 1,
                    _ => {}
                }
            }
        }
    }
    counter
}

#[test]
fn insert_between_connected_sheets_and_collapse() {
    let (p, root, id) = example();
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(states(&p, root), (8, 2, 0));
    let old_child = p.page(id).unwrap().clone();
    let mut doc = Session::new(p, true);
    let inner = doc.edit("Уровень", |p| p.insert_level(root, id)).unwrap();
    let p = doc.project();
    assert!(
        p.page(root)
            .unwrap()
            .block(id)
            .unwrap()
            .name
            .ends_with(" (контекст)")
    );
    let bridge = p.page(id).unwrap();
    assert_eq!(bridge.blocks.len(), 1);
    assert_eq!(bridge.blocks[0].id, inner);
    assert_eq!(bridge.arrows.len(), 4);
    assert_eq!(states(p, root), (16, 2, 0));
    let mut moved = old_child.clone();
    moved.id = inner;
    assert_eq!(&moved, p.page(inner).unwrap());
    assert!(doc.undo());
    assert_eq!(doc.project().page(id), Some(&old_child));
    assert!(doc.redo());
    let mut p = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
    assert_eq!(states(&p, root), (16, 2, 0));
    assert_eq!(p.page(inner).unwrap().blocks, old_child.blocks);
    p.remove_level(root, id).unwrap();
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(states(&p, root), (8, 2, 0));
    assert!(p.page(inner).is_none());
    assert_eq!(p.page(id).unwrap(), &old_child);
    assert_eq!(
        p.page(root).unwrap().block(id).unwrap().name,
        "Выполнить заказ"
    );
}

#[test]
fn synchronize_both_directions_preserve_tunnels_and_repeat() {
    let (mut p, root, id) = example();
    let extra = p
        .connect(
            root,
            End::Border(Side::Top, 0.2),
            End::Block(id, Side::Top, 0.3),
            "Решение",
        )
        .unwrap();
    let input = p
        .connect(
            id,
            End::Border(Side::Left, 0.8),
            End::Free(Point::new(73., 355.)),
            "Ресурс",
        )
        .unwrap();
    let mut hidden = p.page(root).unwrap().arrow(extra).unwrap().clone();
    hidden.id = p.allocate();
    hidden.stream = p.allocate();
    hidden.tunnel[1] = 3;
    hidden.name = "Второй ресурс".into();
    p.page_mut(root).unwrap().arrows.push(hidden);
    assert_eq!(states(&p, root), (8, 3, 2));
    assert_eq!(p.sync_interfaces(root, id).unwrap(), 2);
    assert_eq!(p.sync_interfaces(root, id).unwrap(), 0);
    assert_eq!(states(&p, root), (12, 3, 0));
    let a = p.continue_arrow(Port::new(root, extra, 1)).unwrap();
    let b = p.continue_arrow(Port::new(id, input, 0)).unwrap();
    assert_eq!((a.page, a.end), (id, 0));
    assert_eq!((b.page, b.end), (root, 1));
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(states(&p, root), (12, 3, 0));
    let child = p.page(id).unwrap().arrow(a.arrow).unwrap();
    assert!(matches!(child.a, End::Border(Side::Top, _)));
    assert!(matches!(child.b, End::Free(_)));
    assert_eq!(child.name, "Решение");
}

#[test]
fn reconnect_and_center_without_scrambling_order() {
    let (mut p, root, id) = example();
    let parent = Port::new(root, p.page(root).unwrap().arrows[0].id, 1);
    let other = p.continue_arrow(parent).unwrap();
    let child = p.page_mut(id).unwrap();
    let count = child.arrows.len();
    child
        .arrows
        .iter_mut()
        .find(|e| e.id == other.arrow)
        .unwrap()
        .cross[other.end] = -1;
    assert_eq!(states(&p, root), (6, 2, 2));
    assert_eq!(p.sync_interfaces(root, id).unwrap(), 1);
    assert_eq!(p.page(id).unwrap().arrows.len(), count);
    let early = p
        .connect(
            root,
            End::Border(Side::Left, 0.2),
            End::Block(id, Side::Left, 0.2),
            "Сверху",
        )
        .unwrap();
    let late = p
        .connect(
            root,
            End::Border(Side::Left, 0.9),
            End::Block(id, Side::Left, 0.92),
            "Снизу",
        )
        .unwrap();
    let d = p.page_mut(root).unwrap();
    assert_eq!(d.center_ports(id).unwrap(), 2);
    assert_eq!(d.arrow(early).unwrap().b, End::Block(id, Side::Left, 0.25));
    assert_eq!(d.arrow(late).unwrap().b, End::Block(id, Side::Left, 0.75));
    assert_eq!(d.center_ports(id).unwrap(), 0);
}
#[test]
fn style_propagation_and_invalid_removals_do_not_lose_content() {
    let (mut p, root, id) = example();
    let b = &mut p.page_mut(root).unwrap().blocks[0];
    b.fill = 0xaffebb;
    b.font.style = 3;
    assert_eq!(p.apply_style(root, id).unwrap(), 3);
    assert!(
        p.page(id)
            .unwrap()
            .blocks
            .iter()
            .all(|b| b.fill == 0xaffebb && b.font.style == 3)
    );
    let before = p.rsf().unwrap();
    assert!(p.remove_level(root, id).is_err());
    assert_eq!(before, p.rsf().unwrap());
    p.insert_level(root, id).unwrap();
    p.page_mut(id).unwrap().notes.push(Note {
        text: "Не удалять".into(),
        rect: tamus::Rect::new(10., 12., 44., 18.),
        color: 0,
        font: Default::default(),
    });
    let before = p.rsf().unwrap();
    assert!(p.remove_level(root, id).is_err());
    assert_eq!(before, p.rsf().unwrap());
}
#[test]
fn dfd_leaf_levels() {
    let mut p = Project::new("Склад", Notation::Dfd);
    let root = p.models[0].root;
    let id = p
        .add_block(root, Point::new(450., 200.), "Приёмка", 1)
        .unwrap();
    let store = p
        .add_block(root, Point::new(120., 200.), "Учёт", 1002)
        .unwrap();
    assert!(p.insert_level(root, store).is_err());
    p.connect(
        root,
        End::Block(id, Side::Left, 0.4),
        End::Block(store, Side::Right, 0.7),
        "Запись",
    )
    .unwrap();
    p.insert_level(root, id).unwrap();
    assert_eq!(states(&p, root), (2, 0, 0));
    assert_eq!(p.page(id).unwrap().notation, Notation::Dfd);
    p.remove_level(root, id).unwrap();
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert!(!p.page(id).is_some_and(Page::has_content));
    assert_eq!(states(&p, root), (0, 0, 0));
}
#[test]
#[ignore = "учебная модель Ramus"]
fn real_interfaces_are_not_stream_ids() {
    let p = Project::open(std::path::Path::new(
        "../ramus/dest/doc/ru/Model example.rsf",
    ))
    .unwrap();
    let root = p.models[0].root;
    assert_eq!(states(&p, root), (414, 8, 1));
    let mut p = p;
    let id = p.page(root).unwrap().blocks[0].id;
    p.insert_level(root, id).unwrap();
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(states(&p, root), (438, 8, 1));
    assert!(p.db.rows("model_preferences").is_empty());
    let mut meta = p.clone();
    meta.models[0].description = "Описание".into();
    let saved = meta.rsf().unwrap();
    let reopened = Project::from_rsf(&saved).unwrap();
    assert!(reopened.models[0].created.ends_with('Z'));
    assert!(reopened.models[0].updated.ends_with('Z'));
    assert_eq!(meta.rsf().unwrap(), saved);
    let mut p = p;
    p.remove_level(root, id).unwrap();
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(states(&p, root), (414, 8, 1));
}

#[test]
fn through_arrow_between_siblings_reopens_and_keeps_codes() {
    let mut p = Project::new("Согласование", Notation::Idef0);
    let root = p.models[0].root;
    let a = p
        .add_block(root, Point::new(200., 120.), "Запрос", 2)
        .unwrap();
    let b = p
        .add_block(root, Point::new(560., 320.), "Ответ", 2)
        .unwrap();
    for child in [a, b] {
        p.decompose(root, child, Notation::Idef0).unwrap();
    }
    let x = p
        .add_block(a, Point::new(370., 230.), "Отправить", 3)
        .unwrap();
    let y = p
        .add_block(b, Point::new(380., 210.), "Принять", 3)
        .unwrap();
    let src = p
        .connect(
            a,
            End::Block(x, Side::Right, 0.5),
            End::Free(Point::new(615., 230.)),
            "Заявка",
        )
        .unwrap();
    let port = Port::new(a, src, 1);
    assert!(p.through_arrow(port, root, b, Side::Left).is_err());
    let other = p.through_arrow(port, b, y, Side::Left).unwrap();
    let route = p.models[0].trace(b, other.arrow).unwrap();
    assert_eq!(route.sources[0].block, Some(x));
    assert_eq!(route.destinations[0].block, Some(y));
    assert_eq!(route.pages(), 2);
    assert!(p.through_arrow(port, b, y, Side::Top).is_err());
    let mut p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let index = Interfaces::new(&p.models[0]);
    assert_eq!(index.state(port), Interface::Through(other));
    assert_eq!(index.state(other), Interface::Through(port));
    for (sheet, code) in [(a, "A2"), (b, "A1")] {
        let svg = tamus::render::svg(&p.models[0], sheet).unwrap();
        assert!(svg.contains("data-interface=\"through\""));
        assert!(svg.contains(code));
    }
    assert_eq!(p.unlink_ports(other).unwrap(), port);
    assert_eq!(states(&p, root), (0, 2, 0));
    assert_eq!(p.page(b).unwrap().arrows.len(), 1);
}
#[test]
fn explicit_and_missing_tunnels_and_linked_ports_with_different_names() {
    let (mut p, root, id) = example();
    let first = Port::new(root, p.page(root).unwrap().arrows[0].id, 1);
    let continuation = p.continue_arrow(first).unwrap();
    let other = p
        .page_mut(id)
        .unwrap()
        .arrows
        .iter_mut()
        .find(|e| e.id == continuation.arrow)
        .unwrap();
    other.alternative = true;
    other.name = "Локальное имя".to_string();
    assert!(
        !p.models[0]
            .issues()
            .iter()
            .any(|i| i.message.contains("продолжения"))
    );
    p.unlink_ports(first).unwrap();
    p.page_mut(root).unwrap().arrows[0].tunnel[1] = 0;
    let svg = tamus::render::svg(&p.models[0], root).unwrap();
    assert!(svg.contains("data-interface=\"missing\""));
    let svg = tamus::render::svg(&p.models[0], id).unwrap();
    assert!(svg.contains("data-interface=\"tunnel\""));
    assert!(
        p.models[0]
            .issues()
            .iter()
            .any(|i| i.object == Some(first.arrow) && i.message.contains("продолжения"))
    );
}
