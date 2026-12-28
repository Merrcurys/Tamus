use std::{fs, path::Path};
use tamus::{
    Project,
    team::{AccessEdit, AccessScope, Key, Repository, Role},
};

fn project(root: &Path) -> Repository {
    let mut p = Project::demo();
    p.add_catalog("Этапы").unwrap();
    Repository::init_compact(&root.join("team"), "Разработка", &p.rsf().unwrap()).unwrap()
}
#[test]
fn desktop_admin_issues_a_key_changes_scopes_and_roles_together_then_revokes_access() {
    let dir = tempfile::tempdir().unwrap();
    let repo = project(dir.path());
    let path = dir.path().join("first.tamus-key");
    let next = dir.path().join("second.tamus-key");
    let view = repo.administration().unwrap();
    let a = view.catalogs.last().unwrap().0;
    repo.manage_access(
        &view,
        AccessEdit::Group {
            id: None,
            name: "Группа".into(),
            models: vec![view.models[0].0.root],
            catalogs: vec![a],
        },
    )
    .unwrap();
    let view = repo.administration().unwrap();
    let id = view.groups[0].id;
    repo.manage_access(
        &view,
        AccessEdit::Add {
            name: "Мария".into(),
            role: Role::Viewer,
            scope: AccessScope::WholeProject,
            output: path.clone(),
        },
    )
    .unwrap();
    let first = Key::read(&path).unwrap();
    let user = repo.info(&first).unwrap().member;
    assert_eq!(user.role, Role::Viewer);
    let view = repo.administration().unwrap();
    let edit = |groups| AccessEdit::Update {
        member: user.id,
        name: "Мария К.".into(),
        role: Role::Editor,
        scope: AccessScope::Groups(groups),
    };
    assert!(repo.manage_access(&view, edit(vec![])).is_err());
    assert!(repo.manage_access(&view, edit(vec![9999])).is_err());
    assert_eq!(repo.info(&first).unwrap().member, user);
    repo.manage_access(&view, edit(vec![id])).unwrap();
    let info = repo.info(&first).unwrap();
    assert_eq!(info.member.role, Role::Editor);
    assert_eq!(info.member.name, "Мария К.");
    assert_eq!(info.groups[0].catalogs, [a]);
    let view = repo.administration().unwrap();
    repo.manage_access(
        &view,
        AccessEdit::Reissue {
            member: user.id,
            output: next.clone(),
        },
    )
    .unwrap();
    let second = Key::read(&next).unwrap();
    assert!(repo.info(&first).is_err());
    assert_eq!(repo.info(&second).unwrap(), info);
    assert!(
        repo.manage_access(&view, AccessEdit::Revoke(user.id))
            .is_err()
    );
    let view = repo.administration().unwrap();
    repo.manage_access(&view, AccessEdit::Revoke(user.id))
        .unwrap();
    assert!(repo.info(&second).is_err());
    assert_eq!(repo.verify().unwrap().versions, 1);
    assert!(!repo.administration().unwrap().members[0].active);
    let index = fs::read_to_string(repo.path().join("team.json")).unwrap();
    for file in [path, next] {
        assert!(!index.contains(fs::read_to_string(file).unwrap().trim()));
    }
}

