use std::{
    fs,
    path::Path,
    sync::{Arc, Barrier},
};
use tamus::{
    Project,
    team::{Key, Problem, Repository, Role},
};

fn data(title: &str) -> Vec<u8> {
    let mut p = Project::demo();
    p.models[0].author = title.into();
    p.rsf().unwrap()
}
fn create(path: &Path) -> Repository {
    Repository::init(&path.join("Проект"), "Заявка на ремонт", &data("База")).unwrap()
}
fn problem<T>(r: anyhow::Result<T>, expected: Problem) {
    let e = r.err().expect("ожидался отказ");
    assert_eq!(e.downcast_ref::<Problem>(), Some(&expected), "{e:?}");
}

#[test]
fn permissions_are_checked_on_every_use_and_secrets_stay_out_of_the_model() {
    let dir = tempfile::tempdir().unwrap();
    let repo = create(dir.path());
    assert!(Repository::init(repo.path(), "Чужой", &data("Другое")).is_err());
    let (a, reader) = repo.grant("Алиса", Role::Viewer).unwrap();
    let (_, editor) = repo.grant("Борис", Role::Editor).unwrap();
    assert!(repo.grant("  АЛИСА ", Role::Editor).is_err());
    let path = dir.path().join("Алиса.tamus-key");
    reader.save(&path).unwrap();
    assert!(editor.save(&path).is_err());
    let reader = Key::read(&path).unwrap();
    let index = fs::read_to_string(repo.path().join("team.json")).unwrap();
    let secret = fs::read_to_string(path).unwrap();
    assert!(!index.contains(secret.trim()));
    assert_eq!(repo.info(&reader).unwrap().member, a);
    problem(
        repo.publish(&reader, 1, "Редакция", &data("Заменить")),
        Problem::Permission,
    );
    assert_eq!(repo.info(&editor).unwrap().head.number, 1);
    repo.change_role(a.id, Role::Editor).unwrap();
    let new = data("Алиса");
    let r = repo
        .publish(&reader, 1, "Исправлена подпись", &new)
        .unwrap();
    assert_eq!(r.author, "Алиса");
    assert_eq!(r.number, 2);
    assert_eq!(repo.publish(&reader, 2, "Повтор", &new).unwrap(), r);
    repo.change_role(a.id, Role::Viewer).unwrap();
    problem(
        repo.publish(&reader, 2, "Черновик", &data("Алиса 2")),
        Problem::Permission,
    );
    assert_eq!(repo.read(&reader, 2).unwrap(), new);
    repo.revoke(a.id).unwrap();
    problem(repo.read(&reader, 1), Problem::Authentication);
    problem(repo.info(&reader), Problem::Authentication);
    problem(repo.history(&reader, None), Problem::Authentication);
    assert!(repo.change_role(a.id, Role::Editor).is_err());
    let (replacement, other) = repo.grant("Алиса", Role::Editor).unwrap();
    assert_ne!(replacement.id, a.id);
    assert_eq!(repo.info(&other).unwrap().head.number, 2);
    problem(repo.info(&reader), Problem::Authentication);
    let another = tempfile::tempdir().unwrap();
    problem(
        create(another.path()).info(&editor),
        Problem::Authentication,
    );
    assert!(Key::parse("tamus1.unknown.3").is_err());
}

