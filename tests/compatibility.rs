use std::{fs, path::Path, process::Command};
use tamus::{Notation, Project};

#[test]
fn cli_summary_does_not_export_or_disclose_the_model() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("Личная модель.rsf");
    let output = dir.path().join("Проверено.rsf");
    let p = Project::new("Внутреннее название", Notation::Idef0);
    let bytes = p.rsf().unwrap();
    fs::write(&input, &bytes).unwrap();
    let command = || {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tamus"));
        c.arg("ramus-copy").arg(&input);
        c
    };
    let inspect = command().arg("--json").output().unwrap();
    assert!(
        inspect.status.success(),
        "{}",
        String::from_utf8_lossy(&inspect.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&inspect.stdout).unwrap();
    assert_eq!(json["models"], 1);
    assert_eq!(json["missing"], serde_json::json!([]));
    let text = String::from_utf8(inspect.stdout).unwrap();
    assert!(!text.contains("Внутреннее") && !text.contains("Личная"));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    let create = command().arg("--output").arg(&output).output().unwrap();
    assert!(
        create.status.success(),
        "{}",
        String::from_utf8_lossy(&create.stderr)
    );
    let portable = p.desktop_rsf().unwrap();
    assert_eq!(fs::read(&output).unwrap(), portable);
    for dest in [&input, &output] {
        assert!(
            !command()
                .arg("--output")
                .arg(dest)
                .output()
                .unwrap()
                .status
                .success()
        );
        assert_eq!(
            fs::read(dest).unwrap(),
            if dest == &input { &bytes } else { &portable }.as_slice()
        );
    }
}

#[test]
fn ramus_202_export_keeps_original_and_uses_java8_dates_only_in_the_copy() {
    let mut p = Project::demo();
    p.models[0].created = "2026-12-30T13:11:33.345Z".into();
    let before = p.rsf().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Ramus 2.0.2.rsf");
    p.write_ramus202_copy(&file).unwrap();
    let copy = Project::open(&file).unwrap();
    assert_eq!(copy.models[0].created, "12/30/2026 1:11 PM");
    assert_eq!(p.rsf().unwrap(), before);
    assert!(p.write_ramus202_copy(&file).is_err());
}

#[test]
fn ramus_202_round_trip_preserves_labels_styles_and_connections() {
    use tamus::{Rect, model::Note};
    let mut p = Project::demo();
    let root = p.models[0].root;
    let page = p.page_mut(root).unwrap();
    for (i, title) in ["Пояснение №1", "Вторая строка\nи ещё текст"]
        .iter()
        .enumerate()
    {
        page.notes.push(Note {
            text: title.to_string(),
            rect: Rect::new(40., 70. + i as f64 * 32., 180., 30.),
            color: 0x2a5c81,
            font: Default::default(),
        });
    }
    let a = &mut page.arrows[0];
    a.color = 0x8d52a2;
    a.width = 2.5;
    a.dash = "4,2".into();
    a.font.size = 15;
    let native = p.rsf().unwrap();
    let raw = p.desktop_rsf().unwrap();
    let mut copy = Project::from_rsf(&raw).unwrap();
    assert!(p.compare(&copy).unwrap().changes.is_empty());
    assert_eq!(p.rsf().unwrap(), native);
    for _ in 0..2 {
        for path in [
            "data/application_metadata.xml",
            "data/attributes.xml",
            "data/persistents.xml",
        ] {
            assert!(
                !std::str::from_utf8(copy.db.file(path).unwrap())
                    .unwrap()
                    .contains("TextLabel")
            );
        }
        assert!(
            copy.db
                .file("data/IDEF0/attribute_text_labels.xml")
                .is_none()
        );
        assert_eq!(copy.page(root).unwrap().notes, p.page(root).unwrap().notes);
        let a = &copy.page(root).unwrap().arrows[0];
        assert_eq!(
            (a.color, a.width, a.dash.as_str(), a.font.size),
            (0x8d52a2, 2.5, "4,2", 15)
        );
        copy.page_mut(root).unwrap().arrows[1].color = 0x155177;
        copy = Project::from_rsf(&copy.desktop_rsf().unwrap()).unwrap();
    }
}

#[test]
fn legacy_ru_file_only_relaxes_an_empty_dependency_and_preserves_every_other_entry() {
    let dir = tempfile::tempdir().unwrap();
    for (name, doc) in [
        ("ru/Пример модели.rsf", true),
        ("ru/Model example.rsf", false),
        ("en/Enterprise activity.rsf", false),
    ] {
        let input = Path::new("tests/data/models").join(name);
        let source = fs::read(&input).unwrap();
        let p = Project::from_rsf(&source).unwrap();
        let review = p.ramus_review().unwrap();
        assert_eq!(review.unused_doc_way, doc, "{name}");
        assert_eq!(
            review.unknown_types.len(),
            usize::from(name.starts_with("en/"))
        );
        assert_eq!(
            review.summary().contains("Season.PlanField · полей 1"),
            name.starts_with("en/")
        );
        assert_eq!(
            review.summary().contains("Java Ramus удаляет эти таблицы"),
            doc,
            "{name}"
        );
        assert!(review.can_export(), "{name} · {:?}", review.missing);
        let output = dir.path().join(input.file_name().unwrap());
        p.write_ramus_copy(&output).unwrap();
        let copy = Project::open(&output).unwrap();
        assert!(p.compare(&copy).unwrap().changes.is_empty());
        assert_eq!(fs::read(&input).unwrap(), source);
        assert_eq!(
            review.required,
            copy.ramus_review().unwrap().required + usize::from(doc)
        );
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&source)).unwrap();
        let mut checked = 0;
        for i in 0..zip.len() {
            let mut item = zip.by_index(i).unwrap();
            if item.is_dir() {
                continue;
            }
            let mut content = Vec::new();
            std::io::Read::read_to_end(&mut item, &mut content).unwrap();
            let saved = copy.db.file(item.name()).unwrap();
            assert_eq!(
                saved != content,
                doc && item.name() == "data/application_metadata.xml",
                "{} {}",
                name,
                item.name()
            );
            checked += 1;
        }
        let zipped = fs::read(&output).unwrap();
        assert_eq!(
            checked,
            zip::ZipArchive::new(std::io::Cursor::new(zipped))
                .unwrap()
                .len()
        );
    }
}

