use tamus::{End, Notation, Point, Project, Side::*, model::Reader};

#[test]
fn round_trip_and_decompose() {
    let mut p = Project::demo();
    let m = &mut p.models[0];
    assert_eq!(
        m.tree().iter().map(|n| n.code.as_str()).collect::<Vec<_>>(),
        ["A-0", "A0", "A1", "A2", "A3"]
    );
    let root = m.root;
    let d = m.pages.get_mut(&root).unwrap();
    d.status = 4;
    d.other_status = "Особый".into();
    d.readers = vec![
        Reader {
            name: "Анна".into(),
            date: "2026-03-20".into(),
        },
        Reader {
            name: "Иван".into(),
            date: "2026-03-20".into(),
        },
    ];
    m.project = "Заказ <и> доставка & \"тест\"".into();
    let q = p.add_model("База данных", Notation::Dfd).unwrap();
    let store = p
        .add_block(q, Point::new(360., 144.), "Покупатель", 1002)
        .unwrap();
    let actor = p
        .add_block(q, Point::new(160., 320.), "Клиент", 1001)
        .unwrap();
    p.connect(
        q,
        End::Block(store, Left, 0.5),
        End::Block(actor, Right, 0.5),
        "Прайс",
    )
    .unwrap();
    let next = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(next.models.len(), 2);
    assert_eq!(next.models[0].project, p.models[0].project);
    let r = next.page(root).unwrap();
    assert_eq!(r.blocks.len(), 1);
    assert_eq!(r.arrows.len(), 4);
    assert_eq!(r.status, 4);
    assert_eq!(r.other_status, "Особый");
    assert_eq!(r.readers, p.page(root).unwrap().readers);
    assert_eq!(next.page(r.blocks[0].id).unwrap().arrows.len(), 8);
    assert_eq!(next.page(q).unwrap().notation, Notation::Dfd);
    assert_eq!(next.page(q).unwrap().blocks[0].kind, 1002);
    assert_eq!(next.page(q).unwrap().arrows[0].a.block(), Some(store));
    assert_eq!(p.rsf().unwrap(), next.rsf().unwrap());
}

#[test]
fn branch_shares_stream_and_joint() {
    let mut p = Project::demo();
    let root = p.models[0].root;
    let id = p.page(root).unwrap().arrows[0].id;
    let joint = p.split(root, id, Point::new(115., 222.)).unwrap();
    p.connect(root, joint, End::Free(Point::new(115., 300.)), "Счёт")
        .unwrap();
    let next = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let d = next.page(root).unwrap();
    assert_eq!(d.arrows.len(), 6);
    assert_eq!(d.arrows[0].stream, d.arrows[4].stream);
    assert_eq!(d.arrows[0].b, joint);
    assert_eq!(d.arrows[4].a, joint);
    assert_eq!(d.arrows[5].a, joint);
}

#[test]
fn feedback_and_delete_subtree() {
    let mut p = Project::new("Cycle", Notation::Idef0);
    let r = p.models[0].root;
    let a = p.add_block(r, Point::new(400., 225.), "A", 1).unwrap();
    p.connect(
        r,
        End::Block(a, Right, 0.5),
        End::Block(a, Left, 0.5),
        "Контроль",
    )
    .unwrap();
    p.decompose(r, a, Notation::Idef0).unwrap();
    assert_eq!(p.page(a).unwrap().arrows.len(), 2);
    let mut loaded = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    loaded.delete_block(r, a).unwrap();
    let loaded = Project::from_rsf(&loaded.rsf().unwrap()).unwrap();
    assert!(loaded.db.rows("sector_points").is_empty());
    assert_eq!(loaded.models[0].tree().len(), 1);
    assert!(loaded.page(a).is_none());
}

#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn legacy_edit_preserves_other_pages_and_streams() {
    for file in [
        "ru/Пример модели.rsf",
        "ru/Model example.rsf",
        "en/Enterprise activity.rsf",
    ] {
        let mut p = Project::from_rsf(&std::fs::read(format!("../ramus/dest/doc/{file}")).unwrap())
            .unwrap();
        let m = &mut p.models[0];
        let root = m.root;
        let page = m.pages.get_mut(&root).unwrap();
        page.blocks[0].name = "Согласовать заказ".into();
        let q = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        assert_eq!(
            q.db.files().collect::<Vec<_>>(),
            p.db.files().collect::<Vec<_>>()
        );
        assert_eq!(q.models[0].tree().len(), p.models[0].tree().len());
        assert_eq!(q.page(root).unwrap().blocks[0].name, "Согласовать заказ");
        for (page_id, old) in &p.models[0].pages {
            let new = q.page(*page_id).unwrap();
            assert_eq!(old.arrows.len(), new.arrows.len());
            for e in &old.arrows {
                let b = new.arrow(e.id).unwrap();
                assert_eq!(e.name, b.name);
                assert_eq!(e.points, b.points);
            }
        }
    }
}

#[test]
fn aligned_obstructed_route_and_coincident_ends_keep_unique_ramus_keys() {
    use std::collections::BTreeSet;
    use tamus::Side;
    let mut p = Project::new("Геометрия", Notation::Idef0);
    let root = p.models[0].root;
    let target = p.add_block(root, Point::new(240., 60.), "Цель", 3).unwrap();
    p.add_block(root, Point::new(140., 60.), "Преграда", 3)
        .unwrap();
    let left = End::Border(Side::Left, 60. / 444.);
    let port = End::Block(target, Side::Left, 0.5);
    let aligned = p.connect(root, left, port, "Новый").unwrap();
    let manual = p
        .connect(
            root,
            End::Free(Point::new(70., 125.)),
            End::Free(Point::new(220., 270.)),
            "Ручной",
        )
        .unwrap();
    let zero = p
        .connect(
            root,
            End::Free(Point::new(10., 220.)),
            End::Free(Point::new(150., 220.)),
            "Нулевой",
        )
        .unwrap();
    let d = p.page_mut(root).unwrap();
    let path = d.route(d.arrow(aligned).unwrap());
    assert_eq!(path, vec![d.pos(left), d.pos(port)]);
    let a = d.arrows.iter_mut().find(|e| e.id == manual).unwrap();
    let corner = Point::new(220., 125.);
    a.points = vec![
        Point::new(70., 125.),
        corner,
        corner,
        Point::new(220., 270.),
    ];
    let b = d.arrows.iter_mut().find(|e| e.id == zero).unwrap();
    b.b = b.a;
    b.points = vec![Point::new(10., 220.); 2];
    let loaded = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let mut keys = BTreeSet::new();
    for row in loaded.db.rows("sector_points") {
        assert!(
            keys.insert((
                row.attr(),
                row.element(),
                row.id("X_ORDINATE_ID"),
                row.id("Y_ORDINATE_ID"),
                row.id("VALUE_BRANCH_ID")
            )),
            "{row:?}"
        );
    }
    let d = loaded.page(root).unwrap();
    assert_eq!(d.arrow(aligned).unwrap().points, path);
    assert_eq!(d.arrow(manual).unwrap().points.len(), 3);
    assert_eq!(d.arrow(zero).unwrap().points.len(), 2);
}
