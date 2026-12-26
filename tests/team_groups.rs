use std::fs;
use tamus::{
    End, Id, Notation, Point, Project, Rect, Side,
    team::{Client, Key, Problem, Repository, Role, Server},
};

struct Setup {
    _dir: tempfile::TempDir,
    repo: Repository,
    first: Id,
    second: Id,
    base: Project,
    member: u64,
    key: Key,
}

fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::demo();
    let first = p.models[0].root;
    let second = p.add_model("Бюджет", Notation::Dfd).unwrap();
    p.add_block(second, Point::new(171., 102.), "Бухгалтер", 1001)
        .unwrap();
    p.db.put_file("plugin/local.dat", vec![4, 5, 6]).unwrap();
    let bytes = p.rsf().unwrap();
    let base = Project::from_rsf(&bytes).unwrap();
    let repo = Repository::init(&dir.path().join("repo"), "Общий проект", &bytes).unwrap();
    let (_, original) = repo.grant("Исходный редактор", Role::Editor).unwrap();
    let index = repo.path().join("team.json");
    let version = || {
        serde_json::from_slice::<serde_json::Value>(&fs::read(&index).unwrap()).unwrap()["format"]
            .clone()
    };
    assert_eq!(version(), 1);
    let g = repo.set_group(None, "Заказы", &[first]).unwrap();
    assert_eq!(version(), 2);
    assert_eq!(repo.models().unwrap().len(), 2);
    assert!(repo.info(&original).unwrap().groups.is_empty());
    let (member, key) = repo.grant_in("Михаил", Role::Editor, &[g.id]).unwrap();
    Setup {
        _dir: dir,
        repo,
        first,
        second,
        base,
        member: member.id,
        key,
    }
}

fn reject<T>(r: anyhow::Result<T>, problem: Problem) {
    let e = r.err().expect("ожидался отказ");
    assert_eq!(e.downcast_ref::<Problem>(), Some(&problem), "{e:?}");
}

#[test]
fn one_group_can_edit_move_decompose_add_and_delete_on_assigned_sheets() {
    let Setup {
        repo,
        first,
        second,
        base,
        key,
        ..
    } = &setup();
    let mut p = base.clone();
    let info = repo.info(key).unwrap();
    assert!(info.can_edit(p.model(*first).unwrap()) && !info.can_edit(p.model(*second).unwrap()));
    let mut rev = 1;
    let mut update = |p: &mut Project| {
        let data = p.rsf().unwrap();
        let baseline = Project::from_rsf(&repo.read(key, rev).unwrap()).unwrap();
        info.check_publication(&baseline, &data).unwrap();
        let saved = repo
            .publish(key, rev, "Изменение диаграммы", &data)
            .unwrap();
        rev += 1;
        assert_eq!(saved.number, rev);
        *p = Project::from_rsf(&repo.read(key, rev).unwrap()).unwrap();
        assert_eq!(p.model(*second), base.model(*second));
        assert_eq!(p.db.file("plugin/local.dat"), Some([4, 5, 6].as_slice()));
    };
    let child = p.page(*first).unwrap().blocks[0].id;
    p.page_mut(*first).unwrap().blocks[0].name = "Согласовать заказ".into();
    update(&mut p);
    p.page_mut(*first)
        .unwrap()
        .place(child, Rect::new(337., 172., 130., 86.));
    update(&mut p);
    let stage = p
        .add_block(child, Point::new(225., 338.), "Подготовить ответ", 3)
        .unwrap();
    update(&mut p);
    p.decompose(child, stage, Notation::Idef0).unwrap();
    p.add_block(stage, Point::new(403., 182.), "Проверить", 3)
        .unwrap();
    update(&mut p);
    p.connect(
        *first,
        End::Border(Side::Top, 0.3),
        End::Block(child, Side::Top, 0.25),
        "Новый сигнал",
    )
    .unwrap();
    update(&mut p);
    p.page_mut(*first).unwrap().arrows.pop();
    update(&mut p);
    p.model_mut(*first).unwrap().name = "Отгрузка".into();
    update(&mut p);
    assert_eq!(repo.verify().unwrap().versions, 8);
}

