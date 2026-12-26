use std::{collections::BTreeMap, fs, path::Path};
use tamus::{Notation, Project};
use tempfile::tempdir;
fn collect(path: &Path) -> BTreeMap<std::path::PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut dirs = vec![path.to_owned()];
    while let Some(dir) = dirs.pop() {
        for file in fs::read_dir(dir).unwrap() {
            let file = file.unwrap().path();
            if file.is_dir() {
                dirs.push(file)
            } else {
                files.insert(
                    file.strip_prefix(path).unwrap().to_owned(),
                    fs::read(file).unwrap(),
                );
            }
        }
    }
    files
}

#[test]
fn schema4_round_trip() {
    let temp = tempdir().unwrap();
    let base = temp.path().join("Проект.ramus");
    let mut p = Project::demo();
    p.add_model("Бюджет", Notation::Dfd).unwrap();
    let staff = p.add_catalog("Отделы").unwrap();
    let other = p.add_catalog("Заявки").unwrap();
    let actor = p.add_item(staff, -1, "Отдел № 4").unwrap();
    let doc = p.add_item(other, -1, "Заявка на ремонт").unwrap();
    let rel = p
        .add_column(staff, "Обработка", "ElementList", other)
        .unwrap();
    p.db.link(rel, actor, doc, Some("подписывает")).unwrap();
    let mut attrs = vec![];
    for (name, ty, value) in [
        ("!Сумма", "Double", "2,50"),
        (
            "Комментарий '1': *",
            "Text",
            "Привет, 'мир'\nСледующая строка\r\n&якорь",
        ),
        ("Оценка", "Long", "-3"),
        ("y", "Boolean", "истина"),
        ("Код: вид", "Variant", "да"),
        ("Дата", "Date", "2026-03-01"),
        ("Заказ", "OtherElement", "Заявка на ремонт"),
        ("true", "HTMLText", "<p>Заявка № 5</p>"),
        ("Цена", "Price", "34.12"),
        ("Валюта", "Currency", "15.12"),
    ] {
        let a = p.add_column(staff, name, ty, other).unwrap();
        p.db.set_cell(actor, a, value).unwrap();
        attrs.push((a, p.db.cell(actor, a)));
    }
    let file = p.add_column(staff, "Файл", "File", -1).unwrap();
    p.db.attach_file(actor, file, "файл.bin", vec![0, 255, 37])
        .unwrap();
    let table = p.add_column(staff, "Работы", "Table", -1).unwrap();
    let q = p.db.table_group(table);
    p.db.attach_column(q, attrs[0].0).unwrap();
    let row = p.add_table_row(actor, table).unwrap();
    p.db.set_cell(row, attrs[0].0, "9.2").unwrap();
    for stream in [
        "user/gui/tabs.xml",
        "properties/idef0.xml",
        "shared/данные.bin",
    ] {
        p.db.put_file(stream, vec![42, 1]).unwrap();
    }
    let original = p.to_database().unwrap();
    p.write_directory(&base).unwrap();
    assert!(p.write_directory(&base).is_err());
    let saved = Project::open(&base.join("project.ramus")).unwrap();
    assert_eq!(saved.models.len(), 2);
    assert_eq!(saved.models[0].tree().len(), 5);
    assert_eq!(saved.db.table_rows(actor, table), [row]);
    assert_eq!(saved.db.cell(row, attrs[0].0), "9.2");
    assert_eq!(
        saved
            .db
            .rows("element_lists")
            .iter()
            .filter(|r| r.attr() == rel)
            .count(),
        1
    );
    assert_eq!(saved.db.connected(rel, actor), [doc]);
    for (attr, value) in attrs {
        assert_eq!(saved.db.cell(actor, attr), value);
    }
    for (path, bytes) in original.files() {
        assert_eq!(saved.db.file(path), Some(bytes));
    }
    let second = temp.path().join("copy.ramus");
    Project::from_rsf(&saved.rsf().unwrap())
        .unwrap()
        .write_directory(&second)
        .unwrap();
    let files = collect(&base);
    let next = collect(&second);
    assert_eq!(
        files.keys().collect::<Vec<_>>(),
        next.keys().collect::<Vec<_>>()
    );
    for (path, data) in files {
        assert!(data == next[&path], "Изменился файл {}", path.display());
    }
    fs::remove_dir_all(base.join(".local")).unwrap();
    let reopened = Project::open(&base).unwrap();
    assert_eq!(reopened.db.file("user/gui/tabs.xml"), None);
    assert!(reopened.db.file("properties/idef0.xml").is_some());
}

#[test]
fn malformed_directory() {
    let temp = tempdir().unwrap();
    let base = temp.path().join("unsafe.ramus");
    Project::demo().write_directory(&base).unwrap();
    let manifest = base.join("project.ramus");
    let good = fs::read_to_string(&manifest).unwrap();
    for header in [
        "schema: 3",
        "schema: 4\ncopy: &a [1,2]\nnext: *a",
        "schema: 4\npayload: !tag xxx",
        "schema: 4\nschema: 4",
    ] {
        fs::write(&manifest, header).unwrap();
        assert!(Project::open(&base).is_err());
    }
    fs::write(manifest, good).unwrap();
    fs::write(temp.path().join("adjacent.txt"), "unrelated").unwrap();
    for path in [
        "../adjacent.txt",
        r"..\adjacent.txt",
        "/etc/hosts",
        "C:/Users/data",
        "../unsafe.ramus/attributes.yaml",
        "unknown",
    ] {
        fs::write(
            base.join("streams.yaml"),
            format!("schema: 4\nother:\n- path: '/test'\n  file: '{path}'\n"),
        )
        .unwrap();
        assert!(Project::open(&base).is_err(), "{path}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(temp.path(), base.join("outside")).unwrap();
        fs::write(
            base.join("streams.yaml"),
            "schema: 4\nother:\n- path: '/test'\n  file: 'outside/adjacent.txt'\n",
        )
        .unwrap();
        assert!(Project::open(&base).is_err());
    }
}
#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn legacy_in_directory() {
    for name in [
        "ru/Model example.rsf",
        "ru/Пример модели.rsf",
        "en/Enterprise activity.rsf",
    ] {
        let temp = tempdir().unwrap();
        let base = temp.path().join("archive.ramus");
        let p = Project::open(&Path::new("../ramus/dest/doc").join(name)).unwrap();
        p.write_directory(&base).unwrap();
        let copy = Project::open(&base).unwrap();
        assert_eq!(copy.models[0].tree().len(), p.models[0].tree().len());
        assert_eq!(copy.db.rows("sectors").len(), p.db.rows("sectors").len());
        for q in p.catalogs() {
            let q = q.qualifier();
            assert_eq!(p.db.children(q, -1), copy.db.children(q, -1), "{name} {q}");
            assert_eq!(p.db.item_tree(q), copy.db.item_tree(q), "{name} {q}");
        }
        if name == "ru/Model example.rsf" {
            let q = p.db.element(34).unwrap().qualifier();
            assert_eq!(p.db.children(q, -1), [31, 32, 34]);
            assert_eq!(p.db.item_tree(q), [(31, 0), (32, 0), (34, 0)]);
        }
        for (file, b) in p.db.files() {
            assert_eq!(copy.db.file(file), Some(b));
        }
    }
}