#[test]
fn a_concurrent_grant_or_different_project_requires_a_new_review() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let repo = project(a.path());
    let other = project(b.path());
    let view = repo.administration().unwrap();
    let key = a.path().join("manual.tamus-key");
    let grant = || AccessEdit::Add {
        name: "Наташа".into(),
        role: Role::Editor,
        scope: AccessScope::WholeProject,
        output: key.clone(),
    };
    assert!(other.manage_access(&view, grant()).is_err());
    let (anna, _) = repo.grant("Анна", Role::Viewer).unwrap();
    assert!(repo.manage_access(&view, grant()).is_err());
    assert!(!key.exists());
    let current = repo.administration().unwrap();
    repo.change_role(anna.id, Role::Editor).unwrap();
    assert!(
        repo.manage_access(&current, AccessEdit::Revoke(anna.id))
            .is_err()
    );
    assert_eq!(repo.members().unwrap().len(), 1);
    assert!(repo.members().unwrap()[0].active);
    assert!(other.members().unwrap().is_empty());
}
#[test]
fn failed_key_creation_neither_leaves_a_phantom_member_nor_invalidates_a_working_key() {
    let dir = tempfile::tempdir().unwrap();
    let repo = project(dir.path());
    let file = dir.path().join("key.tamus-key");
    let m = repo
        .grant_to_file("Олег", Role::Viewer, &[], &file)
        .unwrap();
    let key = Key::read(&file).unwrap();
    let bytes = fs::read(&file).unwrap();
    let before = fs::read(repo.path().join("team.json")).unwrap();
    let view = repo.administration().unwrap();
    for path in [
        file.clone(),
        dir.path().join("key.rsf"),
        repo.path().join("wrong.tamus-key"),
        dir.path().join("missing/other.tamus-key"),
    ] {
        assert!(
            repo.grant_to_file("Дубликат", Role::Editor, &[], &path)
                .is_err()
        );
        assert!(
            repo.manage_access(
                &view,
                AccessEdit::Reissue {
                    member: m.id,
                    output: path
                }
            )
            .is_err()
        );
        assert_eq!(repo.info(&key).unwrap().member, m);
        assert_eq!(fs::read(&file).unwrap(), bytes);
        assert_eq!(fs::read(repo.path().join("team.json")).unwrap(), before);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o077, 0);
    }
}

#[test]
fn removing_a_group_never_expands_a_grant_and_never_reuses_ids() {
    let dir = tempfile::tempdir().unwrap();
    let repo = project(dir.path());
    let start = repo.administration().unwrap();
    let root = start.models[0].0.root;
    let a = repo.set_group(None, "Первая", &[root]).unwrap();
    let b = repo.set_group(None, "Вторая", &[root]).unwrap();
    let c = repo.set_group(None, "Третья", &[root]).unwrap();
    let (anna, ka) = repo.grant_in("Анна", Role::Editor, &[a.id]).unwrap();
    let (_, kb) = repo.grant_in("Иван", Role::Editor, &[b.id]).unwrap();
    let view = repo.administration().unwrap();
    assert!(
        repo.manage_access(&view, AccessEdit::RemoveGroup(a.id))
            .is_err()
    );
    assert_eq!(repo.info(&ka).unwrap().groups, std::slice::from_ref(&a));
    repo.revoke(anna.id).unwrap();
    let remove = |n| {
        repo.manage_access(&repo.administration().unwrap(), AccessEdit::RemoveGroup(n))
            .unwrap()
    };
    remove(a.id);
    remove(c.id);
    assert_eq!(repo.info(&kb).unwrap().groups, std::slice::from_ref(&b));
    let d = repo
        .set_group_scope(None, "Первая", &[], &[start.catalogs[0].0])
        .unwrap();
    assert_eq!(d.id, c.id + 1);
    assert!(repo.set_group(Some(a.id), "Первая", &[root]).is_err());
    assert!(repo.grant_in("Анна", Role::Editor, &[c.id]).is_err());
    let mut renamed = b;
    renamed.name = "Новая".to_owned();
    assert_eq!(
        repo.set_group(Some(renamed.id), &renamed.name, &[root])
            .unwrap(),
        renamed
    );
    assert_eq!(repo.info(&kb).unwrap().groups, [renamed]);
    let reopened = Repository::open(repo.path()).unwrap();
    assert_eq!(reopened.info(&kb).unwrap(), repo.info(&kb).unwrap());
    assert_eq!(reopened.verify().unwrap().versions, 1);
    for compact in [true, false] {
        let destination = dir.path().join(format!("backup-{compact}"));
        repo.backup_as(&destination, compact).unwrap();
        let other = Repository::open(&destination).unwrap();
        assert_eq!(other.groups().unwrap(), repo.groups().unwrap());
        assert!(other.info(&kb).is_err());
        assert_eq!(
            other.set_group(None, "Дополнительно", &[root]).unwrap().id,
            d.id + 1
        );
        assert!(other.grant_in("Тест", Role::Editor, &[a.id]).is_err());
        other.verify().unwrap();
    }
}
