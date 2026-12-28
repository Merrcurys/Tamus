use super::*;

fn finish(d: &mut Desk) {
    let timeout = Instant::now() + Duration::from_secs(30);
    while d.worker.is_some() {
        d.poll();
        assert!(Instant::now() < timeout, "Ответ сервера не получен");
        std::thread::yield_now();
    }
}

#[test]
fn administrator_changes_permissions_only_after_review_and_waits_for_the_host() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("Проект");
    let server = example(&path, &Project::demo());
    let ctx = Context::default();
    let mut e = Editor::new(Preferences::default());
    e.open_admin();
    let Some(Dialog::Admin(mut d)) = e.dialog.take() else {
        panic!()
    };
    assert!(d.folder.is_empty());
    d.folder = path.display().to_string();
    d.begin(&ctx, None);
    assert!(!d.guard());
    finish(&mut d);
    assert!(d.error.is_empty(), "{}", d.error);
    let data = d.data.as_ref().unwrap().clone();
    let member = &data.snapshot.members[1];
    let mut draft = Draft::member(Some(member));
    assert_eq!(draft.form.role, Role::Viewer);
    draft.form.role = Role::Editor;
    assert!(draft.prepare(&data.snapshot).is_err());
    draft.form.groups.insert(data.snapshot.groups[0].id);
    let q = draft.prepare(&data.snapshot).unwrap();
    d.start(draft);
    d.question = Some(q);
    assert_eq!(server.members().unwrap()[1].role, Role::Viewer);
    assert!(d.guard());
    assert!(d.question.is_none() && d.draft.is_some());
    let Question::Apply { edit, .. } = d.draft.as_ref().unwrap().prepare(&data.snapshot).unwrap()
    else {
        panic!()
    };
    d.begin(&ctx, Some(edit));
    assert!(d.guard());
    finish(&mut d);
    assert!(
        d.error.is_empty() && !d.message.is_empty() && d.draft.is_none(),
        "{}",
        d.error
    );
    let member = &server.members().unwrap()[1];
    assert_eq!(member.role, Role::Editor);
    assert_eq!(member.groups, [1]);
    assert_eq!(d.data.as_ref().unwrap().snapshot.members[1], *member);
    assert!(!d.guard());
}

#[test]
fn a_new_editor_requires_an_explicit_scope_and_an_unused_key_path() {
    let temp = tempfile::tempdir().unwrap();
    let server = example(&temp.path().join("team"), &Project::demo());
    let snap = server.administration().unwrap();
    let key = temp.path().join("p.tamus-key");
    let mut user = Draft::member(None);
    assert_eq!(user.form.role, Role::Viewer);
    assert!(user.prepare(&snap).is_err());
    user.form.name = "Пётр".into();
    user.form.output = "relative.tamus-key".into();
    assert!(user.prepare(&snap).is_err());
    user.form.output = key.display().to_string();
    assert!(user.prepare(&snap).is_ok());
    user.form.role = Role::Editor;
    assert!(user.prepare(&snap).is_err());
    user.form.whole = true;
    let Question::Apply {
        edit, description, ..
    } = user.prepare(&snap).unwrap()
    else {
        panic!()
    };
    assert!(description.contains("всего проекта"));
    assert!(!key.exists());
    server.manage_access(&snap, edit).unwrap();
    let key = tamus::team::Key::read(&key).unwrap();
    let info = server.info(&key).unwrap();
    assert!(info.groups.is_empty() && info.member.role == Role::Editor);
}

#[test]
fn changes_to_a_group_can_be_cancelled_and_stale_reviews_keep_the_draft() {
    let temp = tempfile::tempdir().unwrap();
    let server = example(&temp.path().join("team"), &Project::demo());
    let data = Arc::new(ViewData::fetch(server.clone()).unwrap());
    let mut desk = Desk {
        data: Some(data.clone()),
        ..Default::default()
    };
    let mut group = Draft::group(data.snapshot.groups.first());
    group.form.name = "Новая".to_owned();
    group.form.models.clear();
    assert!(group.prepare(&data.snapshot).is_err());
    group.form.models.insert(data.snapshot.models[0].0.root);
    let Question::Apply {
        edit, description, ..
    } = group.prepare(&data.snapshot).unwrap()
    else {
        panic!()
    };
    assert!(description.contains("участников  ·  1"));
    desk.start(group);
    assert!(desk.guard() && matches!(desk.question, Some(Question::Discard)));
    assert!(desk.guard() && desk.draft.as_ref().unwrap().dirty());
    server.revoke(1).unwrap();
    desk.begin(&Context::default(), Some(edit));
    finish(&mut desk);
    assert!(desk.error.contains("изменились"));
    assert!(desk.draft.as_ref().unwrap().dirty());
    assert_ne!(server.groups().unwrap()[0].name, "Новая");
}

#[test]
fn inviting_from_an_inactive_profile_reviews_group_rights_and_creates_a_new_identity() {
    let temp = tempfile::tempdir().unwrap();
    let project = Project::demo();
    let path = temp.path().join("Новый сервер");
    let server = example(&path, &project);
    let ctx = Context::default();
    for m in server.members().unwrap() {
        server.revoke(m.id).unwrap();
    }
    let mut editor = Editor::new(Preferences::default());
    editor.open_migrated_team(&ctx, &path);
    let Some(Dialog::Admin(mut desk)) = editor.dialog.take() else {
        panic!()
    };
    finish(&mut desk);
    assert!(desk.retired);
    let data = desk.data.as_ref().unwrap();
    let snap = &data.snapshot;
    let whole = Draft::by_example(snap.members.last().unwrap());
    assert_eq!(whole.id, None);
    assert!(!whole.form.whole);
    assert_eq!(whole.form.role, Role::Viewer);
    let old = &snap.members[0];
    let mut restricted = Draft::by_example(old);
    assert_eq!(
        restricted.form.groups.iter().copied().collect::<Vec<_>>(),
        old.groups
    );
    assert_eq!(restricted.form.role, Role::Editor);
    assert!(!restricted.form.whole);
    let output = temp.path().join("Первый.tamus-key");
    restricted.form.output = output.display().to_string();
    let Question::Apply {
        edit, description, ..
    } = restricted.prepare(snap).unwrap()
    else {
        panic!()
    };
    assert!(matches!(edit, AccessEdit::Add { .. }));
    assert!(description.contains(&snap.groups[0].name));
    assert!(!output.exists());
    server.manage_access(snap, edit).unwrap();
    let info = server
        .info(&tamus::team::Key::read(&output).unwrap())
        .unwrap();
    assert_ne!(info.member.id, old.id);
    assert_eq!(info.member.groups, old.groups);
    assert!(!server.members().unwrap()[0].active);
}
