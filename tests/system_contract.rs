//! Cross-reader fixture for all of the built-in system attribute types.
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use std::{collections::BTreeSet, fs, io::Cursor, process::Command};
use tamus::{
    Project, Rect,
    formula::Target,
    model::{Note, Reader},
    templates::Example,
};

fn sample() -> Project {
    let mut p = Example::Order.build().unwrap();
    let q = p.add_catalog("Регионы").unwrap();
    let attr = p.add_column(q, "Стоимость", "Long", -1).unwrap();
    let area = p.add_item(q, -1, "Урал").unwrap();
    let city = p.add_item(q, area, "Пермь").unwrap();
    let mut buf = Cursor::new(Vec::new());
    let image = RgbaImage::from_pixel(16, 16, Rgba([48, 100, 175, 216]));
    DynamicImage::ImageRgba8(image)
        .write_to(&mut buf, ImageFormat::Png)
        .unwrap();
    let icon = p.add_icon("Участок", &buf.into_inner()).unwrap();
    p.set_item_icons(q, &[city], Some(icon)).unwrap();
    p.set_formula(
        Target::Column {
            qualifier: q,
            attribute: attr,
        },
        "3*7",
        true,
    )
    .unwrap();
    let root = p.models[0].root;
    let page = p.page_mut(root).unwrap();
    page.status = 4;
    page.other_status = "Проверка".into();
    for (name, date) in [
        ("Анна", "2024-02-29"),
        ("Борис", "2024-02-29"),
        ("Вера", "2024-03-01"),
    ] {
        page.readers.push(Reader {
            name: name.into(),
            date: date.into(),
        });
    }
    page.notes.push(Note {
        text: "См. этап №2".into(),
        rect: Rect::new(10., 12., 144., 28.),
        color: 0x123456,
        font: Default::default(),
    });
    p.materialize().unwrap();
    p
}

// The Java program receives expectations through a test-only, tab-delimited
// file. Its values come from the Rust database before Java opens the RSF.
// Compare multisets so Java may reorder rows but cannot drop duplicates.
fn records(project: &Project) -> Vec<String> {
    let names = include_str!("../checks/ramus_fields.tsv")
        .lines()
        .filter_map(|line| line.strip_prefix("system\t"))
        .collect::<BTreeSet<_>>();
    let mut seen = BTreeSet::new();
    let mut tables = BTreeSet::new();
    let mut lines = vec![];
    let db = &project.db;
    for table in db.rows("persistents") {
        let kind = format!("{}.{}", table.get("PLUGIN_NAME"), table.get("TYPE_NAME"));
        if !names.contains(kind.as_str()) || !table.flag("PERSISTENT_EXISTS") {
            continue;
        }
        let name = table
            .get("TABLE_NAME")
            .strip_prefix("ramus_attribute_")
            .unwrap();
        assert!(tables.insert(name), "{name}");
        let rows = db.rows(name);
        assert!(!rows.is_empty(), "Пустая таблица {name}");
        for row in rows {
            let mut line = format!("{kind}\t{name}");
            for (key, value) in row.fields() {
                // Java fills two defaults absent in the bundled RSF schema.
                match (name, key, value) {
                    ("element_lists", "REMOVED_BRANCH_ID", "2147483647")
                    | ("any_to_any_elements", "VALUE_BRANCH_ID", "0") => continue,
                    _ => {}
                }
                assert!(!value.contains(['\n', '\r', '\t']));
                // The JVM prints integral doubles with a .0 suffix.
                let value = match key {
                    "X" | "Y" | "WIDTH" | "HEIGHT" | "CREATE_POS" | "STROKE_DASH_PHASE"
                    | "STROKE_MITER_LIMIT" | "STROKE_WIDTH" | "X_POSITION" | "Y_POSITION"
                    | "TEXT_X" | "TEXT_Y" | "TEXT_HIEGHT" | "TEXT_WIDTH" | "TILDA_POS" => {
                        value.parse::<f64>().unwrap().to_string()
                    }
                    _ => value.to_string(),
                };
                line.push_str(&format!("\t{key}={value}"));
            }
            lines.push(line);
        }
        seen.insert(kind);
    }
    assert_eq!(names.len(), 19);
    assert_eq!(tables.len(), 21);
    assert_eq!(names, seen.iter().map(String::as_str).collect());
    lines.sort();
    lines
}

