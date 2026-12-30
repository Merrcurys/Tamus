use tamus::{
    Project,
    merge::{Choices, Outcome, Pick, reconcile},
    templates::Example,
};
fn snapshot(p: &Project) -> Project {
    Project::from_rsf(&p.rsf().unwrap()).unwrap()
}
fn ready(b: &Project, l: &Project, s: &Project, choices: &Choices) -> Project {
    match reconcile(b, l, s, choices).unwrap() {
        Outcome::Ready(p) => *p,
        Outcome::Review(v) => panic!("Лишние конфликты {v:?}"),
    }
}

#[test]
fn separate_names_same_sheet_reopen_both_ways() {
    let base = snapshot(&Example::Order.build().unwrap());
    let inner = base.page(base.models[0].root).unwrap().blocks[0].id;
    let (mut me, mut other) = (base.clone(), base.clone());
    me.page_mut(inner).unwrap().blocks[0].name = "Согласовать".into();
    other.page_mut(inner).unwrap().blocks[1].name = "Собрать".into();
    for (a, b) in [(&me, &other), (&other, &me)] {
        let combined = ready(&base, a, &snapshot(b), &Choices::new());
        let again = snapshot(&combined);
        let sheet = again.page(inner).unwrap();
        assert_eq!(sheet.blocks[0].name, "Согласовать");
        assert_eq!(sheet.blocks[1].name, "Собрать");
        assert_eq!(base.compare(&again).unwrap().changes.len(), 2);
    }
}

#[test]
fn resolve_one_name_once_and_apply_the_editors_other_fields() {
    let base = snapshot(&Example::Order.build().unwrap());
    check_name_conflict(&base)
}

#[test]
fn desktop_rsf_team_review_merges_edits_without_colliding_on_generated_labels() {
    let bytes = Example::Order.build().unwrap().desktop_rsf().unwrap();
    let base = Project::from_rsf(&bytes).unwrap();
    check_name_conflict(&base)
}

#[test]
fn desktop_rsf_preserves_independent_edits_and_rejects_real_id_conflicts() {
    use tamus::{Notation, Point, Rect, merge::prepare, model::Note};
    let mut order = Example::Order.build().unwrap();
    let main = order.models[0].root;
    let other = order.add_model("Претензии", Notation::Idef0).unwrap();
    let base = Project::from_rsf(&order.desktop_rsf().unwrap()).unwrap();
    let mut me = base.clone();
    me.page_mut(main).unwrap().notes.push(Note {
        text: "Срок 2 дня".into(),
        rect: Rect::new(40., 70., 180., 30.),
        color: 0x2a5c81,
        font: Default::default(),
    });
    let me = snapshot(&me);
    for two_migrations in [false, true] {
        let mut colleague = base.clone();
        let name = &base.page(main).unwrap().blocks[0].name;
        if two_migrations {
            colleague.model_mut(other).unwrap().author = "Анна".into();
        } else {
            colleague.page_mut(main).unwrap().blocks[0].name = "Проверить".into();
        }
        let theirs = snapshot(&colleague);
        for (a, b) in [(&me, &theirs), (&theirs, &me)] {
            let plan = prepare(&base, a, b, &Choices::new()).unwrap();
            assert!(plan.reassigned.is_empty());
            let Outcome::Ready(out) = plan.outcome else {
                panic!("Лишний конфликт")
            };
            let saved = Project::from_rsf(&out.desktop_rsf().unwrap()).unwrap();
            assert_eq!(
                saved.page(main).unwrap().notes.last().unwrap().text,
                "Срок 2 дня"
            );
            assert_eq!(
                saved.page(main).unwrap().blocks[0].name,
                if two_migrations {
                    name.as_str()
                } else {
                    "Проверить"
                }
            );
            if two_migrations {
                assert_eq!(saved.model(other).unwrap().author, "Анна");
            }
        }
    }
    let (mut a, mut b) = (base.clone(), base.clone());
    assert_eq!(
        a.add_block(other, Point::new(150., 50.), "А", 3).unwrap(),
        b.add_block(other, Point::new(450., 50.), "Б", 3).unwrap()
    );
    let error = reconcile(&base, &a, &b, &Choices::new()).err().unwrap();
    assert!(error.to_string().contains("создали объект"), "{error}");
}

