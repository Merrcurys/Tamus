use std::{
    fs,
    sync::{Arc, Barrier},
};
use tamus::{
    Project,
    team::{Client, Key, Repository, Role, Server},
};

#[test]
fn a_reader_can_change_only_their_own_key_without_modifying_roles_or_history() {
    let dir = tempfile::tempdir().unwrap();
    let p = Project::demo();
    let repo =
        Repository::init_compact(&dir.path().join("repo"), "План", &p.rsf().unwrap()).unwrap();
    let group = repo.set_group(None, "Модель", &[p.models[0].root]).unwrap();
    let (a, key) = repo.grant_in("Михаил", Role::Viewer, &[group.id]).unwrap();
    let (_, other) = repo.grant("Анна", Role::Editor).unwrap();
    let service = Server::bind(repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
    let client = Client::new(&format!("http://{}", service.address()), key.clone()).unwrap();
    let before = client.info().unwrap();
    let other_before = repo.info(&other).unwrap();
    let output = dir.path().join("personal.tamus-key");
    let occupied = dir.path().join("used.tamus-key");
    key.save(&occupied).unwrap();
    let contents = fs::read(&occupied).unwrap();
    for invalid in [
        occupied.clone(),
        dir.path().join("personal.rsf"),
        dir.path().join("missing/next.tamus-key"),
    ] {
        assert!(client.replace_key(&invalid).is_err());
        assert_eq!(client.info().unwrap(), before);
        assert_eq!(fs::read(&occupied).unwrap(), contents);
    }
    let (next, updated) = client.replace_key(&output).unwrap();
    assert_eq!(updated, before);
    assert_eq!(repo.info(&Key::read(&output).unwrap()).unwrap(), before);
    assert_eq!(next.info().unwrap(), before);
    assert_eq!(before.member, a);
    assert_eq!(repo.info(&other).unwrap(), other_before);
    assert!(client.info().is_err() && repo.info(&key).is_err());
    let unused = dir.path().join("extra.tamus-key");
    assert!(client.replace_key(&unused).is_err());
    assert!(!unused.exists());
    assert!(next.publish(1, "Нельзя", &p.rsf().unwrap()).is_err());
    assert_eq!(repo.verify().unwrap().versions, 1);
    repo.revoke(a.id).unwrap();
    assert!(next.replace_key(&unused).is_err());
    assert!(!unused.exists());
}

#[test]
fn concurrent_changes_accept_one_new_key_and_do_not_reactivate_the_old_one() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(
        &dir.path().join("repo"),
        "Отдел",
        &Project::demo().rsf().unwrap(),
    )
    .unwrap();
    let (_, old) = repo.grant("Мария", Role::Viewer).unwrap();
    let server = Server::bind(repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
    let client = Client::new(&format!("http://{}", server.address()), old.clone()).unwrap();
    let gate = Arc::new(Barrier::new(2));
    let outputs = ["one.tamus-key", "two.tamus-key"].map(|file| dir.path().join(file));
    let jobs = outputs.clone().map(|path| {
        let client = client.clone();
        let gate = gate.clone();
        std::thread::spawn(move || {
            gate.wait();
            client.replace_key(&path).is_ok()
        })
    });
    let count = jobs
        .into_iter()
        .map(|j| usize::from(j.join().unwrap()))
        .sum::<usize>();
    assert_eq!(count, 1);
    assert!(repo.info(&old).is_err());
    assert_eq!(
        outputs
            .iter()
            .filter_map(|path| Key::read(path).ok())
            .filter(|key| repo.info(key).is_ok())
            .count(),
        1
    );
    assert_eq!(repo.verify().unwrap().versions, 1);
}
