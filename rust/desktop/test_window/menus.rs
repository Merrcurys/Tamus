use super::Window;
use crate::desktop::*;

fn demo(dir: &std::path::Path) -> (Editor, Window) {
    let mut app = Editor::new(Preferences::from_dir(dir.to_owned()));
    app.request(Request::Demo);
    let window = Window::new(&mut app, vec2(1440., 980.));
    (app, window)
}

#[test]
fn tree_filter_can_be_cleared_without_changing_the_diagram() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, mut w) = demo(dir.path());
    let before = app.doc.page_id();
    app.tree_filter = "xyz-filter".into();
    w.redraw(&mut app);
    let cross = w
        .visible
        .iter()
        .filter(|(s, _)| s == "×")
        .min_by(|a, b| a.1.left().total_cmp(&b.1.left()))
        .unwrap()
        .1;
    w.click_at(&mut app, cross.center());
    assert!(app.tree_filter.is_empty());
    assert_eq!(before, app.doc.page_id());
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
    assert!(w.shows("Безридный Илья") && w.shows("Себежко Александр"));
    assert!(!w.shows("Ramus"));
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
        if command == "Мои шаблоны…" {
            w.submenu(&mut app, "Модель", "Шаблоны", command);
        } else {
            w.menu(&mut app, "Модель", command);
        }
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
        if command != "Листы в изображения…" {
            w.click(&mut app, "Обмен данными");
        }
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
    w.submenu(&mut app, "Файл", "Просмотр", command);
    assert!(app.preview.is_none() && w.shows("Только чтение"));
    w.click(&mut app, "Отмена");
    assert!(app.preview.is_none() && app.dialog.is_none());
    w.submenu(&mut app, "Файл", "Просмотр", command);
    w.click(&mut app, "Только запустить");
    wait_preview(&mut w, &mut app, "Сервер работает на 127.0.0.1");
    assert!(app.preview.is_some() && w.shows("Сервер работает на 127.0.0.1"));
    assert!(w.opened.is_empty());
    w.click(&mut app, "Скрыть");
    assert!(app.dialog.is_none() && app.preview.is_some());
    w.submenu(&mut app, "Файл", "Просмотр", "Локальный сервер · работает…");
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
    w.submenu(
        &mut app,
        "Файл",
        "Просмотр",
        "Локальный просмотр в браузере…",
    );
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
    w.submenu(&mut app, "Файл", "Просмотр", "Локальный сервер · работает…");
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

#[test]
fn edit_menu_transfers_the_process_and_child_sheet_only_on_paste() {
    fn add(p: &mut Project, sheet: Id, x: f64, title: &str) -> Id {
        p.add_block(sheet, Point::new(x, 210.), title, 3).unwrap()
    }

    let mut p = Project::new("Исполнение", Notation::Idef0);
    let root = p.models[0].root;
    let from = add(&mut p, root, 115., "Заказы");
    let to = add(&mut p, root, 600., "Поставки");
    p.decompose(root, from, Notation::Idef0).unwrap();
    p.decompose(root, to, Notation::Idef0).unwrap();
    let source = add(&mut p, from, 110., "Принять");
    let process = add(&mut p, from, 460., "Согласовать");
    add(&mut p, to, 450., "Подготовить");
    p.connect(
        from,
        End::Block(source, Side::Right, 0.5),
        End::Block(process, Side::Left, 0.25),
        "Заявление",
    )
    .unwrap();
    p.decompose(from, process, Notation::Idef0).unwrap();
    let child = add(&mut p, process, 300., "Подписать");
    p.page_mut(process).unwrap().arrows[0].b = End::Block(child, Side::Left, 0.5);
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let stream = p.page(from).unwrap().arrows[0].stream;
    let before = p.rsf().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut app = Editor::new(Preferences::from_dir(dir.path().into()));
    app.doc = Session::new(p, true);
    app.go(from, Some(Selection::Block(process)));
    let mut w = Window::new(&mut app, vec2(1500., 1060.));
    let cut = "Перенести на другой лист";
    w.menu(&mut app, "Правка", cut);
    assert!(app.pending_move.is_some() && w.shows("Выберите другой лист"));
    assert_eq!(app.project().rsf().unwrap(), before);
    w.click(&mut app, "Отмена   Esc");
    assert!(app.pending_move.is_none() && !app.doc.dirty());
    assert_eq!(app.project().rsf().unwrap(), before);

    app.doc.select(Some(Selection::Block(process)));
    w.redraw(&mut app);
    w.menu(&mut app, "Правка", cut);
    app.go(to, None);
    w.redraw(&mut app);
    assert!(w.shows("Перенести сюда") && app.doc.can_undo().is_none());
    w.menu(&mut app, "Правка", "Вставить");
    assert!(app.pending_move.is_none() && app.doc.dirty());
    assert_eq!(app.doc.selected(), Some(Selection::Block(process)));
    let moved = app.project().rsf().unwrap();
    let copy = Project::from_rsf(&moved).unwrap();
    assert!(copy.page(from).unwrap().block(process).is_none());
    assert!(copy.page(to).unwrap().block(process).is_some());
    assert!(copy.page(process).unwrap().block(child).is_some());
    for id in [from, to, process] {
        let edges = &copy.page(id).unwrap().arrows;
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].stream, stream);
    }
    app.history(false);
    assert_eq!(app.project().rsf().unwrap(), before);
    assert!(app.doc.can_undo().is_none() && !app.doc.dirty());
    app.history(true);
    assert_eq!(app.project().rsf().unwrap(), moved);
}

