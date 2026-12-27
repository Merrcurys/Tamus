use std::{fs, path::Path};
use tamus::{
    Project,
    team::{Client, Problem, Repository, Role, Server},
};

fn project(size: usize) -> Project {
    let mut p = Project::demo();
    let mut data = vec![0; size];
    fastrand::Rng::with_seed(782).fill(&mut data);
    p.db.put_file("legacy/исходные данные.bin", data).unwrap();
    p
}
fn journal(path: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(path.join("team.json")).unwrap()).unwrap()
}
fn variants(p: &mut Project, n: usize) -> Vec<Vec<u8>> {
    (0..n)
        .map(|id| {
            p.models[0].author = format!("Проверка {id}");
            p.rsf().unwrap()
        })
        .collect()
}

#[test]
fn unchanged_attachments_are_reused_without_changing_client_bytes_or_model_groups() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("team");
    let mut p = project(48 * 1024);
    let versions = variants(&mut p, 5);
    let repo = Repository::init_compact(&root, "Заявки", &versions[0]).unwrap();
    let (_, key) = repo.grant("Анна", Role::Editor).unwrap();
    let server = Server::bind(repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
    let client = Client::new(&format!("http://{}", server.address()), key.clone()).unwrap();
    for (i, data) in versions.iter().enumerate().skip(1) {
        let saved = client.publish(i as u64, "Сверено", data).unwrap();
        assert_eq!(saved.bytes, data.len() as u64);
        assert_eq!(client.download(&saved).unwrap(), *data);
    }
    let sixth = client
        .publish(5, "Вернуться ко второй", &versions[1])
        .unwrap();
    assert_eq!(client.publish(6, "Повтор", &versions[1]).unwrap(), sixth);
    assert_eq!(client.download(&sixth).unwrap(), versions[1]);
    let group = repo.set_group(None, "Заказы", &[p.models[0].root]).unwrap();
    assert_eq!(repo.models().unwrap()[0].0.root, p.models[0].root);
    let (_, editor) = repo.grant_in("Михаил", Role::Editor, &[group.id]).unwrap();
    let mut changed = Project::from_rsf(&versions[1]).unwrap();
    changed.db.put_file("foreign.bin", vec![1, 2]).unwrap();
    let rejected = repo
        .publish(&editor, 6, "Другой файл", &changed.rsf().unwrap())
        .unwrap_err();
    assert_eq!(rejected.downcast_ref::<Problem>(), Some(&Problem::Scope));
    drop(server);
    let repo = Repository::open(&root).unwrap();
    let audit = repo.verify().unwrap();
    assert_eq!((audit.versions, audit.objects, audit.deltas), (6, 5, 4));
    assert!(audit.bytes < audit.original_bytes / 2);
    assert_eq!(repo.usage().unwrap().0, audit.bytes);
    let index = journal(&root);
    assert_eq!(index["format"], 3);
    for delta in index["packed"].as_object().unwrap().values() {
        assert_eq!(delta["base"], 1);
    }
    let full = t.path().join("полные");
    let unpacked = repo.backup_as(&full, false).unwrap();
    assert_eq!(journal(&full)["format"], 2);
    assert_eq!(unpacked.deltas, 0);
    assert_eq!(unpacked.bytes, audit.original_bytes);
    let restored = Repository::open(&full).unwrap();
    assert_eq!(restored.groups().unwrap(), vec![group]);
    assert!(restored.info(&key).is_err());
    let path = t.path().join("копия");
    assert_eq!(restored.backup_as(&path, true).unwrap(), audit);
    let compact = Repository::open(&path).unwrap();
    assert_eq!(compact.verify().unwrap(), audit);
    let (_, viewer) = compact.grant("Читатель", Role::Viewer).unwrap();
    for (i, data) in versions.iter().enumerate() {
        assert_eq!(compact.read(&viewer, i as u64 + 1).unwrap(), *data);
    }
    assert_eq!(repo.read(&key, 6).unwrap(), versions[1]);
    assert_eq!(repo.backup(&t.path().join("так же")).unwrap(), audit);
}

