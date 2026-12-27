use super::Window;
use crate::desktop::*;

fn demo(dir: &std::path::Path) -> (Editor, Window) {
    let mut app = Editor::new(Preferences::from_dir(dir.to_owned()));
    app.request(Request::Demo);
    let window = Window::new(&mut app, vec2(1440., 980.));
    (app, window)
}

#[test]
fn about_copies_build_details_only_and_cancelled_exit_keeps_the_unsaved_edit() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, mut w) = demo(dir.path());
    app.file = Some(dir.path().join("Закрытая смета.rsf"));
    app.edit_page("Черновик", |p| {
        p.blocks[0].name = "Утвердить премии".into();
    });
    let saved = app.project().rsf().unwrap();
    w.redraw(&mut app);
    w.menu(&mut app, "Справка", "О программе");
    assert!(w.shows("Редактор моделей IDEF0 и DFD на Rust"));
    w.click(&mut app, "Скопировать сведения");
    assert!(w.shows("Скопировано"));
    assert_eq!(w.copied.len(), 1);
    let text = &w.copied[0];
    assert_eq!(text.lines().count(), 4);
    assert!(text.contains(env!("CARGO_PKG_VERSION")) && text.contains("Масштаб интерфейса"));
    assert!(!text.contains("Закрытая смета") && !text.contains("премии"));
    let path = dir.path().to_string_lossy().into_owned();
    assert!(!text.contains(&path));
    w.click(&mut app, "Закрыть");
    w.menu(&mut app, "Файл", "Выход");
    assert!(w.shows("Сохранить изменения?") && !app.quitting);
    w.click(&mut app, "Отмена");
    assert!(!app.quitting && app.doc.dirty() && app.dialog.is_none());
    assert_eq!(app.project().rsf().unwrap(), saved);
    app.history(false);
    assert!(!app.doc.dirty());
    assert!(!app.file.as_ref().unwrap().exists());
}

#[test]
fn settings_templates_streams_and_help_close_without_writing_to_the_model() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, mut w) = demo(dir.path());
    let before = app.project().rsf().unwrap();
    for (command, title, back) in [
        ("Параметры проекта…", "Параметры проекта", "Отмена"),
        ("Мои шаблоны…", "На этом компьютере", "Закрыть"),
        ("Потоки проекта…", "Показано", "Закрыть"),
    ] {
        w.menu(&mut app, "Модель", command);
        assert!(app.dialog.is_some() && w.shows(title), "{command}");
        w.click(&mut app, back);
        assert!(app.dialog.is_none(), "{command}");
    }
    w.menu(&mut app, "Справка", "Руководство");
    assert!(w.shows("Справка Tamus"));
    w.click(&mut app, "Закрыть");
    assert!(app.dialog.is_none() && !app.doc.dirty());
    assert_eq!(app.project().rsf().unwrap(), before);
}

#[test]
fn export_dialogs_explain_the_result_before_asking_for_a_destination() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, mut w) = demo(dir.path());
    let before = app.project().rsf().unwrap();
    for (command, title, back) in [
        ("Диаграммы IDEF0 · IDL…", "Windows-1251", "Отмена"),
        ("Проект для браузера · HTML…", "Добавить вложения", "Отмена"),
        ("Листы в изображения…", "Листы в изображения", "Закрыть"),
    ] {
        w.menu(&mut app, "Файл", "Экспорт");
        w.click(&mut app, command);
        assert!(app.dialog.is_some() && w.shows(title), "{command}");
        w.click(&mut app, back);
        assert!(app.dialog.is_none() && !app.doc.dirty(), "{command}");
    }
    assert_eq!(app.project().rsf().unwrap(), before);
}

// The asynchronous result can arrive on the final pass of a redraw.
// A centered modal may move after that pass. Wait for the painted button
// to settle, then submit exactly one press and release.
fn wait_preview(w: &mut Window, app: &mut Editor, message: &str) {
    let start = Instant::now();
    let mut previous = None;
    loop {
        w.redraw(app);
        let current = w
            .visible
            .iter()
            .find(|(t, _)| t == "Скрыть")
            .map(|(_, rect)| *rect);
        if app.preview.is_some() && w.shows(message) && current.is_some() && current == previous {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "{message}");
        previous = current;
    }
}