fn check_name_conflict(base: &Project) {
    let root = base.models[0].root;
    let (mut me, mut other) = (base.clone(), base.clone());
    me.page_mut(root).unwrap().blocks[0].name = "Своя".into();
    me.page_mut(root).unwrap().blocks[0].fill = 0x44aa99;
    other.page_mut(root).unwrap().blocks[0].name = "Коллега".into();
    other.models[0].author = "Анна".into();
    let Outcome::Review(c) = reconcile(base, &me, &other, &Choices::new()).unwrap() else {
        panic!("Не найден конфликт");
    };
    assert_eq!(c.len(), 1, "{c:?}");
    assert_eq!(c[0].local, "Своя");
    assert_eq!(c[0].remote, "Коллега");
    for (pick, value) in [(Pick::Local, "Своя"), (Pick::Remote, "Коллега")] {
        let combined = ready(
            base,
            &me,
            &other,
            &Choices::from([(c[0].key.clone(), pick)]),
        );
        let b = &combined.page(root).unwrap().blocks[0];
        assert_eq!(b.name, value);
        assert_eq!(combined.db.label(b.id), value);
        assert_eq!(b.fill, 0x44aa99);
        assert_eq!(combined.models[0].author, "Анна");
    }
}
#[test]
fn same_new_id_must_not_create_a_chimera() {
    let base = snapshot(&Project::demo());
    let (mut local, mut remote) = (base.clone(), base.clone());
    let root = base.models[0].root;
    let a = local
        .add_block(root, tamus::Point::new(100., 50.), "Наш", 3)
        .unwrap();
    let b = remote
        .add_block(root, tamus::Point::new(440., 190.), "Другой", 3)
        .unwrap();
    assert_eq!(a, b);
    let error = reconcile(&base, &local, &remote, &Choices::new())
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("создали объект"), "{error}");
}

#[test]
fn files_and_unrelated_renames_keep_bytes_and_require_explicit_picks() {
    let mut p = Project::demo();
    p.db.put_file("memo.bin", vec![0; 64]).unwrap();
    let base = snapshot(&p);
    let (mut a, mut b) = (base.clone(), base.clone());
    a.db.put_file("memo.bin", vec![2; 64]).unwrap();
    b.db.put_file("memo.bin", vec![3; 64]).unwrap();
    b.db.put_file("other.bin", vec![1, 2, 3]).unwrap();
    let Outcome::Review(c) = reconcile(&base, &a, &b, &Choices::new()).unwrap() else {
        panic!();
    };
    assert_eq!(c.len(), 1);
    let merged = ready(
        &base,
        &a,
        &b,
        &Choices::from([(c[0].key.clone(), Pick::Local)]),
    );
    assert_eq!(merged.db.file("memo.bin").unwrap(), &[2; 64]);
    assert_eq!(merged.db.file("other.bin").unwrap(), &[1, 2, 3]);
    assert_eq!(base.db.file("memo.bin").unwrap(), &[0; 64]);
}

