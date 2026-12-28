use super::*;

fn setup() -> (Editor, tempfile::TempDir, PathBuf) {
    let mut p = Project::demo();
    p.add_catalog("Регионы").unwrap();
    let mut e = Editor::new(Preferences::default());
    e.doc = Session::new(p, true);
    e.switch(View::Catalog);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Отгрузки.xlsx");
    let a = Grid::from_csv("Регионы", "Название;Код\nУрал;001\nВосток;002".as_bytes()).unwrap();
    let b = Grid::from_csv("Склады", "Название;Размер\nПермь;700".as_bytes()).unwrap();
    std::fs::write(&file, Grid::xlsx(&[a, b]).unwrap()).unwrap();
    (e, dir, file)
}

#[test]
fn preview_defaults_to_one_sheet_and_survives_a_name_collision() {
    let (mut e, _dir, path) = setup();
    let before = e.project().rsf().unwrap();
    let mut s = Selection::open(&path, names(e.project())).unwrap();
    assert_eq!(s.grids.len(), 1);
    assert_eq!(s.choices[0].name, "Регионы (2)");
    assert!(s.check(e.project()).is_ok());
    s.choices[0].name = "Регионы".into();
    assert!(s.check(e.project()).is_err());
    s.choices[0].name = "Страны".into();
    s.choices[1].checked = true;
    s.reload();
    s.group = "Страны".into();
    assert!(s.check(e.project()).is_err());
    s.group = "Места".into();
    let change = s.import(e.project().clone()).unwrap();
    assert_eq!(e.project().rsf().unwrap(), before);
    assert_eq!((change.count, change.rows), (2, 3));
    let group = change.q;
    e.finish_workbook(e.doc.revision(), change).unwrap();
    assert_eq!(e.catalog.q, group);
    assert_eq!(
        e.project().catalog_grids(Some(group)).unwrap()[1].title,
        "Склады"
    );
    let after = e.project().rsf().unwrap();
    assert!(e.doc.undo());
    assert_eq!(e.project().rsf().unwrap(), before);
    assert!(e.doc.redo());
    assert_eq!(e.project().rsf().unwrap(), after);
}

#[test]
fn deselect_reselect_retains_chosen_type_and_new_name() {
    let (mut e, _dir, path) = setup();
    let mut s = Selection::open(&path, names(e.project())).unwrap();
    s.choices[0].name = "Коды".into();
    s.choices[0].types.insert(1, "Text".into());
    s.choices[0].checked = false;
    s.reload();
    assert!(s.check(e.project()).is_err());
    s.choices[0].checked = true;
    s.reload();
    let change = s.import(e.project().clone()).unwrap();
    let target = change.q;
    e.finish_workbook(e.doc.revision(), change).unwrap();
    let g = Grid::catalog(&e.project().db, target).unwrap();
    assert_eq!(g.title, "Коды");
    assert_eq!(g.rows[0][1], "001");
    assert_eq!(e.project().catalog_tree().len(), 2);
}

#[test]
fn confine_background_work_to_the_open_snapshot_and_reject_a_stale_result() {
    let (mut e, _dir, path) = setup();
    let mut s = Selection::open(&path, names(e.project())).unwrap();
    let rev = e.doc.revision();
    let change = s.import(e.project().clone()).unwrap();
    e.doc.edit("Создать", |p| p.add_catalog("Новое")).unwrap();
    let after = e.project().rsf().unwrap();
    assert!(e.finish_workbook(rev, change).is_err());
    assert_eq!(e.project().rsf().unwrap(), after);
    assert_eq!(e.doc.can_undo(), Some("Создать"));
}

#[test]
fn failure_in_a_worker_returns_the_draft_for_correction() {
    let (e, _dir, path) = setup();
    let mut s = Selection::open(&path, names(e.project())).unwrap();
    s.choices[1].checked = true;
    s.choices[1].types.insert(1, "Date".into());
    s.reload();
    let mut draft = Draft {
        selection: Some(Box::new(s)),
        ..Default::default()
    };
    let before = e.project().rsf().unwrap();
    let ctx = Context::default();
    draft.action(&ctx, Action::Import, e.project());
    let result = draft
        .busy
        .take()
        .unwrap()
        .recv_timeout(Duration::from_secs(30))
        .unwrap()
        .unwrap();
    let Reply::Preview(mut selection, message) = result else {
        panic!()
    };
    assert!(
        message.contains("Склады") && message.contains("Строка 2"),
        "{message}"
    );
    assert_eq!(selection.grids.len(), 2);
    assert_eq!(selection.choices[1].types[&1], "Date");
    assert_eq!(e.project().rsf().unwrap(), before);
    selection.choices[1].types.insert(1, "Text".into());
    let change = selection.import(e.project().clone()).unwrap();
    let tables = change.project.catalog_grids(Some(change.q)).unwrap();
    assert_eq!(tables[1].kinds[1], "Text");
    assert_eq!(tables[1].rows[0][1], "700");
}

