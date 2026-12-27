//! Behavioral checks for commands shared with the original Ramus window.
//! These exercise native project, storage and report functions, without
//! synthesizing presses of operating system file chooser buttons.
use tamus::{
    End, Notation, Point, Project, Rect, Side,
    model::{Note, TYPES},
    report::Template,
    working::WorkingCopy,
};

#[test]
fn new_project_save_as_open_and_save_preserve_all_three_notations() {
    let dir = tempfile::tempdir().unwrap();
    for mode in [Notation::Idef0, Notation::Dfd, Notation::Dfds] {
        let path = dir.path().join(format!("Проект {mode:?}.rsf"));
        let p = Project::new("Согласование", mode);
        let id = p.models[0].root;
        WorkingCopy::save_as_rsf(&path, &p).unwrap();
        let original = std::fs::read(&path).unwrap();
        let (mut current, tracked) = WorkingCopy::open(&path).unwrap();
        assert_eq!(current.models[0].name, "Согласование");
        assert_eq!(current.page(id).unwrap().notation, mode);
        let first = current
            .add_block(id, Point::new(240., 205.), "Подготовить", 1)
            .unwrap();
        let mut tracked = tracked.unwrap();
        assert_eq!(
            tracked.save(&current).unwrap().previous.as_deref(),
            Some(original.as_slice())
        );
        let reopened = Project::open(&path).unwrap();
        assert_eq!(
            reopened.page(id).unwrap().block(first).unwrap().name,
            "Подготовить"
        );
        current
            .add_block(id, Point::new(495., 275.), "Проверить", 3)
            .unwrap();
        let copy = path.with_file_name(format!("Копия {mode:?}.rsf"));
        WorkingCopy::save_as_rsf(&copy, &current).unwrap();
        assert_eq!(
            Project::open(&copy).unwrap().page(id).unwrap().blocks.len(),
            2
        );
        assert_eq!(
            Project::open(&path).unwrap().page(id).unwrap().blocks.len(),
            1
        );
    }
}

#[test]
fn process_types_and_custom_colours_roundtrip_in_native_files() {
    let mut p = Project::new("Согласование", Notation::Idef0);
    let id = p.models[0].root;
    for (i, &(kind, text)) in TYPES[..5].iter().enumerate() {
        assert_eq!(kind, i as i64);
        p.add_block(
            id,
            Point::new(175. + (i % 3) as f64 * 210., 125. + (i / 3) as f64 * 180.),
            text,
            kind,
        )
        .unwrap();
    }
    let b = &mut p.page_mut(id).unwrap().blocks[0];
    b.fill = 0x44ccdd;
    b.ink = 0x330022;
    b.font.style = 1;
    let reopened = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let blocks = &reopened.page(id).unwrap().blocks;
    assert_eq!(blocks.len(), 5);
    for (b, (kind, label)) in blocks.iter().zip(TYPES) {
        assert_eq!((b.kind, b.name.as_str()), (kind, label));
    }
    let b = &blocks[0];
    assert_eq!((b.fill, b.ink, b.font.style), (0x44ccdd, 0x330022, 1));
}

#[test]
fn toggling_the_label_background_never_removes_the_note_or_the_callout() {
    let mut p = Project::new("Склад", Notation::Dfd);
    let sheet = p.models[0].root;
    let from = p
        .add_block(sheet, Point::new(165., 150.), "Клиент", 1001)
        .unwrap();
    let to = p
        .add_block(sheet, Point::new(615., 150.), "Заявки", 1002)
        .unwrap();
    let id = p
        .connect(
            sheet,
            End::Block(from, Side::Right, 0.5),
            End::Block(to, Side::Left, 0.5),
            "Заявка",
        )
        .unwrap();
    let d = p.page_mut(sheet).unwrap();
    d.notes.push(Note {
        text: "Примечание".into(),
        rect: Rect::new(300., 300., 120., 28.),
        font: Default::default(),
        color: 0,
    });
    d.arrows[0].fix_label(Rect::new(360., 45., 98., 21.), Some(0.5));
    for transparent in [false, true] {
        p.page_mut(sheet).unwrap().arrows[0].transparent = transparent;
        p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        let d = p.page(sheet).unwrap();
        assert_eq!(d.block(from).unwrap().kind, 1001);
        assert_eq!(d.block(to).unwrap().kind, 1002);
        assert_eq!(d.notes[0].text, "Примечание");
        let a = d.arrow(id).unwrap();
        assert_eq!(a.transparent, transparent);
        assert!(a.leader && !a.hidden);
        assert_eq!(a.name, "Заявка");
    }
}

#[test]
fn exchange_a_report_template_as_xml_then_generate_html_on_the_target() {
    let mut p = Project::empty();
    let q = p.add_catalog("Этапы").unwrap();
    p.add_item(q, -1, "Согласовать <смету>").unwrap();
    let template = p.standard_report(q).unwrap();
    let source = p.add_report(-1, "Документы", &template).unwrap();
    let bytes = p.db.report_xml(source).unwrap().to_vec();
    let t = Template::parse(&bytes).unwrap();
    let target = p.add_report(-1, "Документы 2", &t).unwrap();
    p.delete_report(source).unwrap();
    let next = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(next.db.report_template(target).unwrap(), template);
    let doc = next.generate_report(target, &[]).unwrap();
    let html = String::from_utf8(doc.export("html").unwrap()).unwrap();
    assert!(html.contains("Согласовать &lt;смету&gt;"), "{html}");
}
