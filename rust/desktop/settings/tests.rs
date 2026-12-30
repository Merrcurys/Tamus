use super::*;
use std::fs;

#[test]
fn application_settings_apply_atomically_and_survive_restart_without_editing_the_model() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.json");
    fs::write(&path, br#"{"dark":true,"author":"Old","grid":true}"#).unwrap();
    let mut app = Editor::new(Preferences::from_dir(dir.path().into()));
    assert_eq!(app.prefs.options, Options::default());
    app.request(Request::Demo);
    let revision = app.doc.revision();
    let original = app.project().models.clone();
    app.open_settings();
    let Some(Dialog::Settings(mut f)) = app.dialog.take() else {
        panic!()
    };
    assert_eq!(f.old.theme, Dark);
    assert!(!f.guard());
    f.draft.author = "Автор шаблона".into();
    f.draft.ramus_keys = true;
    f.draft.theme = Light;
    f.draft.grid = false;
    f.draft.options.brushes[0].font.name = "Liberation Mono".into();
    f.draft.options.brushes[2].fill = 0x5bad89;
    f.draft.options.rename_on_double = true;
    f.draft.options.secondary = 6;
    f.draft.options.tables[1].on = true;
    f.draft.options.reopen = true;
    f.draft.options.preview_at_start = true;
    f.draft.options.port = 443;
    assert!(f.guard());
    assert!(f.draft.apply(&mut app.prefs).is_err());
    assert!(Saved::read(&app.prefs) == f.old);
    assert!(Saved::read(&Preferences::from_dir(dir.path().into())) == f.old);
    f.draft.options.port = 8101;
    let broken = tempfile::tempdir().unwrap();
    let file = broken.path().join("file");
    fs::write(&file, b"ordinary file").unwrap();
    app.prefs.dir = Some(file);
    assert!(f.draft.apply(&mut app.prefs).is_err());
    assert!(Saved::read(&app.prefs) == f.old);
    app.prefs.dir = Some(dir.path().into());
    app.prefs.recent.push(dir.path().join("В процессе.rsf"));
    f.draft.apply(&mut app.prefs).unwrap();
    let loaded = Preferences::from_dir(dir.path().into());
    assert_eq!(loaded.options, f.draft.options);
    assert_eq!(loaded.author, f.draft.author);
    assert!(loaded.ramus_keys && !loaded.dark && !loaded.follow_system && !loaded.grid);
    assert_eq!(loaded.recent, app.prefs.recent);
    assert_eq!(original, app.project().models);
    assert_eq!(app.doc.revision(), revision);
    assert!(!app.doc.dirty() && app.preview.is_none());
    f.tab = Tab::Objects;
    f.reset_page();
    assert_eq!(f.draft.options.brushes[0], defaults::Brush::default());
    assert_eq!(f.draft.options.brushes[2].fill, 0x5bad89);
    assert_eq!(app.prefs.options.brushes[0].font.name, "Liberation Mono");
}

#[test]
fn last_opened_project_is_opt_in_and_cannot_hide_recovery_or_replace_an_explicit_file() {
    let dir = tempfile::tempdir().unwrap();
    let last = dir.path().join("Учебный.RSF");
    let other = dir.path().join("Другой.rsf");
    let data = Project::demo().rsf().unwrap();
    fs::write(&last, &data).unwrap();
    let mut app = Editor::new(Preferences::from_dir(dir.path().into()));
    app.prefs.recent = vec![last.clone()];
    assert_eq!(app.launch_path(None), None);
    app.prefs.options.reopen = true;
    assert_eq!(app.launch_path(None).as_ref(), Some(&last));
    assert_eq!(app.launch_path(Some(other.clone())).as_ref(), Some(&other));
    app.prefs.recent.insert(0, other.clone());
    assert!(app.launch_path(None).is_none());
    app.prefs.recent.remove(0);
    app.request(Request::Open(last));
    app.start_preview_if_requested();
    assert!(app.dialog.is_none() && app.preview.is_none());
    app.prefs.options.preview_at_start = true;
    app.start_preview_if_requested();
    assert!(matches!(app.dialog, Some(Dialog::Preview(_))));
    assert!(app.preview.is_none());
    app.request(Request::Demo);
    app.start_preview_if_requested();
    assert!(app.dialog.is_none());
    app.request(Request::Open(other.clone()));
    app.start_preview_if_requested();
    assert!(matches!(app.dialog, Some(Dialog::Error(_))));
    fs::write(dir.path().join("recovery-test.rsf"), data).unwrap();
    app.prefs.refresh_copies();
    assert!(!app.prefs.recovery.is_empty());
    assert_eq!(app.launch_path(None), None);
    assert_eq!(app.launch_path(Some(other.clone())), Some(other));
}

