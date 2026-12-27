use std::collections::BTreeSet;
use tamus::{
    End, Id, Project, Side,
    editing::Session,
    navigator::{Navigator, Relation},
    report::Block,
    search::Target,
};

fn setup() -> (Project, Id, Id, Id) {
    let mut p = Project::demo();
    let roles = p.add_catalog("Роли подразделения").unwrap();
    let officer = p.add_item(roles, -1, "Специалист").unwrap();
    let chief = p.add_item(roles, -1, "Руководитель").unwrap();
    let others = p.add_catalog("Оборудование").unwrap();
    let laptop = p.add_item(others, -1, "Компьютер").unwrap();
    let sheet = p.page(p.models[0].root).unwrap();
    let bottom = sheet
        .arrows
        .iter()
        .find(|a| matches!(a.b, End::Block(_, Side::Bottom, _)))
        .unwrap()
        .stream;
    let left = sheet
        .arrows
        .iter()
        .find(|a| matches!(a.b, End::Block(_, Side::Left, _)))
        .unwrap()
        .stream;
    p.set_stream_items(
        bottom,
        &[
            (chief, "".into()),
            (laptop, "".into()),
            (officer, "".into()),
        ],
        false,
    )
    .unwrap();
    p.set_stream_items(left, &[(laptop, "".into())], false)
        .unwrap();
    (p, roles, officer, chief)
}

#[test]
fn mechanism_assignments_are_dynamic_and_manual_assignments_take_precedence() {
    let (mut p, q, a, b) = setup();
    let page = p.models[0].root;
    let block = p.page(page).unwrap().blocks[0].id;
    let before = p.clone();
    let selected = BTreeSet::from([q]);
    let inferred = p.responsibilities_for(&selected).unwrap();
    assert_eq!(
        inferred.get(p.page(page).unwrap().block(block).unwrap()),
        [a, b]
    );
    assert!(p.owner_catalogs().unwrap().is_empty());
    assert!(p.set_owner_catalogs(&BTreeSet::from([i64::MAX])).is_err());
    p.set_owner_catalogs(&selected).unwrap();
    assert_eq!(p.owner_catalogs().unwrap(), selected);
    assert_eq!(before.compare(&p).unwrap().edited, 1);
    let nav = Navigator::new(&p);
    let target = Target::Block { page, block };
    assert_eq!(
        nav.links(target)
            .filter(|l| l.relation == Relation::Owner)
            .count(),
        2
    );
    let html = p.web(Default::default()).unwrap();
    assert!(html.contains("по механизму"));
    let copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(copy.owner_catalogs().unwrap(), selected);
    assert_eq!(copy.page(page).unwrap().blocks[0].owner, -1);
    assert_eq!(
        copy.responsibilities()
            .unwrap()
            .get(&copy.page(page).unwrap().blocks[0]),
        [a, b]
    );
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Владелец.ramus");
    p.write_directory(&path).unwrap();
    let copy = Project::open(&path).unwrap();
    assert_eq!(copy.owner_catalogs().unwrap(), selected);
    assert_eq!(
        copy.responsibilities()
            .unwrap()
            .get(&copy.page(page).unwrap().blocks[0]),
        [a, b]
    );
    let mut editor = Session::new(p, true);
    editor
        .edit("Указать вручную", |p| {
            p.page_mut(page).unwrap().blocks[0].owner = b;
            Ok(())
        })
        .unwrap();
    assert_eq!(
        editor
            .project()
            .responsibilities()
            .unwrap()
            .get(&editor.page().unwrap().blocks[0]),
        [b]
    );
    assert!(editor.undo());
    assert_eq!(
        editor
            .project()
            .responsibilities()
            .unwrap()
            .get(&editor.page().unwrap().blocks[0]),
        [a, b]
    );
    editor
        .edit("Снять выбор", |p| {
            p.set_owner_catalogs(&BTreeSet::new())
        })
        .unwrap();
    assert!(editor.project().db.file("properties/idef0.xml").is_none());
    assert!(
        editor
            .project()
            .responsibilities()
            .unwrap()
            .get(&editor.page().unwrap().blocks[0])
            .is_empty()
    );
    assert!(editor.undo() && !editor.dirty());
}

