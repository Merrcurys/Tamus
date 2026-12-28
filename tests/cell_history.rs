use tamus::{Id, Project, catalog::CatalogUsage, editing::Session, formula::Target};

const PATH: &str = "properties/standard.xml";
fn fixture() -> (Project, Id, Id, Id) {
    let mut p = Project::demo();
    let q = p.add_catalog("Отгрузки").unwrap();
    let a = p.add_column(q, "Тариф", "Long", -1).unwrap();
    let item = p.add_item(q, -1, "Дополнение").unwrap();
    p.db.set_cell(item, a, "9").unwrap();
    (p, q, item, a)
}
#[test]
fn cell_timeline_includes_clearing_and_survives_undo_disable_and_reopen() {
    let (mut p, q, item, a) = fixture();
    p.db.put_file(
        PATH,
        r#"<?xml version="1.0" encoding="UTF-8"?><properties>
      <entry key="CustomNote">Оставить как есть &amp; &lt;этап&gt;</entry>
      <entry key="HISTORY_QUALIFIER_196">45 </entry>
    </properties>"#
            .as_bytes()
            .to_vec(),
    )
    .unwrap();
    let mut doc = Session::new(p, true);
    let read = |doc: &Session| doc.project().db.cell_history(item, a).unwrap();
    doc.edit("Включить учёт", |p| {
        p.set_cell_history(q, a, true)
    })
    .unwrap();
    assert!(read(&doc).is_empty());
    assert!(doc.undo());
    assert!(doc.project().db.recorded_fields(q).unwrap().is_empty());
    assert!(doc.redo());
    for x in ["12", "18", "18", "", "27"] {
        doc.edit("Тариф", |p| p.set_user_cell(item, a, x)).unwrap();
    }
    let events = read(&doc);
    assert_eq!(
        events.iter().map(|r| r.raw.as_deref()).collect::<Vec<_>>(),
        [Some("12"), Some("18"), None, Some("27")]
    );
    assert!(events.iter().all(|e| e.time.ends_with('Z')));
    assert!(doc.undo());
    assert_eq!(read(&doc), events[..3]);
    assert!(doc.redo());
    assert_eq!(read(&doc), events);
    assert!(
        doc.edit("Тариф", |p| p.set_user_cell(item, a, "Ошибка"))
            .is_err()
    );
    assert_eq!(read(&doc), events);
    doc.edit("Отключить", |p| p.set_cell_history(q, a, false))
        .unwrap();
    doc.edit("Тариф", |p| p.set_user_cell(item, a, "40"))
        .unwrap();
    let copy = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
    assert_eq!(copy.db.cell_history(item, a).unwrap(), events);
    assert_eq!(copy.db.cell(item, a), "40");
    assert!(copy.db.recorded_fields(q).unwrap().is_empty());
    assert!(copy.db.recorded_fields(196).unwrap().contains(&45));
    let props = std::str::from_utf8(copy.db.file(PATH).unwrap()).unwrap();
    assert!(props.contains("Оставить как есть &amp; &lt;этап&gt;"));
}

#[test]
fn history_is_opt_in_by_classifier_and_column_and_captures_final_formula_values() {
    let (mut p, q, item, a) = fixture();
    let other = p.add_catalog("Работы").unwrap();
    let second = p.add_item(other, -1, "Этап").unwrap();
    let total = p.add_column(q, "Итого", "Long", -1).unwrap();
    let name = p.db.qualifier(q).unwrap().id("ATTRIBUTE_FOR_NAME");
    let file = p.add_column(q, "Скан", "File", -1).unwrap();
    assert!(!p.db.can_record_field(file));
    assert!(p.set_cell_history(q, file, true).is_err());
    p.set_formula(
        Target::Column {
            qualifier: q,
            attribute: total,
        },
        "[Тариф]*2",
        true,
    )
    .unwrap();
    assert!(p.set_cell_history(q, total, true).unwrap());
    assert!(!p.set_cell_history(q, total, true).unwrap());
    p.set_cell_history(q, name, true).unwrap();
    let mut doc = Session::new(p, true);
    doc.edit_counted("Вставка", |p| {
        p.set_user_cell(item, a, "22")?;
        p.set_user_cell(item, a, "25")?;
        p.set_user_cell(item, name, "Первый")?;
        p.set_user_cell(second, name, "Второй")?;
        Ok(3)
    })
    .unwrap();
    let db = &doc.project().db;
    let values = db.cell_history(item, total).unwrap();
    assert_eq!(values.len(), 1);
    assert_eq!(values[0].raw.as_deref(), Some("50"));
    assert_eq!(
        db.cell_history(item, name).unwrap()[0].raw.as_deref(),
        Some("Первый")
    );
    assert!(db.cell_history(second, name).unwrap().is_empty());
    assert!(db.cell_history(item, a).unwrap().is_empty());
}