#[test]
fn outside_changes_never_reach_the_journal_even_when_mixed_with_an_allowed_edit() {
    let s = setup();
    let mut seed = s.base.clone();
    seed.page_mut(s.first).unwrap().blocks[0].name = "Разрешённое действие".into();
    let before = s.repo.usage().unwrap();
    for case in 0..6 {
        let mut p = seed.clone();
        match case {
            0 => p.page_mut(s.second).unwrap().blocks[0].name = "Изменение чужой модели".into(),
            1 => p.db.put_file("plugin/local.dat", vec![7, 8]).unwrap(),
            2 => {
                p.add_catalog("Каталог").unwrap();
            }
            3 => {
                p.add_model("Новая модель", Notation::Idef0).unwrap();
            }
            4 => {
                p.db.put_file("reports/extra.xml", b"<root/>".to_vec())
                    .unwrap()
            }
            _ => p.db.remove_file("plugin/local.dat").unwrap(),
        }
        let bytes = p.rsf().unwrap();
        reject(
            s.repo.publish(&s.key, 1, "Проверка", &bytes),
            Problem::Scope,
        );
        assert_eq!(s.repo.usage().unwrap(), before);
        assert_eq!(s.repo.info(&s.key).unwrap().head.number, 1);
    }
    assert!(
        s.repo
            .publish(&s.key, 1, "Разрешённое", &seed.rsf().unwrap())
            .is_ok()
    );
}

#[test]
fn groups_are_additive_reading_is_project_wide_and_role_is_independent() {
    let s = setup();
    let repo = &s.repo;
    assert!(repo.set_group(None, "ЗАКАЗЫ", &[s.first]).is_err());
    assert!(repo.set_group(None, "Нет модели", &[123456]).is_err());
    assert!(repo.assign(s.member, &[]).is_err());
    assert!(repo.assign(s.member, &[10]).is_err());
    assert!(
        repo.grant_in("Неизвестная группа", Role::Editor, &[99])
            .is_err()
    );
    let id = repo.set_group(None, "Бухгалтерия", &[s.second]).unwrap().id;
    let m = repo.assign(s.member, &[id, 1, id]).unwrap();
    assert_eq!(m.groups, [1, id]);
    assert_eq!(repo.groups().unwrap().len(), 2);
    let data = repo.read(&s.key, 1).unwrap();
    let mut p = Project::from_rsf(&data).unwrap();
    p.page_mut(s.second).unwrap().blocks[0].name = "Проверяющий".into();
    let next = p.rsf().unwrap();
    repo.change_role(s.member, Role::Viewer).unwrap();
    reject(
        repo.publish(&s.key, 1, "Не сейчас", &next),
        Problem::Permission,
    );
    assert_eq!(repo.read(&s.key, 1).unwrap(), data);
    repo.change_role(s.member, Role::Editor).unwrap();
    assert_eq!(
        repo.publish(&s.key, 1, "Проверить", &next).unwrap().number,
        2
    );
    repo.allow_all_models(s.member).unwrap();
    assert!(repo.info(&s.key).unwrap().groups.is_empty());
    p.db.put_file("plugin/local.dat", vec![7, 8]).unwrap();
    assert_eq!(
        repo.publish(&s.key, 2, "Общий доступ", &p.rsf().unwrap())
            .unwrap()
            .number,
        3
    );
}

#[test]
fn the_server_rechecks_membership_after_a_client_has_prepared_a_publication() {
    let s = setup();
    let server = Server::bind(s.repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
    let client = Client::new(&format!("http://{}", server.address()), s.key.clone()).unwrap();
    let first = client.info().unwrap();
    assert_eq!(first.groups.len(), 1);
    let mut p = client.open(&first.head).unwrap();
    p.page_mut(s.first).unwrap().blocks[0].name = "Проверить".into();
    let data = p.rsf().unwrap();
    first.check_publication(&s.base, &data).unwrap();
    s.repo.set_group(Some(1), "Финансы", &[s.second]).unwrap();
    reject(client.publish(1, "Проверить", &data), Problem::Scope);
    assert_eq!(client.info().unwrap().groups[0].name, "Финансы");
    s.repo.set_group(Some(1), "Логистика", &[s.first]).unwrap();
    assert_eq!(client.publish(1, "Заказ", &data).unwrap().number, 2);
    s.repo.revoke(s.member).unwrap();
    reject(client.info(), Problem::Authentication);
}

#[test]
fn backups_retain_scopes_without_restoring_credentials_and_v1_cannot_skip_a_group() {
    let s = setup();
    let backup = s._dir.path().join("copy");
    s.repo.backup(&backup).unwrap();
    let copy = Repository::open(&backup).unwrap();
    assert_eq!(copy.groups().unwrap(), s.repo.groups().unwrap());
    assert!(copy.members().unwrap().iter().all(|m| !m.active));
    reject(copy.info(&s.key), Problem::Authentication);
    let index = backup.join("team.json");
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&index).unwrap()).unwrap();
    for (field, val) in [
        ("format", serde_json::json!(1)),
        ("groups", serde_json::json!([])),
    ] {
        let mut invalid = saved.clone();
        invalid[field] = val;
        fs::write(&index, serde_json::to_vec(&invalid).unwrap()).unwrap();
        assert!(Repository::open(&backup).is_err());
    }
}

