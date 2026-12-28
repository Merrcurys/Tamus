use tamus::{
    Id, Project,
    merge::{Choices, Outcome, Pick, reconcile},
};

fn save(p: &Project) -> Project {
    Project::from_rsf(&p.rsf().unwrap()).unwrap()
}
fn sample(n: usize) -> (Project, Id, [Id; 8]) {
    let mut p = Project::demo();
    let stream = p.page(p.models[0].root).unwrap().arrows[0].stream;
    let q = p.add_catalog("Реестр документов").unwrap();
    let ids = [
        "Решение",
        "Счёт",
        "Накладная",
        "Чек",
        "Паспорт",
        "Выписка",
        "Справка",
        "Договор",
    ]
    .map(|v| p.add_item(q, -1, v).unwrap());
    (set(&p, stream, &ids[..n], &[]), stream, ids)
}
fn set(p: &Project, s: Id, ids: &[Id], tags: &[(Id, &str)]) -> Project {
    let mut p = p.clone();
    let items = ids
        .iter()
        .map(|&id| {
            let status = tags.iter().find(|r| r.0 == id).map_or("", |r| r.1);
            (id, status.into())
        })
        .collect::<Vec<_>>();
    p.set_stream_items(s, &items, true).unwrap();
    save(&p)
}
fn ready(p: &Project, l: &Project, r: &Project, choices: &Choices) -> Project {
    match reconcile(p, l, r, choices).unwrap() {
        Outcome::Ready(p) => save(&p),
        Outcome::Review(v) => panic!("Лишние конфликты {v:?}"),
    }
}
fn order(p: &Project, s: Id) -> Vec<Id> {
    p.db.stream_items(s).into_iter().map(|a| a.0).collect()
}

#[test]
fn keep_a_reorder_and_an_edit_on_the_other_side_with_the_same_caption_after_reopen() {
    let (base, s, [a, b, c, d, ..]) = sample(4);
    let local = set(&base, s, &[b, a, c, d], &[]);
    let remote = set(&base, s, &[a, b, c, d], &[(b, "123|Принят")]);
    for (x, y) in [(&local, &remote), (&remote, &local)] {
        let p = ready(&base, x, y, &Choices::new());
        assert_eq!(order(&p, s), [b, a, c, d]);
        assert_eq!(p.db.stream_items(s)[0].1, "123|Принят");
        assert_eq!(
            p.db.stream_titles()[&s],
            "Счёт (Принят);\nРешение;\nНакладная;\nЧек"
        );
        assert_eq!(
            p.page(p.models[0].root).unwrap().arrows[0].name,
            p.db.stream_titles()[&s]
        );
    }
    assert_eq!(order(&base, s), [a, b, c, d]);
}

#[test]
fn independent_permutations_and_private_insertions_combine_around_their_anchors() {
    let (base, s, [a, b, c, d, e, f, g, h]) = sample(4);
    let l = set(&base, s, &[e, b, a, f, c, d], &[]);
    let r = set(&base, s, &[a, b, d, g, c, h], &[]);
    for (x, y) in [(&l, &r), (&r, &l)] {
        let out = ready(&base, x, y, &Choices::new());
        assert_eq!(order(&out, s), [e, b, a, f, d, g, c, h]);
    }
}

#[test]
fn two_moves_of_the_same_section_need_a_choice_but_keep_the_other_sections() {
    let (base, s, [a, b, c, d, e, f, g, h]) = sample(8);
    let l = set(&base, s, &[b, a, c, e, d, f, g, h], &[(b, "13|Оплачен")]);
    let r = set(&base, s, &[a, c, b, d, e, f, h, g], &[(a, "17|Выдано")]);
    let Outcome::Review(v) = reconcile(&base, &l, &r, &Choices::new()).unwrap() else {
        panic!()
    };
    assert_eq!(v.len(), 1);
    let conflict = &v[0];
    assert!(conflict.title.contains(&format!("потока #{s}")));
    assert_eq!(
        conflict.order.as_ref().unwrap().rows,
        [[a, b, a], [b, a, c], [c, c, b]]
    );
    for (pick, expected) in [(Pick::Local, [b, a, c]), (Pick::Remote, [a, c, b])] {
        let out = ready(&base, &l, &r, &[(conflict.key.clone(), pick)].into());
        assert_eq!(&order(&out, s)[..3], &expected);
        assert_eq!(&order(&out, s)[3..], &[e, d, f, h, g]);
        let t = &out.db.stream_titles()[&s];
        assert!(t.contains("Счёт (Оплачен)") && t.contains("Решение (Выдано)"));
    }
}

#[test]
fn remove_a_link_while_the_other_side_moves_neighbors_and_edits_status() {
    let (base, s, [a, b, c, d, ..]) = sample(4);
    let l = set(&base, s, &[a, c, d], &[]);
    let r = set(&base, s, &[c, a, b, d], &[(c, "45|Принята")]);
    for (x, y) in [(&l, &r), (&r, &l)] {
        let out = ready(&base, x, y, &Choices::new());
        assert_eq!(order(&out, s), [c, a, d]);
        assert_eq!(out.db.stream_items(s)[0].1, "45|Принята");
    }
}