#[test]
fn independent_palettes_preserve_readability_and_never_tint_exported_paper() {
    let p = Project::demo();
    let m = &p.models[0];
    let d = &m.pages[&m.root];
    let export = render::svg(m, m.root).unwrap();
    let mut o = Options::default();
    assert_eq!(o.sheet_style(), render::SheetStyle::Original);
    o.paper = [0x090d11, 0xfefefa];
    assert!(matches!(
        o.sheet_style(),
        render::SheetStyle::Display { dark: true, .. }
    ));
    o.paper = [0xfefefa, 0x22334b];
    assert!(matches!(
        o.sheet_style(),
        render::SheetStyle::Display { dark: false, .. }
    ));
    o.smooth = false;
    o.cache = false;
    assert!(o.tables[0].row(1).is_none());
    let t = &mut o.tables[1];
    t.on = true;
    t.ink = 0x101010;
    t.row = [0x101010, 0xffffff];
    t.link = 0;
    t.marker = 0x010101;
    assert_eq!(t.row(1).unwrap().1, Color::WHITE);
    assert_eq!(t.row(2).unwrap().1, defaults::rgb(0x101010));
    assert_eq!(t.marker(), Color::WHITE);
    t.stripes = false;
    assert_eq!(t.row(2), t.row(1));
    let ctx = Context::default();
    theme::activate(&ctx, true);
    assert_eq!(sheet_style(), render::SheetStyle::Original);
    theme::screen_options(&o);
    assert_eq!(theme::quality(), (false, false));
    let night = render::display_sheet(m, d, sheet_style()).unwrap().0;
    assert!(night.contains("#fefefa"));
    assert_eq!(render::svg(m, m.root).unwrap(), export);
    theme::activate(&ctx, false);
    theme::screen_options(&o);
    assert_eq!(render::display_sheet(m, d, sheet_style()).unwrap().0, night);
    assert_eq!(o.rows(), o.tables[0]);
    theme::activate(&ctx, false);
}

#[test]
fn settings_window_previews_shapes_and_both_table_palettes_without_writing_the_document() {
    let mut app = Editor::new(Preferences::default());
    app.request(Request::Demo);
    let before = app.project().rsf().unwrap();
    let current = app.prefs.options.clone();
    app.open_settings();
    let mut ui = crate::desktop::test_window::Window::new(&mut app, vec2(1110., 760.));
    ui.click(&mut app, "Редактор");
    ui.click(&mut app, "Новые объекты");
    for (index, title) in defaults::NAMES.iter().enumerate() {
        ui.click(&mut app, title);
        let Some(Dialog::Settings(f)) = &app.dialog else {
            panic!()
        };
        assert!(f.tab == Tab::Objects && f.brush == index);
        assert!(f.sample.as_ref().is_some_and(Result::is_ok));
    }
    ui.click(&mut app, "Внешний вид");
    ui.click(&mut app, "Экран");
    assert!(
        matches!(&app.dialog,Some(Dialog::Settings(f)) if f.tab==Tab::Screen && f.sample.as_ref().is_some_and(Result::is_ok))
    );
    ui.click(&mut app, "Таблицы и матрицы");
    ui.click(&mut app, "Тёмная");
    assert!(matches!(&app.dialog,Some(Dialog::Settings(f)) if f.tab==Tab::Tables&&f.dark));
    ui.click(&mut app, "Светлая");
    assert!(matches!(&app.dialog,Some(Dialog::Settings(f)) if f.tab==Tab::Tables&&!f.dark));
    ui.click(&mut app, "Отмена");
    assert!(app.dialog.is_none());
    assert!(app.prefs.options == current);
    assert_eq!(app.project().rsf().unwrap(), before);
}

#[test]
fn narrow_settings_search_and_discard_keep_document_and_panels_intact() {
    use crate::desktop::test_window::Window;
    let mut app = Editor::new(Preferences::default());
    app.request(Request::Demo);
    let initial = app.project().rsf().unwrap();
    let revision = app.doc.revision();
    let grid = app.prefs.grid;
    let mut w = Window::new(&mut app, vec2(820., 560.));
    let sides = app.visible_sides();
    assert_ne!(sides.0, sides.1);
    w.key(&mut app, Key::Comma, egui::Modifiers::COMMAND);
    w.click(&mut app, "Поиск по настройкам");
    w.text(&mut app, "рамка");
    assert!(!w.shows("Модели API"));
    w.click(&mut app, "Редактор");
    w.click(&mut app, "Исходный лист с рамкой");
    w.click(&mut app, "Сетка");
    w.key(&mut app, Key::Escape, egui::Modifiers::NONE);
    assert!(w.shows("Закрыть без сохранения"));
    w.click(&mut app, "Продолжить правку");
    w.click(&mut app, "Применить");
    assert!(app.dialog.is_none() && app.prefs.original_sheet && app.prefs.grid != grid);
    app.open_settings();
    w.redraw(&mut app);
    w.click(&mut app, "Внешний вид");
    w.click(&mut app, "Тёмная");
    w.accessible_button(&mut app, "Закрыть настройки");
    w.click(&mut app, "Закрыть без сохранения");
    assert!(app.dialog.is_none());
    assert_eq!(app.project().rsf().unwrap(), initial);
    assert_eq!(app.doc.revision(), revision);
    assert!(!app.doc.dirty() && app.doc.can_undo().is_none());
    assert_eq!(app.visible_sides(), sides);
}
