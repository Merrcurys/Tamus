use std::path::Path;
use tamus::{
    End, Id, Notation, Point, Project, Side,
    editing::Session,
    formula::Target,
    hierarchy::{Interface, Interfaces, Port},
    transfer::Options,
};

fn attr(p: &Project, name: &str) -> Id {
    let a =
        p.db.rows("attributes")
            .iter()
            .find(|r| r.live() && !r.flag("ATTRIBUTE_SYSTEM") && r.get("ATTRIBUTE_NAME") == name)
            .map_or(-1, |r| r.attr());
    assert!(a >= 0, "Нет поля {name}");
    a
}
fn item(p: &Project, name: &str) -> Id {
    p.db.rows("elements")
        .iter()
        .find(|r| r.get("ELEMENT_NAME") == name)
        .unwrap_or_else(|| panic!("Нет элемента {name}"))
        .element()
}
fn sample() -> (Project, Id) {
    let mut p = Project::demo();
    let m = &p.models[0];
    let model = m.qualifier;
    let root = m.root;
    let main = p.page(root).unwrap().blocks[0].id;
    let task = p.page(main).unwrap().blocks[0].id;
    let stream = p
        .page(main)
        .unwrap()
        .arrows
        .iter()
        .find(|e| e.name == "Заявка")
        .unwrap()
        .stream;
    let staff = p.add_catalog("Команда").unwrap();
    let group = p.add_item(staff, -1, "Отдел").unwrap();
    let owner = p.add_item(staff, group, "Алексей").unwrap();
    let other = p.add_item(staff, group, "Виктор").unwrap();
    let docs = p.add_catalog("Документы").unwrap();
    let linked = p.add_item(docs, -1, "Бланк").unwrap();
    let unrelated = p.add_catalog("Прочее").unwrap();
    let private = p.add_item(unrelated, -1, "Приватное письмо").unwrap();
    let file = p.add_column(docs, "Файл", "File", -1).unwrap();
    p.db.attach_file(linked, file, "Акт.txt", b"data".to_vec())
        .unwrap();
    let hidden = p.add_column(unrelated, "Другое", "File", -1).unwrap();
    p.db.attach_file(private, hidden, "Скрыто.txt", b"secret".to_vec())
        .unwrap();
    p.db.put_file("user/private.xml", b"secret".to_vec())
        .unwrap();
    let role = p
        .add_column(docs, "Подписант", "OtherElement", staff)
        .unwrap();
    p.db.set_cell(linked, role, "Алексей").unwrap();
    let m = p
        .add_column(staff, "Проверка", "ElementList", docs)
        .unwrap();
    p.db.link(m, owner, linked, Some("подписывает")).unwrap();
    p.page_mut(main).unwrap().blocks[0].owner = owner;
    p.page_mut(main).unwrap().blocks[1].owner = other;
    p.set_stream_items(stream, &[(linked, "1|одобрен".into())], true)
        .unwrap();
    let info = p.add_column(model, "Описание", "HTMLText", -1).unwrap();
    let table = p.add_column(staff, "Работы", "Table", -1).unwrap();
    let sum = p.add_column(staff, "Итого", "Double", -1).unwrap();
    let qty = p.add_column(staff, "Часы", "Long", -1).unwrap();
    let rate = p.add_column(staff, "Тариф", "Double", -1).unwrap();
    let q = p.db.table_group(table);
    p.db.attach_column(q, qty).unwrap();
    p.db.attach_column(q, sum).unwrap();
    let r = p.add_table_row(owner, table).unwrap();
    let cat = p.add_catalog("Справочник курсов").unwrap();
    let currency = p.add_item(cat, -1, "Евро").unwrap();
    let price = p.add_column(cat, "Курс", "Double", -1).unwrap();
    p.db.set_cell(owner, rate, "4").unwrap();
    p.db.set_cell(r, qty, "3").unwrap();
    p.db.set_cell(currency, price, "90").unwrap();
    p.set_formula(
        Target::Table {
            qualifier: staff,
            table,
            attribute: sum,
        },
        "[Работы.Часы]*[Тариф]*[Справочник курсов.Евро.Курс]",
        true,
    )
    .unwrap();
    p.materialize().unwrap();
    p.db.set_cell(task, info, "<p>Порядок рассмотрения</p>")
        .unwrap();
    (p, task)
}

