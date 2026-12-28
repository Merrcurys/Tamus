use std::fs;
use tamus::{
    Id, Project,
    formula::Target,
    team::{Client, Key, Problem, Repository, Role, Server},
};

struct Fixture {
    dir: tempfile::TempDir,
    repo: Repository,
    base: Project,
    key: Key,
    catalog: Id,
    other: Id,
    item: Id,
    worker: Id,
    hours: Id,
    label: Id,
}

fn setup(compact: bool) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::demo();
    let catalog = p.add_catalog("Этапы").unwrap();
    let other = p.add_catalog("Персонал").unwrap();
    let hours = p.add_column(catalog, "Часы", "Long", -1).unwrap();
    let label = p.add_column(catalog, "Примечание", "Text", -1).unwrap();
    let total = p.add_column(catalog, "Итого", "Long", -1).unwrap();
    p.add_column(catalog, "Ставка", "Double", -1).unwrap();
    p.add_column(catalog, "Стоимость", "Currency", -1).unwrap();
    p.add_column(catalog, "Срок", "Date", -1).unwrap();
    p.add_column(catalog, "Готово", "Boolean", -1).unwrap();
    p.add_column(catalog, "Описание", "HTMLText", -1).unwrap();
    p.add_column(catalog, "Руководитель", "OtherElement", other)
        .unwrap();
    p.add_column(catalog, "Исполнители", "ElementList", other)
        .unwrap();
    let status = p.add_column(catalog, "Статус", "Variant", -1).unwrap();
    let item = p.add_item(catalog, -1, "Этап 1").unwrap();
    let sibling = p.add_item(catalog, -1, "Этап 2").unwrap();
    let worker = p.add_item(other, -1, "Мастер").unwrap();
    p.db.set_cell(item, hours, "2").unwrap();
    p.db.set_cell(item, status, "План").unwrap();
    p.db.set_cell(sibling, status, "Готов").unwrap();
    p.set_formula(
        Target::Column {
            qualifier: catalog,
            attribute: total,
        },
        "[Часы]*2",
        true,
    )
    .unwrap();
    let bytes = p.rsf().unwrap();
    let base = Project::from_rsf(&bytes).unwrap();
    let create = if compact {
        Repository::init_compact
    } else {
        Repository::init
    };
    let repo = create(&dir.path().join("shared"), "Планирование", &bytes).unwrap();
    let group = repo
        .set_group_scope(None, "Учёт", &[], &[catalog, catalog])
        .unwrap();
    assert_eq!(group.catalogs, [catalog]);
    assert!(group.models.is_empty());
    let (_, key) = repo.grant_in("Михаил", Role::Editor, &[group.id]).unwrap();
    Fixture {
        dir,
        repo,
        base,
        key,
        catalog,
        other,
        item,
        worker,
        hours,
        label,
    }
}

impl Fixture {
    fn attr(&self, name: &str) -> Id {
        self.base
            .db
            .columns(self.catalog)
            .into_iter()
            .find(|r| r.get("ATTRIBUTE_NAME") == name)
            .unwrap()
            .attr()
    }
    fn name(&self, q: Id) -> Id {
        self.base.db.qualifier(q).unwrap().id("ATTRIBUTE_FOR_NAME")
    }
    fn reject(&self, p: &Project) {
        let bytes = p.rsf().unwrap();
        let info = self.repo.info(&self.key).unwrap();
        let local = info.check_publication(&self.base, &bytes).unwrap_err();
        assert_eq!(local.downcast_ref::<Problem>(), Some(&Problem::Scope));
        let remote = self
            .repo
            .publish(&self.key, 1, "Проверка", &bytes)
            .unwrap_err();
        assert_eq!(remote.downcast_ref::<Problem>(), Some(&Problem::Scope));
        assert_eq!(self.repo.verify().unwrap().versions, 1);
    }
}

