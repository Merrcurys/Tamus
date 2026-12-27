//! A collaborator may have a plugin that Tamus cannot interpret. Preserve
//! the original XML in a one-sided change. Never blend two incompatible edits.
#[path = "support/review.rs"]
mod review;
use review::plugin;
use tamus::{
    Project,
    merge::{Choices, Outcome, Pick, prepare},
};

fn blocked(base: &Project, first: &Project, second: &Project) {
    for (a, b) in [(first, second), (second, first)] {
        let message = match prepare(base, a, b, &Choices::new()) {
            Err(err) => format!("{err:#}"),
            Ok(_) => panic!("Нельзя смешивать изменения неизвестной таблицы"),
        };
        assert!(message.contains("review_log"), "{message}");
    }
}

#[test]
fn an_unknown_table_never_loses_a_column_type_change_during_a_concurrent_value_edit() {
    let base = plugin(&Project::demo(), "VARCHAR", "7");
    let mine = plugin(&base, "BIGINT", "7");
    let other = plugin(&base, "VARCHAR", "Согласовано");
    blocked(&base, &mine, &other);
    let text = plugin(&base, "VARCHAR", "8");
    let number = plugin(&base, "BIGINT", "8");
    blocked(&base, &text, &number);
}

#[test]
fn adjacent_swaps_and_a_shared_name_conflict_are_independent_of_plugin_data() {
    let mut p = Project::demo();
    let q = p.add_catalog("Этапы").unwrap();
    let a = p.add_item(q, -1, "Проверить").unwrap();
    let b = p.add_item(q, -1, "Согласовать").unwrap();
    let c = p.add_item(q, -1, "Отправить").unwrap();
    let base = plugin(&p, "VARCHAR", "Черновик");
    let (mut mine, mut other) = (base.clone(), base.clone());
    let root = base.models[0].root;
    mine.page_mut(root).unwrap().blocks[0].name = "Согласовать смету".into();
    other.page_mut(root).unwrap().blocks[0].name = "Проверить затраты".into();
    mine.db.move_item(b, -1, 0).unwrap();
    other.db.move_item(c, -1, 1).unwrap();
    assert_eq!(mine.db.children(q, -1), [b, a, c]);
    assert_eq!(other.db.children(q, -1), [a, c, b]);
    let mine = plugin(&mine, "VARCHAR", "Отдел продаж");
    let other_extra = plugin(&other, "VARCHAR", "Юристы");
    let original = [&base, &mine, &other, &other_extra].map(|p| p.rsf().unwrap());
    blocked(&base, &mine, &other_extra);

    let proposal = |picks: &Choices| prepare(&base, &mine, &other, picks).unwrap().outcome;
    let Outcome::Review(items) = proposal(&Choices::new()) else {
        panic!()
    };
    assert_eq!(items.len(), 2, "{items:?}");
    let order = items.iter().find(|c| c.order.is_some()).unwrap();
    let title = items.iter().find(|c| c.order.is_none()).unwrap();
    assert_eq!(title.local, "Согласовать смету");
    assert_eq!(title.remote, "Проверить затраты");
    for (side, expected) in [(Pick::Local, [b, a, c]), (Pick::Remote, [a, c, b])] {
        let mut picks = Choices::from([(order.key.clone(), side)]);
        let Outcome::Review(rest) = proposal(&picks) else {
            panic!()
        };
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].key, title.key);
        let labels = [(Pick::Local, &title.local), (Pick::Remote, &title.remote)];
        for (choice, name) in labels {
            picks.insert(title.key.clone(), choice);
            let Outcome::Ready(answer) = proposal(&picks) else {
                panic!()
            };
            let bytes = answer.rsf().unwrap();
            let reopened = Project::from_rsf(&bytes).unwrap();
            assert_eq!(reopened.db.children(q, -1), expected);
            assert_eq!(&reopened.page(root).unwrap().blocks[0].name, name);
            let review = &reopened.db.rows("review_log")[0];
            assert_eq!(review.get("STAGE"), "Отдел продаж");
        }
    }
    let unchanged = [&base, &mine, &other, &other_extra].map(|p| p.rsf().unwrap());
    assert_eq!(unchanged, original);
}

