use tamus::{
    Point, Project,
    editing::{Alignment, Selection, Session},
};
#[test]
fn edit_undo_and_save_boundary() {
    let mut s = Session::new(Project::demo(), true);
    let id = s.page().unwrap().blocks[0].id;
    let pos = s.page().unwrap().blocks[0].rect;
    s.select(Some(Selection::Block(id)));
    for _ in 0..10 {
        s.shift(Point::new(1., 0.), Some(1)).unwrap();
    }
    s.mark_saved();
    s.shift(Point::new(0., 1.), Some(1)).unwrap();
    assert!(s.dirty() && s.undo() && !s.dirty());
    assert_eq!(
        s.page().unwrap().blocks[0].rect,
        pos.moved(Point::new(10., 0.))
    );
    assert!(s.undo() && s.dirty());
    assert_eq!(s.page().unwrap().blocks[0].rect, pos);
    assert!(!s.undo() && s.redo() && !s.dirty());
    s.remove().unwrap();
    assert!(s.dirty() && !s.redo());
    assert!(s.project().page(id).is_none());
    assert!(s.undo() && s.project().page(id).is_some());
}

#[test]
fn clipboard_remaps_edges_and_failed_edit_is_atomic() {
    let mut s = Session::new(Project::demo(), true);
    assert!(s.navigate(s.page().unwrap().blocks[0].id));
    let ids = s
        .page()
        .unwrap()
        .blocks
        .iter()
        .map(|b| b.id)
        .collect::<Vec<_>>();
    s.select_many(ids.iter().map(|&id| Selection::Block(id)).collect());
    let f = s.copy().unwrap();
    s.paste(&f, Point::new(0., 65.)).unwrap();
    assert_eq!(s.page().unwrap().blocks.len(), 6);
    assert_eq!(s.page().unwrap().arrows.len(), 10);
    for a in &s.page().unwrap().arrows[8..] {
        assert!(a.ends().iter().all(|e| !ids.contains(&e.block().unwrap())));
    }
    s.align(Alignment::Left).unwrap();
    assert_eq!(
        s.page().unwrap().blocks[3].rect.x,
        s.page().unwrap().blocks[5].rect.x
    );
    let data = s.project().rsf().unwrap();
    let rev = s.revision();
    assert!(
        s.edit::<()>("Ошибка", |p| {
            p.models.clear();
            anyhow::bail!("отказ")
        })
        .is_err()
    );
    assert_eq!(s.revision(), rev);
    assert_eq!(data, s.project().rsf().unwrap());
    assert!(s.undo() && s.undo() && !s.dirty());
}
