use tamus::{Id, Project, catalog::VariantOption, formula::Target};

struct Demo {
    p: Project,
    q: Id,
    source: Id,
    first: Id,
    second: Id,
}
fn init() -> Demo {
    let mut p = Project::demo();
    let q = p.add_catalog("Документы").unwrap();
    let source = p.add_column(q, "Происхождение", "Variant", -1).unwrap();
    let first = p.add_item(q, -1, "Договор").unwrap();
    let second = p.add_item(q, -1, "Приказ").unwrap();
    let list = ["Внешний", "Внутренний", "Прочее"].map(VariantOption::new);
    p.db.set_variant_options(source, &list).unwrap();
    p.db.set_cell(first, source, "Внешний").unwrap();
    p.db.set_cell(second, source, "Внутренний").unwrap();
    Demo {
        p,
        q,
        source,
        first,
        second,
    }
}

#[test]
fn keep_ids_on_reorder_and_rename_across_catalogs_and_recalculate_formulas() {
    let Demo {
        mut p,
        q,
        source,
        first,
        second,
    } = init();
    let other = p.add_catalog("Архив").unwrap();
    p.db.attach_column(other, source).unwrap();
    let archived = p.add_item(other, -1, "Архивный договор").unwrap();
    p.db.set_cell(archived, source, "Внешний").unwrap();
    let banner = p.add_column(q, "Заголовок", "Text", -1).unwrap();
    p.set_formula(
        Target::Column {
            qualifier: q,
            attribute: banner,
        },
        "'Тип — '+[Происхождение]",
        true,
    )
    .unwrap();
    assert_eq!(p.db.cell(first, banner), "Тип — Внешний");
    let mut list = p.db.variant_options(source);
    let id = list[0].id.unwrap();
    let used = p.db.variant_usage(source);
    assert_eq!(used[&id], 2);
    list.swap(0, 1);
    let before = p.clone();
    p.db.set_variant_options(source, &list).unwrap();
    let diff = before.compare(&p).unwrap();
    assert_eq!(diff.changes.len(), 1);
    assert!(
        diff.changes[0]
            .fields
            .iter()
            .all(|f| f.name.starts_with("Порядок варианта"))
    );
    list[1].value = "От поставщика".into();
    list.pop();
    list.push(VariantOption::new("Смешанный"));
    p.db.set_variant_options(source, &list).unwrap();
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(p.db.variant_options(source)[1].id, Some(id));
    for e in [first, archived] {
        assert_eq!(p.db.cell(e, source), "От поставщика");
        assert_eq!(
            p.db.value("variants", e, source).unwrap().id("VARIANT_ID"),
            id
        );
    }
    assert_eq!(p.db.cell(first, banner), "Тип — От поставщика");
    assert_eq!(p.db.cell(second, banner), "Тип — Внутренний");
    assert_eq!(p.db.variant_usage(source), used);
}

#[test]
fn refuse_a_used_deletion_duplicates_unknown_identifiers_and_empty_entries_atomically() {
    let Demo { mut p, source, .. } = init();
    let list = p.db.variant_options(source);
    let before = p.rsf().unwrap();
    let mut reserved = list[0].clone();
    reserved.id = Some(99999);
    for invalid in [
        vec![],
        list[1..].to_vec(),
        vec![reserved],
        vec![list[0].clone(), list[0].clone()],
        vec![VariantOption::new("  ")],
        vec![VariantOption::new("Да"), VariantOption::new("Да")],
    ] {
        assert!(p.db.set_variant_options(source, &invalid).is_err());
        assert_eq!(p.rsf().unwrap(), before);
    }
    p.db.set_variant_options(source, &list[..2]).unwrap();
    assert_eq!(p.db.variant_options(source), list[..2]);
}

#[test]
fn auto_append_uses_the_same_dictionary_and_yaml_roundtrips_its_order() {
    let Demo {
        mut p,
        source,
        first,
        ..
    } = init();
    let mut list = p.db.variant_options(source);
    list.rotate_right(1);
    p.db.set_variant_options(source, &list).unwrap();
    p.db.set_cell(first, source, "Получен по ЭДО").unwrap();
    p.db.set_cell(first, source, "Получен по ЭДО").unwrap();
    let actual = p.db.variant_options(source);
    assert_eq!(actual[..3], list[..]);
    assert_eq!(actual[3].value, "Получен по ЭДО");
    assert_eq!(actual.len(), 4);
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("Документы.ramus");
    p.write_directory(&out).unwrap();
    let loaded = Project::open(&out).unwrap();
    let q = loaded
        .catalogs()
        .into_iter()
        .find(|r| r.get("QUALIFIER_NAME") == "Документы")
        .unwrap()
        .qualifier();
    let source = loaded.db.columns(q)[1].attr();
    assert_eq!(loaded.db.variant_options(source), actual);
    assert_eq!(
        loaded.db.cell(loaded.db.items(q)[0].element(), source),
        "Получен по ЭДО"
    );
}

#[test]
fn a_failed_calculation_rolls_back_the_whole_dictionary() {
    let Demo {
        mut p,
        q,
        source,
        first,
        ..
    } = init();
    let numeric = p.add_column(q, "Коэффициент", "Double", -1).unwrap();
    p.set_formula(
        Target::Cell {
            element: first,
            attribute: numeric,
        },
        "100 / LENGTH([Происхождение])",
        true,
    )
    .unwrap();
    let mut list = p.db.variant_options(source);
    let before = p.rsf().unwrap();
    list[0].value = "Переносы".into();
    list[1].value = "Переименование".into();
    p.set_formula(
        Target::Cell {
            element: first,
            attribute: numeric,
        },
        "100 / (LENGTH([Происхождение])-8)",
        true,
    )
    .unwrap();
    let edited = p.rsf().unwrap();
    assert_ne!(before, edited);
    assert!(p.db.set_variant_options(source, &list).is_err());
    assert_eq!(p.rsf().unwrap(), edited);
}
