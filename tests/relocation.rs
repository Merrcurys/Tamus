use tamus::{
    End, Id,
    Notation::Idef0,
    Point, Project,
    Side::*,
    editing::{MoveReport, Selection::Block, Session},
    hierarchy::{Interface, Interfaces, Port},
};

fn reopen(p: &Project) -> Project {
    Project::from_rsf(&p.rsf().unwrap()).unwrap()
}
fn sample() -> (Project, Id, Id, Id, Id) {
    let mut p = Project::new("Исполнение", Idef0);
    let root = p.models[0].root;
    let a = p
        .add_block(root, Point::new(115., 78.), "Заказы", 3)
        .unwrap();
    let b = p
        .add_block(root, Point::new(600., 305.), "Поставки", 3)
        .unwrap();
    p.decompose(root, a, Idef0).unwrap();
    p.decompose(root, b, Idef0).unwrap();
    let c = p
        .add_block(a, Point::new(425., 214.), "Согласовать", 3)
        .unwrap();
    let supplier = p
        .add_block(a, Point::new(130., 130.), "Принять", 3)
        .unwrap();
    p.connect(
        a,
        End::Block(supplier, Right, 0.5),
        End::Block(c, Left, 0.25),
        "Заявление",
    )
    .unwrap();
    p.connect(
        a,
        End::Border(Top, 0.6),
        End::Block(c, Top, 0.75),
        "Регламент",
    )
    .unwrap();
    p.connect(
        a,
        End::Block(c, Right, 0.5),
        End::Border(Right, 0.4),
        "Протокол",
    )
    .unwrap();
    p.decompose(a, c, Idef0).unwrap();
    let lower = p
        .add_block(c, Point::new(300., 220.), "Подписать", 3)
        .unwrap();
    for edge in &mut p.page_mut(c).unwrap().arrows {
        if let End::Border(side, _) = edge.a {
            edge.b = End::Block(lower, side, 0.5);
        }
        if let End::Border(side, _) = edge.b {
            edge.a = End::Block(lower, side, 0.5);
        }
    }
    p.add_block(b, Point::new(410., 220.), "Подготовить", 3)
        .unwrap();
    (reopen(&p), root, a, b, c)
}
fn verify_across(p: &Project, from: Id, to: Id, block: Id) {
    let model = p.model(to).unwrap();
    model.ensure_consistent().unwrap();
    let index = Interfaces::new(model);
    assert!(p.page(from).unwrap().block(block).is_none());
    let d = p.page(to).unwrap();
    let moved = d.block(block).unwrap();
    assert_eq!(moved.name, "Согласовать");
    assert!(!d.blocks[0].rect.overlaps(moved.rect));
    assert_eq!(d.arrows.len(), 3);
    for arrow in &d.arrows {
        let i = usize::from(arrow.b.block() == Some(block));
        assert_eq!(arrow.ends()[i].block(), Some(block));
        let Interface::Through(old) = index.state(Port::new(to, arrow.id, 1 - i)) else {
            panic!("{} без продолжения", arrow.name)
        };
        let Interface::Linked(child) = index.state(Port::new(to, arrow.id, i)) else {
            panic!("{} без связи с нижним листом", arrow.name)
        };
        assert_eq!((old.page, child.page), (from, block));
        assert_eq!(
            p.page(from).unwrap().arrow(old.arrow).unwrap().stream,
            arrow.stream
        );
        assert_eq!(
            p.page(block).unwrap().arrow(child.arrow).unwrap().stream,
            arrow.stream
        );
    }
}

#[test]
fn relocate_an_entire_branch_retains_ids_descendants_and_streams_across_save_and_undo() {
    let (p, _, from, to, block) = sample();
    let original = p.rsf().unwrap();
    let before = p.page(block).unwrap().clone();
    let mut doc = Session::new(p, true);
    assert!(doc.navigate(from));
    doc.select(Some(Block(block)));
    let cut = doc.prepare_move().unwrap();
    assert!(doc.navigate(to));
    assert_eq!(doc.project().rsf().unwrap(), original);
    assert!(!doc.dirty());
    let report = doc.move_here(&cut).unwrap();
    assert_eq!(
        report,
        MoveReport {
            moved: 1,
            continued: 3,
            joined: 0
        }
    );
    assert_eq!(doc.selected(), Some(Block(block)));
    assert_eq!(doc.project().page(block), Some(&before));
    assert!(!cut.current(&doc));
    verify_across(doc.project(), from, to, block);
    let saved = doc.project().rsf().unwrap();
    verify_across(&reopen(doc.project()), from, to, block);
    assert!(doc.undo());
    assert_eq!(doc.project().rsf().unwrap(), original);
    assert!(!doc.dirty());
    assert!(doc.redo());
    assert_eq!(doc.project().rsf().unwrap(), saved);
}