#[test]
fn quota_counts_encoded_snapshots_and_a_new_full_file_becomes_a_checkpoint() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("team");
    let mut p = project(550_000);
    let versions = variants(&mut p, 2);
    let repo = Repository::init_compact(&root, "Заявки", &versions[0]).unwrap();
    repo.set_quota(1).unwrap();
    let (_, editor) = repo.grant("Редактор", Role::Editor).unwrap();
    repo.publish(&editor, 1, "Малая правка", &versions[1])
        .unwrap();
    assert!(repo.usage().unwrap().0 < 1024 * 1024);
    assert!(repo.verify().unwrap().original_bytes > 1024 * 1024);
    let full = t.path().join("не поместится");
    assert!(repo.backup_as(&full, false).is_err());
    assert!(!full.exists());
    let mut data = vec![0; 550_000];
    fastrand::Rng::with_seed(491).fill(&mut data);
    p.db.put_file("legacy/исходные данные.bin", data).unwrap();
    let next = variants(&mut p, 2);
    let result = repo
        .publish(&editor, 2, "Новое вложение", &next[0])
        .unwrap_err();
    assert_eq!(result.downcast_ref::<Problem>(), Some(&Problem::Quota));
    assert_eq!(repo.info(&editor).unwrap().head.number, 2);
    repo.set_quota(3).unwrap();
    repo.publish(&editor, 2, "Новое вложение", &next[0])
        .unwrap();
    let last = repo.publish(&editor, 3, "Малая правка", &next[1]).unwrap();
    assert_eq!(journal(&root)["packed"][&last.sha256]["base"], 3);
    assert_eq!(repo.read(&editor, 4).unwrap(), next[1]);
    let audit = repo.verify().unwrap();
    assert_eq!(audit.deltas, 2);
    assert_eq!(
        repo.backup_as(&full, false).unwrap().bytes,
        audit.original_bytes
    );
    assert_eq!(journal(&full)["format"], 1);
    assert_eq!(
        Repository::open(&full).unwrap().verify().unwrap().objects,
        4
    );
}

#[test]
fn a_broken_delta_or_checkpoint_is_never_returned_or_copied() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("team");
    let versions = variants(&mut project(16384), 3);
    let repo = Repository::init_compact(&root, "Заявки", &versions[0]).unwrap();
    let (_, editor) = repo.grant("Редактор", Role::Editor).unwrap();
    let first = repo.info(&editor).unwrap().head;
    let second = repo.publish(&editor, 1, "Вторая", &versions[1]).unwrap();
    repo.publish(&editor, 2, "Третья", &versions[2]).unwrap();
    let folder = root.join("revisions");
    let delta = folder.join(format!("{}.1.tmd", second.sha256));
    let bytes = fs::read(&delta).unwrap();
    let copy = t.path().join("неполная");
    for i in [0, 4, 8, 12, 16, bytes.len() - 1] {
        let mut bad = bytes.clone();
        bad[i] ^= 0x80;
        fs::write(&delta, &bad).unwrap();
        assert!(repo.read(&editor, 2).is_err());
    }
    assert!(repo.backup(&copy).is_err());
    assert!(!copy.exists());
    assert_eq!(repo.read(&editor, 3).unwrap(), versions[2]);
    fs::write(&delta, &bytes).unwrap();
    let index = journal(&root);
    for base in [0, 2, 3, u64::MAX] {
        let mut bad = index.clone();
        bad["packed"][&second.sha256]["base"] = base.into();
        fs::write(root.join("team.json"), bad.to_string()).unwrap();
        assert!(Repository::open(&root).is_err());
    }
    fs::write(root.join("team.json"), index.to_string()).unwrap();
    let mut bad = versions[0].clone();
    bad[0] ^= 1;
    fs::write(folder.join(format!("{}.rsf", first.sha256)), bad).unwrap();
    assert!(repo.read(&editor, 3).is_err());
    assert!(repo.verify().is_err());
    assert!(Repository::open(&root).is_err());
    assert!(repo.backup(&copy).is_err());
    assert!(!copy.exists());
}

#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn legacy_projects_and_repeated_model_scoped_edits_restore_exactly() {
    for file in [
        "ru/Пример модели.rsf",
        "ru/Model example.rsf",
        "en/Enterprise activity.rsf",
    ] {
        let t = tempfile::tempdir().unwrap();
        let data = fs::read(format!("../ramus/dest/doc/{file}")).unwrap();
        let repo = Repository::init_compact(&t.path().join("team"), "Архив", &data).unwrap();
        let root = repo.models().unwrap()[0].0.root;
        let g = repo.set_group(None, "Модель", &[root]).unwrap();
        let (_, editor) = repo.grant_in("Михаил", Role::Editor, &[g.id]).unwrap();
        let mut originals = vec![data];
        for i in 1..=4 {
            let mut p = Project::from_rsf(originals.last().unwrap()).unwrap();
            p.page_mut(root).unwrap().blocks[0].name = format!("Оформить заявку {i}");
            let new = p.rsf().unwrap();
            let rev = repo.publish(&editor, i, "Новая подпись", &new).unwrap();
            assert_eq!(repo.read(&editor, rev.number).unwrap(), new);
            originals.push(new);
        }
        let audit = repo.verify().unwrap();
        assert!(audit.deltas >= 3, "{file}: {audit:?}");
        let full = t.path().join("архив");
        repo.backup_as(&full, false).unwrap();
        let copy = Repository::open(&full).unwrap();
        let (_, reader) = copy.grant("Архив", Role::Viewer).unwrap();
        for (i, original) in originals.iter().enumerate() {
            assert_eq!(&copy.read(&reader, i as u64 + 1).unwrap(), original);
        }
    }
}
