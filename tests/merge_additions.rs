use std::collections::{BTreeMap, BTreeSet};
use tamus::{
    End, Id, Notation, Point, Project, Side,
    merge::{Choices, Outcome, Pick, prepare},
};

fn saved(p: &Project) -> Project {
    Project::from_rsf(&p.rsf().unwrap()).unwrap()
}

fn merge(base: &Project, local: &Project, remote: &Project) -> (Project, BTreeMap<Id, Id>) {
    let v = prepare(base, local, remote, &Choices::default()).unwrap();
    let p = match v.outcome {
        Outcome::Ready(p) => p,
        Outcome::Review(items) => panic!("Лишний конфликт {items:?}"),
    };
    if !v.reassigned.is_empty() {
        let n = v.normalized.unwrap();
        let local = saved(local);
        let remote = saved(remote);
        for (&old, &new) in &v.reassigned {
            assert_eq!(n.db.label(new), local.db.label(old));
            assert_eq!(p.db.label(old), remote.db.label(old));
            assert_eq!(p.db.label(new), n.db.label(new));
        }
    }
    (saved(&p), v.reassigned)
}

fn add(p: &mut Project, page: Id, name: &str, y: f64) -> [Id; 3] {
    let block = p.add_block(page, Point::new(290., y), name, 3).unwrap();
    let arrow = p
        .connect(
            page,
            End::Border(Side::Left, y / 444.),
            End::Block(block, Side::Left, 0.5),
            &format!("Вход {name}"),
        )
        .unwrap();
    let stream = p.page(page).unwrap().arrow(arrow).unwrap().stream;
    [block, arrow, stream]
}

fn verify(p: &Project, page: Id, ids: [Id; 3], name: &str) {
    let d = p.page(page).unwrap();
    assert_eq!(d.block(ids[0]).unwrap().name, name);
    let e = d.arrow(ids[1]).unwrap();
    assert_eq!(e.stream, ids[2]);
    assert_eq!(e.b.block(), Some(ids[0]));
    assert_eq!(e.name, format!("Вход {name}"));
}

#[test]
fn separate_two_blocks_and_their_streams_in_a_populated_model() {
    let base = saved(&Project::demo());
    let page = base.models[0].root;
    let before = base.page(page).unwrap().blocks[0].id;
    let (mut me, mut other) = (base.clone(), base.clone());
    let a = add(&mut me, page, "Учёт", 60.);
    let b = add(&mut other, page, "Аудит", 380.);
    assert_eq!(a, b);
    let a_data = me.rsf().unwrap();
    let b_data = other.rsf().unwrap();
    for (mine, theirs, x, y) in [
        (&me, &other, "Учёт", "Аудит"),
        (&other, &me, "Аудит", "Учёт"),
    ] {
        let (p, ids) = merge(&base, mine, theirs);
        assert_eq!(ids.len(), 3);
        let fresh = a.map(|old| ids[&old]);
        verify(&p, page, fresh, x);
        verify(&p, page, b, y);
        let sheet = p.page(page).unwrap();
        assert_eq!(
            sheet.blocks.iter().map(|b| b.id).collect::<Vec<_>>(),
            [before, b[0], fresh[0]]
        );
        let mut joint_ids = BTreeSet::new();
        let mut coord_ids = BTreeMap::new();
        for id in [b[1], fresh[1]] {
            let arrow = sheet.arrow(id).unwrap();
            assert!(
                arrow
                    .cross
                    .into_iter()
                    .all(|n| n >= 0 && joint_ids.insert(n))
            );
            for row in
                p.db.rows("sector_points")
                    .iter()
                    .filter(|r| r.element() == id)
            {
                for axis in ["X_ORDINATE_ID", "Y_ORDINATE_ID"] {
                    assert_eq!(*coord_ids.entry(row.id(axis)).or_insert(id), id);
                }
            }
        }
        let mut again = p.clone();
        let ids = add(&mut again, page, "Отгрузка", 120.);
        let again = saved(&again);
        verify(&again, page, ids, "Отгрузка");
        assert!(
            again
                .page(page)
                .unwrap()
                .arrow(ids[1])
                .unwrap()
                .cross
                .into_iter()
                .all(|n| joint_ids.insert(n))
        );
    }
    assert_eq!(me.rsf().unwrap(), a_data);
    assert_eq!(other.rsf().unwrap(), b_data);
}