#[test]
fn matrix_selection_keeps_original_sheets_and_returns_for_another_choice() {
    let (mut e, _dir, path) = setup();
    let mut p = e.project().clone();
    let a = p.add_catalog("Роли").unwrap();
    let b = p.add_catalog("Документы").unwrap();
    p.add_item(a, -1, "Пермь").unwrap();
    p.add_item(b, -1, "Размер").unwrap();
    let m = p.add_column(a, "Вход", "ElementList", b).unwrap();
    e.doc = Session::new(p, true);
    e.switch(View::Matrix);
    let mut selection = Selection::read_source(&path, BTreeSet::new(), true).unwrap();
    assert_eq!(selection.grids[&0].rows[0][1], "001");
    std::fs::write(&path, b"replaced").unwrap();
    selection.current = 1;
    selection.reload();
    assert_eq!(selection.grids.len(), 1);
    assert_eq!(selection.grids[&1].rows[0][1], "700");
    let mut d = Draft {
        revision: e.doc.revision(),
        matrix: Some(m),
        selection: Some(Box::new(selection)),
        ..Default::default()
    };
    let before = e.project().rsf().unwrap();
    e.preview_matrix_sheet(&mut d, m).unwrap();
    assert!(matches!(e.dialog, Some(Dialog::MatrixPaste(_))));
    assert_eq!(e.project().rsf().unwrap(), before);
}
#[test]
fn old_matrix_preview_cannot_redirect_a_sheet() {
    let (mut e, _dir, path) = setup();
    let selection = Selection::read_source(&path, BTreeSet::new(), true).unwrap();
    let mut d = Draft {
        revision: e.doc.revision(),
        matrix: Some(500),
        selection: Some(Box::new(selection)),
        ..Default::default()
    };
    e.doc
        .edit("Изменение", |p| p.add_catalog("Ещё один"))
        .unwrap();
    assert!(e.preview_matrix_sheet(&mut d, 500).is_err());
    assert!(d.selection.unwrap().grids.contains_key(&0));
}

fn complete_worker(e: &mut Editor, ui: &mut crate::desktop::test_window::Window) {
    let stop = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while matches!(e.dialog.as_ref(),Some(Dialog::ImportWorkbook(d)) if d.busy.is_some()) {
        assert!(
            std::time::Instant::now() < stop,
            "Время чтения тестовой книги истекло"
        );
        std::thread::yield_now();
        ui.redraw(e);
    }
    ui.redraw(e);
}

#[test]
fn workbook_form_opens_a_real_xlsx_selects_both_tabs_and_undoes_in_one_step() {
    let (mut e, _dir, path) = setup();
    let before = e.project().rsf().unwrap();
    e.open_workbook_import();
    let mut ui = crate::desktop::test_window::Window::new(&mut e, vec2(1190., 770.));
    ui.text(&mut e, &format!("\"{}\"", path.display()));
    ui.key(&mut e, Key::Enter, egui::Modifiers::NONE);
    complete_worker(&mut e, &mut ui);
    assert!(ui.shows("Регионы (2)") && ui.shows("Склады"));
    ui.click(&mut e, "Все видимые");
    complete_worker(&mut e, &mut ui);
    assert!(ui.shows("Выбрано листов · 2 из 2"));
    assert_eq!(e.project().rsf().unwrap(), before);
    ui.click(&mut e, "Импортировать");
    complete_worker(&mut e, &mut ui);
    assert!(e.dialog.is_none());
    let saved = Project::from_rsf(&e.project().rsf().unwrap()).unwrap();
    for (name, row, value) in [("Регионы (2)", "Урал", "001"), ("Склады", "Пермь", "700")]
    {
        let q = saved
            .catalogs()
            .into_iter()
            .find(|c| c.get("QUALIFIER_NAME") == name)
            .unwrap()
            .qualifier();
        let data = Grid::catalog(&saved.db, q).unwrap();
        assert_eq!(data.rows[0], [row, value]);
    }
    assert!(e.doc.undo());
    assert_eq!(e.project().rsf().unwrap(), before);
}

#[test]
fn workbook_form_on_a_small_screen_leaves_failed_and_cancelled_imports_unchanged() {
    let (mut e, dir, path) = setup();
    let before = e.project().rsf().unwrap();
    e.open_workbook_import();
    let mut ui = crate::desktop::test_window::Window::new(&mut e, vec2(840., 590.));
    ui.text(&mut e, &dir.path().join("Нет.xlsx").display().to_string());
    ui.click(&mut e, "Открыть");
    complete_worker(&mut e, &mut ui);
    assert!(
        matches!(e.dialog.as_ref(),Some(Dialog::ImportWorkbook(d)) if d.selection.is_none()&&!d.error.is_empty())
    );
    ui.click(&mut e, "Отмена");
    assert!(e.dialog.is_none());
    e.open_workbook_import();
    ui.redraw(&mut e);
    ui.text(&mut e, path.to_str().unwrap());
    ui.click(&mut e, "Открыть");
    complete_worker(&mut e, &mut ui);
    ui.click(&mut e, "Снять выбор");
    complete_worker(&mut e, &mut ui);
    assert!(
        matches!(e.dialog.as_ref(),Some(Dialog::ImportWorkbook(d)) if d.selection.as_ref().is_some_and(|s|s.grids.is_empty()))
    );
    ui.key(&mut e, Key::Enter, egui::Modifiers::COMMAND);
    assert!(e.dialog.is_some());
    ui.key(&mut e, Key::Escape, egui::Modifiers::NONE);
    assert!(e.dialog.is_none());
    assert_eq!(e.project().rsf().unwrap(), before);
}
