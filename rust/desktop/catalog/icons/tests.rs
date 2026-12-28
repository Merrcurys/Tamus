use super::*;

fn setup() -> (Editor, Draft, Id, Id) {
    let mut p = Project::demo();
    let q = p.add_catalog("Регионы").unwrap();
    let a = p.add_item(q, -1, "Урал").unwrap();
    let b = p.add_item(q, a, "Порт").unwrap();
    let mut editor = Editor::new(Preferences::default());
    editor.doc = Session::new(p, true);
    editor.switch(View::Catalog);
    editor.select_data_source(q);
    editor.catalog.item = a;
    editor.start_icons(q, a);
    let Some(Dialog::CatalogIcons(f)) = editor.dialog.take() else {
        panic!("Не найдено окно значков")
    };
    (editor, *f, a, b)
}

#[test]
fn preset_for_multiple_records_is_one_reversible_edit_and_filter_never_changes_selection() {
    let (mut editor, mut f, a, b) = setup();
    let before = editor.project().rsf().unwrap();
    assert_eq!(f.current(), Some(Choice::Reset));
    assert!(!f.can_apply());
    f.selected.insert(b);
    f.query = format!("#{a}");
    f.filter = "отов".into();
    assert_eq!(f.options(), [("Готово".into(), Choice::Preset(0))]);
    f.selection = Some(Choice::Preset(0));
    assert_eq!(editor.project().rsf().unwrap(), before);
    assert!(editor.finish_icons(&mut f));
    let db = &editor.project().db;
    let id = db.item_icon(a).unwrap();
    assert_eq!(db.item_icon(b), Some(id));
    assert_eq!(db.icon_entries().count(), 1);
    let saved = editor.project().rsf().unwrap();
    editor.history(false);
    assert_eq!(editor.project().rsf().unwrap(), before);
    assert!(editor.doc.can_undo().is_none());
    editor.history(true);
    assert_eq!(editor.project().rsf().unwrap(), saved);
}

#[test]
fn preset_library_contains_distinct_small_images() {
    let mut pictures = BTreeSet::new();
    for i in 0..PRESETS.len() {
        let image = thumbnail(&presets::png(i).unwrap()).unwrap();
        assert_eq!(image.dimensions(), (16, 16));
        assert!(image.pixels().any(|c| c[3] == 255));
        assert!(pictures.insert(image.into_raw()));
    }
}
#[test]
fn uploaded_picture_is_temporary_until_confirmation_and_stale_dialog_cannot_write() {
    let (mut editor, mut f, a, _) = setup();
    let file = tempfile::tempdir().unwrap();
    let path = file.path().join("Наш знак.png");
    std::fs::write(&path, b"not a picture").unwrap();
    f.import(&path);
    assert!(!f.error.is_empty() && f.selection.is_none());
    std::fs::write(&path, presets::png(3).unwrap()).unwrap();
    f.kind = Some(Kind::Closed);
    f.import(&path);
    assert!(f.error.is_empty() && f.can_apply());
    assert_eq!(editor.project().db.icon_entries().count(), 0);
    assert!(editor.finish_icons(&mut f));
    let db = &editor.project().db;
    let only = db.icon_entries().next().unwrap();
    assert_eq!(only.get("NAME"), "Наш знак");
    assert_eq!(db.icon_defaults(f.q).closed, Some(only.element()));
    assert_eq!(db.item_icon(a), None);
    f.selection = Some(Choice::Reset);
    assert!(!editor.finish_icons(&mut f));
    assert!(f.error.contains("изменился"));
}
#[test]
fn cache_distinguishes_leaf_and_branches_and_follows_local_overrides_after_undo() {
    let (mut editor, f, a, b) = setup();
    let q = f.q;
    let mut cache = CatalogIcons::default();
    let ctx = Context::default();
    editor
        .doc
        .edit("Папки", |p| {
            for (i, k) in [Kind::Leaf, Kind::Closed, Kind::Open]
                .into_iter()
                .enumerate()
            {
                let id = p.add_icon(PRESETS[i].0, &presets::png(i)?)?;
                p.set_default_icon(q, k, Some(id))?;
            }
            Ok(())
        })
        .unwrap();
    let check = |db: &Database, revision: u64, cache: &mut CatalogIcons| {
        cache.refresh(db, revision, q);
        let opened = cache.texture(&ctx, db, a, false).unwrap();
        let closed = cache.texture(&ctx, db, a, true).unwrap();
        let leaf = cache.texture(&ctx, db, b, false).unwrap();
        assert_ne!(opened, closed);
        assert_ne!(leaf, opened);
        assert_ne!(leaf, closed);
    };
    check(&editor.project().db, editor.doc.revision(), &mut cache);
    editor
        .doc
        .edit("Персональный значок", |p| {
            p.set_item_icons(q, &[a], p.db.icon_defaults(q).leaf)
        })
        .unwrap();
    let db = &editor.project().db;
    cache.refresh(db, editor.doc.revision(), q);
    assert_eq!(
        cache.texture(&ctx, db, a, false),
        cache.texture(&ctx, db, b, false)
    );
    assert_eq!(
        cache.texture(&ctx, db, a, true),
        cache.texture(&ctx, db, b, false)
    );
    editor.history(false);
    check(&editor.project().db, editor.doc.revision(), &mut cache);
}