#[test]
fn preserve_unknown_properties_and_reject_malformed_or_wrong_sources() {
    let (mut p, q, _, _) = setup();
    let path = "properties/idef0.xml";
    p.db.put_file(
        path,
        b"<properties><entry key=\"plugin\">A &amp; B</entry></properties>".to_vec(),
    )
    .unwrap();
    p.set_owner_catalogs(&BTreeSet::from([q])).unwrap();
    p.set_owner_catalogs(&BTreeSet::new()).unwrap();
    assert!(
        std::str::from_utf8(p.db.file(path).unwrap())
            .unwrap()
            .contains(r#"<entry key="plugin">A &amp; B</entry>"#)
    );
    assert!(p.process_passport(q).is_err());
    let bytes = b"<properties><entry key=\"OUNERS_IDS\">bad</entry></properties>";
    p.db.put_file(path, bytes.to_vec()).unwrap();
    assert!(p.owner_catalogs().is_err());
    assert!(p.set_owner_catalogs(&BTreeSet::from([q])).is_err());
    assert_eq!(p.db.file(path).unwrap(), bytes);
}

#[test]
fn editable_passport_uses_live_data_and_selection_and_keeps_stream_names() {
    let (mut p, q, _, b) = setup();
    p.set_owner_catalogs(&BTreeSet::from([q])).unwrap();
    let page = p.models[0].root;
    let qualifier = p.models[0].qualifier;
    let src = p.process_passport(qualifier).unwrap();
    let id = p
        .add_jssp(-1, "Пример", &src, Some(qualifier), false)
        .unwrap();
    let block = p.page(page).unwrap().blocks[0].id;
    let doc = p.generate_report(id, &[block]).unwrap();
    let html = doc.html();
    for keyword in [
        "Специалист; Руководитель",
        "Сотрудник",
        "Заказ",
        "A0",
        "Готовый заказ",
    ] {
        assert!(html.contains(keyword), "{keyword}");
    }
    assert_eq!(
        doc.blocks
            .iter()
            .filter(|b| matches!(b, Block::Table(_)))
            .count(),
        1
    );
    assert!(!html.contains("A1 Принять заказ"));
    p.page_mut(page).unwrap().blocks[0].owner = b;
    let copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let direct = copy.generate_report(id, &[block]).unwrap().html();
    assert!(!direct.contains("Специалист") && direct.contains("Руководитель"));
    let whole = copy.generate_report(id, &[]).unwrap();
    assert_eq!(
        whole
            .blocks
            .iter()
            .filter(|b| matches!(b, Block::Table(_)))
            .count(),
        4
    );
    assert!(whole.export("pdf").unwrap().starts_with(b"%PDF-"));
    assert!(whole.export("xlsx").unwrap().starts_with(b"PK"));
}

#[test]
fn report_review_distinguishes_manual_people_from_mechanism_assignments() {
    let (mut p, q, a, b) = setup();
    let root = p.models[0].root;
    let diagram = p.page(root).unwrap();
    let stream = diagram
        .arrows
        .iter()
        .find(|s| matches!(s.b, End::Block(_, Side::Bottom, _)))
        .unwrap()
        .stream;
    let id = diagram.blocks[0].id;
    let mut block = diagram.blocks[0].clone();
    let none = p.responsibilities().unwrap();
    assert!(!none.review_manual_owner(&p, &block));
    block.owner = b;
    assert!(none.review_manual_owner(&p, &block));
    p.set_owner_catalogs(&BTreeSet::from([q])).unwrap();
    let both = p.responsibilities().unwrap();
    assert_eq!(both.mechanisms(id), [a, b]);
    assert_eq!(both.get(&block), [b]);
    assert!(both.review_manual_owner(&p, &block));
    p.set_stream_items(stream, &[(b, String::new())], false)
        .unwrap();
    let same = p.responsibilities().unwrap();
    assert_eq!(same.mechanisms(id), [b]);
    assert!(!same.review_manual_owner(&p, &block));
    block.owner = a;
    assert!(same.review_manual_owner(&p, &block));
    block.owner = id;
    assert!(!same.review_manual_owner(&p, &block));
    block.owner = a;
    block.kind = 1003;
    assert!(!same.review_manual_owner(&p, &block));
    block.kind = 0;
    block.owner = i64::MAX;
    assert!(!same.review_manual_owner(&p, &block));
    let before = p.rsf().unwrap();
    for suffix in ["Собственники", "Owners", "Власники"] {
        let group =
            p.db.qualifier(p.models[0].qualifier)
                .unwrap()
                .get("QUALIFIER_NAME");
        let hints = p.report_query_hints(&format!("{group}.{suffix}")).unwrap();
        assert!(hints.uses_owners());
        assert!(!hints.extended());
    }
    assert_eq!(p.rsf().unwrap(), before);
}
