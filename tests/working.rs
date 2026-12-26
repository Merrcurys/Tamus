use std::{fs, path::Path};
use tamus::{Project, templates::Example, working::WorkingCopy};

fn edit(p: &mut Project, title: &str) {
    let root = p.models[0].root;
    p.page_mut(root).unwrap().blocks[0].name = title.into();
}
fn title(p: &Project) -> &str {
    let root = p.models[0].root;
    &p.page(root).unwrap().blocks[0].name
}
fn tracked(file: &Path) -> (Project, WorkingCopy) {
    let (p, b) = WorkingCopy::open(file).unwrap();
    (p, b.unwrap())
}

#[test]
fn archive_detects_identical_mtimes_and_keeps_old_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Заказ.rsf");
    let mut p = Project::demo();
    let original = p.rsf().unwrap();
    let mut binding = WorkingCopy::save_as_rsf(&file, &p).unwrap();
    let (mut second, mut other) = tracked(&file);
    assert!(!binding.is_directory());
    let time = fs::metadata(&file).unwrap().modified().unwrap();
    edit(&mut p, "Центр заказов");
    let report = binding.save(&p).unwrap();
    assert_eq!(report.previous, Some(original.clone()));
    let updated = fs::read(&file).unwrap();
    assert_eq!(
        Project::open(&file).unwrap().models[0].pages.len(),
        p.models[0].pages.len()
    );
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(time)
        .unwrap();
    edit(&mut second, "Другой проект");
    assert!(other.save(&second).is_err());
    assert_eq!(fs::read(&file).unwrap(), updated);
    assert!(binding.save(&p).unwrap().previous.is_none());
    fs::remove_file(&file).unwrap();
    assert!(binding.save(&p).is_err());
    assert!(!file.exists());
}

#[test]
fn import_stays_detached_and_foreign_paths_are_not_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let idl = dir.path().join("выгрузка.idl");
    let data = Project::demo().models[0]
        .idl(tamus::idl::Encoding::Utf8)
        .unwrap();
    fs::write(&idl, &data).unwrap();
    let (p, b) = WorkingCopy::open(&idl).unwrap();
    assert!(b.is_none());
    assert!(WorkingCopy::save_as_rsf(&idl, &p).is_err());
    assert_eq!(fs::read(&idl).unwrap(), data);
}

#[test]
fn save_only_changed_yaml_keep_comments_git_and_external_edits() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Схема.ramus");
    Example::Order
        .build()
        .unwrap()
        .write_directory(&root)
        .unwrap();
    let attrs = root.join("attributes.yaml");
    let comment = format!(
        "# комментарий автора\n{}",
        fs::read_to_string(&attrs).unwrap()
    );
    fs::write(&attrs, comment.as_bytes()).unwrap();
    fs::write(root.join(".gitignore"), b".local/\nnotes/\n").unwrap();
    fs::create_dir(root.join(".git")).unwrap();
    fs::write(root.join(".git/HEAD"), b"ref: refs/heads/work").unwrap();
    fs::write(root.join("qualifiers/personal.md"), b"note").unwrap();
    let (mut p, mut b) = tracked(&root.join("project.ramus"));
    let (mut stale, mut other) = tracked(&root);
    assert!(b.is_directory());
    assert!(b.matches_path(&root));
    assert!(b.save(&p).unwrap().changed.is_empty());
    assert!(!root.join(".local/tamus-save.lock").exists());
    let original = title(&p).to_owned();
    edit(&mut p, "Мой заказ");
    let result = b.save(&p).unwrap();
    assert!(
        result
            .changed
            .iter()
            .any(|name| name.starts_with("qualifiers/"))
    );
    assert!(!result.changed.iter().any(|name| name == "attributes.yaml"));
    assert_eq!(
        title(&Project::from_rsf(&result.previous.unwrap()).unwrap()),
        original
    );
    assert_eq!(title(&Project::open(&root).unwrap()), "Мой заказ");
    assert_eq!(fs::read_to_string(&attrs).unwrap(), comment);
    assert_eq!(
        fs::read(root.join(".gitignore")).unwrap(),
        b".local/\nnotes/\n"
    );
    assert_eq!(
        fs::read(root.join(".git/HEAD")).unwrap(),
        b"ref: refs/heads/work"
    );
    assert_eq!(
        fs::read(root.join("qualifiers/personal.md")).unwrap(),
        b"note"
    );
    assert!(b.save(&p).unwrap().changed.is_empty());
    edit(&mut stale, "Чужие правки");
    assert!(other.save(&stale).is_err());
    assert_eq!(title(&Project::open(&root).unwrap()), "Мой заказ");
    fs::write(&attrs, format!("{comment}\n# новая пометка\n")).unwrap();
    edit(&mut p, "Второй заказ");
    let err = b.save(&p).unwrap_err();
    assert!(err.to_string().contains("attributes.yaml"), "{err:#}");
    assert_eq!(title(&Project::open(&root).unwrap()), "Мой заказ");
}

