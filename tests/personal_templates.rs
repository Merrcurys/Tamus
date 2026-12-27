use std::fs;
use tamus::{
    End, Notation, Point, Project, Side,
    catalog::{StreamMember, StreamSource},
    model::Reader,
    templates::Library,
};
use tempfile::tempdir;

#[test]
fn save_only_the_active_drawing_and_optionally_include_referenced_names() {
    let mut p = Project::demo();
    let root = p.models[0].root;
    let page = p.page(root).unwrap().blocks[0].id;
    let id = p.page(page).unwrap().blocks[0].id;
    p.decompose(page, id, Notation::Dfd).unwrap();
    p.add_block(id, Point::new(340., 146.), "Скрытый процесс", 1)
        .unwrap();
    let q = p.add_catalog("Роли").unwrap();
    let org = p.add_item(q, -1, "Отдел").unwrap();
    let member = p.add_item(q, org, "Эксперт").unwrap();
    p.add_item(q, org, "Соседняя строка").unwrap();
    let file = p.add_column(q, "Договор", "File", -1).unwrap();
    p.db.attach_file(member, file, "Файл.txt", b"hidden".to_vec())
        .unwrap();
    p.db.put_file("user/private.xml", b"private".to_vec())
        .unwrap();
    let d = p.page_mut(page).unwrap();
    d.blocks[0].owner = member;
    d.author = "Автор".into();
    d.readers.push(Reader {
        name: "Читатель".into(),
        date: "2026-03-26".into(),
    });
    d.blocks[1].fill = 0xed5566;
    let flow = d.arrows.iter().find(|a| a.name == "Заявка").unwrap().stream;
    p.set_stream_items(flow, &[(member, "1223|Принято".into())], true)
        .unwrap();
    let original = p.rsf().unwrap();
    for records in [false, true] {
        let template = p.sheet_template(page, "Один лист", records).unwrap();
        let data = template.project();
        let d = template.page();
        assert_eq!(d.blocks.len(), 3);
        assert!(d.readers.is_empty() && d.author.is_empty());
        assert_eq!(d.blocks[1].fill, 0xed5566);
        assert_eq!(d.blocks[1].rect, p.page(page).unwrap().blocks[1].rect);
        assert_eq!(d.arrows.len(), p.page(page).unwrap().arrows.len());
        assert!(d.arrows.iter().all(|a| a.cross == [-1, -1]));
        assert!(
            data.models[0]
                .pages
                .values()
                .filter(|d| d.has_content())
                .count()
                == 1
        );
        assert!(
            data.db
                .files()
                .all(|(_, bytes)| bytes != b"hidden" && bytes != b"private")
        );
        assert!(
            !data
                .db
                .rows("attributes")
                .iter()
                .any(|r| r.get("ATTRIBUTE_NAME") == "Договор")
        );
        assert!(
            !data
                .db
                .rows("elements")
                .iter()
                .any(|r| matches!(r.get("ELEMENT_NAME"), "Соседняя строка" | "Скрытый процесс"))
        );
        let flow = d
            .arrows
            .iter()
            .find(|a| a.name.contains("Эксперт"))
            .unwrap();
        assert_eq!(flow.derived, records);
        let owner = d.blocks[0].owner;
        if records {
            assert_eq!(data.db.label(owner), "Эксперт");
            assert_eq!(data.db.label(data.db.parent(owner)), "Отдел");
            assert_eq!(
                data.db.stream_items(flow.stream),
                vec![(owner, "Принято".into())]
            );
        } else {
            assert_eq!(owner, -1);
            assert!(data.catalogs().is_empty());
            assert!(data.db.stream_items(flow.stream).is_empty());
        }
    }
    assert_eq!(original, p.rsf().unwrap());
}