fn marked(p: &Project, marker: &str) -> Project {
    let xml = format!(
        r#"<table name="review_log"><fields>
        <field id="0" name="STAGE" type="VARCHAR"/>
        </fields><data><row private="{marker}">
        <f id="0">Закрытая заявка</f></row></data></table>"#
    );
    review::with_xml(p, &xml)
}

#[test]
fn version_comparison_detects_private_xml_markup_and_never_displays_the_payload() {
    use tamus::compare::{Kind, State};
    let project = Project::demo();
    let a = marked(&project, "Отдел 1");
    let b = marked(&a, "Отдел 2");
    assert_eq!(a.db.rows("review_log"), b.db.rows("review_log"));
    let old = a.db.file(review::NAME).unwrap();
    let new = b.db.file(review::NAME).unwrap();
    assert_eq!(old.len(), new.len());
    assert_ne!(old, new);
    for (before, after, state) in [
        (&project, &a, State::Added),
        (&a, &b, State::Edited),
        (&b, &project, State::Removed),
    ] {
        let diff = before.compare(after).unwrap();
        assert_eq!(diff.changes.len(), 1);
        let change = &diff.changes[0];
        assert_eq!(change.kind, Kind::Extension);
        assert_eq!(change.state, state);
        assert_eq!(change.id, "review_log");
        let text = serde_json::to_string(&diff).unwrap();
        assert!(text.contains("SHA-256") && text.contains(review::NAME));
        assert!(!text.contains("Отдел") && !text.contains("Закрытая заявка"));
        assert!(change.before.is_none() && change.after.is_none());
    }
    let report = a.check_copy().unwrap();
    assert!(report.intact());
    let saved = Project::from_rsf(&a.rsf().unwrap()).unwrap();
    assert_eq!(saved.db.file(review::NAME), Some(old));
    assert!(a.compare(&saved).unwrap().changes.is_empty());
}

#[test]
fn merging_unrecognized_row_annotations_is_lossless_or_explicitly_blocked() {
    let base = marked(&Project::demo(), "Секрет 0");
    let first = marked(&base, "Секрет 1");
    let second = marked(&base, "Секрет 2");
    let start = [&base, &first, &second].map(|p| p.rsf().unwrap());
    blocked(&base, &first, &second);
    let Err(error) = prepare(&base, &first, &second, &Choices::new()) else {
        panic!()
    };
    let message = error.to_string();
    for label in ["Исходная", "У меня", "На сервере", "SHA-256"] {
        assert!(message.contains(label));
    }
    assert!(!message.contains("Секрет") && !message.contains("Закрытая заявка"));

    let root = base.models[0].root;
    for copy in [&base, &first] {
        let mut named = copy.clone();
        named.page_mut(root).unwrap().blocks[0].name = "Уточнить статус".into();
        for (a, b) in [(&first, &named), (&named, &first)] {
            let plan = prepare(&base, a, b, &Choices::new()).unwrap();
            let Outcome::Ready(combined) = plan.outcome else {
                panic!()
            };
            let saved = Project::from_rsf(&combined.rsf().unwrap()).unwrap();
            let label = &saved.page(root).unwrap().blocks[0].name;
            assert_eq!(label, "Уточнить статус");
            assert_eq!(saved.db.file(review::NAME), first.db.file(review::NAME));
        }
    }
    let end = [&base, &first, &second].map(|p| p.rsf().unwrap());
    assert_eq!(end, start);
}

#[test]
fn a_table_and_a_file_must_not_silently_replace_each_other_at_one_path() {
    let base = marked(&Project::demo(), "План");
    let mut named = base.clone();
    let root = base.models[0].root;
    named.page_mut(root).unwrap().blocks[0].name = "Подтвердить".into();
    let file = review::with_xml(&base, "<document>Черновик</document>");
    assert!(file.db.rows("review_log").is_empty());
    blocked(&base, &file, &named);

    let after = review::with_xml(&file, "<document>Обновлено</document>");
    let diff = file.compare(&after).unwrap();
    assert_eq!(diff.changes.len(), 1);
    assert_eq!(diff.changes[0].id, review::NAME);
    let text = serde_json::to_string(&diff).unwrap();
    assert!(!text.contains("Обновлено") && !text.contains("Черновик"));
    assert!(after.check_copy().unwrap().intact());
}