#[test]
fn save_renamed_catalog_deleted_stream_and_new_attachment() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Заказ.ramus");
    let mut p = Project::demo();
    let q = p.add_catalog("Этапы").unwrap();
    let a = p.add_column(q, "Договор", "File", -1).unwrap();
    let i = p.add_item(q, -1, "Этап 1").unwrap();
    p.db.put_file("sample.bin", vec![42]).unwrap();
    p.write_directory(&root).unwrap();
    let (mut p, mut b) = tracked(&root);
    p.rename_catalog(q, "Этапы УК").unwrap();
    p.db.remove_file("sample.bin").unwrap();
    p.db.attach_file(i, a, "план.txt", "Согласовано".as_bytes().to_vec())
        .unwrap();
    let result = b.save(&p).unwrap();
    assert!(result.changed.contains(&"streams/sample.bin".to_string()));
    assert!(!root.join("streams/sample.bin").exists());
    let reopened = Project::open(&root).unwrap();
    assert_eq!(reopened.db.cell(i, a), "план.txt");
    assert_eq!(
        reopened.db.file(&format!("elements/{i}/{a}/Core/file")),
        Some("Согласовано".as_bytes())
    );
    assert!(b.save(&p).unwrap().changed.is_empty());
    p.db.put_file("sample.bin", vec![1, 3]).unwrap();
    fs::write(root.join("streams/sample.bin"), b"keep").unwrap();
    assert!(b.save(&p).is_err());
    assert_eq!(fs::read(root.join("streams/sample.bin")).unwrap(), b"keep");
    assert!(
        Project::open(&root)
            .unwrap()
            .db
            .file("sample.bin")
            .is_none()
    );
}

#[test]
fn folder_lock_and_untracked_links_cannot_be_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("проект.ramus");
    Project::demo().write_directory(&root).unwrap();
    let (mut p, mut b) = tracked(&root);
    let lock = fs::File::create(root.join(".local/tamus-save.lock")).unwrap();
    lock.lock().unwrap();
    let old = title(&p).to_string();
    edit(&mut p, "Редакция");
    assert!(b.save(&p).is_err());
    assert_eq!(title(&Project::open(&root).unwrap()), old);
    drop(lock);
    b.save(&p).unwrap();
    assert_eq!(title(&Project::open(&root).unwrap()), "Редакция");
    #[cfg(unix)]
    {
        let target = dir.path().join("foreign");
        fs::create_dir(&target).unwrap();
        fs::create_dir_all(root.join("streams")).unwrap();
        std::os::unix::fs::symlink(&target, root.join("streams/outside")).unwrap();
        p.db.put_file("outside/test.txt", vec![42]).unwrap();
        assert!(b.save(&p).is_err());
        assert!(!target.join("test.txt").exists());
    }
}

#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn three_upstream_examples_are_idempotent_after_a_real_edit() {
    for name in [
        "ru/Пример модели.rsf",
        "ru/Model example.rsf",
        "en/Enterprise activity.rsf",
    ] {
        let p = Project::open(&Path::new("../ramus/dest/doc").join(name)).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("пример.ramus");
        p.write_directory(&root).unwrap();
        let (mut p, mut b) = tracked(&root);
        assert!(b.save(&p).unwrap().changed.is_empty());
        edit(&mut p, "Изменено в Tamus");
        let change = b.save(&p).unwrap();
        assert_eq!(change.changed.len(), 1, "{name}: {:?}", change.changed);
        assert!(change.changed[0].starts_with("qualifiers/"));
        assert_eq!(title(&Project::open(&root).unwrap()), "Изменено в Tamus");
        assert!(b.save(&p).unwrap().changed.is_empty());
    }
}