#[test]
fn old_events_prevent_accidental_bulk_deletion_and_follow_an_explicit_merge() {
    let (mut p, q, item, a) = fixture();
    let second = p.add_item(q, -1, "Ещё").unwrap();
    p.set_cell_history(q, a, true).unwrap();
    let mut doc = Session::new(p, true);
    for (row, v) in [(item, "1"), (second, "2")] {
        doc.edit("Правка", |p| p.set_user_cell(row, a, v)).unwrap();
    }
    let mut p = doc.project().clone();
    assert_eq!(CatalogUsage::new(&p).get(second).history, 1);
    assert!(p.delete_unlinked(q, &[second]).is_err());
    let plan = p.plan_item_merge(item, &[second]).unwrap();
    plan.apply(&mut p, &vec![0; plan.conflicts().count()])
        .unwrap();
    let all = p.db.cell_history(item, a).unwrap();
    assert_eq!(all.len(), 2);
    p.delete_item(item).unwrap();
    assert!(all.iter().all(|e| p.db.element(e.id).is_none()));
    p.delete_catalogs(&[q].into()).unwrap();
    assert!(p.db.recorded_fields(q).unwrap().is_empty());
}

#[test]
fn retain_typed_values_and_avoid_backfilling_malformed_legacy_files() {
    let (mut p, q, item, a) = fixture();
    let bad = b"<properties><broken>".to_vec();
    p.db.put_file(PATH, bad.clone()).unwrap();
    assert!(p.set_cell_history(q, a, true).is_err());
    let mut doc = Session::new(p, true);
    doc.edit("Обычная правка", |p| {
        p.set_user_cell(item, a, "11")
    })
    .unwrap();
    assert_eq!(doc.project().db.file(PATH).unwrap(), bad);
    let mut p = doc.project().clone();
    p.db.remove_file(PATH).unwrap();
    let types = [
        ("Text", "План & <этап>"),
        ("Date", "2026-03-13T21:40:00.777Z"),
        ("Double", "12.5"),
        ("Boolean", "Нет"),
        ("Currency", "1400.21"),
    ];
    let mut columns = vec![];
    for (kind, text) in types {
        let attr = p.add_column(q, kind, kind, -1).unwrap();
        p.set_cell_history(q, attr, true).unwrap();
        columns.push((attr, text));
    }
    let mut doc = Session::new(p, true);
    doc.edit("Сведения", |p| {
        for &(attr, v) in &columns {
            p.set_user_cell(item, attr, v)?;
        }
        Ok(())
    })
    .unwrap();
    let db = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap().db;
    for (attr, v) in columns {
        let entries = db.cell_history(item, attr).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].raw.as_deref(), Some(v));
    }
}

#[test]
fn restricted_publication_rebuilds_cell_events_and_rejects_tampering() {
    use tamus::team::{Repository, Role};
    let (mut original, q, item, a) = fixture();
    original.set_cell_history(q, a, true).unwrap();
    let bytes = original.rsf().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(&dir.path().join("shared"), "Смена", &bytes).unwrap();
    let group = repo.set_group_scope(None, "Учёт", &[], &[q]).unwrap();
    let (_, key) = repo.grant_in("Михаил", Role::Editor, &[group.id]).unwrap();
    let p = Project::from_rsf(&bytes).unwrap();
    let mut doc = Session::new(p.clone(), true);
    doc.edit("Тариф", |p| p.set_user_cell(item, a, "99"))
        .unwrap();
    let info = repo.info(&key).unwrap();
    let honest = doc.project().rsf().unwrap();
    info.check_publication(&p, &honest).unwrap();
    let mut tampered = doc.project().clone();
    let event = tampered.db.cell_history(item, a).unwrap()[0].id;
    tampered.db.set_cell(event, a, "42").unwrap();
    assert!(
        info.check_publication(&p, &tampered.rsf().unwrap())
            .is_err()
    );
    let mut skipped = p.clone();
    skipped.set_user_cell(item, a, "99").unwrap();
    assert!(info.check_publication(&p, &skipped.rsf().unwrap()).is_err());
    repo.publish(&key, 1, "Новый тариф", &honest).unwrap();
    assert_eq!(repo.verify().unwrap().versions, 2);
}

#[test]
fn keep_the_timeline_reachable_even_if_the_column_is_now_empty() {
    let (mut p, q, item, a) = fixture();
    p.set_cell_history(q, a, true).unwrap();
    let mut doc = Session::new(p, true);
    doc.edit("Убрать значение", |p| {
        p.set_user_cell(item, a, "")
    })
    .unwrap();
    let mut p = doc.project().clone();
    assert!(p.db.detach_column(q, a).is_err());
    p.set_cell_history(q, a, false).unwrap();
    assert!(p.db.detach_column(q, a).is_err());
    assert_eq!(p.db.cell_history(item, a).unwrap().len(), 1);
}
