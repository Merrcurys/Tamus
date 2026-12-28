use std::collections::BTreeMap;
use tamus::{Id, Project, editing::Session};
fn fixture() -> (Project, Id, Id, Id, Id, Id) {
    let mut p = Project::demo();
    let q = p.add_catalog("Отгрузки").unwrap();
    let q2 = p.add_catalog("Продажи").unwrap();
    let a = p.add_column(q, "Тариф", "Long", -1).unwrap();
    let b = p.add_column(q, "Часы", "Long", -1).unwrap();
    let row = p.add_item(q, -1, "Дополнение").unwrap();
    p.db.set_cell(row, a, "9").unwrap();
    (p, q, q2, a, b, row)
}
fn node(p: &Project, q: Id) -> Id {
    p.catalog_tree()
        .into_iter()
        .find(|r| r.qualifier == q)
        .unwrap()
        .node
        .unwrap()
}

#[test]
fn the_catalog_list_owns_distinct_fields_on_its_nodes_with_undo_and_roundtrip() {
    let (p, q, q2, a, b, row) = fixture();
    let n = node(&p, q);
    let m = node(&p, q2);
    let group = p.db.system("QualifiersQualifier");
    let keys = |p: &Project| {
        p.db.rows("qualifiers_attributes")
            .iter()
            .filter(|r| r.qualifier() == group && r.flag("ATTRIBUTE_SYSTEM"))
            .cloned()
            .collect::<Vec<_>>()
    };
    let system = keys(&p);
    let mut doc = Session::new(p, true);
    doc.edit("Поля списка", |p| {
        p.set_catalog_list_fields(q, &[a, b], &[(a, "147".into()), (b, "7".into())].into())
    })
    .unwrap();
    doc.edit("Часы", |p| {
        p.set_catalog_list_fields(q2, &[b, a], &[(b, "11".into())].into())
    })
    .unwrap();
    assert!(doc.undo());
    assert_eq!(doc.project().db.catalog_list_fields(), [a, b]);
    assert!(doc.redo());
    let mut p = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
    assert_eq!(keys(&p), system);
    assert_eq!(p.db.catalog_list_fields(), [b, a]);
    assert_eq!(p.db.cell(n, a), "147");
    assert_eq!(p.db.cell(n, b), "7");
    assert_eq!(p.db.cell(m, b), "11");
    assert_eq!(p.db.cell(m, a), "");
    assert_eq!(p.db.cell(row, a), "9");
    assert!(
        !p.set_catalog_list_fields(q, &[b, a], &BTreeMap::new())
            .unwrap()
    );
}

#[test]
fn prevent_removing_occupied_list_fields_and_reject_system_or_invalid_edits_atomically() {
    let (mut p, q, q2, a, b, _) = fixture();
    let fixed = p.db.attr("QualifierId");
    let tree = p.db.system("QualifiersQualifier");
    p.set_catalog_list_fields(q, &[a], &[(a, "5".into())].into())
        .unwrap();
    let bytes = p.rsf().unwrap();
    assert!(
        p.set_catalog_list_fields(q2, &[], &BTreeMap::new())
            .is_err()
    );
    assert!(
        p.set_catalog_list_fields(q, &[a, b], &[(a, "8".into()), (b, "нет".into())].into())
            .is_err()
    );
    assert!(
        p.set_catalog_list_fields(q, &[a, a], &BTreeMap::new())
            .is_err()
    );
    assert!(
        p.set_catalog_list_fields(q, &[a, fixed], &BTreeMap::new())
            .is_err()
    );
    assert!(
        p.set_catalog_list_fields(tree, &[a], &BTreeMap::new())
            .is_err()
    );
    assert!(
        p.set_catalog_list_fields(q, &[a], &[(b, "1".into())].into())
            .is_err()
    );
    assert_eq!(p.rsf().unwrap(), bytes);
    p.set_catalog_list_fields(q, &[a], &[(a, "".into())].into())
        .unwrap();
    p.set_catalog_list_fields(q, &[], &BTreeMap::new()).unwrap();
    assert!(p.db.catalog_list_fields().is_empty());
}
