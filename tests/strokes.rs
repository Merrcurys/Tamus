use tamus::{
    Project,
    editing::{Selection, Session},
    line::{Kind, Stroke},
    render,
};

fn styles() -> (Project, tamus::Id) {
    let mut p = Project::demo();
    let m = &mut p.models[0];
    let child = m.pages[&m.root].blocks[0].id;
    let d = m.pages.get_mut(&child).unwrap();
    for (i, e) in d.arrows.iter_mut().take(6).enumerate() {
        e.stroke.kind = if i < 3 { Kind::Way } else { Kind::Arrowed };
        e.stroke.variant = (i % 3) as i32;
        e.color = 0x143B65;
    }
    let a = &mut d.arrows[6];
    a.stroke = Stroke {
        cap: 1,
        join: 2,
        miter: 7.5,
        phase: 2.5,
        ..Default::default()
    };
    a.width = 2.5;
    a.dash = "9.5,3,2,4".into();
    (p, child)
}
#[test]
fn six_ramus_patterns_and_basic_stroke_are_used_in_print() {
    let (p, child) = styles();
    let m = &p.models[0];
    let s = render::svg(m, child).unwrap();
    assert_eq!(s.matches(r#"data-stroke="way""#).count(), 3);
    assert_eq!(s.matches(r#"data-stroke="arrowed""#).count(), 3);
    for a in [
        r#"stroke-linecap="round""#,
        r#"stroke-linejoin="bevel""#,
        r#"stroke-dashoffset="2.5""#,
        r#"stroke-dasharray="9.5 3 2 4""#,
        r#"stroke-miterlimit="7.5""#,
    ] {
        assert!(s.contains(a), "{a}");
    }
    assert!(s.contains("h.5L") && s.contains("matrix("));
    assert!(!s.contains("NaN"));
    assert!(render::pixmap(&s, 1.).unwrap().data().len() > 100_000);
    let pdf = render::pdf(m, &[child]).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
}
#[test]
fn style_survives_rsf_directory_edits_and_replacement() {
    let (p, child) = styles();
    let d = p.page(child).unwrap();
    let rsf = p.rsf().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("style.ramus");
    p.write_directory(&path).unwrap();
    for source in [
        Project::from_rsf(&rsf).unwrap(),
        Project::open(&path).unwrap(),
    ] {
        for a in &d.arrows {
            let b = source.page(child).unwrap().arrow(a.id).unwrap();
            assert_eq!(a.stroke, b.stroke);
            assert_eq!(a.dash, b.dash);
            assert_eq!(a.width, b.width);
        }
        let mut doc = Session::new(source, true);
        doc.navigate(child);
        let id = d.arrows[0].id;
        doc.select(Some(Selection::Arrow(id)));
        doc.edit("Обычная линия", |p| {
            p.page_mut(child)
                .unwrap()
                .arrows
                .iter_mut()
                .find(|e| e.id == id)
                .unwrap()
                .stroke = Default::default();
            Ok(())
        })
        .unwrap();
        let reopen = || Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
        assert_eq!(
            reopen().page(child).unwrap().arrow(id).unwrap().stroke.kind,
            Kind::Basic
        );
        assert!(doc.undo());
        assert_eq!(
            doc.page().unwrap().arrow(id).unwrap().stroke.kind,
            Kind::Way
        );
    }
}
#[test]
fn repeated_polygon_size_is_bounded_even_on_pathological_paths() {
    let (mut p, child) = styles();
    let a = &mut p.page_mut(child).unwrap().arrows[0];
    a.points = vec![
        tamus::Point::new(-1e6, 100.),
        tamus::Point::new(-1e6, 100.),
        tamus::Point::new(1e6, 100.),
    ];
    let s = render::svg(&p.models[0], child).unwrap();
    assert!(s.len() < 1_000_000);
    assert!(!s.contains("NaN"));
}