#[test]
fn aligning_a_block_or_sheet_and_switching_the_grid_respects_the_saved_project() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::demo();
    let page = p.models[0].root;
    let id = p.page(page).unwrap().blocks[0].id;
    for offset in [0.09, 0.12] {
        p.connect(
            page,
            End::Border(Side::Left, offset),
            End::Block(id, Side::Left, offset),
            "Заказ",
        )
        .unwrap();
    }
    let before = p.rsf().unwrap();
    let mut expected = p.page(page).unwrap().clone();
    assert!(expected.center_ports(id).unwrap() > 0);
    let mut app = Editor::new(Preferences::from_dir(dir.path().into()));
    app.doc = Session::new(p, true);
    app.go(page, Some(Selection::Block(id)));
    app.open_properties();
    let mut w = Window::new(&mut app, vec2(1600., 1240.));
    w.menu(&mut app, "Действия с блоком", "Центрировать стрелки");
    assert_eq!(app.doc.page().unwrap().arrows, expected.arrows);
    let aligned = app.project().rsf().unwrap();
    assert_ne!(aligned, before);
    assert_eq!(app.doc.selected(), Some(Selection::Block(id)));
    let revision = app.doc.revision();
    w.submenu(
        &mut app,
        "Модель",
        "Расположение стрелок",
        "Центрировать все стрелки",
    );
    assert_eq!(app.doc.revision(), revision);
    app.history(false);
    assert_eq!(app.project().rsf().unwrap(), before);
    w.redraw(&mut app);
    w.submenu(
        &mut app,
        "Модель",
        "Расположение стрелок",
        "Центрировать все стрелки",
    );
    assert_eq!(app.project().rsf().unwrap(), aligned);
    app.history(false);
    assert_eq!(app.project().rsf().unwrap(), before);
    assert!(!app.doc.dirty() && app.doc.can_undo().is_none());

    w.redraw(&mut app);
    let grid = app.prefs.grid;
    w.submenu(&mut app, "Вид", "Инструменты и сетка", "Показать сетку");
    w.key(&mut app, Key::Escape, egui::Modifiers::NONE);
    assert_eq!(app.prefs.grid, !grid);
    let button = format!("Точки сетки  ·  {}", app.prefs.grid_key().name());
    w.accessible_button(&mut app, &button);
    assert_eq!(app.prefs.grid, grid);
    w.accessible_button(&mut app, &button);
    assert_eq!(app.prefs.grid, !grid);
    assert_eq!(app.project().rsf().unwrap(), before);
    assert!(app.doc.can_undo().is_none() && !app.doc.dirty());
}

#[test]
fn choose_a_block_count_before_creating_a_child_diagram_then_undo_in_one_step() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, mut w) = demo(dir.path());
    let parent = app.doc.page().unwrap().blocks[0].id;
    let process = app.project().page(parent).unwrap().blocks[0].id;
    let before = app.project().rsf().unwrap();
    let select = Some(Selection::Block(process));
    let choice = "Открыть декомпозицию";
    let count = |app: &Editor| match &app.dialog {
        Some(Dialog::Decompose(f)) => f.count,
        _ => panic!("Ожидается выбор числа блоков"),
    };
    app.go(parent, select);
    w.redraw(&mut app);
    w.submenu(&mut app, "Модель", "Вкладки и уровни", choice);
    assert_eq!(count(&app), tamus::decomposition::DEFAULT);
    w.click(&mut app, "5");
    assert_eq!(count(&app), 5);
    w.click(&mut app, "Отмена");
    assert!(app.dialog.is_none() && app.doc.can_undo().is_none());
    assert_eq!(app.project().rsf().unwrap(), before);

    app.doc.select(select);
    w.redraw(&mut app);
    w.submenu(&mut app, "Модель", "Вкладки и уровни", choice);
    w.click(&mut app, "6");
    assert_eq!(count(&app), 6);
    w.click(&mut app, "+");
    assert_eq!(count(&app), 7);
    w.click(&mut app, "−");
    assert_eq!(count(&app), 6);
    assert_eq!(app.doc.page_id(), parent);
    assert_eq!(app.project().rsf().unwrap(), before);
    w.click(&mut app, "Создать");
    assert!(app.dialog.is_none() && app.doc.dirty());
    assert_eq!(app.doc.page_id(), process);
    let after = app.project().rsf().unwrap();
    let reopened = Project::from_rsf(&after).unwrap();
    assert_eq!(reopened.page(process).unwrap().blocks.len(), 6);
    app.history(false);
    assert_eq!(app.project().rsf().unwrap(), before);
    assert!(app.doc.can_undo().is_none() && !app.doc.dirty());
    app.history(true);
    assert_eq!(app.project().rsf().unwrap(), after);
}