#[test]
fn cli_owner_catalogs_extend_only_the_preview_and_new_copy() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.rsf");
    let out = dir.path().join("copy.rsf");
    let mut p = Project::demo();
    let team = p.add_catalog("Участники заказа").unwrap();
    let second = p.add_catalog("Сотрудники филиала").unwrap();
    let third = p.add_catalog("Совет проекта").unwrap();
    // A name can look like the numeric selector of another catalog.
    let ambiguous = format!("#{team}");
    p.add_catalog(&ambiguous).unwrap();
    p.set_owner_catalogs(&[team].into()).unwrap();
    let bytes = p.rsf().unwrap();
    fs::write(&source, &bytes).unwrap();
    let call = |names: &[&str], save: bool, json: bool| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tamus"));
        c.arg("ramus-copy").arg(&source);
        for name in names {
            c.arg("--owner-catalog").arg(name);
        }
        if save {
            c.arg("--output").arg(&out).arg("--safe-decimals");
        }
        if json {
            c.arg("--json");
        }
        c.output().unwrap()
    };
    let number = format!("#{third}");
    let names = ["Сотрудники филиала", &number, "Совет проекта"];
    let preview = call(&names, false, false);
    assert!(
        preview.status.success(),
        "{}",
        String::from_utf8_lossy(&preview.stderr)
    );
    assert!(String::from_utf8_lossy(&preview.stdout).contains("для проверки · 2"));
    assert!(!out.exists());
    assert!(
        !call(&["Сотрудники филиала", "#99999999"], true, false)
            .status
            .success()
    );
    assert!(!call(&[&p.models[0].name], true, false).status.success());
    let rejected = call(&[&ambiguous], true, false);
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("Неоднозначный"));
    assert!(!out.exists());
    let saved = call(&names, true, true);
    assert!(
        saved.status.success(),
        "{}",
        String::from_utf8_lossy(&saved.stderr)
    );
    let json = String::from_utf8(saved.stdout).unwrap();
    assert!(serde_json::from_str::<serde_json::Value>(&json).is_ok());
    assert!(!json.contains("филиала") && !json.contains("Совет проекта"));
    let copy = Project::open(&out).unwrap();
    assert_eq!(copy.owner_catalogs().unwrap(), [team, second, third].into());
    let prior = fs::read(&out).unwrap();
    assert!(!call(&["Сотрудники филиала"], true, true).status.success());
    assert_eq!(prior, fs::read(&out).unwrap());
    assert_eq!(bytes, fs::read(&source).unwrap());
}

#[test]
fn cli_can_check_the_legacy_owner_selection_before_writing_a_ramus_copy() {
    let dir = tempfile::tempdir().unwrap();
    let source = Path::new("tests/data/models/ru/Пример модели.rsf");
    let output = dir.path().join("selected.rsf");
    let cli = || {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tamus"));
        c.arg("ramus-copy")
            .arg(source)
            .args(["--owner-catalog", "Трудовые ресурсы", "--json"]);
        c
    };
    let original = fs::read(source).unwrap();
    let before = Project::from_rsf(&original).unwrap();
    assert!(before.owner_catalogs().unwrap().is_empty());
    assert_eq!(before.ramus_review().unwrap().manual_owners, 22);
    for selected in [false, true] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_tamus"));
        cmd.arg("ramus-copy").arg(source);
        if selected {
            cmd.args(["--owner-catalog", "Трудовые ресурсы"]);
        }
        let result = cmd.output().unwrap();
        assert!(result.status.success());
        let summary = String::from_utf8(result.stdout).unwrap();
        assert_eq!(summary.contains("--owner-catalog"), !selected);
        assert_eq!(summary.contains("ответственных для проверки · 1"), selected);
        assert_eq!(fs::read(source).unwrap(), original);
    }
    let preview = cli().output().unwrap();
    assert!(preview.status.success());
    let saved = cli().arg("--output").arg(&output).output().unwrap();
    assert!(
        saved.status.success(),
        "{}",
        String::from_utf8_lossy(&saved.stderr)
    );
    assert_eq!(preview.stdout, saved.stdout);
    let p = Project::open(&output).unwrap();
    assert_eq!(p.owner_catalogs().unwrap(), [15].into());
    let json: serde_json::Value = serde_json::from_slice(&saved.stdout).unwrap();
    assert_eq!(json["manual_owners"], 0);
    assert_eq!(
        p.ramus_review().unwrap().manual_owners,
        json["manual_owners"]
    );
    assert_eq!(original, fs::read(source).unwrap());
}