#[test]
fn registered_system_fields_exchange_values_with_ramus() {
    let project = sample();
    let bytes = project.rsf().unwrap();
    let fresh = Project::from_rsf(&bytes).unwrap();
    let before = records(&fresh);
    assert_eq!(
        records(&Project::from_rsf(&fresh.rsf().unwrap()).unwrap()),
        before
    );
    if std::env::var("TAMUS_TEST_JAVA_SYSTEM").as_deref() != Ok("1") {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("source.rsf");
    let output = tmp.path().join("edited.rsf");
    let expected = tmp.path().join("expected.tsv");
    fs::write(&input, &bytes).unwrap();
    fs::write(&expected, before.join("\n")).unwrap();
    let result = Command::new("java")
        .args([
            "-Djava.awt.headless=true",
            "-Duser.timezone=UTC",
            "checks/SystemContract.java",
        ])
        .arg(&input)
        .arg(&output)
        .arg(expected)
        .status()
        .unwrap();
    assert!(result.success());
    assert_eq!(fs::read(input).unwrap(), bytes);
    let edited = Project::from_rsf(&fs::read(output).unwrap()).unwrap();
    let root = edited.models[0].root;
    let page = edited.page(root).unwrap();
    assert_eq!(page.notes[0].text, "Проверено в Ramus");
    assert_eq!(page.readers, fresh.page(root).unwrap().readers);
    let mut expected = before
        .iter()
        .map(|line| line.replace("\tTEXT=См. этап №2", "\tTEXT=Проверено в Ramus"))
        .collect::<Vec<_>>();
    expected.sort();
    let actual = records(&edited);
    assert_eq!(actual.len(), expected.len());
    for (stored, source) in actual.iter().zip(&expected) {
        assert_eq!(stored, source);
    }
}

#[test]
fn first_project_reader_in_a_legacy_file_gets_non_null_project_options_in_ramus() {
    let source = include_bytes!("data/models/ru/Model example.rsf");
    let mut p = Project::from_rsf(source).unwrap();
    let m = &p.models[0];
    let root = m.root;
    let child = m
        .tree()
        .into_iter()
        .find(|n| n.id != root && m.pages.contains_key(&n.id))
        .unwrap()
        .id;
    let attr = p.db.attr("F_PROJECT_PREFERENCES");
    assert!(p.db.value("model_preferences", root, attr).is_none());
    let first = tamus::model::Reader {
        name: "Анна".into(),
        date: "2024-02-29".into(),
    };
    p.page_mut(root).unwrap().readers.push(first.clone());
    let bytes = p.rsf().unwrap();
    assert_eq!(bytes, p.rsf().unwrap());
    let loaded = Project::from_rsf(&bytes).unwrap();
    let prefs = loaded.db.value("model_preferences", root, attr).unwrap();
    assert!(prefs.get("CREATE_DATE").ends_with('Z'));
    assert!(prefs.get("CHANGE_DATE").ends_with('Z'));
    let model = &loaded.models[0];
    assert_eq!(model.reader_source(&model.pages[&child]).readers, [first]);
    assert!(tamus::render::svg(model, child).unwrap().contains("Анна"));
    assert!(model.pages[&child].readers.is_empty());
    assert_eq!(
        loaded
            .db
            .rows("readers")
            .iter()
            .filter(|r| r.element() == root)
            .count(),
        1
    );
    if std::env::var("TAMUS_TEST_JAVA_SYSTEM").as_deref() == Ok("1") {
        let tmp = tempfile::tempdir().unwrap();
        let input = tmp.path().join("first.rsf");
        fs::write(&input, &bytes).unwrap();
        let result = Command::new("java")
            .args([
                "-Djava.awt.headless=true",
                "-Duser.timezone=UTC",
                "checks/SystemContract.java",
            ])
            .arg(&input)
            .arg("--first-reader")
            .args([root.to_string(), attr.to_string()])
            .status()
            .unwrap();
        assert!(result.success());
        assert_eq!(fs::read(input).unwrap(), bytes);
    }
}