#[test]
fn properties_choose_each_standard_process_kind_and_a_sheet_status_in_the_visible_editor() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::new("Исполнение", Notation::Idef0);
    p.models[0].author = "Первый автор".into();
    let sheet = p.models[0].root;
    let id = p
        .add_block(sheet, Point::new(340., 190.), "Согласование", 3)
        .unwrap();
    let before = p.rsf().unwrap();
    let mut app = Editor::new(Preferences::from_dir(dir.path().into()));
    app.doc = Session::new(p, true);
    app.go(sheet, Some(Selection::Block(id)));
    app.open_properties();
    let mut w = Window::new(&mut app, vec2(1580., 1240.));
    let mut current = "Операция";
    for (expected, label) in [
        (0, "Комплекс процессов"),
        (1, "Процесс"),
        (2, "Часть процесса"),
        (3, "Операция"),
        (4, "Действие"),
    ] {
        assert!(w.shows("Тип блока"));
        w.click(&mut app, current);
        w.click(&mut app, label);
        let copy = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
        let block = copy.page(sheet).unwrap().block(id).unwrap();
        assert_eq!(block.kind, expected, "{label}");
        assert_eq!(block.name, "Согласование");
        current = label;
    }
    app.doc.select(None);
    w.redraw(&mut app);
    assert!(w.shows("Свойства модели"));
    let field = w
        .visible
        .iter()
        .filter(|(s, _)| s == "Первый автор")
        .max_by(|a, b| a.1.left().total_cmp(&b.1.left()))
        .unwrap()
        .1;
    w.click_at(&mut app, field.center());
    w.key(&mut app, Key::A, egui::Modifiers::COMMAND);
    w.text(&mut app, "Автор модели");
    let copy = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
    assert_eq!(copy.models[0].author, "Автор модели");
    let status = app.doc.page().unwrap().status;
    let previous = model::STATUSES[status.clamp(0, 4) as usize];
    let choice = if status == 2 { 1 } else { 2 };
    w.click(&mut app, previous);
    w.click(&mut app, model::STATUSES[choice]);
    let copy = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
    assert_eq!(copy.page(sheet).unwrap().status, choice as i32);
    while app.doc.can_undo().is_some() {
        assert!(app.doc.undo());
    }
    assert_eq!(app.project().rsf().unwrap(), before);
    assert!(!app.doc.dirty());
}

#[test]
fn layout_regression_navigator_preserves_project_width() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, mut w) = demo(dir.path());
    let width = |w: &Window| {
        egui::containers::panel::PanelState::load(&w.ctx, egui::Id::new("navigator"))
            .unwrap()
            .rect
            .width()
    };
    let before = width(&w);
    app.switch(View::Navigator);
    for _ in 0..5 {
        w.redraw(&mut app);
    }
    assert!(
        (width(&w) - before).abs() < 1.,
        "{} -> {}",
        before,
        width(&w)
    );
}

#[test]
fn palette_changes_only_the_chosen_block_color_and_undo_restores_it() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, mut w) = demo(dir.path());
    let original = app.doc.page().unwrap().blocks[0].clone();
    app.doc.select(Some(Selection::Block(original.id)));
    app.open_properties();
    w.redraw(&mut app);
    for (label, ink) in [("Цвет текста", true), ("Заливка", false)] {
        w.click(&mut app, label);
        assert!(w.shows("HEX"));
        w.accessible_button(&mut app, "#2563EB");
        let block = app.doc.page().unwrap().block(original.id).unwrap();
        assert_eq!(block.ink, if ink { 0x2563eb } else { original.ink });
        assert_eq!(block.fill, if ink { original.fill } else { 0x2563eb });
        assert!(app.doc.undo());
        app.doc.select(Some(Selection::Block(original.id)));
        w.redraw(&mut app);
    }
}