#[test]
fn edit_scalar_values_existing_options_links_names_and_derived_totals() {
    let f = setup(false);
    let info = f.repo.info(&f.key).unwrap();
    assert!(info.can_edit_catalog(f.catalog));
    assert!(!info.can_edit_catalog(f.other));
    assert!(!info.can_edit(&f.base.models[0]));
    let mut p = f.base.clone();
    for (attr, value) in [
        (f.hours, "8"),
        (f.label, "Утро"),
        (f.name(f.catalog), "Укладка"),
        (f.attr("Ставка"), "10.5"),
        (f.attr("Стоимость"), "84"),
        (f.attr("Срок"), "2027-01-21"),
        (f.attr("Готово"), "Да"),
        (f.attr("Описание"), "<p>Готово</p>"),
        (f.attr("Руководитель"), "Мастер"),
        (f.attr("Статус"), "Готов"),
    ] {
        p.db.set_cell(f.item, attr, value).unwrap();
    }
    let bytes = p.rsf().unwrap();
    info.check_publication(&f.base, &bytes).unwrap();
    f.repo.publish(&f.key, 1, "Данные этапа", &bytes).unwrap();
    let mut saved = Project::from_rsf(&f.repo.read(&f.key, 2).unwrap()).unwrap();
    assert_eq!(saved.db.label(f.item), "Укладка");
    assert_eq!(saved.db.cell(f.item, f.attr("Итого")), "16");
    assert_eq!(saved.db.cell(f.item, f.attr("Руководитель")), "Мастер");
    for attr in [
        f.label,
        f.attr("Срок"),
        f.attr("Описание"),
        f.attr("Руководитель"),
    ] {
        saved.db.set_cell(f.item, attr, "").unwrap();
    }
    f.repo
        .publish(&f.key, 2, "Очистить поля", &saved.rsf().unwrap())
        .unwrap();
}

#[test]
fn other_classifiers_diagrams_formula_targets_schema_and_files_stay_protected() {
    let f = setup(false);
    let mut seed = f.base.clone();
    seed.db
        .set_cell(f.item, f.label, "Допустимая правка")
        .unwrap();
    for case in 0..10 {
        let mut p = seed.clone();
        let root = p.models[0].root;
        match case {
            0 => p.db.set_cell(f.worker, f.name(f.other), "Смена").unwrap(),
            1 => p.page_mut(root).unwrap().blocks[0].name = "Согласование".into(),
            2 => p.db.put_file("plugin/data.bin", vec![42]).unwrap(),
            3 => {
                p.add_item(f.catalog, -1, "Дополнительный").unwrap();
            }
            4 => p.rename_catalog(f.catalog, "Работа").unwrap(),
            5 => {
                p.db.set_cell(f.item, f.attr("Статус"), "Новый вариант")
                    .unwrap()
            }
            6 => {
                p.db.link(f.attr("Исполнители"), f.item, f.worker, Some("R"))
                    .unwrap()
            }
            7 => p.db.set_cell(f.item, f.attr("Итого"), "12345").unwrap(),
            8 => {
                p.set_formula(
                    Target::Cell {
                        element: f.item,
                        attribute: f.hours,
                    },
                    "14",
                    false,
                )
                .unwrap();
            }
            _ => {
                p.db.put_file(
                    &format!(
                        "elements/{}/{}/Core/index.html",
                        f.worker,
                        f.attr("Описание")
                    ),
                    b"<p>test</p>".to_vec(),
                )
                .unwrap()
            }
        }
        f.reject(&p);
    }
}