#[test]
fn invalid_paste_on_another_project_a_descendant_or_a_fresher_revision_is_atomic() {
    let (p, _, a, b, c) = sample();
    let mut doc = Session::new(p.clone(), true);
    doc.navigate(a);
    doc.select(Some(Block(c)));
    let cut = doc.prepare_move().unwrap();
    let mut other = Session::new(p, true);
    other.navigate(b);
    assert!(other.move_here(&cut).is_err());
    doc.navigate(c);
    assert!(doc.move_here(&cut).is_err());
    assert!(!doc.dirty());
    assert!(doc.can_undo().is_none());
    doc.navigate(a);
    assert_eq!(doc.move_here(&cut).unwrap(), MoveReport::default());
    doc.edit("Статус", |p| {
        p.page_mut(b).unwrap().status = 2;
        Ok(())
    })
    .unwrap();
    doc.navigate(b);
    assert!(doc.move_here(&cut).is_err());
    assert_eq!(doc.can_undo(), Some("Статус"));
    assert!(doc.undo());
    assert_eq!(doc.project().rsf().unwrap(), other.project().rsf().unwrap());
}

#[test]
fn move_down_and_back_joins_only_the_two_halves_of_the_same_stream() {
    let mut p = Project::new("Согласование", Idef0);
    let root = p.models[0].root;
    let parent = p
        .add_block(root, Point::new(380., 200.), "Согласовать", 3)
        .unwrap();
    p.decompose(root, parent, Idef0).unwrap();
    let item = p
        .add_block(parent, Point::new(300., 220.), "Проверить", 3)
        .unwrap();
    let dest = p
        .add_block(parent, Point::new(610., 310.), "Подготовить", 3)
        .unwrap();
    p.decompose(parent, dest, Idef0).unwrap();
    p.add_block(dest, Point::new(130., 72.), "Начать", 3)
        .unwrap();
    for side in [Left, Top, Right, Bottom] {
        let from = End::Border(side, 0.4);
        let to = End::Block(item, side, 0.5);
        p.connect(parent, from, to, &format!("Поток {side:?}"))
            .unwrap();
    }
    let streams = |p: &Project| {
        p.page(parent)
            .unwrap()
            .arrows
            .iter()
            .map(|e| (e.id, e.stream, e.name.clone()))
            .collect::<Vec<_>>()
    };
    let original = streams(&p);
    let mut doc = Session::new(reopen(&p), true);
    doc.navigate(parent);
    doc.select(Some(Block(item)));
    let cut = doc.prepare_move().unwrap();
    doc.navigate(dest);
    assert_eq!(doc.move_here(&cut).unwrap().continued, 4);
    let mut doc = Session::new(reopen(doc.project()), true);
    doc.navigate(parent);
    assert_eq!(streams(doc.project()), original);
    let index = Interfaces::new(doc.model().unwrap());
    for a in &doc.page().unwrap().arrows {
        let i = usize::from(a.b.block() == Some(dest));
        assert!(matches!(
            index.state(Port::new(parent, a.id, i)),
            Interface::Linked(_)
        ));
    }
    doc.navigate(dest);
    doc.select(Some(Block(item)));
    let cut = doc.prepare_move().unwrap();
    doc.navigate(parent);
    assert_eq!(doc.move_here(&cut).unwrap().joined, 4);
    let p = reopen(doc.project());
    assert!(p.page(dest).unwrap().arrows.is_empty());
    assert_eq!(streams(&p), original);
    for a in &p.page(parent).unwrap().arrows {
        assert!(a.ends().iter().any(|e| e.block() == Some(item)));
    }
}

