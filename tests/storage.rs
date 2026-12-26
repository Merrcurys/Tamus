use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use tamus::Database;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

fn expand(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut f = zip.by_index(i).unwrap();
            let mut bytes = vec![];
            f.read_to_end(&mut bytes).unwrap();
            (f.name().to_owned(), bytes)
        })
        .collect()
}

fn roundtrip(bytes: &[u8]) {
    let db = Database::decode(bytes).unwrap();
    assert!(db.attr("F_BASE_FUNCTION_QUALIFIER_ID") > 0);
    assert!(db.system("F_SECTORS") > 0);
    let next = db.encode().unwrap();
    assert_eq!(next, db.encode().unwrap());
    assert_eq!(expand(bytes), expand(&next));
    let mut other = db.clone();
    other
        .put_file("elements/2/1/тест.bin", vec![0, 255, 42])
        .unwrap();
    assert!(db.file("elements/2/1/тест.bin").is_none());
    let saved = Database::decode(&other.encode().unwrap()).unwrap();
    assert_eq!(saved.file("elements/2/1/тест.bin").unwrap(), &[0, 255, 42]);
}
#[test]
fn java_schema() {
    roundtrip(include_bytes!("../src/base.rsf"));
}
#[test]
fn malformed_archive() {
    for name in [
        "../attack",
        "data/../../attack",
        "data/attributes.xml",
        "C:/system",
    ] {
        let mut zip = ZipWriter::new(Cursor::new(vec![]));
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(b"<!DOCTYPE e [<!ENTITY x 'boom'>]><e>&x;</e>")
            .unwrap();
        assert!(Database::decode(&zip.finish().unwrap().into_inner()).is_err());
    }
}
#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn upstream_storage() {
    for path in [
        "ru/Пример модели.rsf",
        "ru/Model example.rsf",
        "en/Enterprise activity.rsf",
    ] {
        roundtrip(&std::fs::read(format!("../ramus/dest/doc/{path}")).unwrap());
    }
}

#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn upstream_diagrams() {
    for (path, blocks, arrows) in [
        ("ru/Пример модели.rsf", 27, 353),
        ("ru/Model example.rsf", 27, 353),
        ("en/Enterprise activity.rsf", 24, 326),
    ] {
        let db =
            Database::decode(&std::fs::read(format!("../ramus/dest/doc/{path}")).unwrap()).unwrap();
        let mut models = db.models().unwrap();
        assert_eq!(models.len(), 1);
        let m = models.remove(0);
        let routes: Vec<_> = m.pages.values().flat_map(|p| &p.arrows).collect();
        let missing: Vec<_> = routes
            .iter()
            .filter(|r| r.points.len() < 2)
            .map(|r| r.id)
            .collect();
        println!(
            "{path}: {} blocks, {} arrows, {} without routes",
            m.tree().len() - 1,
            routes.len(),
            missing.len()
        );
        assert_eq!(m.tree().len() - 1, blocks);
        assert_eq!(routes.len(), arrows);
        assert!(missing.is_empty(), "{missing:?}");
    }
}

#[test]
fn creating_outputs_cannot_overwrite_a_competing_export() {
    use std::{sync::Barrier, thread};
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("Один файл.rsf");
    let start = Barrier::new(2);
    thread::scope(|s| {
        let ops = [1u8, 2].map(|value| {
            let start = &start;
            let path = &path;
            s.spawn(move || {
                start.wait();
                (
                    value,
                    tamus::storage::write_new(path, &[value; 8192]).is_ok(),
                )
            })
        });
        let winners = ops
            .into_iter()
            .map(|j| j.join().unwrap())
            .filter(|(_, success)| *success)
            .collect::<Vec<_>>();
        assert_eq!(winners.len(), 1);
        assert_eq!(std::fs::read(&path).unwrap(), [winners[0].0; 8192]);
    });
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
}