#[test]
fn the_same_link_in_two_different_gaps_is_one_decision_and_one_link() {
    let (base, s, [a, b, c, d, e, f, ..]) = sample(3);
    let l = set(&base, s, &[a, d, e, b, c], &[]);
    let r = set(&base, s, &[a, b, d, c, f], &[]);
    let Outcome::Review(v) = reconcile(&base, &l, &r, &Choices::new()).unwrap() else {
        panic!()
    };
    assert_eq!(v.len(), 1);
    let issue = &v[0];
    assert!(issue.title.contains("потока"));
    for (pick, expected) in [
        (Pick::Local, [a, d, e, b, c, f]),
        (Pick::Remote, [a, b, d, e, c, f]),
    ] {
        let out = ready(&base, &l, &r, &[(issue.key.clone(), pick)].into());
        assert_eq!(order(&out, s), expected);
    }
}

#[test]
fn a_status_and_removal_dispute_names_the_member_and_uses_no_sector_prefix() {
    let (base, s, [a, b, c, ..]) = sample(3);
    let l = set(&base, s, &[a, c], &[]);
    let r = set(&base, s, &[b, c, a], &[(b, "9973|В работе")]);
    let Outcome::Review(v) = reconcile(&base, &l, &r, &Choices::new()).unwrap() else {
        panic!()
    };
    assert_eq!(v.len(), 1);
    let issue = &v[0];
    assert!(issue.title.contains("Счёт") && issue.title.contains(&format!("#{s}")));
    assert_eq!(issue.remote, "В работе");
    assert_ne!(issue.local, issue.original);
    for (pick, expected) in [(Pick::Local, vec![c, a]), (Pick::Remote, vec![b, c, a])] {
        let out = ready(&base, &l, &r, &[(issue.key.clone(), pick)].into());
        assert_eq!(order(&out, s), expected);
        if pick == Pick::Remote {
            assert_eq!(out.db.stream_items(s)[0].1, "9973|В работе");
        }
    }
}

#[test]
fn the_same_new_order_with_independent_status_changes_has_no_dispute() {
    let (base, s, [a, b, c, d, ..]) = sample(2);
    let l = set(&base, s, &[c, b, a, d], &[(a, "31|Подписано")]);
    let r = set(&base, s, &[c, b, a, d], &[(b, "91|Оплачен")]);
    let out = ready(&base, &l, &r, &Choices::new());
    assert_eq!(order(&out, s), [c, b, a, d]);
    assert_eq!(out.db.stream_items(s)[1].1, "91|Оплачен");
    assert_eq!(out.db.stream_items(s)[2].1, "31|Подписано");
}

#[test]
fn matching_status_text_on_different_sectors_keeps_the_stored_server_key() {
    let (base, s, [a, b, c, ..]) = sample(3);
    let l = set(&base, s, &[c, b, a], &[(b, "333|Оплачен")]);
    let r = set(&base, s, &[a, b, c], &[(b, "483|Оплачен")]);
    let out = ready(&base, &l, &r, &Choices::new());
    assert_eq!(out.db.stream_items(s)[1], (b, "483|Оплачен".into()));
    assert_eq!(order(&out, s), [c, b, a]);
    let next = set(&out, s, &[c, b, a], &[(b, "483|Отменён")]);
    let merged = ready(&out, &next, &l, &Choices::new());
    assert_eq!(merged.db.stream_items(s)[1], (b, "483|Отменён".into()));
}

fn place(mut p: Project, x: f64) -> Project {
    let a = &mut p.page_mut(p.models[0].root).unwrap().arrows[0];
    a.fix_label(tamus::Rect::new(x, 96., 144., 55.), Some(0.35));
    save(&p)
}

#[test]
fn keep_a_hand_moved_caption_when_another_author_changes_the_text() {
    let (base, s, [a, b, c, ..]) = sample(3);
    let local = place(base.clone(), 77.);
    let remote = set(&base, s, &[a, b, c], &[(a, "83|Подписано")]);
    for (x, y) in [(&local, &remote), (&remote, &local)] {
        let out = ready(&base, x, y, &Choices::new());
        let arrow = &out.page(out.models[0].root).unwrap().arrows[0];
        assert!(arrow.name.contains("Подписано"));
        assert_eq!(arrow.label, Some(tamus::Rect::new(77., 96., 144., 55.)));
        assert!(arrow.leader);
        assert_eq!(arrow.leader_at, 0.35);
    }
}

#[test]
fn two_hand_moved_captions_still_require_a_choice_even_after_status_edits() {
    let (base, s, [a, b, c, ..]) = sample(3);
    let local = place(set(&base, s, &[a, b, c], &[(a, "83|Подписано")]), 77.);
    let remote = place(set(&base, s, &[a, b, c], &[(b, "84|Получено")]), 120.);
    let Outcome::Review(v) = reconcile(&base, &local, &remote, &Choices::new()).unwrap() else {
        panic!()
    };
    assert_eq!(v.len(), 1);
    for (pick, x) in [(Pick::Local, 77.), (Pick::Remote, 120.)] {
        let out = ready(&base, &local, &remote, &[(v[0].key.clone(), pick)].into());
        let arrow = &out.page(out.models[0].root).unwrap().arrows[0];
        assert!(arrow.name.contains("Подписано") && arrow.name.contains("Получено"));
        assert_eq!(arrow.label, Some(tamus::Rect::new(x, 96., 144., 55.)));
        assert!(arrow.leader);
        assert_eq!(arrow.leader_at, 0.35);
    }
}