#[test]
fn custom_fields_attachments_and_matrix_links_follow_the_process_even_after_another_save() {
    let (mut p, _, a, b, c) = sample();
    let q = p.model(a).unwrap().qualifier;
    let staff = p.add_catalog("Персонал").unwrap();
    let lead = p.add_item(staff, -1, "Администратор").unwrap();
    let matrix = p.add_column(q, "Роли", "ElementList", staff).unwrap();
    p.db.link(matrix, c, lead, Some("Проверяет")).unwrap();
    let text = p.add_column(q, "Условие", "Text", -1).unwrap();
    let file = p.add_column(q, "Договор", "File", -1).unwrap();
    p.db.set_cell(c, text, "До полудня").unwrap();
    p.db.attach_file(c, file, "Вложение.bin", vec![0, 255, 1, 128])
        .unwrap();
    let mut doc = Session::new(reopen(&p), true);
    doc.navigate(a);
    doc.select(Some(Block(c)));
    let cut = doc.prepare_move().unwrap();
    doc.navigate(b);
    doc.move_here(&cut).unwrap();
    let read = reopen(&reopen(doc.project()));
    assert_eq!(read.db.cell(c, text), "До полудня");
    assert_eq!(read.db.connected(matrix, c), vec![lead]);
    assert_eq!(
        read.db.file(&format!("elements/{c}/{file}/Core/file")),
        Some([0, 255, 1, 128].as_slice())
    );
    assert_eq!(read.db.label(c), "Согласовать");
}

#[test]
fn foreign_models_and_incompatible_flow_names_do_not_modify_the_source() {
    let (mut p, _, a, b, c) = sample();
    let other = p.add_model("Бюджет", Idef0).unwrap();
    let mut doc = Session::new(p, true);
    doc.navigate(a);
    doc.select(Some(Block(c)));
    let cut = doc.prepare_move().unwrap();
    doc.navigate(other);
    assert!(doc.move_here(&cut).is_err());
    assert!(doc.can_undo().is_none());
    doc.navigate(b);
    doc.move_here(&cut).unwrap();
    doc.edit("Локальная подпись", |p| {
        let e = &mut p.page_mut(b).unwrap().arrows[0];
        e.name = "Расшифровка".into();
        e.alternative = true;
        Ok(())
    })
    .unwrap();
    let second = doc.prepare_move().unwrap();
    doc.navigate(a);
    let before = doc.project().rsf().unwrap();
    assert!(doc.move_here(&second).is_err());
    assert_eq!(doc.project().rsf().unwrap(), before);
    assert_eq!(doc.can_undo(), Some("Локальная подпись"));
}

#[test]
fn incompatible_objects_and_full_pages_keep_the_group_in_place() {
    let (mut p, _, a, b, c) = sample();
    p.page_mut(a).unwrap().notation = tamus::Notation::Dfd;
    let entity = p
        .add_block(a, Point::new(109., 316.), "Банк", 1001)
        .unwrap();
    let mut doc = Session::new(p, true);
    doc.navigate(a);
    doc.select_many(vec![Block(c), Block(entity)]);
    let cut = doc.prepare_move().unwrap();
    doc.navigate(b);
    assert!(
        doc.move_here(&cut)
            .unwrap_err()
            .to_string()
            .contains("IDEF0")
    );
    assert!(!doc.dirty());
    doc.edit("Занять лист", |p| {
        let page = p.page_mut(b).unwrap();
        page.blocks[0].rect = page.area().expand(-5.);
        Ok(())
    })
    .unwrap();
    doc.navigate(a);
    doc.select(Some(Block(c)));
    let cut = doc.prepare_move().unwrap();
    doc.navigate(b);
    let source = doc.project().page(a).unwrap().clone();
    assert!(
        doc.move_here(&cut)
            .unwrap_err()
            .to_string()
            .contains("свободного места")
    );
    assert_eq!(doc.project().page(a), Some(&source));
    assert_eq!(doc.can_undo(), Some("Занять лист"));
}

#[test]
fn attached_arrow_alone_cannot_leave_lost_endpoints_but_plain_notes_travel() {
    use tamus::{Rect, editing::Selection};
    let (mut p, _, a, b, _) = sample();
    let d = p.page_mut(a).unwrap();
    let connected = d.arrows[0].id;
    d.notes.push(tamus::model::Note {
        text: "Общее замечание".into(),
        rect: Rect::new(124., 305., 165., 32.),
        color: 0,
        font: Default::default(),
    });
    let mut doc = Session::new(p, true);
    doc.navigate(a);
    doc.select(Some(Selection::Arrow(connected)));
    let cut = doc.prepare_move().unwrap();
    doc.navigate(b);
    assert!(doc.move_here(&cut).is_err());
    assert!(!doc.dirty());
    doc.navigate(a);
    doc.select(Some(Selection::Note(0)));
    let note = doc.prepare_move().unwrap();
    doc.navigate(b);
    assert_eq!(doc.move_here(&note).unwrap().moved, 1);
    let p = reopen(doc.project());
    assert_eq!(p.page(b).unwrap().notes[0].text, "Общее замечание");
    assert!(p.page(a).unwrap().notes.is_empty());
    assert!(p.page(a).unwrap().arrow(connected).is_some());
}