#[test]
fn child_diagrams_follow_their_new_parent() {
    let base = saved(&Project::new("Коллективная работа", Notation::Idef0));
    let root = base.models[0].root;
    let (mut a, mut b) = (base.clone(), base.clone());
    for (p, name, y) in [(&mut a, "Один", 110.), (&mut b, "Два", 330.)] {
        let [id, _, _] = add(p, root, name, y);
        p.decompose(root, id, Notation::Idef0).unwrap();
        p.add_block(id, Point::new(320., 214.), &format!("{name} внутри"), 3)
            .unwrap();
    }
    let (p, _) = merge(&base, &a, &b);
    let d = p.page(root).unwrap();
    assert_eq!(d.blocks.len(), 2);
    for block in &d.blocks {
        let sheet = p.page(block.id).unwrap();
        assert_eq!(sheet.blocks[0].name, format!("{} внутри", block.name));
        let incoming = d
            .arrows
            .iter()
            .find(|e| e.b.block() == Some(block.id))
            .unwrap();
        assert_eq!(sheet.arrows[0].stream, incoming.stream);
        assert_eq!(sheet.arrows[0].cross[0], incoming.cross[1]);
    }
}

#[test]
fn classifiers_keep_attachments_owners_matrix_links_and_plain_numbers() {
    let mut p = Project::new("Счета", Notation::Idef0);
    let root = p.models[0].root;
    let docs = p.add_catalog("Реестр").unwrap();
    let staff = p.add_catalog("Сотрудники").unwrap();
    let folder = p.add_item(docs, -1, "Акты").unwrap();
    let owner = p
        .add_column(docs, "Руководитель", "OtherElement", staff)
        .unwrap();
    let amount = p.add_column(docs, "Номер", "Long", -1).unwrap();
    let files = p.add_column(docs, "Текст", "File", -1).unwrap();
    let matrix = p
        .add_column(docs, "Проверил", "ElementList", staff)
        .unwrap();
    let base = saved(&p);
    let (mut a, mut b) = (base.clone(), base.clone());
    let mut old = 0;
    for (p, name, y) in [(&mut a, "Пётр", 40.), (&mut b, "Ольга", 350.)] {
        let e = p.add_item(docs, folder, &format!("Акт {name}")).unwrap();
        let person = p.add_item(staff, -1, name).unwrap();
        old = person;
        p.db.set_cell(e, owner, name).unwrap();
        p.db.set_cell(e, amount, &person.to_string()).unwrap();
        p.db.link(matrix, e, person, Some("Да")).unwrap();
        p.db.attach_file(e, files, &format!("{name}.txt"), name.as_bytes().to_vec())
            .unwrap();
        let id = p.add_block(root, Point::new(280., y), name, 3).unwrap();
        p.page_mut(root)
            .unwrap()
            .blocks
            .iter_mut()
            .find(|b| b.id == id)
            .unwrap()
            .owner = person;
    }
    let (p, ids) = merge(&base, &a, &b);
    let people = p.db.children(staff, -1);
    let acts = p.db.children(docs, folder);
    assert_eq!(people, [old, ids[&old]]);
    assert_eq!(acts.len(), 2);
    for (i, name) in ["Ольга", "Пётр"].into_iter().enumerate() {
        let (e, person) = (acts[i], people[i]);
        assert_eq!(p.db.label(person), name);
        assert_eq!(p.db.cell(e, owner), name);
        assert_eq!(p.db.cell(e, amount), old.to_string());
        assert_eq!(p.db.connected(matrix, e), [person]);
        assert_eq!(p.db.cell(e, files), format!("{name}.txt"));
        assert_eq!(
            p.db.file(&format!("elements/{e}/{files}/Core/file"))
                .unwrap(),
            name.as_bytes()
        );
        assert_eq!(p.page(root).unwrap().blocks[i].owner, person);
    }
}