#[test]
fn branch_is_self_contained_and_keeps_only_reachable_data() {
    let (p, task) = sample();
    let original = p.rsf().unwrap();
    let (copy, stats) = p.copy_branch(task, Options::default()).unwrap();
    assert_eq!(p.rsf().unwrap(), original);
    assert_eq!(
        (stats.blocks, stats.sheets, stats.files, stats.formulas),
        (1, 1, 1, 1)
    );
    let mut copy = Project::from_rsf(&copy.rsf().unwrap()).unwrap();
    let model = &copy.models[0];
    let d = &model.pages[&model.root];
    assert_eq!(model.name, "Принять заказ");
    assert_eq!(d.blocks.len(), 1);
    assert_eq!(d.blocks[0].rect.center(), d.area().center());
    assert_eq!(d.arrows.len(), 3);
    for arrow in &d.arrows {
        assert!(arrow.ends().iter().any(|e| matches!(e, End::Border(..))));
        assert!(
            arrow
                .ends()
                .iter()
                .any(|e| e.block() == Some(d.blocks[0].id))
        );
    }
    let id = d.blocks[0].id;
    let owner = d.blocks[0].owner;
    assert_eq!(copy.db.label(owner), "Алексей");
    assert_eq!(copy.db.label(copy.db.parent(owner)), "Отдел");
    assert_eq!(
        copy.db.cell(id, attr(&copy, "Описание")),
        "<p>Порядок рассмотрения</p>"
    );
    let linked = item(&copy, "Бланк");
    assert_eq!(copy.db.cell(linked, attr(&copy, "Подписант")), "Алексей");
    assert_eq!(copy.db.connected(attr(&copy, "Проверка"), owner), [linked]);
    let path = format!("elements/{linked}/{}/Core/file", attr(&copy, "Файл"));
    assert_eq!(copy.db.file(&path).unwrap(), b"data");
    assert!(d.arrows.iter().any(|a| a.name == "Бланк (одобрен)"));
    assert!(!copy.db.files().any(|(_, v)| v == b"secret"));
    for label in [
        "Виктор",
        "Приватное письмо",
        "Собрать заказ",
        "Выдать заказ",
    ] {
        assert!(
            copy.db
                .rows("elements")
                .iter()
                .all(|r| r.get("ELEMENT_NAME") != label),
            "{label}"
        );
    }
    assert!(
        copy.catalogs()
            .iter()
            .all(|r| r.get("QUALIFIER_NAME") != "Прочее")
    );
    let row = copy.db.table_rows(owner, attr(&copy, "Работы"))[0];
    let total = attr(&copy, "Итого");
    assert_eq!(copy.db.cell(row, total), "1080");
    copy.db
        .set_cell(item(&copy, "Евро"), attr(&copy, "Курс"), "100")
        .unwrap();
    assert_eq!(copy.db.cell(row, total), "1200");
    let (all, stats) = p
        .copy_branch(
            task,
            Options {
                all_catalogs: true,
                omit_files: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(stats.files, 0);
    assert!(item(&all, "Виктор") > 0 && item(&all, "Приватное письмо") > 0);
    assert!(all.db.files().all(|(s, _)| !s.ends_with("/Core/file")));
}

#[test]
fn imported_hierarchy_and_joint_ids_survive_undo() {
    let mut src = Project::demo();
    let source = src.models[0].root;
    let sub = src.page(source).unwrap().blocks[0].id;
    let a = src.page(sub).unwrap().arrows[0].id;
    let path = src
        .page(sub)
        .unwrap()
        .route(src.page(sub).unwrap().arrow(a).unwrap());
    let joint = src.split(sub, a, (path[0] + path[1]) * 0.5).unwrap();
    src.connect(sub, joint, End::Free(Point::new(63., 53.)), "Ответвление")
        .unwrap();
    let mut target = Project::new("Запрос", Notation::Idef0);
    let r = target.models[0].root;
    let id = target
        .add_block(r, Point::new(310., 180.), "Разобрать запрос", 1)
        .unwrap();
    target
        .connect(
            r,
            End::Border(Side::Left, 0.5),
            End::Block(id, Side::Left, 0.5),
            "Заказ",
        )
        .unwrap();
    let mut s = Session::new(target, true);
    let stats = s
        .edit("Вставка", |p| {
            p.import_model(&src, source, Some(id), Options::default())
        })
        .unwrap();
    assert_eq!(stats.sheets, 2);
    assert_eq!(stats.pairs, 1);
    assert_eq!(stats.stubs, 3);
    assert!(s.undo() && s.project().page(id).is_none());
    assert!(s.redo());
    let mut saved = Project::from_rsf(&s.project().rsf().unwrap()).unwrap();
    let index = Interfaces::new(&saved.models[0]);
    assert!(index.missing(r, id).is_empty());
    let context = saved.page(id).unwrap().blocks[0].id;
    assert!(index.missing(id, context).is_empty());
    let d = saved.page(context).unwrap();
    assert_eq!(
        d.arrows
            .iter()
            .flat_map(|a| a.ends())
            .filter(|e| matches!(e, End::Joint(..)))
            .count(),
        3
    );
    let before = saved.rsf().unwrap();
    assert!(
        saved
            .import_model(&src, source, Some(id), Options::default())
            .is_err()
    );
    assert_eq!(saved.rsf().unwrap(), before);
}

#[test]
fn reusing_a_catalog_respects_existing_cells_and_unrelated_branches() {
    let (src, task) = sample();
    let copy = src.copy_branch(task, Options::default()).unwrap().0;
    let root = copy.models[0].root;
    let mut dst = Project::new("В проекте", Notation::Dfd);
    let q = dst.add_catalog("Команда").unwrap();
    let dept = dst.add_item(q, -1, "Отдел").unwrap();
    let original = dst.add_item(q, dept, "Алексей").unwrap();
    let second = dst.add_item(q, -1, "Алексей").unwrap();
    let rate = dst.add_column(q, "Тариф", "Double", -1).unwrap();
    dst.db.set_cell(original, rate, "100").unwrap();
    let stats = dst
        .import_model(
            &copy,
            root,
            None,
            Options {
                reuse: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(stats.reused, 2);
    let id = stats.root;
    assert_eq!(dst.page(id).unwrap().blocks[0].owner, original);
    assert_eq!(dst.db.cell(original, rate), "100");
    assert!(dst.db.cell(second, rate).is_empty());
    let stats = dst
        .import_model(&copy, root, None, Options::default())
        .unwrap();
    assert_eq!(stats.reused, 0);
    assert_ne!(dst.page(stats.root).unwrap().blocks[0].owner, original);
    assert!(
        dst.catalogs()
            .iter()
            .any(|r| r.get("QUALIFIER_NAME") == "Команда (2)")
    );
    let dest = tempfile::tempdir().unwrap();
    let path = dest.path().join("Импорт.ramus");
    dst.write_directory(&path).unwrap();
    let next = Project::open(&path).unwrap();
    assert_eq!(next.models.len(), 3);
    assert_eq!(next.db.cell(original, rate).parse::<f64>().unwrap(), 100.);
}

#[test]
#[ignore = "Образец из соседнего Ramus"]
fn legacy_branch_keeps_links_and_reopens() {
    let p = Project::open(Path::new("../ramus/dest/doc/ru/Model example.rsf")).unwrap();
    let m = &p.models[0];
    let node = m.tree().into_iter().find(|n| n.code == "A1").unwrap();
    let (out, stats) = p.copy_branch(node.id, Options::default()).unwrap();
    assert!(stats.sheets > 2 && stats.blocks > 2);
    let p = Project::from_rsf(&out.rsf().unwrap()).unwrap();
    let m = &p.models[0];
    assert_eq!(m.name, node.name);
    let links = Interfaces::new(m);
    let mut pairs = 0;
    for d in m.pages.values() {
        for a in &d.arrows {
            for i in 0..2 {
                let state = links.state(Port::new(d.id, a.id, i));
                if matches!(state, Interface::Linked(_)) {
                    pairs += 1;
                }
            }
        }
    }
    assert!(pairs > 20);
    assert!(p.db.reports().is_empty());
    assert_eq!(m.pages[&m.root].blocks.len(), 1);
    assert!(p.web(Default::default()).is_ok());
}

#[test]
fn dfd_with_history_variants_and_cell_formula_keeps_typed_values() {
    let mut p = Project::new("Склад", Notation::Dfd);
    let r = p.models[0].root;
    let group = p.add_catalog("Товары").unwrap();
    let x = p.add_item(group, -1, "Монитор").unwrap();
    let y = p.add_item(group, -1, "Экран").unwrap();
    let price = p.add_column(group, "Цена", "Price", -1).unwrap();
    let status = p.add_column(group, "Вид", "Variant", -1).unwrap();
    let amount = p.add_column(group, "Наличие", "Long", -1).unwrap();
    let result = p.add_column(group, "Остаток", "Double", -1).unwrap();
    p.db.set_price(x, price, "2025-01-03", 413.30).unwrap();
    p.db.set_price(x, price, "2026-03-10", 522.12).unwrap();
    p.db.set_cell(y, status, "Продан").unwrap();
    p.db.set_cell(x, status, "На складе").unwrap();
    p.db.set_cell(x, amount, "12").unwrap();
    p.set_formula(
        Target::Cell {
            element: x,
            attribute: result,
        },
        "[Наличие]*2",
        true,
    )
    .unwrap();
    let external = p
        .add_block(r, Point::new(115., 120.), "Заказчик", 1001)
        .unwrap();
    let store = p
        .add_block(r, Point::new(415., 120.), "Хранилище", 1002)
        .unwrap();
    p.page_mut(r).unwrap().blocks[1].link = x;
    p.connect(
        r,
        End::Block(external, Side::Right, 0.5),
        End::Block(store, Side::Left, 0.5),
        "Поставка",
    )
    .unwrap();
    assert!(p.copy_branch(store, Default::default()).is_err());
    let (copy, stats) = p.copy_branch(r, Default::default()).unwrap();
    assert_eq!((stats.items, stats.formulas), (1, 1));
    let mut out = Project::from_rsf(&copy.rsf().unwrap()).unwrap();
    let n = out.models[0].root;
    assert_eq!(out.page(n).unwrap().notation, Notation::Dfd);
    let target = item(&out, "Монитор");
    assert_eq!(out.page(n).unwrap().blocks[1].link, target);
    let (price, status, amount, result) = (
        attr(&out, "Цена"),
        attr(&out, "Вид"),
        attr(&out, "Наличие"),
        attr(&out, "Остаток"),
    );
    assert_eq!(
        out.db
            .rows("prices")
            .iter()
            .filter(|r| r.element() == target && r.attr() == price)
            .count(),
        2
    );
    assert_eq!(out.db.cell(target, price), "522.12");
    assert_eq!(out.db.cell(target, status), "На складе");
    assert_eq!(
        out.db
            .rows("variant_properties")
            .iter()
            .filter(|r| r.id("ATTRIBUTE") == status)
            .count(),
        2
    );
    out.db.set_cell(target, amount, "8").unwrap();
    assert_eq!(out.db.cell(target, result), "16");
}

#[test]
fn incompatible_fields_report_conflicts_without_partial_writes() {
    let (p, task) = sample();
    let (source, stats) = p.copy_branch(task, Default::default()).unwrap();
    let mut target = Project::demo();
    let group = target.add_catalog("Команда").unwrap();
    target.add_column(group, "Тариф", "Text", -1).unwrap();
    let original = target.rsf().unwrap();
    let reuse = Options {
        reuse: true,
        ..Default::default()
    };
    let e = target
        .import_model(&source, stats.root, None, reuse)
        .unwrap_err();
    assert!(format!("{e:#}").contains("Тариф"));
    assert_eq!(target.rsf().unwrap(), original);
    let mut target = Project::demo();
    let group = target.add_catalog("Команда").unwrap();
    let parent = target.add_item(group, -1, "Отдел").unwrap();
    target.add_item(group, parent, "Алексей").unwrap();
    target.add_item(group, parent, "Алексей").unwrap();
    let before = target.rsf().unwrap();
    assert!(
        target
            .import_model(&source, stats.root, None, reuse)
            .is_err()
    );
    assert_eq!(target.rsf().unwrap(), before);
}

#[path = "transfer/catalog_exchange.rs"]
mod catalog_exchange;