#[test]
fn temporary_browser_copy_requires_an_explicit_start_and_stops_after_reopening_the_menu() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, mut w) = demo(dir.path());
    app.prefs.options.port = 0;
    let command = "Локальный просмотр в браузере…";
    w.menu(&mut app, "Файл", command);
    assert!(app.preview.is_none() && w.shows("Только чтение"));
    w.click(&mut app, "Отмена");
    assert!(app.preview.is_none() && app.dialog.is_none());
    w.menu(&mut app, "Файл", command);
    w.click(&mut app, "Только запустить");
    wait_preview(&mut w, &mut app, "Сервер работает на 127.0.0.1");
    assert!(app.preview.is_some() && w.shows("Сервер работает на 127.0.0.1"));
    assert!(w.opened.is_empty());
    w.click(&mut app, "Скрыть");
    assert!(app.dialog.is_none() && app.preview.is_some());
    w.menu(&mut app, "Файл", "Локальный сервер · работает…");
    w.click(&mut app, "Остановить сервер");
    assert!(app.dialog.is_none() && app.preview.is_none());
    assert!(!app.doc.dirty() && w.copied.is_empty());
}

#[test]
fn block_menu_copies_only_the_chosen_styles_and_switches_to_the_inner_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = Editor::new(Preferences::from_dir(dir.path().to_owned()));
    let mut p = Project::demo();
    let root = p.models[0].root;
    let parent = &mut p.page_mut(root).unwrap().blocks[0];
    let id = parent.id;
    parent.font.size = 17;
    parent.font.style = 1;
    parent.fill = 0xffcc88;
    parent.ink = 0x123456;
    let donor = parent.clone();
    let children = p.page(id).unwrap().blocks.clone();
    assert!(!children.is_empty());
    let before = p.rsf().unwrap();
    app.doc = Session::new(p, true);
    app.switch(View::Diagram);
    app.doc.select(Some(Selection::Block(id)));
    app.open_properties();
    let size = vec2(1580., 1240.);
    let mut w = Window::new(&mut app, size);
    for (command, font, fill, ink) in [
        ("Только шрифт", true, false, false),
        ("Только заливка", false, true, false),
        ("Только цвет текста", false, false, true),
        ("Всё оформление", true, true, true),
    ] {
        let menu = "Применить стиль к потомкам";
        w.menu(&mut app, "Действия с блоком", menu);
        w.click(&mut app, command);
        let mut expected = children.clone();
        for block in expected.iter_mut().filter(|b| b.process()) {
            if font {
                block.font.clone_from(&donor.font);
            }
            if fill {
                block.fill = donor.fill;
            }
            if ink {
                block.ink = donor.ink;
            }
        }
        assert_eq!(
            app.project().page(id).unwrap().blocks,
            expected,
            "{command}"
        );
        assert!(app.doc.undo() && !app.doc.dirty());
        assert_eq!(app.project().rsf().unwrap(), before);
        app.doc.select(Some(Selection::Block(id)));
        w.redraw(&mut app);
    }
    let enter = "Открыть во внутренней вкладке";
    w.menu(&mut app, "Действия с блоком", enter);
    assert!(app.dialog.is_none() && !app.doc.dirty());
    assert_eq!(app.doc.page_id(), id);
    assert_eq!(app.project().rsf().unwrap(), before);
}

#[test]
fn refreshing_a_browser_copy_keeps_its_address_and_emits_only_one_open_request() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, mut w) = demo(dir.path());
    app.prefs.options.port = 0;
    w.menu(&mut app, "Файл", "Локальный просмотр в браузере…");
    w.click(&mut app, "Запустить и открыть");
    wait_preview(&mut w, &mut app, "Сервер работает на 127.0.0.1");
    assert_eq!(w.opened.len(), 1);
    assert!(w.opened[0].starts_with("http://127.0.0.1:"));
    w.click(&mut app, "Скрыть");
    assert!(app.dialog.is_none() && app.preview.is_some());
    app.edit_page("Изменить подпись", |p| {
        p.blocks[0].name.push_str(" · правка");
    });
    let updated = app.project().rsf().unwrap();
    w.redraw(&mut app);
    w.menu(&mut app, "Файл", "Локальный сервер · работает…");
    assert!(w.shows("Браузер показывает предыдущую копию"));
    w.click(&mut app, "Обновить копию");
    wait_preview(&mut w, &mut app, "Копия обновлена");
    w.click(&mut app, "Скопировать ссылку");
    assert_eq!(w.copied, w.opened);
    assert_eq!(w.opened.len(), 1);
    w.click(&mut app, "Остановить сервер");
    assert!(app.preview.is_none() && app.doc.dirty());
    assert_eq!(app.project().rsf().unwrap(), updated);
}