#[test]
fn simultaneous_publications_do_not_discard_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let repo = create(dir.path());
    let (_, observer) = repo.grant("Наблюдатель", Role::Viewer).unwrap();
    let first = repo.read(&observer, 1).unwrap();
    let barrier = Arc::new(Barrier::new(3));
    let jobs = ["Пётр", "Дарья"].map(|name| {
        let local = Repository::open(repo.path()).unwrap();
        let (_, key) = repo.grant(name, Role::Editor).unwrap();
        let barrier = barrier.clone();
        let bytes = data(name);
        std::thread::spawn(move || {
            let info = local.info(&key).unwrap();
            barrier.wait();
            (
                local.publish(&key, info.head.number, "Готово", &bytes),
                bytes,
                key,
            )
        })
    });
    barrier.wait();
    let mut results = jobs.map(|t| t.join().unwrap());
    results.sort_by_key(|r| r.0.is_err());
    let [(accepted, version, _), (rejected, other, retry)] = results;
    let r = accepted.unwrap();
    assert_eq!(r.number, 2);
    problem(rejected, Problem::Conflict);
    assert_eq!(repo.read(&observer, 2).unwrap(), version);
    assert_eq!(repo.read(&observer, 1).unwrap(), first);
    let latest = repo.publish(&retry, 2, "Согласовано", &other).unwrap();
    assert_eq!(latest.number, 3);
    let reopened = Repository::open(repo.path()).unwrap();
    assert_eq!(reopened.read(&observer, 3).unwrap(), other);
    let history = reopened.history(&observer, None).unwrap();
    assert_eq!(history.len(), 3);
    assert_eq!(history[0], latest);
    assert_eq!(history[1], r);
    assert_eq!(reopened.history(&observer, Some(3)).unwrap(), &history[1..]);
    assert!(reopened.history(&observer, Some(1)).unwrap().is_empty());
    problem(reopened.read(&observer, u64::MAX), Problem::NotFound);
    problem(reopened.read(&observer, 0), Problem::NotFound);
}

#[test]
fn invalid_uploads_quota_and_damaged_objects_never_replace_the_head() {
    let dir = tempfile::tempdir().unwrap();
    let repo = create(dir.path());
    let (_, key) = repo.grant("Диспетчер", Role::Editor).unwrap();
    let before = repo.info(&key).unwrap().head;
    let original = repo.read(&key, 1).unwrap();
    repo.set_quota(1).unwrap();
    let mut p = Project::demo();
    let mut noise = vec![0; 1100000];
    fastrand::fill(&mut noise);
    p.db.put_file("attachment.bin", noise).unwrap();
    let bytes = p.rsf().unwrap();
    problem(
        repo.publish(&key, 1, "Добавлен файл", &bytes),
        Problem::Quota,
    );
    problem(repo.publish(&key, 1, "Не проект", b"PK."), Problem::Invalid);
    problem(
        repo.publish(&key, 1, "Перенос\nстроки", &original),
        Problem::Invalid,
    );
    assert_eq!(repo.info(&key).unwrap().head, before);
    assert_eq!(repo.usage().unwrap().0, before.bytes);
    assert_eq!(repo.read(&key, 1).unwrap(), original);
    repo.set_quota(2).unwrap();
    let second = repo.publish(&key, 1, "Добавлен файл", &bytes).unwrap();
    assert!(repo.set_quota(1).is_err());
    let used = repo.usage().unwrap().0;
    repo.publish(&key, 2, "Вернуться к исходному", &original)
        .unwrap();
    assert_eq!(repo.usage().unwrap().0, used);
    fs::write(
        repo.path()
            .join("revisions")
            .join(format!("{}.rsf", second.sha256)),
        b"broken",
    )
    .unwrap();
    problem(repo.read(&key, 2), Problem::Corrupt);
    assert_eq!(repo.read(&key, 3).unwrap(), original);
}