#[test]
fn formulas_use_the_combined_inputs() {
    use tamus::formula::Target;
    let mut p = Project::empty();
    let q = p.add_catalog("Продажи").unwrap();
    let e = p.add_item(q, -1, "Лист").unwrap();
    let a = p.add_column(q, "Цена", "Double", -1).unwrap();
    let b = p.add_column(q, "Штуки", "Double", -1).unwrap();
    let s = p.add_column(q, "Всего", "Double", -1).unwrap();
    p.db.set_cell(e, a, "2").unwrap();
    p.db.set_cell(e, b, "3").unwrap();
    p.set_formula(
        Target::Column {
            qualifier: q,
            attribute: s,
        },
        "[Цена]*[Штуки]",
        true,
    )
    .unwrap();
    let base = snapshot(&p);
    let (mut l, mut r) = (base.clone(), base.clone());
    l.db.set_cell(e, a, "10").unwrap();
    r.db.set_cell(e, b, "4").unwrap();
    let merged = ready(&base, &l, &r, &Choices::new());
    let get = |p: &Project| p.db.cell(e, s).parse::<f64>().unwrap();
    assert_eq!(get(&l), 30.);
    assert_eq!(get(&r), 8.);
    assert_eq!(get(&merged), 40.);
}

#[test]
fn legacy_merge_independent_renames_preserves_routes() {
    for file in [
        "ru/Пример модели.rsf",
        "ru/Model example.rsf",
        "en/Enterprise activity.rsf",
    ] {
        let base = Project::open(&std::path::Path::new("tests/data/models").join(file)).unwrap();
        let inner = base.page(base.models[0].root).unwrap().blocks[0].id;
        let (mut a, mut b) = (base.clone(), base.clone());
        a.page_mut(inner).unwrap().blocks[0].name = "Регистрация".into();
        b.page_mut(inner).unwrap().blocks[1].name = "Учёт".into();
        let result = ready(&base, &a, &b, &Choices::new());
        let diff = base.compare(&result).unwrap();
        assert_eq!(diff.changes.len(), 2, "{file} {diff:?}");
        assert!(
            diff.changes
                .iter()
                .all(|d| d.fields.len() == 1 && d.fields[0].name == "Название")
        );
    }
}

#[test]
fn an_attachment_is_one_value_including_its_filename_and_bytes() {
    let mut p = Project::empty();
    let q = p.add_catalog("Документы").unwrap();
    let e = p.add_item(q, -1, "Акт").unwrap();
    let a = p.add_column(q, "Скан", "File", -1).unwrap();
    p.db.attach_file(e, a, "Основа.txt", b"old".to_vec())
        .unwrap();
    let path = format!("elements/{e}/{a}/Core/file");
    let base = snapshot(&p);
    for delete in [false, true] {
        let (mut me, mut other) = (base.clone(), base.clone());
        if delete {
            me.db.set_cell(e, a, "").unwrap();
        } else {
            me.db
                .attach_file(e, a, "Обновлённый.txt", b"old".to_vec())
                .unwrap();
        }
        // A legacy client updated the payload, leaving the filename alone.
        other.db.put_file(&path, b"new".to_vec()).unwrap();
        let Outcome::Review(c) = reconcile(&base, &me, &other, &Choices::new()).unwrap() else {
            panic!()
        };
        assert_eq!(c.len(), 1, "{c:?}");
        for (pick, selected) in [(Pick::Local, &me), (Pick::Remote, &other)] {
            let merged = ready(
                &base,
                &me,
                &other,
                &Choices::from([(c[0].key.clone(), pick)]),
            );
            assert_eq!(merged.db.file(&path), selected.db.file(&path));
            assert_eq!(merged.db.cell(e, a), selected.db.cell(e, a));
        }
    }
}

#[test]
fn two_moves_must_not_create_an_ancestry_cycle() {
    let mut p = Project::empty();
    let q = p.add_catalog("Каталог").unwrap();
    let top_a = p.add_item(q, -1, "Раздел А").unwrap();
    let top_b = p.add_item(q, -1, "Раздел Б").unwrap();
    let a = p.add_item(q, top_a, "А").unwrap();
    let b = p.add_item(q, top_b, "Б").unwrap();
    let base = snapshot(&p);
    let (mut me, mut other) = (base.clone(), base.clone());
    me.db.move_item(a, b, 0).unwrap();
    other.db.move_item(b, a, 0).unwrap();
    let error = reconcile(&base, &me, &other, &Choices::new())
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("цикл"), "{error}");
}
