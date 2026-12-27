use super::*;
use crate::{dates, formula::Target};

fn sample() -> (Project, Id, Id, Id) {
    let mut p = Project::demo();
    let q = p.add_catalog("Услуги").unwrap();
    let e = p.add_item(q, -1, "Доставка").unwrap();
    let a = p.add_column(q, "Тариф", "Price", -1).unwrap();
    let total = p.add_column(q, "Сумма", "Double", -1).unwrap();
    for (date, v) in [
        ("2026-03-01", 180.),
        ("2025-01-01", 97.5),
        ("2026-01-01", 145.),
    ] {
        p.db.set_price(e, a, date, v).unwrap();
    }
    p.set_formula(
        Target::Cell {
            element: e,
            attribute: total,
        },
        "[Тариф]*2",
        true,
    )
    .unwrap();
    (Project::from_rsf(&p.rsf().unwrap()).unwrap(), e, a, total)
}
fn write(p: &mut Project, e: Id, a: Id, at: Option<usize>, date: &str, v: &str) {
    let mut h = p.db.price_history(e, a).unwrap();
    h.change(at, date, v).unwrap();
    h.apply(&mut p.db).unwrap();
}
fn conflicts(b: &Project, l: &Project, s: &Project) -> Vec<Conflict> {
    let Outcome::Review(v) = reconcile(b, l, s, &Choices::new()).unwrap() else {
        panic!("Требуется выбор")
    };
    v
}
fn ready(b: &Project, l: &Project, s: &Project, c: Choices) -> Project {
    match reconcile(b, l, s, &c).unwrap() {
        Outcome::Review(v) => panic!("Лишний вопрос {v:?}"),
        Outcome::Ready(p) => *p,
    }
}
#[test]
fn different_dates_coexist_and_latest_recalculates() {
    let (b, e, a, total) = sample();
    let (mut l, mut s) = (b.clone(), b.clone());
    write(&mut l, e, a, Some(0), "2025-01-01", "101");
    write(&mut s, e, a, Some(1), "2026-01-01", "150");
    write(&mut l, e, a, None, "2027-01-01", "230.75");
    write(&mut s, e, a, None, "2026-04-15", "190");
    for (x, y) in [(&l, &s), (&s, &l)] {
        let p = ready(&b, x, y, Choices::new());
        let h = p.db.price_history(e, a).unwrap();
        assert_eq!(
            h.rows().iter().map(|r| r.get("VALUE")).collect::<Vec<_>>(),
            ["101", "150", "180", "190", "230.75"]
        );
        assert!(
            h.rows()
                .iter()
                .enumerate()
                .all(|(i, r)| r.id("POSITION") == i as Id)
        );
        assert_eq!(p.db.cell(e, total), "461.5");
    }
}
#[test]
fn selection_only_affects_the_disputed_step() {
    let (b, e, a, total) = sample();
    let (mut l, mut s) = (b.clone(), b.clone());
    write(&mut l, e, a, Some(2), "2026-03-01", "196");
    write(&mut s, e, a, Some(2), "2026-03-01", "203");
    write(&mut l, e, a, Some(0), "2025-01-01", "99");
    write(&mut s, e, a, Some(1), "2026-01-01", "155");
    let v = conflicts(&b, &l, &s);
    assert_eq!(v.len(), 1);
    let c = &v[0];
    assert!(
        c.title.contains("01.03.2026") && c.title.contains("Доставка"),
        "{c:?}"
    );
    assert_eq!([&*c.original, &*c.local, &*c.remote], ["180", "196", "203"]);
    for (pick, amount) in [(Pick::Local, "392"), (Pick::Remote, "406")] {
        let p = ready(&b, &l, &s, Choices::from([(c.key.clone(), pick)]));
        let h = p.db.price_history(e, a).unwrap();
        assert_eq!(h.on("01.01.2025").unwrap(), Some("99"));
        assert_eq!(h.on("01.01.2026").unwrap(), Some("155"));
        assert_eq!(p.db.cell(e, total), amount);
    }
}
#[test]
fn deletion_and_value_on_separate_disputes_get_distinct_keys() {
    let (b, e, a, total) = sample();
    let (mut l, mut s) = (b.clone(), b.clone());
    let mut h = l.db.price_history(e, a).unwrap();
    h.remove(1).unwrap();
    h.apply(&mut l.db).unwrap();
    write(&mut l, e, a, Some(1), "2026-03-01", "230");
    write(&mut s, e, a, Some(1), "2026-01-01", "155");
    write(&mut s, e, a, Some(2), "2026-03-01", "251");
    let v = conflicts(&b, &l, &s);
    assert_eq!(v.len(), 2, "{v:?}");
    assert_eq!(v[0].local, "Отсутствует");
    let p = ready(
        &b,
        &l,
        &s,
        Choices::from([
            (v[0].key.clone(), Pick::Local),
            (v[1].key.clone(), Pick::Remote),
        ]),
    );
    assert_eq!(p.db.price_history(e, a).unwrap().rows().len(), 2);
    assert_eq!(p.db.cell(e, total), "502");
}
#[test]
fn matching_instant_and_number_have_one_identity() {
    let (b, e, a, _) = sample();
    let (mut l, mut s) = (b.clone(), b.clone());
    let r = &mut l.db.edit("prices")[1];
    r.set("START_DATE", "2025-01-01T04:30:00+04:30");
    r.set("VALUE", "9.750e1");
    assert_eq!(b.compare(&l).unwrap().changes.len(), 0);
    write(&mut s, e, a, Some(0), "2025-01-01", "104.05");
    write(&mut l, e, a, Some(1), "2026-01-01", "148");
    let p = ready(&b, &l, &s, Choices::new());
    let h = p.db.price_history(e, a).unwrap();
    assert_eq!(h.rows().len(), 3);
    assert_eq!(h.on("01.01.2025").unwrap(), Some("104.05"));
    assert_eq!(h.on("01.01.2026").unwrap(), Some("148"));
}
#[test]
fn ambiguous_rescheduling_preserves_whole_series_on_explicit_pick() {
    let (b, e, a, _) = sample();
    let (mut l, mut s) = (b.clone(), b.clone());
    write(&mut l, e, a, Some(1), "2026-01-20", "151");
    write(&mut s, e, a, Some(1), "2026-01-10", "154");
    let v = conflicts(&b, &l, &s);
    assert_eq!(v.len(), 1);
    let c = &v[0];
    assert!(c.local.contains("151") && c.remote.contains("154"), "{c:?}");
    let p = ready(&b, &l, &s, Choices::from([(c.key.clone(), Pick::Local)]));
    assert_eq!(
        p.db.price_history(e, a).unwrap().rows(),
        Project::from_rsf(&l.rsf().unwrap())
            .unwrap()
            .db
            .price_history(e, a)
            .unwrap()
            .rows()
    );
}
#[test]
fn repeated_instants_are_visible_in_diffs_and_cannot_be_silently_combined() {
    let (mut b, e, a, _) = sample();
    let mut row = b.db.rows("prices")[1].clone();
    assert_eq!(dates::display(row.get("START_DATE")), "01.01.2025");
    row.set("POSITION", 3);
    row.set("VALUE", "111");
    b.db.push("prices", row);
    let (mut l, mut s) = (b.clone(), b.clone());
    l.db.edit("prices")[1].set("VALUE", "108");
    s.db.edit("prices")[3].set("VALUE", "115");
    let diff = b.compare(&l).unwrap();
    assert_eq!(diff.changes.len(), 1);
    assert_eq!(diff.changes[0].fields[0].after.as_deref(), Some("108"));
    let v = conflicts(&b, &l, &s);
    assert_eq!(v.len(), 1);
    assert!(v[0].local.contains("108") && v[0].remote.contains("115"));
    let p = ready(
        &b,
        &l,
        &s,
        Choices::from([(v[0].key.clone(), Pick::Remote)]),
    );
    assert_eq!(
        p.db.price_history(e, a).unwrap().rows(),
        Project::from_rsf(&s.rsf().unwrap())
            .unwrap()
            .db
            .price_history(e, a)
            .unwrap()
            .rows()
    );
}

