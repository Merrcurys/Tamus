use tamus::{
    Id, Project,
    catalog::{GroupRow, Grouped, Hierarchies, Hierarchy},
};
fn view(fields: &[Id]) -> Hierarchy {
    Hierarchy {
        fields: fields.to_vec(),
        show_base: false,
    }
}
fn groups(p: &Project, q: Id, h: &Hierarchy) -> Grouped {
    p.db.group_items(q, h, &p.db.item_tree(q)).unwrap()
}
fn all(rows: &Grouped) -> Vec<String> {
    rows.rows
        .iter()
        .map(|r| match r {
            GroupRow::Header {
                depth,
                label,
                count,
                end,
                ..
            } => format!("{depth} {label} {count}/{end}"),
            GroupRow::Record { depth, element } => format!("{depth} #{element}"),
        })
        .collect()
}
fn path(q: Id) -> String {
    format!("user/gui/table/view/com.ramussoft.gui.qualifier.QualifierPlugin$1$2.{q}.xml")
}
#[test]
fn automatic_hierarchy_is_virtual_and_recomputes_after_edits() {
    let mut p = Project::demo();
    let q = p.add_catalog("Реестр").unwrap();
    let kind = p.add_column(q, "Тип", "Text", -1).unwrap();
    let count = p.add_column(q, "Срок", "Long", -1).unwrap();
    let a = p.add_item(q, -1, "Счёт").unwrap();
    let b = p.add_item(q, a, "Приложение").unwrap();
    let c = p.add_item(q, -1, "Накладная").unwrap();
    let d = p.add_item(q, -1, "Акт").unwrap();
    for (id, label, n) in [
        (a, "Исходящие", "21"),
        (b, "Исходящие", "3"),
        (c, "Входящие", "-8"),
    ] {
        p.db.set_cell(id, kind, label).unwrap();
        p.db.set_cell(id, count, n).unwrap();
    }
    let h = view(&[kind, count]);
    let original = p.rsf().unwrap();
    assert_eq!(h.title(&p.db), "Тип → Срок");
    let g = groups(&p, q, &h);
    assert_eq!((g.records, g.groups), (4, 7));
    assert_eq!(
        all(&g),
        vec![
            "0 Входящие 1/3".to_string(),
            "1 -8 1/3".into(),
            format!("2 #{c}"),
            "0 Исходящие 2/8".into(),
            "1 3 1/6".into(),
            format!("2 #{b}"),
            "1 21 1/8".into(),
            format!("2 #{a}"),
            "0  1/11".into(),
            "1  1/11".into(),
            format!("2 #{d}"),
        ]
    );
    assert_eq!(original, p.rsf().unwrap());
    let mut base = h.clone();
    base.show_base = true;
    let tree = groups(&p, q, &base);
    assert_eq!((tree.records, tree.rows.len()), (4, 12));
    assert_eq!(all(&tree)[8], format!("3 #{b}"));
    p.db.set_cell(b, count, "21").unwrap();
    let updated = groups(&p, q, &h);
    assert_eq!(updated.groups, 6);
    assert!(all(&updated).contains(&"1 21 2/7".to_string()));
    assert_eq!(p.db.parent(b), a);
}
#[test]
fn matrices_and_links_group_by_reference_even_for_duplicate_names() {
    let mut p = Project::demo();
    let people = p.add_catalog("Должности").unwrap();
    let q = p.add_catalog("Работы").unwrap();
    let a = p.add_item(people, -1, "Контролёр").unwrap();
    let b = p.add_item(people, -1, "Контролёр").unwrap();
    let work = p.add_item(q, -1, "Согласовать").unwrap();
    let plan = p.add_item(q, -1, "Изготовить").unwrap();
    let free = p.add_item(q, -1, "Принять").unwrap();
    let matrix = p.add_column(q, "Участники", "ElementList", people).unwrap();
    let reference = p.add_column(q, "Отвечает", "OtherElement", people).unwrap();
    p.db.link_many(matrix, &[(work, a), (work, b), (plan, b)], Some("R"))
        .unwrap();
    for (job, id) in [(work, a), (plan, b)] {
        p.db.set_cell(job, reference, &format!("#{id}")).unwrap();
    }
    let g = groups(&p, q, &view(&[matrix]));
    assert_eq!((g.groups, g.records, g.rows.len()), (3, 3, 7));
    assert_eq!(
        all(&g)
            .iter()
            .filter(|s| **s == format!("1 #{work}"))
            .count(),
        2
    );
    assert!(matches!(g.rows[0],GroupRow::Header{reference:Some(id),count:1,..} if id==a));
    assert!(matches!(g.rows[2],GroupRow::Header{reference:Some(id),count:2,..} if id==b));
    assert!(matches!(g.rows[6],GroupRow::Record{element,..} if element==free));
    let g = groups(&p, q, &view(&[reference]));
    assert_eq!(g.groups, 3);
    let g =
        p.db.group_items(q, &view(&[matrix, reference]), &[(work, 0)])
            .unwrap();
    assert_eq!((g.groups, g.records, g.rows.len()), (4, 1, 6));
}
#[test]
fn views_survive_rsf_directory_and_preserve_unrelated_ramus_preferences() {
    let mut p = Project::demo();
    let q = p.add_catalog("Отгрузки").unwrap();
    let a = p.add_column(q, "Дата", "Date", -1).unwrap();
    let b = p.add_column(q, "Сумма", "Currency", -1).unwrap();
    let xml = format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE properties SYSTEM "http://java.sun.com/dtd/properties.dtd">
<properties><comment>View</comment><entry key="selectedRows">[0, 3]</entry>
<entry key="hideAttributes">[{a}]</entry><entry key="expandedRows">[0]</entry>
<entry key="hierarchyCount">1</entry><entry key="activeHierarchy">0</entry>
<entry key="hierarchicalAttributes_0">[{b}, {a}]</entry>
<entry key="showBaseHierarchy_0">true</entry></properties>"#
    );
    p.db.put_file(&path(q), xml.as_bytes().into()).unwrap();
    let mut settings = p.db.table_hierarchies(q).unwrap();
    let h = settings.current().unwrap();
    assert!(h.show_base);
    assert_eq!(h.fields, [b, a]);
    p.db.set_table_hierarchies(q, &settings).unwrap();
    assert_eq!(p.db.file(&path(q)).unwrap(), xml.as_bytes());
    settings.views.push(view(&[a]));
    settings.active = Some(1);
    p.db.set_table_hierarchies(q, &settings).unwrap();
    let mut saved = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(saved.db.table_hierarchies(q).unwrap(), settings);
    let bytes = std::str::from_utf8(saved.db.file(&path(q)).unwrap()).unwrap();
    assert!(bytes.contains("selectedRows\">[0, 3]"));
    assert!(bytes.contains(&format!("hideAttributes\">[{a}]")));
    assert!(bytes.contains("expandedRows\">[0]"));
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Таблицы.ramus");
    saved.write_directory(&dir).unwrap();
    let restored = Project::open(&dir.join("project.ramus")).unwrap();
    assert_eq!(restored.db.table_hierarchies(q).unwrap(), settings);
    saved
        .db
        .set_table_hierarchies(q, &Hierarchies::default())
        .unwrap();
    let bytes = std::str::from_utf8(saved.db.file(&path(q)).unwrap()).unwrap();
    assert!(!bytes.contains("hierarchicalAttributes_"));
    assert!(!bytes.contains("showBaseHierarchy_"));
    assert!(bytes.contains("selectedRows"));
}
#[test]
fn broken_configuration_or_cross_table_selection_never_changes_the_original() {
    let mut p = Project::demo();
    let q = p.add_catalog("Реестр").unwrap();
    let name = p.db.columns(q)[0].attr();
    let id = p.add_item(q, -1, "Счёт").unwrap();
    let original = p.rsf().unwrap();
    for h in [
        view(&[]),
        view(&[name, name]),
        view(&[-5]),
        view(&[999_999]),
    ] {
        let options = Hierarchies {
            views: vec![h.clone()],
            active: Some(0),
        };
        assert!(p.db.set_table_hierarchies(q, &options).is_err());
        assert!(p.db.group_items(q, &h, &[(id, 0)]).is_err());
    }
    let h = view(&[name]);
    assert!(p.db.group_items(q, &h, &[(id, 0), (id, 0)]).is_err());
    assert!(p.db.group_items(q, &h, &[(p.models[0].root, 0)]).is_err());
    assert_eq!(p.rsf().unwrap(), original);
    for xml in [
        "<no/>",
        r#"<properties><entry key="hierarchyCount">100000000</entry></properties>"#,
        r#"<properties><entry key="activeHierarchy">0</entry></properties>"#,
    ] {
        p.db.put_file(&path(q), xml.as_bytes().into()).unwrap();
        assert!(p.db.table_hierarchies(q).is_err());
        assert!(
            p.db.set_table_hierarchies(q, &Hierarchies::default())
                .is_err()
        );
        assert_eq!(p.db.file(&path(q)), Some(xml.as_bytes()));
    }
}