#[test]
fn http_clients_share_one_history_and_reject_outdated_changes() {
    use tamus::team::{Client, Server};
    let dir = tempfile::tempdir().unwrap();
    let repo = create(dir.path());
    let (a, alice) = repo.grant("Алиса", Role::Editor).unwrap();
    let (_, bob) = repo.grant("Борис", Role::Editor).unwrap();
    let (_, guest) = repo.grant("Совет", Role::Viewer).unwrap();
    let server = Server::bind(repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
    let url = format!("http://{}/", server.address());
    let alice = Client::new(&url, alice).unwrap();
    let bob = Client::new(&url, bob).unwrap();
    let guest = Client::new(&url, guest).unwrap();
    let first = alice.info().unwrap();
    assert_eq!(first.member, a);
    assert_eq!(first.title, "Заявка на ремонт");
    let own = bob.info().unwrap();
    assert_eq!(first.head, own.head);
    let mut copy = bob.open(&own.head).unwrap();
    let work = data("Алиса");
    let saved = alice.publish(first.head.number, "Готово ✓", &work).unwrap();
    assert_eq!(saved.message, "Готово ✓");
    assert_eq!(saved.author, "Алиса");
    assert_eq!(guest.download(&saved).unwrap(), work);
    problem(
        guest.publish(saved.number, "Подмена", &work),
        Problem::Permission,
    );
    copy.models[0].author = "Борис".into();
    let bytes = copy.rsf().unwrap();
    problem(
        bob.publish(own.head.number, "Другая запись", &bytes),
        Problem::Conflict,
    );
    problem(
        bob.publish(saved.number, "Не проект", b"1234"),
        Problem::Invalid,
    );
    assert_eq!(guest.info().unwrap().head, saved);
    let other = bob.open(&saved).unwrap();
    assert!(!copy.compare(&other).unwrap().changes.is_empty());
    assert_eq!(
        bob.history(Some(saved.number)).unwrap(),
        vec![first.head.clone()]
    );
    assert_eq!(bob.revision(1).unwrap(), first.head);
    assert_eq!(bob.revision(2).unwrap(), saved);
    problem(bob.revision(3), Problem::NotFound);
    let again = bob.publish(saved.number, "После сверки", &bytes).unwrap();
    assert_eq!(again.number, 3);
    assert_eq!(guest.open(&again).unwrap().models[0].author, "Борис");
    repo.revoke(a.id).unwrap();
    problem(alice.info(), Problem::Authentication);
    problem(alice.download(&first.head), Problem::Authentication);
    problem(
        alice.publish(again.number, "Закрыто", &work),
        Problem::Authentication,
    );
    let mut fake = again.clone();
    fake.sha256 = String::from_utf8(vec![b'0'; 64]).unwrap();
    problem(guest.download(&fake), Problem::Corrupt);
    assert_eq!(guest.history(None).unwrap().len(), 3);
}

#[test]
fn server_requires_local_binding_and_client_rejects_plaintext_and_secrets_in_urls() {
    use tamus::team::{Client, Server};
    let dir = tempfile::tempdir().unwrap();
    let repo = create(dir.path());
    let (_, token) = repo.grant("Анна", Role::Viewer).unwrap();
    assert!(Server::bind(repo, "0.0.0.0:0".parse().unwrap()).is_err());
    for address in [
        "http://example.test/",
        "https://user:pass@example.test",
        "https://example.test/#name",
        "file:///tmp/f",
        "https://example.test/?token=oops",
        "http://127.0.0.1.example.test",
        "http://[::]",
    ] {
        assert!(Client::new(address, token.clone()).is_err(), "{address}");
    }
    for address in [
        "http://127.0.0.1:7452",
        "http://[::1]:8877",
        "https://example.test/projects/design",
    ] {
        assert_eq!(
            Client::new(address, token.clone()).unwrap().endpoint(),
            address
        );
    }
    assert_eq!(
        Client::new("http://localhost:9000/", token)
            .unwrap()
            .endpoint(),
        "http://127.0.0.1:9000"
    );
}

#[test]
fn backup_is_verified_at_a_fixed_version_without_reviving_old_keys() {
    let dir = tempfile::tempdir().unwrap();
    let repo = create(dir.path());
    let path = dir.path().join("Резерв.tamus-server");
    let (a, key) = repo.grant("Анна", Role::Editor).unwrap();
    let one = repo.read(&key, 1).unwrap();
    let two = data("Новая");
    repo.publish(&key, 1, "Публикация", &two).unwrap();
    repo.publish(&key, 2, "Вернуться", &one).unwrap();
    let audit = repo.backup(&path).unwrap();
    assert_eq!(audit.versions, 3);
    assert_eq!(audit.objects, 2);
    assert_eq!(audit.bytes, (one.len() + two.len()) as u64);
    assert_eq!(repo.verify().unwrap(), audit);
    assert!(repo.backup(&path).is_err());
    assert!(repo.backup(&repo.path().join("test")).is_err());
    repo.publish(&key, 3, "После копирования", &two).unwrap();
    let backup = Repository::open(&path).unwrap();
    assert_eq!(backup.verify().unwrap(), audit);
    problem(backup.read(&key, 1), Problem::Authentication);
    assert!(backup.members().unwrap().iter().all(|m| !m.active));
    let (m, k) = backup.grant("Анна", Role::Editor).unwrap();
    assert_ne!(m.id, a.id);
    assert_eq!(backup.read(&k, 2).unwrap(), two);
    assert_eq!(backup.read(&k, 3).unwrap(), one);
    let r = backup
        .publish(&k, 3, "Снова в работе", &data("После восстановления"))
        .unwrap();
    assert_eq!(r.number, 4);
    assert_eq!(repo.read(&key, 4).unwrap(), two);
    problem(repo.info(&k), Problem::Authentication);
}

#[test]
fn offline_verification_finds_corruption_in_old_versions_and_does_not_finish_backup() {
    let dir = tempfile::tempdir().unwrap();
    let repo = create(dir.path());
    let (_, key) = repo.grant("Редактор", Role::Editor).unwrap();
    let old = repo.info(&key).unwrap().head;
    let new = data("Последняя");
    repo.publish(&key, 1, "Вторая", &new).unwrap();
    fs::write(
        repo.path()
            .join("revisions")
            .join(format!("{}.rsf", old.sha256)),
        b"bad",
    )
    .unwrap();
    let reopened = Repository::open(repo.path()).unwrap();
    assert_eq!(reopened.read(&key, 2).unwrap(), new);
    let err = reopened.verify().unwrap_err().to_string();
    assert!(err.contains("№1"), "{err}");
    let dest = dir.path().join("backup");
    assert!(reopened.backup(&dest).is_err());
    assert!(!dest.exists());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn rejected_large_uploads_report_the_server_decision_before_transmitting_the_project() {
    use tamus::team::{Client, Server};
    let dir = tempfile::tempdir().unwrap();
    let repo = create(dir.path());
    let (_, first) = repo.grant("Нина", Role::Editor).unwrap();
    let (_, second) = repo.grant("Олег", Role::Editor).unwrap();
    let (reader_id, viewer) = repo.grant("Отдел", Role::Viewer).unwrap();
    let server = Server::bind(repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
    let url = format!("http://{}", server.address());
    let writer = Client::new(&url, first).unwrap();
    let late = Client::new(&url, second).unwrap();
    let reader = Client::new(&url, viewer).unwrap();
    let changed = data("Нина");
    let new = writer.publish(1, "Согласовано", &changed).unwrap();
    let mut p = Project::demo();
    let mut attachment = vec![0; 2 * 1024 * 1024];
    fastrand::Rng::with_seed(1671).fill(&mut attachment);
    p.db.put_file("legacy/Акт.bin", attachment).unwrap();
    let large = p.rsf().unwrap();
    assert!(large.len() > 2 * 1024 * 1024);
    for _ in 0..3 {
        problem(late.publish(1, "Устарело", &large), Problem::Conflict);
        problem(reader.publish(2, "Нельзя", &large), Problem::Permission);
    }
    repo.revoke(reader_id.id).unwrap();
    problem(
        reader.publish(2, "Закрыт доступ", &large),
        Problem::Authentication,
    );
    assert_eq!(late.info().unwrap().head, new);
    assert_eq!(late.download(&new).unwrap(), changed);
    let next = late.publish(2, "Вложение", &large).unwrap();
    assert_eq!(next.number, 3);
    assert_eq!(writer.download(&next).unwrap(), large);
}

#[test]
fn three_copy_review_checks_the_second_download_and_never_leaves_a_partial_archive() {
    use tamus::team::{Client, Server};
    let d = tempfile::tempdir().unwrap();
    let repo = create(d.path());
    let server = Server::bind(repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
    let (member, key) = repo.grant("Анна", Role::Editor).unwrap();
    let first = repo.info(&key).unwrap().head;
    let last = repo.publish(&key, 1, "Версия", &data("Финал")).unwrap();
    let client = Client::new(&format!("http://{}", server.address()), key).unwrap();
    let local = data("Изменения");
    let path = d.path().join("Сверка.zip");
    let bad = |a, b, bytes: &[u8]| {
        assert!(client.write_review(a, bytes, b, &path).is_err());
        assert!(!path.exists());
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
    };
    bad(&first, &first, &local);
    bad(&last, &first, &local);
    bad(&first, &last, b"not RSF");
    let mut broken = last.clone();
    broken.sha256 = "0".repeat(64);
    bad(&first, &broken, &local);
    assert!(
        client
            .write_review(&first, &local, &last, &path.with_extension("rsf"))
            .is_err()
    );
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
    repo.revoke(member.id).unwrap();
    bad(&first, &last, &local);
}

#[test]
fn team_review_cli_checks_the_chosen_branch_and_preserves_every_rsf_and_existing_zip() {
    use sha2::{Digest, Sha256};
    use std::{io::Read, process::Command};
    use tamus::team::Server;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let base = data("Снимок");
    let repo = Repository::init_compact(&dir.join("Общее"), "Сверка", &base).unwrap();
    let server = Server::bind(repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
    let address = format!("http://{}", server.address());
    let (_, editor) = repo.grant("Контрольный редактор", Role::Editor).unwrap();
    let (_, reader) = repo.grant("Только читаю", Role::Viewer).unwrap();
    let key = dir.join("участник.tamus-key");
    reader.save(&key).unwrap();
    let branch = repo.create_branch(&editor, 0, 1, "Другая ветка").unwrap();
    let remote = data("Проверить");
    repo.publish_branch(&editor, branch.id, 1, "Приватный комментарий", &remote)
        .unwrap();
    repo.publish_branch(&editor, branch.id, 2, "Следующая", &data("Новая"))
        .unwrap();
    repo.publish(&editor, 1, "Главная", &data("Другой вариант"))
        .unwrap();
    let source = dir.join("Мой проект.rsf");
    let local = data("Уточнить");
    fs::write(&source, &local).unwrap();
    let output = dir.join("Сверка.ZIP");
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_tamus"))
            .args(["team", "--server", &address, "--key"])
            .arg(&key)
            .args(["--branch", &branch.id.to_string(), "--json", "review"])
            .arg(&source)
            .arg(&output)
            .args(["--base", "1", "--revision", "2"])
            .output()
            .unwrap()
    };
    let result = run();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let summary: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(
        summary,
        serde_json::json!({"branch":branch.id,"base":1,"remote":2})
    );
    let bytes = fs::read(&output).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    assert_eq!(zip.len(), 5);
    let mut sums = String::new();
    for (name, expected) in [
        ("base.rsf", &base),
        ("local.rsf", &local),
        ("remote.rsf", &remote),
    ] {
        let mut copy = Vec::new();
        zip.by_name(name).unwrap().read_to_end(&mut copy).unwrap();
        assert_eq!(&copy, expected);
        sums.push_str(&format!("{:x}  {name}\n", Sha256::digest(&copy)));
    }
    let mut checks = String::new();
    zip.by_name("SHA256SUMS")
        .unwrap()
        .read_to_string(&mut checks)
        .unwrap();
    assert_eq!(checks, sums);
    let mut guide = String::new();
    zip.by_name("README.txt")
        .unwrap()
        .read_to_string(&mut guide)
        .unwrap();
    assert!(guide.contains(&format!("Ветка №{}", branch.id)) && guide.contains("сервера №2"));
    for text in [
        "Приватный комментарий",
        "Только читаю",
        "Контрольный редактор",
        &address,
        source.to_str().unwrap(),
        key.to_str().unwrap(),
    ] {
        assert!(!guide.contains(text));
    }
    assert!(!run().status.success());
    assert_eq!(fs::read(&output).unwrap(), bytes);
    assert_eq!(fs::read(&source).unwrap(), local);
    assert_eq!(repo.branch_info(&editor, branch.id).unwrap().head.number, 3);
    assert_eq!(repo.info(&editor).unwrap().head.number, 2);
}