#[test]
fn retiring_the_last_model_in_a_group_never_restores_or_widens_access() {
    let s = setup();
    let (_, owner) = s.repo.grant("Владелец", Role::Editor).unwrap();
    let mut p = s.base.clone();
    let root = p.add_model("Приложение", Notation::Idef0).unwrap();
    let saved = p.rsf().unwrap();
    s.repo
        .publish(&owner, 1, "Добавлена модель", &saved)
        .unwrap();
    s.repo.set_group(Some(1), "Приложения", &[root]).unwrap();
    assert!(
        s.repo
            .info(&s.key)
            .unwrap()
            .can_edit(p.model(root).unwrap())
    );
    p.delete_model_entry(root).unwrap();
    s.repo
        .publish(&owner, 2, "Убрана модель", &p.rsf().unwrap())
        .unwrap();
    assert!(s.repo.groups().unwrap()[0].models.is_empty());
    s.repo
        .publish(&owner, 3, "Вернули старый снимок", &saved)
        .unwrap();
    let info = s.repo.info(&s.key).unwrap();
    let mut old = Project::from_rsf(&saved).unwrap();
    assert!(old.models.iter().all(|m| !info.can_edit(m)));
    old.model_mut(root).unwrap().name = "Отчётность".into();
    let data = old.rsf().unwrap();
    reject(
        s.repo
            .publish(&s.key, 4, "Требуется новое назначение", &data),
        Problem::Scope,
    );
    s.repo.set_group(Some(1), "Приложения", &[root]).unwrap();
    assert_eq!(
        s.repo
            .publish(&s.key, 4, "Разрешено", &data)
            .unwrap()
            .number,
        5
    );
}

#[test]
fn catalog_attachments_and_links_are_protected_during_diagram_edits() {
    let s = setup();
    let (_, owner) = s.repo.grant("Администратор", Role::Editor).unwrap();
    let mut p = s.base.clone();
    let q = p.add_catalog("Каталог документов").unwrap();
    let doc = p.add_item(q, -1, "Акт сверки").unwrap();
    let attr = p.add_column(q, "Документ", "File", -1).unwrap();
    p.db.attach_file(doc, attr, "Текст.txt", b"reference".to_vec())
        .unwrap();
    let stream = p.page(s.first).unwrap().arrows[0].stream;
    p.set_stream_items(stream, &[(doc, "актуален".into())], true)
        .unwrap();
    let data = p.rsf().unwrap();
    s.repo
        .publish(&owner, 1, "Вложение и связь", &data)
        .unwrap();
    let mut valid = Project::from_rsf(&data).unwrap();
    valid.page_mut(s.first).unwrap().blocks[0].name = "Сверка".into();
    for case in 0..2 {
        let mut bad = valid.clone();
        if case == 0 {
            bad.db
                .attach_file(doc, attr, "Текст.txt", b"other".to_vec())
                .unwrap();
        } else {
            bad.set_stream_items(stream, &[], false).unwrap();
        }
        reject(
            s.repo
                .publish(&s.key, 2, "Правка вне модели", &bad.rsf().unwrap()),
            Problem::Scope,
        );
    }
    assert_eq!(
        s.repo
            .publish(&s.key, 2, "Правка блока", &valid.rsf().unwrap())
            .unwrap()
            .number,
        3
    );
}

#[test]
fn a_journal_from_before_groups_preserves_its_existing_members() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("v1");
    let bytes = Project::demo().rsf().unwrap();
    let repo = Repository::init(&root, "Без групп", &bytes).unwrap();
    let (_, key) = repo.grant("Вера", Role::Editor).unwrap();
    let (_, other) = repo.grant("Павел", Role::Viewer).unwrap();
    let index = root.join("team.json");
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&index).unwrap()).unwrap();
    json.as_object_mut().unwrap().remove("groups");
    for account in json["users"].as_array_mut().unwrap() {
        account["member"].as_object_mut().unwrap().remove("groups");
    }
    fs::write(&index, serde_json::to_vec(&json).unwrap()).unwrap();
    let old = Repository::open(&root).unwrap();
    let mut p = Project::from_rsf(&bytes).unwrap();
    assert!(old.info(&key).unwrap().can_edit(&p.models[0]));
    assert!(!old.info(&other).unwrap().can_edit(&p.models[0]));
    p.add_catalog("Общий каталог").unwrap();
    assert_eq!(
        old.publish(&key, 1, "Общая правка", &p.rsf().unwrap())
            .unwrap()
            .number,
        2
    );
}