#[test]
fn filtered_out_parent_is_not_replaced_by_a_different_branch() {
    let mut p = Project::demo();
    let q = p.add_catalog("Каталог").unwrap();
    let data = p.add_column(q, "Вид", "Text", -1).unwrap();
    let first = p.add_item(q, -1, "А").unwrap();
    let second = p.add_item(q, -1, "Б").unwrap();
    let child = p.add_item(q, second, "Б.1").unwrap();
    let mut h = view(&[data]);
    h.show_base = true;
    let g = p.db.group_items(q, &h, &[(first, 0), (child, 1)]).unwrap();
    assert_eq!(
        all(&g),
        [
            "0  2/3".to_string(),
            format!("1 #{first}"),
            format!("1 #{child}")
        ]
    );
}

#[test]
fn negative_and_large_i64_values_are_ordered_without_float_precision_loss() {
    let mut p = Project::demo();
    let q = p.add_catalog("Данные").unwrap();
    let a = p.add_column(q, "Остаток", "Long", -1).unwrap();
    let data = [
        0,
        -2,
        -50,
        9007199254740993i64,
        -11,
        9007199254740992,
        100,
        999,
        1,
        2,
        -1,
    ];
    for v in data {
        let id = p.add_item(q, -1, "Статья").unwrap();
        p.db.set_cell(id, a, &v.to_string()).unwrap();
    }
    let g = groups(&p, q, &view(&[a]));
    let numbers = g
        .rows
        .iter()
        .filter_map(|r| {
            if let GroupRow::Header { label, .. } = r {
                label.parse::<i64>().ok()
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let mut sorted = data;
    sorted.sort();
    assert_eq!(numbers, sorted);
}
