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
    assert_eq!(fs::read(&output).unwrap(), bytes);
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
        assert_eq!(fs::read(dest).unwrap(), bytes);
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