#[test]
fn conflict_choices_do_not_mix_new_elements_and_identical_versions_stay_single() {
    let base = saved(&Project::demo());
    let r = base.models[0].root;
    let (mut a, mut b) = (base.clone(), base.clone());
    for (p, name, y) in [(&mut a, "Один", 60.), (&mut b, "Два", 370.)] {
        p.page_mut(r).unwrap().blocks[0].name = name.into();
        add(p, r, name, y);
    }
    let single = merge(&base, &a, &saved(&a));
    assert!(single.1.is_empty());
    assert_eq!(single.0.page(r).unwrap().blocks.len(), 2);
    let v = prepare(&base, &a, &b, &Choices::default()).unwrap();
    let Outcome::Review(c) = v.outcome else {
        panic!("Пропущен конфликт")
    };
    assert_eq!(c.len(), 1, "{c:?}");
    let w = prepare(
        &base,
        &a,
        &b,
        &Choices::from([(c[0].key.clone(), Pick::Local)]),
    )
    .unwrap();
    assert_eq!(v.reassigned, w.reassigned);
    let Outcome::Ready(p) = w.outcome else {
        panic!()
    };
    assert_eq!(
        p.page(r)
            .unwrap()
            .blocks
            .iter()
            .map(|x| x.name.as_str())
            .collect::<Vec<_>>(),
        ["Один", "Два", "Один"]
    );
}

#[test]
fn opaque_local_plugin_data_stops_renumbering() {
    let base = saved(&Project::demo());
    let r = base.models[0].root;
    let (mut a, mut b) = (base.clone(), base.clone());
    let ids = add(&mut a, r, "Один", 120.);
    add(&mut b, r, "Два", 320.);
    let path = format!("elements/{}/custom.bin", ids[0]);
    a.db.put_file(&path, vec![1, 3]).unwrap();
    let e = prepare(&base, &a, &b, &Choices::new())
        .err()
        .unwrap()
        .to_string();
    assert!(e.contains(&path), "{e}");
}

#[test]
fn branches_on_distinct_existing_routes_keep_separate_junctions() {
    let base = saved(&Project::demo());
    let root = base.models[0].root;
    let (mut a, mut b) = (base.clone(), base.clone());
    for (p, name, i, point, offset) in [
        (
            &mut a,
            "Форма",
            0,
            Point::new(115., 222.),
            Point::new(0., 68.),
        ),
        (
            &mut b,
            "Проверка",
            1,
            Point::new(400., 112.),
            Point::new(100., 0.),
        ),
    ] {
        let arrow = p.page(root).unwrap().arrows[i].id;
        let joint = p.split(root, arrow, point).unwrap();
        p.connect(root, joint, End::Free(point + offset), name)
            .unwrap();
    }
    let (p, _) = merge(&base, &a, &b);
    let arrows = &p.page(root).unwrap().arrows;
    assert_eq!(arrows.len(), 8);
    let mut groups = BTreeMap::<Id, Vec<_>>::new();
    for arrow in arrows {
        for end in arrow.ends() {
            if let End::Joint(id, pos) = end {
                groups.entry(id).or_default().push(pos);
            }
        }
    }
    assert_eq!(groups.len(), 2, "{groups:?}");
    assert!(
        groups
            .values()
            .all(|points| points.len() == 3 && points.iter().all(|x| *x == points[0])),
        "{groups:?}"
    );
    assert_eq!(p.models[0].pages.len(), base.models[0].pages.len());
}

#[test]
fn changes_to_sibling_order_are_never_silently_discarded() {
    let mut p = Project::empty();
    let q = p.add_catalog("Каталог").unwrap();
    let a = p.add_item(q, -1, "А").unwrap();
    let b = p.add_item(q, -1, "Б").unwrap();
    let base = saved(&p);
    let (mut local, mut remote) = (base.clone(), base.clone());
    local.add_item(q, -1, "В").unwrap();
    remote.add_item(q, -1, "Г").unwrap();
    local.db.move_item(b, -1, 0).unwrap();
    assert_eq!(local.db.children(q, -1)[..2], [b, a]);
    let (merged, _) = merge(&base, &local, &remote);
    let list = merged.db.children(q, -1);
    let names = list
        .iter()
        .map(|id| merged.db.label(*id))
        .collect::<Vec<_>>();
    // Both authors appended, but only one changed the old order.
    assert_eq!(names, ["Б", "А", "Г", "В"]);
}

