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

#[test]
fn center_all_orders_two_ends_sharing_sides_and_preserves_manual_work() {
    let (mut p, root, page) = example();
    let (a, b) = {
        let p = p.page(page).unwrap();
        (p.blocks[0].id, p.blocks[1].id)
    };
    let note = tamus::Rect::new(214., 18., 116., 24.);
    let high = p
        .connect(
            page,
            End::Block(a, Side::Right, 0.07),
            End::Block(b, Side::Left, 0.93),
            "Второй",
        )
        .unwrap();
    let low = p
        .connect(
            page,
            End::Block(a, Side::Right, 0.91),
            End::Block(b, Side::Left, 0.06),
            "Третий",
        )
        .unwrap();
    let old = p.page(root).unwrap().clone();
    let before = states(&p, root);
    let d = p.page_mut(page).unwrap();
    let existing = d.arrows.iter().position(|a| a.name == "Заявка").unwrap();
    d.arrows[existing].points = d.route(&d.arrows[existing]);
    let manual = d.arrows[existing].clone();
    let focused = d.arrows.iter_mut().find(|r| r.id == high).unwrap();
    focused.fix_label(note, Some(0.7));
    assert_eq!(d.center_all_ports(), 4);
    assert_eq!(d.arrows[existing], manual);
    assert_eq!(d.arrow(high).unwrap().label, Some(note));
    assert_eq!(d.arrow(high).unwrap().leader_at, 0.7);
    for (id, source, target) in [(high, 0.25, 0.75), (low, 0.75, 0.25)] {
        let e = d.arrow(id).unwrap();
        assert_eq!(e.a, End::Block(a, Side::Right, source));
        assert_eq!(e.b, End::Block(b, Side::Left, target));
        let points = d.route(e);
        assert_eq!(points[0], d.pos(e.a));
        assert_eq!(*points.last().unwrap(), d.pos(e.b));
        assert!(
            points
                .windows(2)
                .all(|p| p[0].x == p[1].x || p[0].y == p[1].y)
        );
    }
    assert_eq!(d.center_all_ports(), 0);
    assert_eq!(p.page(root).unwrap(), &old);
    let mut again = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(states(&again, root), before);
    assert_eq!(again.page_mut(page).unwrap().center_all_ports(), 0);
    assert_eq!(
        again.page(page).unwrap().arrow(high).unwrap().label,
        Some(note)
    );
}

#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn center_all_legacy_models_survive_reopening_without_losing_crosspoints() {
    for file in [
        "ru/Пример модели.rsf",
        "ru/Model example.rsf",
        "en/Enterprise activity.rsf",
    ] {
        let mut p = Project::open(&std::path::Path::new("../ramus/dest/doc").join(file)).unwrap();
        let root = p.models[0].root;
        let old = states(&p, root);
        let mut total = 0;
        for page in p.models[0].pages.values_mut() {
            total += page.center_all_ports();
            assert_eq!(page.center_all_ports(), 0);
        }
        assert!(total > 0);
        assert_eq!(states(&p, root), old);
        let mut again = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        assert_eq!(states(&again, root), old);
        for d in again.models[0].pages.values_mut() {
            assert_eq!(d.center_all_ports(), 0, "{file} · {}", d.id);
        }
    }
}

fn sibling_sheets(notation: Notation) -> (Project, Id, Id, Id, Id) {
    let mut p = Project::new("Исполнение", notation);
    let root = p.models[0].root;
    let a = p
        .add_block(root, Point::new(220., 120.), "Заказы", 3)
        .unwrap();
    let b = p
        .add_block(root, Point::new(590., 330.), "Поставки", 3)
        .unwrap();
    for child in [a, b] {
        p.decompose(root, child, notation).unwrap();
    }
    let x = p
        .add_block(a, Point::new(375., 160.), "Согласовать", 3)
        .unwrap();
    let y = p
        .add_block(b, Point::new(435., 270.), "Отгрузить", 3)
        .unwrap();
    (p, a, b, x, y)
}