#[test]
fn personal_library_persists_renames_and_deletion_without_overwriting_other_windows() {
    let dir = tempdir().unwrap();
    let load = || Library::open(dir.path()).unwrap();
    let mut library = load();
    let mut other = load();
    let p = Project::demo();
    let template = p.sheet_template(p.models[0].root, "Заказы", false).unwrap();
    library.add(&template).unwrap();
    assert!(other.add(&template).is_err());
    assert!(other.entries().is_empty());
    assert!(library.add(&template).is_err());
    let mut other = load();
    library.rename(0, "Входные заявки").unwrap();
    assert!(other.remove(0).is_err());
    assert!(other.rename(0, "Новое имя").is_err());
    assert!(library.rename(0, "   ").is_err());
    assert_eq!(
        load().entries()[0].sheet().unwrap().project().models[0].name,
        "Входные заявки"
    );
    library.add(&template).unwrap();
    assert!(library.rename(1, "   ВХОДНЫЕ ЗАЯВКИ ").is_err());
    assert!(library.remove(2).is_err());
    library.remove(0).unwrap();
    assert_eq!(load().entries()[0].name, "Заказы");
    library.remove(0).unwrap();
    assert!(load().entries().is_empty());
    fs::write(dir.path().join("sheet-templates.json"), b"bad").unwrap();
    assert!(Library::open(dir.path()).is_err());
    assert!(library.add(&template).is_err());
    assert_eq!(
        fs::read(dir.path().join("sheet-templates.json")).unwrap(),
        b"bad"
    );
}

#[test]
fn applying_a_saved_sheet_reconnects_matching_ports_and_never_replaces_existing_work() {
    let p = Project::demo();
    let page = p.page(p.models[0].root).unwrap().blocks[0].id;
    let template = p.sheet_template(page, "Заказы", false).unwrap();
    let mut dst = Project::new("Продажи", Notation::Idef0);
    let root = dst.models[0].root;
    let id = dst
        .add_block(root, Point::new(380., 195.), "Продать", 3)
        .unwrap();
    dst.connect(
        root,
        End::Border(Side::Left, 0.5),
        End::Block(id, Side::Left, 0.5),
        "Заказ",
    )
    .unwrap();
    let stats = template.apply(&mut dst, Some(id), true).unwrap();
    assert_eq!(stats.pairs, 1);
    assert_eq!(stats.root, id);
    let bytes = dst.rsf().unwrap();
    assert!(template.apply(&mut dst, Some(id), true).is_err());
    assert_eq!(dst.rsf().unwrap(), bytes);
    assert_eq!(
        Project::from_rsf(&bytes)
            .unwrap()
            .page(id)
            .unwrap()
            .blocks
            .len(),
        3
    );
    for _ in 0..2 {
        let s = template.apply(&mut dst, None, true).unwrap();
        assert_eq!(dst.page(s.root).unwrap().blocks.len(), 3);
    }
    assert_ne!(dst.models[1].name, dst.models[2].name);
}

#[test]
fn dfds_role_links_and_automatic_titles_survive_the_library_and_later_import() {
    let mut p = Project::new("Операции", Notation::Dfds);
    let root = p.models[0].root;
    let task = p
        .add_block(root, Point::new(213., 120.), "Проверить", 1)
        .unwrap();
    let role = p
        .add_block(root, Point::new(213., 320.), "Редактор", 1003)
        .unwrap();
    p.page_mut(root).unwrap().blocks[0].long_name = "Проверить комплект".into();
    p.page_mut(root).unwrap().blocks[1].name.clear();
    p.set_role_process(root, role, Some(task)).unwrap();
    let q = p.add_catalog("Роли").unwrap();
    let who = p.add_item(q, -1, "Специалист").unwrap();
    p.apply_role_members(
        root,
        role,
        &[StreamMember {
            source: StreamSource::Record(who),
            status: "".into(),
        }],
        true,
    )
    .unwrap();
    let dir = tempdir().unwrap();
    for records in [false, true] {
        let template = p
            .sheet_template(root, &format!("Рисунок {records}"), records)
            .unwrap();
        let mut library = Library::open(dir.path()).unwrap();
        library.add(&template).unwrap();
        let loaded = Library::open(dir.path())
            .unwrap()
            .entries()
            .last()
            .unwrap()
            .sheet()
            .unwrap();
        let mut dst = Project::demo();
        let s = loaded.apply(&mut dst, None, true).unwrap();
        let reopened = Project::from_rsf(&dst.rsf().unwrap()).unwrap();
        let d = reopened.page(s.root).unwrap();
        let owner = d.blocks.iter().find(|b| b.process()).unwrap();
        let role = d.blocks.iter().find(|b| b.dfds_role()).unwrap();
        assert_eq!(role.owner, owner.id);
        assert_eq!(owner.long_name, "Проверить комплект");
        assert_eq!(reopened.model(d.id).unwrap().role_title(role), "Специалист");
        assert_eq!(role.link >= 0, records);
        if records {
            assert_eq!(reopened.db.stream_items(role.link).len(), 1);
        }
    }
}