#[test]
fn server_rechecks_classifiers_over_http_and_combines_separate_grants() {
    let f = setup(true);
    let server = Server::bind(f.repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
    let client = Client::new(&format!("http://{}", server.address()), f.key.clone()).unwrap();
    let info = client.info().unwrap();
    let mut p = client.open(&info.head).unwrap();
    p.db.set_cell(f.item, f.hours, "19").unwrap();
    let bytes = p.rsf().unwrap();
    info.check_publication(&f.base, &bytes).unwrap();
    f.repo
        .set_group_scope(Some(1), "Мастера", &[], &[f.other])
        .unwrap();
    let err = client.publish(1, "План", &bytes).unwrap_err();
    assert_eq!(err.downcast_ref::<Problem>(), Some(&Problem::Scope));
    let root = p.models[0].root;
    f.repo
        .set_group_scope(Some(1), "Этапы", &[], &[f.catalog])
        .unwrap();
    let g = f.repo.set_group(None, "Схемы", &[root]).unwrap();
    f.repo.assign(info.member.id, &[1, g.id]).unwrap();
    p.page_mut(root).unwrap().blocks[0].name = "Общий план".into();
    let bytes = p.rsf().unwrap();
    let updated = client.info().unwrap();
    updated.check_publication(&f.base, &bytes).unwrap();
    assert_eq!(client.publish(1, "План и схема", &bytes).unwrap().number, 2);
    f.repo.change_role(info.member.id, Role::Viewer).unwrap();
    assert!(!client.info().unwrap().can_edit_catalog(f.catalog));
    assert_eq!(f.repo.read(&f.key, 2).unwrap(), bytes);
}

#[test]
fn catalog_journal_repacking_keeps_permissions_and_invalidates_old_keys() {
    for compact in [false, true] {
        let f = setup(compact);
        let mut p = f.base.clone();
        p.db.set_cell(f.item, f.label, "План").unwrap();
        f.repo
            .publish(&f.key, 1, "Проверка", &p.rsf().unwrap())
            .unwrap();
        let path = f.repo.path().join("team.json");
        let mut index: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(index["format"], 4);
        assert_eq!(index["compact"], compact);
        let dst = f.dir.path().join("copy");
        let copy = f.repo.backup_as(&dst, !compact).unwrap();
        assert_eq!(copy.versions, 2);
        let saved = Repository::open(&dst).unwrap();
        assert_eq!(saved.groups().unwrap(), f.repo.groups().unwrap());
        assert!(saved.info(&f.key).is_err());
        let next: serde_json::Value =
            serde_json::from_slice(&fs::read(dst.join("team.json")).unwrap()).unwrap();
        assert_eq!(next["compact"], !compact);
        assert_eq!(next["format"], 4);
        index["format"] = 3.into();
        index.as_object_mut().unwrap().remove("compact");
        fs::write(&path, serde_json::to_vec(&index).unwrap()).unwrap();
        assert!(Repository::open(f.repo.path()).is_err());
    }
}

#[test]
fn group_replacement_is_explicit_atomic_and_only_offers_user_classifiers() {
    let f = setup(false);
    let before = f.repo.groups().unwrap();
    let root = f.base.models[0].root;
    let q = f.base.models[0].qualifier;
    assert!(!f.repo.catalogs().unwrap().iter().any(|(id, _)| *id == q));
    for (models, groups) in [
        (&[][..], &[][..]),
        (&[root], &[q][..]),
        (&[root], &[i64::MAX][..]),
    ] {
        assert!(
            f.repo
                .set_group_scope(Some(1), "Нет", models, groups)
                .is_err()
        );
        assert_eq!(f.repo.groups().unwrap(), before);
    }
    let g = f
        .repo
        .set_group_scope(Some(1), "План", &[root], &[f.catalog, f.other])
        .unwrap();
    assert_eq!(g.catalogs, [f.catalog, f.other]);
    assert_eq!(g.models[0].root, root);
    let g = f.repo.set_group(Some(1), "Схемы", &[root]).unwrap();
    assert!(g.catalogs.is_empty());
    assert!(!f.repo.info(&f.key).unwrap().can_edit_catalog(f.catalog));
}

#[test]
fn deleted_classifier_stays_retired_when_a_revision_is_restored() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::demo();
    let q = p.add_catalog("Резерв").unwrap();
    let bytes = p.rsf().unwrap();
    let repo = Repository::init(&dir.path().join("repo"), "Тест", &bytes).unwrap();
    let (_, owner) = repo.grant("Координатор", Role::Editor).unwrap();
    let group = repo.set_group_scope(None, "Резерв", &[], &[q]).unwrap();
    let (_, key) = repo.grant_in("Михаил", Role::Editor, &[group.id]).unwrap();
    p.delete_catalogs(&[q].into_iter().collect()).unwrap();
    repo.publish(&owner, 1, "Удалить", &p.rsf().unwrap())
        .unwrap();
    assert!(repo.groups().unwrap()[0].catalogs.is_empty());
    repo.publish(&owner, 2, "Вернуть", &bytes).unwrap();
    let view = repo.info(&key).unwrap();
    assert_eq!(view.groups.len(), 1);
    assert!(!view.can_edit_catalog(q));
    assert!(!view.can_edit(&p.models[0]));
}

#[test]
fn cli_offers_catalog_only_and_combined_assignments() {
    let f = setup(false);
    let command = |action: &str, options: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_tamus"))
            .arg("server")
            .arg(action)
            .arg(f.repo.path())
            .args(options)
            .output()
            .unwrap()
    };
    let q = f.other.to_string();
    let root = f.base.models[0].root.to_string();
    let list = command("catalogs", &[]);
    assert!(list.status.success());
    assert!(String::from_utf8_lossy(&list.stdout).contains(&format!("#{q} · Персонал")));
    let alone = command("group", &["--name", "Отдел", "--catalog", &q]);
    assert!(
        alone.status.success(),
        "{}",
        String::from_utf8_lossy(&alone.stderr)
    );
    let g = f.repo.groups().unwrap().pop().unwrap();
    assert_eq!(g.catalogs, [f.other]);
    assert!(g.models.is_empty());
    assert!(
        command(
            "group",
            &[
                "--id",
                "2",
                "--name",
                "Работа",
                "--catalog",
                &q,
                "--model",
                &root
            ]
        )
        .status
        .success()
    );
    let both = f.repo.groups().unwrap().pop().unwrap();
    assert_eq!(both.catalogs, [f.other]);
    assert_eq!(both.models[0].root, f.base.models[0].root);
    assert!(!command("group", &["--name", "Пусто"]).status.success());
}