#[test]
fn tab_arrows_preview_exact_ports_keep_direction_and_reopen() {
    use tamus::hierarchy::ThroughStart;
    for (notation, first, second, outward) in [
        (Notation::Idef0, Side::Right, Side::Top, true),
        (Notation::Idef0, Side::Left, Side::Right, false),
        (Notation::Idef0, Side::Bottom, Side::Right, false),
        (Notation::Dfd, Side::Left, Side::Top, true),
        (Notation::Dfds, Side::Top, Side::Bottom, true),
    ] {
        let (mut p, a, b, x, y) = sibling_sheets(notation);
        let source = End::Block(x, first, 0.27);
        let target = End::Block(y, second, 0.68);
        let s = ThroughStart::New {
            page: a,
            anchor: source,
        };
        let shown = p.through_preview(s, b, target).unwrap();
        assert!(p.page(b).unwrap().arrows.is_empty());
        let (l, r) = p.through_connect(s, b, target, "Отгрузка").unwrap();
        assert_eq!(l.end, usize::from(outward));
        assert_eq!(r.end, 1 - l.end);
        let left = p.page(a).unwrap().arrow(l.arrow).unwrap();
        let right = p.page(b).unwrap().arrow(r.arrow).unwrap();
        assert_eq!(left.ends()[1 - l.end], source);
        assert_eq!(right.ends(), shown);
        assert_eq!(right.ends()[l.end], target);
        assert_eq!(left.stream, right.stream);
        let stream = left.stream;
        p.rename_stream(stream, "Поставка");
        let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        let model = &p.models[0];
        let index = Interfaces::new(model);
        assert_eq!(index.state(l), Interface::Through(r));
        assert_eq!(index.state(r), Interface::Through(l));
        assert_eq!(p.page(a).unwrap().arrow(l.arrow).unwrap().name, "Поставка");
        assert_eq!(p.page(b).unwrap().arrow(r.arrow).unwrap().name, "Поставка");
        let route = model.trace(b, r.arrow).unwrap();
        let pair = if outward { (x, y) } else { (y, x) };
        assert_eq!(route.sources[0].block, Some(pair.0));
        assert_eq!(route.destinations[0].block, Some(pair.1));
    }
}

#[test]
fn invalid_through_requests_never_reserve_ids_or_leave_half_a_flow() {
    use tamus::hierarchy::ThroughStart;
    let (mut p, a, b, x, y) = sibling_sheets(Notation::Idef0);
    let root = p.models[0].root;
    p.decompose(a, x, Notation::Idef0).unwrap();
    let child = p
        .add_block(x, Point::new(222., 222.), "Сотрудник", 3)
        .unwrap();
    let other = p.add_model("Чужая", Notation::Idef0).unwrap();
    let z = p
        .add_block(other, Point::new(342., 222.), "Блок", 3)
        .unwrap();
    let mut clean = p.clone();
    let original = p.rsf().unwrap();
    let start = ThroughStart::New {
        page: a,
        anchor: End::Block(x, Side::Right, 0.25),
    };
    for (page, end) in [
        (a, End::Block(x, Side::Left, 0.5)),
        (root, End::Block(b, Side::Left, 0.5)),
        (x, End::Block(child, Side::Left, 0.5)),
        (other, End::Block(z, Side::Left, 0.5)),
        (b, End::Block(y, Side::Right, 0.5)),
        (b, End::Block(y, Side::Left, f64::NAN)),
        (b, End::Free(Point::new(600., 100.))),
        (b, End::Block(z, Side::Top, 0.5)),
    ] {
        assert!(p.through_preview(start, page, end).is_err());
        assert!(p.through_connect(start, page, end, "Не создавать").is_err());
    }
    assert_eq!(p.rsf().unwrap(), original);
    assert_eq!(p.allocate(), clean.allocate());
    assert_eq!(p.new_joint(), clean.new_joint());
}