#[test]
fn a_manual_resolution_starts_from_the_archived_server_copy_and_preserves_history() {
    use std::{fs, io::Read};
    use tamus::{
        compare::Kind,
        team::{Client, Problem, Repository, Role, Server},
    };

    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::demo();
    let q = p.add_catalog("Этапы").unwrap();
    let a = p.add_item(q, -1, "Проверка").unwrap();
    let b = p.add_item(q, -1, "Согласование").unwrap();
    let c = p.add_item(q, -1, "Подача").unwrap();
    let root = p.models[0].root;
    let base = plugin(&p, "VARCHAR", "Черновик");
    let mut local = plugin(&base, "VARCHAR", "Отдел продаж");
    let mut remote = plugin(&base, "VARCHAR", "Юристы");
    local.page_mut(root).unwrap().blocks[0].name = "Согласовать смету".into();
    remote.page_mut(root).unwrap().blocks[0].name = "Сверить расходы".into();
    local.db.move_item(b, -1, 0).unwrap();
    remote.db.move_item(c, -1, 1).unwrap();
    blocked(&base, &local, &remote);
    let [base, local, remote] = [base, local, remote].map(|p| p.rsf().unwrap());
    let repo = Repository::init_compact(&dir.path().join("Журнал"), "Смета", &base).unwrap();
    let server = Server::bind(repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
    let editor = |name| {
        let (_, key) = repo.grant(name, Role::Editor).unwrap();
        Client::new(&format!("http://{}", server.address()), key).unwrap()
    };
    let (anna, boris) = (editor("Анна"), editor("Борис"));
    let first = anna.info().unwrap().head;
    let second = boris.publish(first.number, "Проверка", &remote).unwrap();
    let path = dir.path().join("Сверка.zip");
    anna.write_review(&first, &local, &second, &path).unwrap();
    let archive = fs::read(&path).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&archive)).unwrap();
    let [original, mine, mut copy] = ["base.rsf", "local.rsf", "remote.rsf"].map(|file| {
        let mut bytes = vec![];
        zip.by_name(file).unwrap().read_to_end(&mut bytes).unwrap();
        Project::from_rsf(&bytes).unwrap()
    });
    blocked(&original, &mine, &copy);
    assert_eq!(original.db.children(q, -1), [a, b, c]);
    assert_eq!(mine.db.children(q, -1), [b, a, c]);
    assert_eq!(copy.db.children(q, -1), [a, c, b]);
    // The operator keeps the server order, copies the local name and
    // uses the external module (simulated by plugin) for its own data.
    let before = copy.clone();
    copy.page_mut(root).unwrap().blocks[0].name = mine.page(root).unwrap().blocks[0].name.clone();
    let stage = |p: &Project| p.db.rows("review_log")[0].get("STAGE").to_owned();
    let resolved = format!("{} и {}", stage(&mine), stage(&copy));
    let copy = plugin(&copy, "VARCHAR", &resolved);
    let changes = before.compare(&copy).unwrap().changes;
    assert!(changes.iter().any(|e| e.kind == Kind::Block));
    assert!(changes.iter().any(|e| e.kind == Kind::Extension));
    assert!(copy.check_copy().unwrap().intact());
    let result = copy.rsf().unwrap();
    let late = anna
        .publish(first.number, "Устаревшая", &result)
        .unwrap_err();
    assert_eq!(late.downcast_ref::<Problem>(), Some(&Problem::Conflict));
    assert_eq!(anna.info().unwrap().head, second);
    let third = anna.publish(second.number, "Сверено", &result).unwrap();
    assert_eq!(third.number, 3);
    let final_copy = boris.open(&third).unwrap();
    assert_eq!(final_copy.db.children(q, -1), [a, c, b]);
    assert_eq!(
        final_copy.page(root).unwrap().blocks[0].name,
        "Согласовать смету"
    );
    assert_eq!(stage(&final_copy), "Отдел продаж и Юристы");
    assert_eq!(boris.download(&first).unwrap(), base);
    assert_eq!(boris.download(&second).unwrap(), remote);
    assert_eq!(fs::read(path).unwrap(), archive);
}
