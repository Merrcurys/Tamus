use StreamSource::{Catalog, New, Record};
use tamus::{
    Id, Project,
    catalog::{StreamMember, StreamSource, stream_status},
    navigator::{Navigator, Relation},
    search::Target,
    transfer::Options,
    web::WebOptions,
};
fn source() -> (Project, Id, Id, Id, Id) {
    let mut p = Project::demo();
    let a = &p.page(p.models[0].root).unwrap().arrows[0];
    let (stream, segment) = (a.stream, a.id);
    let docs = p.add_catalog("Реестр документов").unwrap();
    let item = p.add_item(docs, -1, "Заявка на поставку").unwrap();
    (p, docs, item, stream, segment)
}
fn member(source: StreamSource, status: &str) -> StreamMember {
    StreamMember {
        source,
        status: status.into(),
    }
}
fn label(p: &Project, stream: Id) -> String {
    let mut segments = p
        .models
        .iter()
        .flat_map(|m| m.pages.values())
        .flat_map(|d| &d.arrows)
        .filter(|a| a.stream == stream && !a.alternative);
    let name = segments.next().unwrap().name.clone();
    assert!(segments.all(|a| a.name == name));
    name
}
#[test]
fn status_keys_stay_out_of_labels_and_unchanged_legacy_values_keep_their_bytes() {
    let (mut p, docs, item, s, a) = source();
    let second = p.add_item(docs, -1, "Договор").unwrap();
    p.set_stream_items(
        s,
        &[(item, "9923|Проверена".into()), (second, "В работе".into())],
        true,
    )
    .unwrap();
    let old = p.rsf().unwrap();
    let mut members = p.db.stream_members(s);
    assert_eq!(
        members,
        [
            member(Record(item), "Проверена"),
            member(Record(second), "В работе")
        ]
    );
    p.apply_stream_members(s, a, &members, true).unwrap();
    assert_eq!(p.rsf().unwrap(), old);
    members[0].status = "Согласована | финал".into();
    members[1].status = "Подписан".into();
    p.apply_stream_members(s, a, &members, true).unwrap();
    let mut p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(
        p.db.stream_items(s),
        [
            (item, "9923|Согласована | финал".into()),
            (second, format!("{a}3|Подписан"))
        ]
    );
    assert_eq!(p.db.stream_members(s), members);
    assert_eq!(
        label(&p, s),
        "Заявка на поставку (Согласована | финал);\nДоговор (Подписан)"
    );
    members[0].status.clear();
    p.apply_stream_members(s, a, &members, true).unwrap();
    assert_eq!(p.db.stream_items(s)[0], (item, "".to_owned()));
    assert_eq!(stream_status("123|получен|версия 2"), "получен|версия 2");
    assert_eq!(stream_status("123|"), "");
    assert!(!label(&p, s).contains("()"));
}
#[test]
fn classifier_link_uses_a_single_tree_node_and_navigation_works_in_both_directions() {
    let (mut p, q, item, s, a) = source();
    let root = p.models[0].root;
    p.apply_stream_members(s, a, &[member(Catalog(q), "Утверждён")], true)
        .unwrap();
    let node = p
        .catalog_tree()
        .into_iter()
        .find(|r| r.qualifier == q)
        .unwrap()
        .node
        .unwrap();
    assert_ne!(item, node);
    assert_eq!(p.db.stream_items(s), [(node, format!("{a}3|Утверждён"))]);
    p.rename_catalog(q, "Реестр <сводный>").unwrap();
    assert_eq!(label(&p, s), "Реестр <сводный> (Утверждён)");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Потоки.ramus");
    p.write_directory(&path).unwrap();
    let p = Project::open(&path.join("project.ramus")).unwrap();
    assert_eq!(p.db.stream_members(s), [member(Catalog(q), "Утверждён")]);
    let nav = Navigator::new(&p);
    let arrow = Target::Arrow {
        page: root,
        arrow: a,
    };
    let catalog = Target::Catalog { qualifier: q };
    for (from, to) in [(arrow, catalog), (catalog, arrow)] {
        assert!(nav.links(from).any(|e| e.target == to
            && e.relation == Relation::Document
            && e.role.contains("Утверждён")));
    }
    let html = p.web(WebOptions::default()).unwrap();
    let flow = html
        .split(&format!("id=\"flow-{s}\""))
        .nth(1)
        .unwrap()
        .split("</article>")
        .next()
        .unwrap();
    assert!(
        flow.contains(&format!("href=\"#catalog-{q}\"")) && flow.contains("Реестр &lt;сводный&gt;")
    );
    let cat = html
        .split(&format!("id=\"catalog-{q}\""))
        .nth(1)
        .unwrap()
        .split("</article>")
        .next()
        .unwrap();
    assert!(cat.contains(&format!("href=\"#flow-{s}\"")) && cat.contains("Утверждён"));
    assert!(!html.contains(&format!("{a}3|Утверждён")));
}
#[test]
fn copying_a_classifier_link_does_not_disclose_unselected_records() {
    let (mut p, q, item, s, a) = source();
    p.add_column(q, "Номер", "Long", -1).unwrap();
    p.db.set_cell(item, p.db.columns(q)[1].attr(), "217")
        .unwrap();
    p.apply_stream_members(s, a, &[member(Catalog(q), "")], true)
        .unwrap();
    let root = p.models[0].root;
    for all_catalogs in [false, true] {
        let (copy, stats) = p
            .copy_branch(
                root,
                Options {
                    all_catalogs,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(stats.external, 0);
        let copy = Project::from_rsf(&copy.rsf().unwrap()).unwrap();
        let docs = copy
            .catalogs()
            .into_iter()
            .find(|r| r.get("QUALIFIER_NAME") == "Реестр документов")
            .unwrap()
            .qualifier();
        let stream = copy.models[0]
            .pages
            .values()
            .flat_map(|d| &d.arrows)
            .find(|a| a.name == "Реестр документов")
            .unwrap()
            .stream;
        assert_eq!(copy.db.stream_members(stream), [member(Catalog(docs), "")]);
        assert_eq!(copy.db.columns(docs).len(), 2);
        assert_eq!(copy.db.items(docs).len(), usize::from(all_catalogs));
    }
}
#[test]
fn draft_rolls_back_new_records_on_a_late_error_and_keeps_custom_names() {
    let (mut p, q, item, s, a) = source();
    let original = p.rsf().unwrap();
    let name = label(&p, s);
    let add = member(
        New {
            catalog: q,
            parent: item,
            name: "Чертёж".into(),
        },
        "На проверке",
    );
    let existing = member(Record(item), "");
    assert!(
        p.apply_stream_members(
            s,
            a,
            &[add.clone(), existing.clone(), existing.clone()],
            false
        )
        .is_err()
    );
    assert!(
        p.apply_stream_members(s, a, &[add.clone(), member(Record(9999999), "")], true)
            .is_err()
    );
    assert!(
        p.apply_stream_members(s, -1, std::slice::from_ref(&existing), true)
            .is_err()
    );
    assert_eq!(p.rsf().unwrap(), original);
    p.apply_stream_members(s, a, &[existing, add], false)
        .unwrap();
    assert_eq!(label(&p, s), name);
    let child = p.db.children(q, item)[0];
    assert_eq!(
        p.db.stream_members(s)[1],
        member(Record(child), "На проверке")
    );
    assert_eq!(p.db.label(child), "Чертёж");
}

#[test]
fn revision_compares_status_text_without_exposing_internal_sector_keys() {
    let (mut original, _, item, s, _) = source();
    original
        .set_stream_items(s, &[(item, "9923|На подписи".into())], false)
        .unwrap();
    let mut newer = original.clone();
    newer
        .set_stream_items(s, &[(item, "153|На подписи".into())], false)
        .unwrap();
    assert!(original.compare(&newer).unwrap().changes.is_empty());
    newer
        .set_stream_items(s, &[(item, "153|Отказано".into())], false)
        .unwrap();
    let diff = original.compare(&newer).unwrap();
    assert!(!diff.changes.is_empty());
    for c in diff.changes {
        let field = c
            .fields
            .iter()
            .find(|f| f.name.starts_with("Состав ·"))
            .unwrap();
        assert_eq!(field.before.as_deref(), Some("На подписи"));
        assert_eq!(field.after.as_deref(), Some("Отказано"));
    }
}

#[test]
fn unnamed_stream_and_last_detachment_are_stable_across_reopening() {
    let (mut p, _, r, s, id) = source();
    p.rename_stream(s, "");
    p.apply_stream_members(s, id, &[member(Record(r), "")], false)
        .unwrap();
    let check = |p: &Project, expected: &str, derived: bool| {
        let saved = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        for doc in [p, &saved] {
            let arrow = doc.page(doc.models[0].root).unwrap().arrow(id).unwrap();
            assert_eq!(arrow.name, expected);
            assert_eq!(arrow.derived, derived);
        }
    };
    check(&p, "Заявка на поставку", true);
    p.apply_stream_members(s, id, &[], true).unwrap();
    check(&p, "", false);
    assert_eq!(p.db.label(r), "Заявка на поставку");
}