#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn legacy_additions_retain_existing_pages_and_new_streams() {
    for name in [
        "ru/Пример модели.rsf",
        "ru/Model example.rsf",
        "en/Enterprise activity.rsf",
    ] {
        let base = Project::open(&std::path::Path::new("../ramus/dest/doc").join(name)).unwrap();
        let root = base.models[0].root;
        let (mut a, mut b) = (base.clone(), base.clone());
        let local = add(&mut a, root, "Согласование", 60.);
        let remote = add(&mut b, root, "Проверка", 370.);
        // The extra allocation shifts the automatic tree node. In one
        // direction a new block uses the other copy's tree node number.
        let extra = b
            .add_block(root, Point::new(575., 130.), "Резерв", 3)
            .unwrap();
        let control = |p: &Project| {
            let d = p.page(root).unwrap();
            d.route(d.arrow(761).unwrap())
        };
        assert_eq!(control(&base), control(&b));
        assert_ne!(control(&base), control(&a));
        let (p, ids) = merge(&base, &a, &b);
        assert_eq!(control(&p), control(&a), "{name}");
        assert_eq!(p.page(root).unwrap().block(extra).unwrap().name, "Резерв");
        if name.starts_with("en/") {
            let (q, shifted) = merge(&base, &b, &a);
            assert_eq!(control(&q), control(&a), "{name}");
            assert_eq!(
                q.page(root).unwrap().block(shifted[&extra]).unwrap().name,
                "Резерв"
            );
        }
        verify(&p, root, local.map(|v| ids[&v]), "Согласование");
        verify(&p, root, remote, "Проверка");
        assert_eq!(
            p.models[0].pages.len(),
            base.models[0].pages.len(),
            "{name}"
        );
    }
}

#[test]
fn old_stream_reserves_its_number_even_without_an_element_row() {
    let mut p = Project::demo();
    let id = p.db.next_element() + 500;
    let path = format!("elements/{id}/17/report.1.xml");
    p.db.put_file(&path, b"archived".to_vec()).unwrap();
    let mut p = saved(&p);
    let next = p
        .add_block(p.models[0].root, Point::new(280., 120.), "Поставка", 3)
        .unwrap();
    assert!(next > id);
    let p = saved(&p);
    assert_eq!(p.db.file(&path).unwrap(), b"archived");
    assert!(p.db.element(id).is_none());
}

#[test]
fn simultaneous_decompositions_cannot_duplicate_inherited_ports() {
    let mut p = Project::new("Проверка", Notation::Idef0);
    let root = p.models[0].root;
    let [id, _, _] = add(&mut p, root, "Процесс", 214.);
    let base = saved(&p);
    let (mut me, mut other) = (base.clone(), base.clone());
    for (p, name) in [(&mut me, "Один"), (&mut other, "Другой")] {
        p.decompose(root, id, Notation::Idef0).unwrap();
        p.add_block(id, Point::new(290., 234.), name, 3).unwrap();
    }
    let err = prepare(&base, &me, &other, &Choices::default())
        .err()
        .unwrap()
        .to_string();
    assert!(err.contains("подключения"), "{err}");
}

fn registry<const N: usize>() -> (Project, Id, [Id; N], Id) {
    let mut p = Project::empty();
    let q = p.add_catalog("Этапы").unwrap();
    let note = p.add_column(q, "Примечание", "Text", -1).unwrap();
    let ids = std::array::from_fn(|i| p.add_item(q, -1, &format!("Шаг {}", i + 1)).unwrap());
    (saved(&p), q, ids, note)
}