#[test]
fn selective_process_style_skips_special_nodes_and_keeps_saved_undo_history() {
    use tamus::hierarchy::BlockStyle;
    let mut p = Project::new("Регламент", Notation::Dfd);
    let root = p.models[0].root;
    let top = p
        .add_block(root, Point::new(380., 228.), "Заказ", 1)
        .unwrap();
    p.decompose(root, top, Notation::Dfd).unwrap();
    let middle = p
        .add_block(top, Point::new(260., 240.), "Проверка", 1)
        .unwrap();
    p.decompose(top, middle, Notation::Dfd).unwrap();
    let leaf = p
        .add_block(middle, Point::new(400., 150.), "Ответ", 1)
        .unwrap();
    for (x, kind) in [(140., 1001), (380., 1002), (620., 1003)] {
        p.add_block(middle, Point::new(x, 355.), "Внешний объект", kind)
            .unwrap();
    }
    let source = &mut p.page_mut(root).unwrap().blocks[0];
    source.fill = 0xffc122;
    source.ink = 0x112366;
    source.font.style = 3;
    source.font.size = 17;
    let source = source.clone();
    p.page_mut(top).unwrap().blocks[0].font = source.font.clone();
    let original = p.page(middle).unwrap().blocks.clone();
    let mut doc = Session::new(p, true);
    let change = |doc: &mut Session, style| {
        doc.edit_counted("Стиль", |p| p.apply_process_style(root, top, style))
            .unwrap()
    };
    assert_eq!(change(&mut doc, BlockStyle::FONT), 1);
    let styled = doc.project().page(middle).unwrap().block(leaf).unwrap();
    assert_eq!(
        (styled.fill, styled.ink),
        (original[0].fill, original[0].ink)
    );
    assert_eq!(styled.font, source.font);
    assert!(doc.undo());
    assert_eq!(doc.project().page(middle).unwrap().blocks, original);
    assert_eq!(change(&mut doc, BlockStyle::default()), 0);
    assert!(!doc.dirty());
    assert!(doc.can_undo().is_none());
    assert!(doc.redo());
    assert_eq!(change(&mut doc, BlockStyle::FOREGROUND), 2);
    let styled = doc.project().page(middle).unwrap().block(leaf).unwrap();
    assert_eq!((styled.fill, styled.ink), (original[0].fill, source.ink));
    assert_eq!(change(&mut doc, BlockStyle::BACKGROUND), 2);
    doc.mark_saved();
    assert_eq!(change(&mut doc, BlockStyle::ALL), 0);
    assert!(!doc.dirty());
    assert_eq!(
        doc.project().page(middle).unwrap().blocks[1..],
        original[1..]
    );
    let mut copy = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
    assert_eq!(copy.apply_style(root, top).unwrap(), 0);
    let saved = copy.page(middle).unwrap().block(leaf).unwrap();
    assert_eq!(
        (saved.fill, saved.ink, &saved.font),
        (source.fill, source.ink, &source.font)
    );
    assert!(copy.apply_style(middle, original[1].id).is_err());
    assert_eq!(
        doc.project().page(top).unwrap().block(middle).unwrap().fill,
        source.fill
    );
    assert!(doc.undo());
    for id in [top, middle] {
        assert_eq!(
            doc.project().page(id).unwrap().blocks[0].fill,
            original[0].fill
        );
    }
}

#[test]
fn wrap_root_keeps_original_block_identity_subtrees_notes_and_reader_frame() {
    use tamus::model::Reader;
    let (mut p, root, child) = example();
    let page = p.page_mut(root).unwrap();
    page.author = "Автор".into();
    page.readers.push(Reader {
        name: "Читатель".into(),
        date: "2026-03-19".into(),
    });
    page.notes.push(Note {
        text: "Проверить".into(),
        rect: tamus::Rect::new(415., 330., 108., 35.),
        font: Default::default(),
        color: 0x001122,
    });
    let old = page.clone();
    let original_subtree = p.page(child).unwrap().clone();
    let before = states(&p, root);
    let mut doc = Session::new(p, true);
    let id = doc.edit("Уровень листа", |p| p.wrap_sheet(root)).unwrap();
    let p = doc.project();
    let inner = p.page(id).unwrap();
    assert_eq!(inner.blocks, old.blocks);
    assert_eq!(inner.notes, old.notes);
    assert_eq!(inner.arrows.len(), old.arrows.len());
    assert_eq!(p.page(child), Some(&original_subtree));
    assert_ne!(id, child);
    for state in [p, &Project::from_rsf(&p.rsf().unwrap()).unwrap()] {
        let outer = state.page(root).unwrap();
        assert_eq!(outer.blocks.len(), 1);
        assert_eq!(outer.blocks[0].id, id);
        assert_eq!(outer.blocks[0].name, state.models[0].name);
        assert!(outer.notes.is_empty());
        assert_eq!(outer.readers, old.readers);
        assert_eq!(outer.author, "Автор");
        let inner = state.page(id).unwrap();
        assert!(inner.readers.is_empty());
        assert_eq!(inner.notes[0].text, "Проверить");
        assert_eq!(inner.blocks[0].id, child);
        assert_eq!(
            states(state, root),
            (before.0 + 2 * outer.arrows.len(), before.1, before.2)
        );
    }
    assert!(doc.undo() && !doc.dirty());
    assert_eq!(doc.page(), Some(&old));
    assert!(doc.redo());
    assert!(doc.project().page(id).is_some());
}

