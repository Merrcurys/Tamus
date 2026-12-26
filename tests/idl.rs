use tamus::{
    End, Notation, Point, Project, Side,
    hierarchy::{Interface, Interfaces, Port},
    idl::Encoding,
};

fn counts(p: &Project) -> (usize, usize, usize, usize, usize) {
    let m = &p.models[0];
    let index = Interfaces::new(m);
    let (mut boxes, mut arrows, mut pairs, mut joints) = (0, 0, 0, 0);
    for d in m.pages.values() {
        boxes += d.blocks.len();
        arrows += d.arrows.len();
        for a in &d.arrows {
            for (end, pin) in a.ends().into_iter().enumerate() {
                if matches!(pin, End::Joint(..)) {
                    joints += 1;
                }
                if matches!(
                    index.state(Port::new(d.id, a.id, end)),
                    Interface::Linked(_)
                ) {
                    pairs += 1;
                }
            }
        }
    }
    (m.pages.len(), boxes, arrows, pairs / 2, joints)
}

#[test]
fn editable_idef0_across_encodings_and_archives() {
    let mut p = Project::demo();
    let data = &mut p.models[0];
    data.author = "Семён О'Брайен".into();
    data.project = "Тест; (1) \\ два\nтри <CR>".into();
    let author = data.author.clone();
    let name = data.project.clone();
    let root = data.pages.get_mut(&data.root).unwrap();
    let d = root.blocks[0].id;
    let r = root.blocks[0].rect;
    root.blocks[0].ink = 0x0000ff;
    root.blocks[0].fill = 0xafffaf;
    root.blocks[0].font.style = 3;
    root.status = 2;
    let child = data.pages.get_mut(&d).unwrap();
    child.status = 4;
    child.other_status = "Особый; лист".into();
    child.arrows[0].leader = true;
    child.arrows[0].leader_at = 0.25;
    child.arrows[1].hidden = true;
    for encoding in [Encoding::Utf8, Encoding::Windows1251] {
        let idl = p.models[0].idl(encoding).unwrap();
        let copy = Project::from_idl(&idl, None).unwrap();
        assert_eq!(counts(&copy), counts(&p));
        let m = &copy.models[0];
        assert_eq!((&m.author, &m.project), (&author, &name));
        let root = &m.pages[&m.root];
        assert_eq!(root.status, 2);
        let b = &root.blocks[0];
        assert_eq!((b.fill, b.ink, b.font.style), (0xafffaf, 0xff, 3));
        assert!(b.rect.center().distance(r.center()) < 1e-5);
        let d = &m.pages[&b.id];
        assert_eq!(d.other_status, "Особый; лист");
        assert!(d.arrows[0].leader);
        assert!((d.arrows[0].leader_at - 0.25).abs() < 0.001);
        assert!(d.arrows[1].hidden);
        let saved = Project::from_rsf(&copy.rsf().unwrap()).unwrap();
        assert_eq!(counts(&saved), counts(&p));
        assert_eq!(saved.models[0].author, author);
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("Заказ.IDL");
        std::fs::write(&file, idl).unwrap();
        assert_eq!(counts(&Project::open(&file).unwrap()), counts(&p));
    }
    assert!(p.models[0].idl(Encoding::Windows1252).is_err());
    let mut western = Project::new("Étude", Notation::Idef0);
    western.models[0].author = "Éric".into();
    let bytes = western.models[0].idl(Encoding::Windows1252).unwrap();
    assert_eq!(
        Project::from_idl(&bytes, Some(Encoding::Windows1252))
            .unwrap()
            .models[0]
            .author,
        "Éric"
    );
    assert!(Project::from_idl(&bytes, Some(Encoding::Utf8)).is_err());
}