#[test]
fn same_new_step_competes_but_other_insertions_stay() {
    let (b, e, a, total) = sample();
    let (mut l, mut s) = (b.clone(), b.clone());
    write(&mut l, e, a, None, "2027-01-01", "203");
    write(&mut s, e, a, None, "2027-01-01", "204");
    write(&mut s, e, a, None, "2026-04-15", "195");
    let v = conflicts(&b, &l, &s);
    assert_eq!(v.len(), 1);
    let c = &v[0];
    assert_eq!(
        [&*c.original, &*c.local, &*c.remote],
        ["Отсутствует", "203", "204"]
    );
    let p = ready(&b, &l, &s, Choices::from([(c.key.clone(), Pick::Local)]));
    let h = p.db.price_history(e, a).unwrap();
    assert_eq!(h.rows().len(), 5);
    assert_eq!(h.on("01.11.2026").unwrap(), Some("195"));
    assert_eq!(p.db.cell(e, total), "406");
}
#[test]
fn deletion_and_unrelated_insertion_merge_without_a_prompt() {
    let (b, e, a, total) = sample();
    let (mut l, mut s) = (b.clone(), b.clone());
    let mut h = l.db.price_history(e, a).unwrap();
    h.remove(2).unwrap();
    h.apply(&mut l.db).unwrap();
    write(&mut s, e, a, None, "2026-02-14", "172");
    let p = ready(&b, &l, &s, Choices::new());
    let h = p.db.price_history(e, a).unwrap();
    assert_eq!(h.rows().len(), 3);
    assert_eq!(h.latest(), Some("172"));
    assert_eq!(p.db.cell(e, total), "344");
}
#[test]
fn incomplete_timestamps_and_branch_rows_are_an_indivisible_choice() {
    let (initial, _, _, _) = sample();
    for (field, raw) in [
        ("START_DATE", ""),
        ("START_DATE", "not-a-date"),
        ("VALUE_BRANCH_ID", "2"),
    ] {
        let mut b = initial.clone();
        b.db.edit("prices")[0].set(field, raw);
        let (mut l, mut s) = (b.clone(), b.clone());
        l.db.edit("prices")[1].set("VALUE", "108");
        s.db.edit("prices")[2].set("VALUE", "122");
        let v = conflicts(&b, &l, &s);
        assert_eq!(v.len(), 1);
        assert!(v[0].title.contains("вся история"), "{v:?}");
        let p = ready(&b, &l, &s, Choices::from([(v[0].key.clone(), Pick::Local)]));
        assert_eq!(
            p.db.rows("prices"),
            Project::from_rsf(&l.rsf().unwrap())
                .unwrap()
                .db
                .rows("prices")
        );
    }
}