#[test]
fn wrap_active_page_preserves_parent_name_and_all_previous_cross_sheet_connections() {
    let (mut p, root, context) = example();
    let outer = p.page(root).unwrap().clone();
    let before = p.page(context).unwrap().clone();
    let counts = states(&p, root);
    let inner = p.wrap_sheet(context).unwrap();
    assert_eq!(p.page(root), Some(&outer));
    let bridge = p.page(context).unwrap();
    assert_eq!(bridge.blocks[0].name, outer.blocks[0].name);
    assert_eq!(bridge.blocks[0].id, inner);
    assert_eq!(p.page(inner).unwrap().blocks, before.blocks);
    assert_eq!(p.page(inner).unwrap().arrows.len(), before.arrows.len());
    let expected = (counts.0 + 2 * bridge.arrows.len(), counts.1, counts.2);
    assert_eq!(states(&p, root), expected);
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(states(&p, root), expected);
    let mut empty = Project::new("Архив", Notation::Dfd);
    let id = empty.models[0].root;
    assert!(empty.wrap_sheet(id).is_err());
    assert!(empty.wrap_sheet(-1).is_err());
    assert_eq!(empty.models[0].pages.len(), 1);
}

#[test]
#[ignore = "учебная модель Ramus"]
fn wrap_original_page_keeps_paired_ports_and_existing_tunnels_after_reopening() {
    let source = Project::open(std::path::Path::new(
        "../ramus/dest/doc/ru/Model example.rsf",
    ))
    .unwrap();
    let root = source.models[0].root;
    let counts = states(&source, root);
    for sheet in [root, source.page(root).unwrap().blocks[0].id] {
        let mut p = source.clone();
        let old = p.page(sheet).unwrap().clone();
        let inner = p.wrap_sheet(sheet).unwrap();
        let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        let n = p.page(sheet).unwrap().arrows.len();
        assert_eq!(states(&p, root), (counts.0 + 2 * n, counts.1, counts.2));
        let copy = p.page(inner).unwrap();
        assert_eq!(
            copy.blocks.iter().map(|b| b.id).collect::<Vec<_>>(),
            old.blocks.iter().map(|b| b.id).collect::<Vec<_>>()
        );
        let arrows = |p: &Page| {
            p.arrows
                .iter()
                .map(|a| (a.id, a.stream))
                .collect::<std::collections::BTreeSet<_>>()
        };
        assert_eq!(arrows(copy), arrows(&old));
    }
}

#[test]
fn inserting_then_removing_a_level_on_a_leaf_preserves_sheet_absence_and_local_ports() {
    // All three leaf processes use local endpoints with stable joint IDs
    // after opening a real RSF. Rewriting them would make three fake edits.
    let original = Project::from_rsf(&Project::demo().rsf().unwrap()).unwrap();
    let parent = original.page(original.models[0].root).unwrap().blocks[0].id;
    for block in &original.page(parent).unwrap().blocks {
        let leaf = block.id;
        assert!(original.page(leaf).is_none());
        let mut p = original.clone();
        let inner = p.insert_level(parent, leaf).unwrap();
        let mut p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        assert!(p.page(inner).is_none());
        p.remove_level(parent, leaf).unwrap();
        let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        let diff = original.compare(&p).unwrap();
        assert!(diff.changes.is_empty(), "{:?}", diff.changes);
        assert!(p.page(leaf).is_none());
        assert_eq!(p.page(parent), original.page(parent));
    }
}

#[test]
fn removing_a_level_preserves_an_explicit_empty_sheet_with_its_own_metadata() {
    let (mut original, _, parent) = example();
    let leaf = original.page(parent).unwrap().blocks[0].id;
    let mut empty = original.models[0].new_sheet(leaf, Notation::Dfd);
    empty.author = "Ирина Л.".into();
    original.models[0].pages.insert(leaf, empty);
    let original = Project::from_rsf(&original.rsf().unwrap()).unwrap();
    let mut p = original.clone();
    p.insert_level(parent, leaf).unwrap();
    let mut p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    p.remove_level(parent, leaf).unwrap();
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(p.page(leaf).unwrap(), original.page(leaf).unwrap());
    assert_eq!(p.page(parent), original.page(parent));
}