#[test]
fn legacy_locale_duplicate_context_codes_and_forward_junctions() {
    let s = r#"KIT; IDL VERSION 1.2.8; MODEL 'Распределение'; AUTHOR 'Тест';
    DIAGRAM GRAPHIC A0; TITLE 'Контекст';
    BOX 0; NAME '{LWI I 0 255 1 255}Блок'; BOX COORDINATES (0,25;0,75) (0,75;0,25); DETAIL REFERENCE N A0; ENDBOX;
    ARROWSEG 1; SOURCE BORDER; PATH (0,019;0,52)(0,25;0,52); LABEL 'Первый; поток'; LABEL COORDINATES (0,02;0,49); SINK BOX 0I1; ENDSEG;
    ENDDIAGRAM;
    DIAGRAM GRAPHIC A0;
    ARROWSEG 3; SOURCE BRANCH 5; PATH (0.25,0.52)(0.25,0.68); SINK TUNNEL {LWI Q} BORDER; ENDSEG;
    ARROWSEG 5; SOURCE BORDER I1 (0.019,0.52); PATH (0.019,0.52)(0.25,0.52); SINK BRANCH 3 8; ENDSEG;
    ARROWSEG 8; SOURCE BRANCH 5; PATH (0.25,0.52)(0.978,0.52); SINK TUNNEL BORDER; ENDSEG;
    ENDDIAGRAM; ENDMODEL; ENDKIT;"#;
    let p = Project::from_idl(s.as_bytes(), None).unwrap();
    let m = &p.models[0];
    let page = &m.pages[&m.root];
    assert_eq!(page.blocks[0].fill, 0x00ff00);
    assert!((page.blocks[0].rect.w - 410.).abs() < 1e-6);
    assert_eq!(page.arrows[0].name, "Первый; поток");
    assert_eq!(counts(&p), (2, 1, 4, 1, 3));
    let d = &m.pages[&page.blocks[0].id];
    assert!(matches!(d.arrows[0].b, End::Free(_)));
    assert_eq!(d.arrows[2].tunnel[1], 3);
    let idl = m.idl(Encoding::Utf8).unwrap();
    assert_eq!(counts(&Project::from_idl(&idl, None).unwrap()), counts(&p));
    let mut wide = vec![0xff, 0xfe];
    wide.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
    assert_eq!(counts(&Project::from_idl(&wide, None).unwrap()), counts(&p));
    let invalid = s.replace("BRANCH 3 8", "BRANCH 3 88");
    assert!(Project::from_idl(invalid.as_bytes(), None).is_err());
}

#[test]
fn limits_and_structural_errors_are_reported() {
    for s in [
        "",
        "KIT; ENDKIT;",
        "KIT; MODEL 'unclosed;",
        "KIT; MODEL 'sample';ENDMODEL; ENDKIT;",
        "KIT; MODEL 'a'; DIAGRAM GRAPHIC A-0; BOX 1; ENDBOX; ENDDIAGRAM; ENDMODEL; ENDKIT;",
        "KIT; MODEL 'a'; DIAGRAM GRAPHIC A-0; ARROWSEG 1; PATH (NaN,0)(1,1);ENDSEG; ENDDIAGRAM; ENDMODEL;ENDKIT;",
        "KIT; MODEL 'a'; DIAGRAM GRAPHIC A-0; ENDDIAGRAM; DIAGRAM GRAPHIC A01; ENDDIAGRAM; ENDMODEL; ENDKIT;",
    ] {
        assert!(Project::from_idl(s.as_bytes(), None).is_err(), "{s}");
    }
    assert!(
        Project::new("DFD", Notation::Dfd).models[0]
            .idl(Encoding::Utf8)
            .is_err()
    );
    let mut p = Project::new("Тест", Notation::Idef0);
    let id = p.models[0].root;
    p.connect(
        id,
        End::Free(Point::new(56., 153.)),
        End::Border(Side::Right, 0.5),
        "Пример",
    )
    .unwrap();
    let parsed = Project::from_idl(&p.models[0].idl(Encoding::Utf8).unwrap(), None).unwrap();
    assert!(matches!(
        parsed.models[0].pages[&id].arrows[0].a,
        End::Free(_)
    ));
}

#[test]
#[ignore = "Учебные модели Ramus"]
fn legacy_projects_keep_all_interfaces_and_joints() {
    for name in [
        "ru/Model example",
        "ru/Пример модели",
        "en/Enterprise activity",
    ] {
        let p = Project::open(std::path::Path::new(&format!(
            "../ramus/dest/doc/{name}.rsf"
        )))
        .unwrap();
        let idl = p.models[0].idl(Encoding::Utf8).unwrap();
        let copy = Project::from_idl(&idl, None).unwrap();
        assert_eq!(counts(&copy), counts(&p), "{name}");
        let saved = Project::from_rsf(&copy.rsf().unwrap()).unwrap();
        assert_eq!(counts(&saved), counts(&p), "{name}");
    }
}
