use std::{
    fs,
    sync::{Arc, Barrier},
};
use tamus::{
    Project,
    editing::Session,
    team::{Client, Repository, Role, Server},
};

fn changed(p: &Project, name: &str) -> Vec<u8> {
    let mut doc = Session::new(p.clone(), true);
    let id = doc.page_id();
    doc.edit("Процесс", |p| {
        p.page_mut(id).unwrap().blocks[0].name = name.to_owned();
        Ok(())
    })
    .unwrap();
    doc.project().rsf().unwrap()
}

#[test]
fn a_new_child_starts_at_the_reviewed_parent_and_has_its_own_numbered_history() {
    let dir = tempfile::tempdir().unwrap();
    let p = Project::demo();
    let initial = p.rsf().unwrap();
    let repo = Repository::init_compact(&dir.path().join("repo"), "План", &initial).unwrap();
    let (_, key) = repo.grant("Анна", Role::Editor).unwrap();
    let root = repo.branches(&key).unwrap();
    assert_eq!(root.len(), 1);
    assert_eq!(root[0].head, 1);
    assert!(root[0].parent.is_none());
    let first = changed(&p, "Первая версия плана");
    let second = changed(&p, "Дополнительный план");
    let last = changed(&p, "Новая главная");
    repo.publish(&key, 1, "Старт", &first).unwrap();
    assert!(repo.create_branch(&key, 0, 1, "Устарела").is_err());
    let a = repo.create_branch(&key, 0, 2, "Вариант А").unwrap();
    assert_eq!((a.id, a.head, a.parent, a.origin), (1, 1, Some(0), 2));
    assert_eq!(repo.branch_info(&key, a.id).unwrap().head.number, 1);
    assert_eq!(repo.read_branch(&key, a.id, 1).unwrap(), first);
    assert_eq!(repo.verify().unwrap().objects, 2);
    assert_eq!(
        repo.publish_branch(&key, a.id, 1, "Вариант", &second)
            .unwrap()
            .number,
        2
    );
    assert_eq!(repo.info(&key).unwrap().head.number, 2);
    assert_eq!(repo.administration().unwrap().revision, 2);
    assert_eq!(repo.read(&key, 2).unwrap(), first);
    let nested = repo.create_branch(&key, a.id, 2, "Вариант А2").unwrap();
    assert_eq!(nested.parent, Some(a.id));
    assert_eq!(repo.read_branch(&key, nested.id, 1).unwrap(), second);
    assert_eq!(repo.publish(&key, 2, "Главная", &last).unwrap().number, 3);
    assert!(
        repo.publish_branch(&key, a.id, 1, "Устарела", &last)
            .is_err()
    );
    assert_eq!(
        repo.publish_branch(&key, a.id, 2, "Вариант", &second)
            .unwrap()
            .number,
        2
    );
    assert_eq!(
        repo.publish_branch(&key, nested.id, 1, "Ещё вариант", &initial)
            .unwrap()
            .number,
        2
    );
    assert_eq!(repo.read_branch(&key, nested.id, 2).unwrap(), initial);
    assert_eq!(repo.read(&key, 3).unwrap(), last);
    assert_eq!(repo.read_branch(&key, a.id, 2).unwrap(), second);
    assert_eq!(repo.history(&key, None).unwrap().len(), 3);
    let rows = repo.branch_history(&key, a.id, None).unwrap();
    assert_eq!(rows.iter().map(|r| r.number).collect::<Vec<_>>(), [2, 1]);
    assert_eq!(repo.branch_history(&key, a.id, Some(2)).unwrap(), rows[1..]);
    assert_eq!(repo.branch_history(&key, nested.id, None).unwrap().len(), 2);
    assert_eq!(
        repo.branch_history(&key, nested.id, Some(1)).unwrap().len(),
        0
    );
    assert!(repo.read_branch(&key, nested.id, 3).is_err());
    let audit = repo.verify().unwrap();
    assert_eq!((audit.versions, audit.objects), (5, 4));
    let live = Repository::open(repo.path()).unwrap();
    assert_eq!(live.branches(&key).unwrap(), repo.branches(&key).unwrap());
    for compact in [true, false] {
        let dest = dir.path().join(format!("backup-{compact}"));
        let check = repo.backup_as(&dest, compact).unwrap();
        assert_eq!((check.versions, check.objects), (5, 4));
        let copy = Repository::open(&dest).unwrap();
        assert!(copy.info(&key).is_err());
        let (_, read) = copy.grant("Проверка", Role::Viewer).unwrap();
        assert_eq!(copy.branches(&read).unwrap(), repo.branches(&key).unwrap());
        assert_eq!(copy.read(&read, 3).unwrap(), last);
        assert_eq!(copy.read_branch(&read, nested.id, 1).unwrap(), second);
        assert_eq!(copy.read_branch(&read, a.id, 1).unwrap(), first);
        copy.verify().unwrap();
    }
}

