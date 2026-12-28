use super::*;
use std::collections::{BTreeMap, BTreeSet};
use tamus::transfer::{CatalogBatch, MatchMode};
fn group(p: &Project, name: &str) -> Id {
    p.catalogs()
        .into_iter()
        .find(|r| r.get("QUALIFIER_NAME") == name)
        .unwrap_or_else(|| panic!("Нет классификатора {name}"))
        .qualifier()
}
fn selected(p: &Project) -> CatalogBatch {
    CatalogBatch {
        selected: BTreeMap::from([(
            group(p, "Команда"),
            Some(BTreeSet::from([item(p, "Алексей")])),
        )]),
        files: true,
        ..Default::default()
    }
}
#[test]
fn classifier_only_rsf_has_selected_records_and_required_links_but_no_diagrams_or_unrelated_files()
{
    let (p, _) = sample();
    let before = p.rsf().unwrap();
    let batch = selected(&p);
    let (out, stats) = p.copy_catalogs(&batch).unwrap();
    assert_eq!(p.rsf().unwrap(), before);
    assert_eq!(stats.rows, 1);
    assert_eq!(stats.stats.files, 1);
    assert_eq!(stats.stats.formulas, 1);
    assert_eq!(stats.catalogs.len(), 3);
    let staff = stats.catalogs.iter().find(|c| c.name == "Команда").unwrap();
    assert_eq!((staff.explicit, staff.linked), (1, 1));
    assert!(staff.requested);
    assert_eq!(stats.catalogs.iter().filter(|c| c.requested).count(), 1);
    let mut out = Project::from_rsf(&out.rsf().unwrap()).unwrap();
    assert!(out.models.is_empty());
    assert_eq!(out.catalogs().len(), 3);
    let worker = item(&out, "Алексей");
    assert_eq!(out.db.parent(worker), item(&out, "Отдел"));
    let linked = item(&out, "Бланк");
    assert_eq!(out.db.connected(attr(&out, "Проверка"), worker), [linked]);
    assert_eq!(out.db.cell(linked, attr(&out, "Подписант")), "Алексей");
    assert_eq!(
        out.db.attachment(linked, attr(&out, "Файл")),
        Some(&b"data"[..])
    );
    assert!(out.db.files().all(|(_, data)| data != b"secret"));
    for label in ["Виктор", "Приватное письмо", "Принять заказ"] {
        assert!(
            out.db
                .rows("elements")
                .iter()
                .all(|r| r.get("ELEMENT_NAME") != label)
        );
    }
    let row = out.db.table_rows(worker, attr(&out, "Работы"))[0];
    let total = attr(&out, "Итого");
    assert_eq!(out.db.cell(row, total), "1080");
    out.db
        .set_cell(item(&out, "Евро"), attr(&out, "Курс"), "100")
        .unwrap();
    assert_eq!(out.db.cell(row, total), "1200");
}
#[test]
fn catalog_import_matches_full_paths_and_updates_only_explicit_records_once() {
    let (p, _) = sample();
    let mut batch = selected(&p);
    let mut destination = Project::demo();
    let staff = destination.add_catalog("Команда").unwrap();
    let parent = destination.add_item(staff, -1, "Отдел").unwrap();
    let worker = destination.add_item(staff, parent, "Алексей").unwrap();
    let other = destination.add_item(staff, -1, "Алексей").unwrap();
    let price = destination
        .add_column(staff, "Тариф", "Double", -1)
        .unwrap();
    destination.db.set_cell(worker, price, "14").unwrap();
    destination.db.set_cell(other, price, "91").unwrap();
    let curr = destination.add_catalog("Справочник курсов").unwrap();
    let euro = destination.add_item(curr, -1, "Евро").unwrap();
    let rate = destination.add_column(curr, "Курс", "Double", -1).unwrap();
    destination.db.set_cell(euro, rate, "100").unwrap();
    let old = destination.rsf().unwrap();
    let mut session = Session::new(destination, true);
    batch.mode = MatchMode::Keep;
    let kept = session
        .edit("Обмен", |next| next.import_catalogs(&p, &batch))
        .unwrap();
    assert_eq!(kept.stats.reused, 3);
    assert_eq!(session.project().db.cell(worker, price), "14");
    assert!(
        session
            .project()
            .db
            .table_rows(worker, attr(session.project(), "Работы"))
            .is_empty()
    );
    assert!(session.undo());
    assert_eq!(session.project().rsf().unwrap(), old);
    batch.mode = MatchMode::Update;
    let stats = session
        .edit("Обмен", |next| next.import_catalogs(&p, &batch))
        .unwrap();
    assert_eq!(stats.stats.reused, 3);
    assert_eq!(stats.catalogs.iter().map(|c| c.updated).sum::<usize>(), 1);
    let mut reopened = Project::from_rsf(&session.project().rsf().unwrap()).unwrap();
    assert_eq!(reopened.models.len(), 1);
    assert_eq!(reopened.db.cell(worker, price), "4");
    assert_eq!(reopened.db.cell(other, price), "91");
    assert_eq!(reopened.db.cell(euro, rate), "100");
    let table = attr(&reopened, "Работы");
    let rows = reopened.db.table_rows(worker, table);
    assert_eq!(rows.len(), 1);
    assert_eq!(reopened.db.cell(rows[0], attr(&reopened, "Итого")), "1200");
    let again = reopened.import_catalogs(&p, &batch).unwrap();
    assert_eq!(again.kept_rows, 1);
    assert_eq!(reopened.db.table_rows(worker, table), rows);
    assert!(session.undo());
    assert_eq!(session.project().rsf().unwrap(), old);
}
#[test]
fn selecting_only_schemas_of_dependencies_or_omitting_tables_never_loads_hidden_rows() {
    let (p, _) = sample();
    let mut batch = selected(&p);
    batch.files = false;
    batch.tables = false;
    let (out, stats) = p.copy_catalogs(&batch).unwrap();
    assert_eq!(stats.rows, 0);
    assert_eq!(stats.stats.files, 0);
    assert_eq!(stats.stats.formulas, 0);
    assert!(
        out.db
            .files()
            .all(|(path, _)| !path.ends_with("/Core/file"))
    );
    assert!(
        !out.db
            .columns(group(&out, "Команда"))
            .iter()
            .any(|a| out.db.kind(a.attr()) == "Table")
    );
    assert!(
        out.catalogs()
            .iter()
            .all(|r| r.get("QUALIFIER_NAME") != "Справочник курсов")
    );
    let mut p = Project::empty();
    let catalog = p.add_catalog("Должности").unwrap();
    let empty = p.add_catalog("Роли").unwrap();
    p.add_item(empty, -1, "Не включать").unwrap();
    p.add_column(catalog, "Доступ", "OtherElement", empty)
        .unwrap();
    let batch = CatalogBatch {
        selected: BTreeMap::from([(catalog, None)]),
        ..Default::default()
    };
    let (result, stats) = p.copy_catalogs(&batch).unwrap();
    assert_eq!(stats.stats.items, 0);
    assert_eq!(stats.catalogs.len(), 2);
    assert!(result.db.items(group(&result, "Роли")).is_empty());
}
#[test]
fn classifier_import_rejects_bad_ids_ambiguous_names_and_incompatible_types_atomically() {
    let (p, _) = sample();
    let mut batch = selected(&p);
    let mut d = Project::demo();
    let original = d.rsf().unwrap();
    for q in [p.models[0].qualifier, -1, group(&p, "Прочее")] {
        batch
            .selected
            .insert(q, Some(BTreeSet::from([item(&p, "Алексей")])));
        assert!(d.import_catalogs(&p, &batch).is_err());
        assert_eq!(d.rsf().unwrap(), original);
        batch.selected.remove(&q);
    }
    batch.mode = MatchMode::Update;
    let q = d.add_catalog("Команда").unwrap();
    d.add_item(q, -1, "Отдел").unwrap();
    d.add_item(q, -1, "Отдел").unwrap();
    let before = d.rsf().unwrap();
    assert!(d.import_catalogs(&p, &batch).is_err());
    assert_eq!(d.rsf().unwrap(), before);
    let mut d = Project::empty();
    let q = d.add_catalog("Команда").unwrap();
    d.add_column(q, "Тариф", "Text", -1).unwrap();
    let before = d.rsf().unwrap();
    assert!(d.import_catalogs(&p, &batch).is_err());
    assert_eq!(d.rsf().unwrap(), before);
    batch.mode = MatchMode::Separate;
    d.import_catalogs(&p, &batch).unwrap();
    assert_ne!(group(&d, "Команда (2)"), q);
}
#[test]
fn classifier_exchange_cli_dry_run_subset_and_no_clobber() {
    let (p, _) = sample();
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path();
    let source = tmp.join("Заказы.rsf");
    std::fs::write(&source, p.rsf().unwrap()).unwrap();
    let q = group(&p, "Команда").to_string();
    let row = item(&p, "Алексей").to_string();
    let cmd = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_tamus"))
            .current_dir(tmp)
            .arg("catalogs")
            .args(args)
            .output()
            .unwrap()
    };
    let list = cmd(&["list", "Заказы.rsf", "--catalog", &q]);
    assert!(list.status.success());
    assert!(String::from_utf8_lossy(&list.stdout).contains("Алексей"));
    let mut args = vec!["export", "Заказы.rsf", "--catalog", &q, "--row", &row];
    let check = cmd(&args);
    assert!(check.status.success(), "{:?}", check.stderr);
    assert_eq!(std::fs::read_dir(tmp).unwrap().count(), 1);
    args.extend(["--output", "Обмен.rsf"]);
    assert!(cmd(&args).status.success());
    assert!(!cmd(&args).status.success());
    let copy = Project::open(&tmp.join("Обмен.rsf")).unwrap();
    assert!(copy.models.is_empty());
    assert!(copy.db.files().all(|(s, _)| !s.ends_with("/Core/file")));
    let done = cmd(&[
        "import",
        "Заказы.rsf",
        "Обмен.rsf",
        "--all",
        "--on-match",
        "keep",
        "--output",
        "Копия.rsf",
    ]);
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    assert_eq!(
        Project::open(&tmp.join("Копия.rsf")).unwrap().models.len(),
        1
    );
    assert_eq!(std::fs::read(source).unwrap(), p.rsf().unwrap());
}

#[test]
fn classifier_exchange_keeps_group_paths_without_copying_siblings() {
    let mut p = Project::empty();
    let q = p.add_catalog("Производство").unwrap();
    let parent = p.group_catalog(q, "Отделы").unwrap();
    let other = p.add_catalog("Не включать").unwrap();
    p.move_catalog(other, tamus::catalog::CatalogDrop::Inside(parent))
        .unwrap();
    let top = p.group_catalog(parent, "Подразделения").unwrap();
    p.add_item(q, -1, "Токарный участок").unwrap();
    let batch = CatalogBatch {
        selected: BTreeMap::from([(q, None)]),
        ..Default::default()
    };
    let (a, summary) = p.copy_catalogs(&batch).unwrap();
    assert!(
        summary
            .catalogs
            .iter()
            .any(|c| c.source == top && !c.requested)
    );
    let out = Project::from_rsf(&a.rsf().unwrap()).unwrap();
    let entries = out.catalog_tree();
    assert_eq!(
        entries
            .iter()
            .map(|n| (n.name.as_str(), n.depth))
            .collect::<Vec<_>>(),
        [("Подразделения", 0), ("Отделы", 1), ("Производство", 2)]
    );
}