#[test]
fn adjacent_swaps_choose_a_sequence_without_losing_independent_cell_edits() {
    let (base, q, [a, b, c], note) = registry();
    let (mut me, mut other) = (base.clone(), base.clone());
    me.db.move_item(b, -1, 0).unwrap();
    other.db.move_item(c, -1, 1).unwrap();
    me.db.set_cell(a, note, "Срок").unwrap();
    other.db.set_cell(c, note, "Цена").unwrap();
    let Outcome::Review(items) = prepare(&base, &me, &other, &Choices::new())
        .unwrap()
        .outcome
    else {
        panic!()
    };
    assert_eq!(items.len(), 1);
    let issue = &items[0];
    assert!(issue.key.starts_with("order/"));
    assert!(issue.title.contains("Этапы"));
    assert!(issue.local.starts_with("Шаг 2"));
    assert!(issue.remote.starts_with("Шаг 1"));
    assert!(issue.original.contains("Шаг 3"));
    let review = issue.order.as_ref().unwrap();
    assert_eq!(review.first, 1);
    assert_eq!(review.rows, [[a, b, a], [b, a, c], [c, c, b]]);
    for (pick, order) in [(Pick::Local, [b, a, c]), (Pick::Remote, [a, c, b])] {
        let choices = Choices::from([(issue.key.clone(), pick)]);
        let Outcome::Ready(p) = prepare(&base, &me, &other, &choices).unwrap().outcome else {
            panic!()
        };
        let p = saved(&p);
        assert_eq!(p.db.children(q, -1), order);
        assert_eq!(p.db.cell(a, note), "Срок");
        assert_eq!(p.db.cell(c, note), "Цена");
    }
}

#[test]
fn independent_swaps_and_parallel_insertions_are_composed_at_their_anchors() {
    let (base, q, [a, b, c, d, e, f], _) = registry();
    let (mut me, mut other) = (base.clone(), base.clone());
    me.db.move_item(b, -1, 0).unwrap();
    other.db.move_item(f, -1, 4).unwrap();
    let mine = me.add_item(q, -1, "У меня").unwrap();
    let server = other.add_item(q, -1, "На сервере").unwrap();
    me.db.move_item(mine, -1, 3).unwrap();
    other.db.move_item(server, -1, 3).unwrap();
    let (p, reassigned) = merge(&base, &me, &other);
    let ordered = [b, a, c, server, reassigned[&mine], d, f, e];
    assert_eq!(p.db.children(q, -1), ordered);
    let h = p.db.attr("HierarchicalAttribute");
    for (id, previous) in ordered.into_iter().zip(std::iter::once(-1).chain(ordered)) {
        assert_eq!(
            p.db.value("hierarchicals", id, h)
                .unwrap()
                .id("PREVIOUS_ELEMENT_ID"),
            previous
        );
    }
}

#[test]
fn two_neighbor_disputes_in_a_nested_catalog_can_be_decided_separately() {
    let (mut p, q, [group], _) = registry();
    let [a, b, c, d, e, f]: [Id; 6] =
        std::array::from_fn(|i| p.add_item(q, group, &format!("Документ {i}")).unwrap());
    let base = saved(&p);
    let (mut me, mut other) = (base.clone(), base.clone());
    me.db.move_item(b, group, 0).unwrap();
    me.db.move_item(e, group, 3).unwrap();
    other.db.move_item(c, group, 1).unwrap();
    other.db.move_item(f, group, 4).unwrap();
    let Outcome::Review(items) = prepare(&base, &me, &other, &Choices::new())
        .unwrap()
        .outcome
    else {
        panic!()
    };
    assert_eq!(items.len(), 2);
    let mut choices = Choices::new();
    for issue in &items {
        assert!(issue.title.contains("Шаг 1"));
        choices.insert(
            issue.key.clone(),
            if issue.title.contains("1–3") {
                Pick::Local
            } else {
                Pick::Remote
            },
        );
    }
    let Outcome::Ready(project) = prepare(&base, &me, &other, &choices).unwrap().outcome else {
        panic!()
    };
    let p = saved(&project);
    assert_eq!(p.db.children(q, -1), [group]);
    assert_eq!(p.db.children(q, group), [b, a, c, d, f, e]);
    assert_eq!(p.db.children(q, group).len(), 6);
}

#[test]
fn moving_an_existing_member_and_changing_the_same_list_requires_parent_review() {
    let (base, _, [a, b, c], _) = registry();
    let (mut me, mut other) = (base.clone(), base.clone());
    me.db.move_item(a, b, 0).unwrap();
    other.db.move_item(c, -1, 1).unwrap();
    let err = prepare(&base, &me, &other, &Choices::new())
        .err()
        .unwrap()
        .to_string();
    assert!(err.contains("переносы"), "{err}");
}