#[test]
fn editing_a_branch_comment_keeps_versions_and_detects_a_stale_annotation() {
    let dir = tempfile::tempdir().unwrap();
    let data = Project::demo().rsf().unwrap();
    let repo = Repository::init(&dir.path().join("repo"), "План", &data).unwrap();
    let (_, key) = repo.grant("Анна", Role::Editor).unwrap();
    let root = repo.branches(&key).unwrap().remove(0);
    let updated = repo
        .edit_branch_comment(&key, &root, "Общая версия")
        .unwrap();
    assert_eq!(updated.generation, 2);
    assert!(
        repo.edit_branch_comment(&key, &root, "Вторая правка")
            .is_err()
    );
    assert_eq!(repo.branches(&key).unwrap(), [updated]);
    let b = repo.create_branch(&key, 0, 1, "Другая схема").unwrap();
    let server = Server::bind(repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
    let client = Client::new(&format!("http://{}", server.address()), key.clone()).unwrap();
    let other = client.activate_branch(b.id).unwrap();
    assert_eq!(other.branch_id(), 1);
    assert_eq!(client.branch_id(), 0);
    assert_eq!(other.branches().unwrap(), client.branches().unwrap());
    assert!(other.edit_branch_comment(1, "Первая\nВторая").is_err());
    let changed = other.edit_branch_comment(1, "Доработка").unwrap();
    assert_eq!(changed.generation, 2);
    assert_eq!(changed.reason, "Доработка");
    assert!(other.edit_branch_comment(1, "Старая").is_err());
    assert_eq!(other.branches().unwrap()[1], changed);
    assert_eq!(other.download(&other.info().unwrap().head).unwrap(), data);
    assert_eq!(repo.verify().unwrap().versions, 1);
    assert!(client.activate_branch(123).is_err());
}

#[test]
fn switching_never_changes_another_client_or_inherits_main_model_numbers_as_grants() {
    let dir = tempfile::tempdir().unwrap();
    let p = Project::demo();
    let data = p.rsf().unwrap();
    let repo = Repository::init(&dir.path().join("repo"), "Смена", &data).unwrap();
    let group = repo
        .set_group(None, "Мои модели", &[p.models[0].root])
        .unwrap();
    let (_, key) = repo.grant("Владелец", Role::Editor).unwrap();
    let (reader, v) = repo.grant("Читатель", Role::Viewer).unwrap();
    let (_, limited) = repo.grant_in("Михаил", Role::Editor, &[group.id]).unwrap();
    let server = Server::bind(repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
    let connect = |key| Client::new(&format!("http://{}", server.address()), key).unwrap();
    let main = connect(key);
    let child = main.create_branch(1, "Опыт").unwrap();
    let variant = main.activate_branch(child.id).unwrap();
    let from = changed(&p, "Процесс в варианте");
    variant.publish(1, "Мой вариант", &from).unwrap();
    assert_eq!(main.info().unwrap().head.number, 1);
    assert_eq!(main.history(None).unwrap().len(), 1);
    assert_eq!(variant.history(None).unwrap().len(), 2);
    assert_eq!(variant.info().unwrap().branch, 1);
    assert_eq!(
        variant.download(&variant.revision(1).unwrap()).unwrap(),
        data
    );
    assert_eq!(
        variant.download(&variant.revision(2).unwrap()).unwrap(),
        from
    );
    assert!(variant.publish(1, "Старая", &data).is_err());
    for client in [connect(v.clone()), connect(limited)] {
        assert!(client.create_branch(1, "Другое").is_err());
        let active = client.activate_branch(1).unwrap();
        assert_eq!(active.download(&active.info().unwrap().head).unwrap(), from);
        let info = active.info().unwrap();
        assert!(!info.can_edit(&p.models[0]));
        assert!(info.check_publication(&p, &data).is_err());
        assert!(active.publish(2, "Недоступно", &data).is_err());
        assert!(active.edit_branch_comment(1, "Другая").is_err());
        assert!(active.create_branch(2, "Другая").is_err());
    }
    assert_eq!(repo.groups().unwrap(), [group]);
    repo.revoke(reader.id).unwrap();
    assert!(connect(v).branches().is_err());
}

#[test]
fn concurrent_branches_can_publish_the_same_payload_without_charging_twice() {
    let dir = tempfile::tempdir().unwrap();
    let p = Project::demo();
    let repo =
        Repository::init_compact(&dir.path().join("repo"), "Смена", &p.rsf().unwrap()).unwrap();
    let (_, key) = repo.grant("Анна", Role::Editor).unwrap();
    let child = repo.create_branch(&key, 0, 1, "Филиал").unwrap();
    let data = changed(&p, "Изменение");
    let gate = Arc::new(Barrier::new(2));
    let jobs = [0, child.id].map(|id| {
        let repo = repo.clone();
        let key = key.clone();
        let data = data.clone();
        let gate = gate.clone();
        std::thread::spawn(move || {
            gate.wait();
            repo.publish_branch(&key, id, 1, "Изменение", &data)
                .unwrap()
        })
    });
    for j in jobs {
        assert_eq!(j.join().unwrap().number, 2)
    }
    let audit = repo.verify().unwrap();
    assert_eq!((audit.versions, audit.objects), (3, 2));
    assert_eq!(repo.read_branch(&key, 0, 2).unwrap(), data);
    assert_eq!(repo.read_branch(&key, 1, 2).unwrap(), data);
    let path = repo.path().join("team.json");
    let meta: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for change in ["cycle", "wrong-parent", "unreachable", "reuse", "downgrade"] {
        let mut next = meta.clone();
        match change {
            "cycle" => next["tracks"][1]["info"]["parent"] = 1.into(),
            "wrong-parent" => next["tracks"][1]["info"]["origin"] = 2.into(),
            "unreachable" => next["tracks"][0]["snapshots"][1] = 999999.into(),
            "reuse" => {
                next["tracks"][1]["snapshots"][1] = meta["tracks"][0]["snapshots"][1].clone()
            }
            _ => next["format"] = 5.into(),
        }
        fs::write(&path, serde_json::to_vec(&next).unwrap()).unwrap();
        assert!(Repository::open(repo.path()).is_err(), "{change}");
    }
}