#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn legacy_schema_upgrade_is_reproduced_without_granting_catalog_access() {
    for file in [
        "ru/Пример модели.rsf",
        "ru/Model example.rsf",
        "en/Enterprise activity.rsf",
    ] {
        let data = fs::read(format!("../ramus/dest/doc/{file}")).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(&dir.path().join("repo"), "Архив", &data).unwrap();
        let root = repo.models().unwrap()[0].0.root;
        let g = repo.set_group(None, "Первая модель", &[root]).unwrap();
        let (_, key) = repo.grant_in("Михаил", Role::Editor, &[g.id]).unwrap();
        for rev in 1..=4 {
            let mut p = Project::from_rsf(&repo.read(&key, rev).unwrap()).unwrap();
            let block = p.page(root).unwrap().blocks[0].id;
            match rev {
                1 => p.page_mut(root).unwrap().blocks[0].name = "Согласовать заявку".into(),
                2 => {
                    let mut with_new = p.clone();
                    with_new
                        .add_block(block, Point::new(251., 143.), "Оформить", 3)
                        .unwrap();
                    let outgoing = with_new.rsf().unwrap();
                    repo.info(&key)
                        .unwrap()
                        .check_publication(&p, &outgoing)
                        .unwrap();
                    with_new.add_catalog("Новый справочник").unwrap();
                    reject(
                        repo.publish(&key, rev, "Посторонние правки", &with_new.rsf().unwrap()),
                        Problem::Scope,
                    );
                    p.page_mut(root)
                        .unwrap()
                        .place(block, Rect::new(337., 172., 130., 86.));
                }
                3 => p.page_mut(root).unwrap().status = 2,
                _ => p.page_mut(root).unwrap().blocks[0].name = "Вернуть инициатору".into(),
            }
            let bytes = p.rsf().unwrap();
            let saved = repo
                .publish(&key, rev, "Изменение диаграммы", &bytes)
                .unwrap();
            assert_eq!(saved.number, rev + 1);
            assert_eq!(repo.read(&key, rev + 1).unwrap(), bytes);
        }
        assert_eq!(repo.verify().unwrap().versions, 5);
    }
}

#[test]
fn shared_stream_name_requires_access_to_both_models_but_position_does_not() {
    let s = setup();
    let (_, owner) = s.repo.grant("Администратор", Role::Editor).unwrap();
    let mut p = s.base.clone();
    let arrow = p.page(s.first).unwrap().arrows[0].clone();
    let block = p.page(s.second).unwrap().blocks[0].id;
    let other = p
        .connect(
            s.second,
            End::Border(Side::Left, 0.5),
            End::Block(block, Side::Left, 0.5),
            &arrow.name,
        )
        .unwrap();
    p.page_mut(s.second)
        .unwrap()
        .arrows
        .iter_mut()
        .find(|e| e.id == other)
        .unwrap()
        .stream = arrow.stream;
    let data = p.rsf().unwrap();
    s.repo.publish(&owner, 1, "Общий поток", &data).unwrap();
    let mut p = Project::from_rsf(&data).unwrap();
    let id = p.page(s.first).unwrap().blocks[0].id;
    p.page_mut(s.first)
        .unwrap()
        .place(id, Rect::new(337., 172., 130., 86.));
    let moved = p.rsf().unwrap();
    assert_eq!(
        s.repo
            .publish(&s.key, 2, "Новая позиция", &moved)
            .unwrap()
            .number,
        3
    );
    let mut changed = Project::from_rsf(&moved).unwrap();
    changed.rename_stream(arrow.stream, "Исправленный общий поток");
    let edit = changed.rsf().unwrap();
    reject(
        s.repo.publish(&s.key, 3, "Общее имя", &edit),
        Problem::Scope,
    );
    s.repo
        .set_group(Some(1), "Общий поток", &[s.first, s.second])
        .unwrap();
    assert_eq!(
        s.repo
            .publish(&s.key, 3, "Исправили имя в двух моделях", &edit)
            .unwrap()
            .number,
        4
    );
}
