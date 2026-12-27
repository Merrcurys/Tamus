//! Cross-window actions through the controls that a user sees.
use super::{Event, Modifiers, PointerButton, Window};
use crate::desktop::*;

fn editor(path: &Path, p: Project, view: View) -> Editor {
    let mut app = Editor::new(Preferences::from_dir(path.to_owned()));
    app.doc = Session::new(p, true);
    app.switch(view);
    app
}

fn show(app: &mut Editor) -> Window {
    Window::new(app, vec2(1550., 1180.))
}

fn await_label(w: &mut Window, app: &mut Editor, label: &str) {
    let start = Instant::now();
    while !w.shows(label) {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "Не видно «{label}»"
        );
        w.redraw(app);
        std::thread::yield_now();
    }
    w.redraw(app);
}

fn undo_all(app: &mut Editor, before: &[u8]) {
    while app.doc.can_undo().is_some() {
        assert!(app.doc.undo());
    }
    assert_eq!(app.project().rsf().unwrap(), before);
    assert!(!app.doc.dirty());
}

#[test]
fn model_menu_creates_a_second_model_and_deletes_it_only_after_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = editor(dir.path(), Project::demo(), View::Diagram);
    let mut w = show(&mut app);
    let first = app.doc.page_id();
    let before = app.project().rsf().unwrap();
    let count = app.project().models.len();
    w.menu(&mut app, "Модель", "Добавить модель…");
    assert!(w.shows("Название модели"));
    w.text(&mut app, "Отгрузки за месяц");
    w.click(&mut app, "Создать");
    let second = app.doc.page_id();
    assert_ne!(first, second);
    assert_eq!(app.doc.model().unwrap().name, "Отгрузки за месяц");
    assert_eq!(app.project().models.len(), count + 1);
    let both = app.project().rsf().unwrap();
    for choice in ["Отмена", "Удалить"] {
        w.menu(&mut app, "Модель", "Текущая модель");
        w.click(&mut app, "Удалить модель…");
        assert!(w.shows("Удалить модель?") && w.shows("Отгрузки за месяц"));
        assert_eq!(app.project().rsf().unwrap(), both);
        w.click(&mut app, choice);
        if choice == "Отмена" {
            assert_eq!(app.project().rsf().unwrap(), both);
            assert_eq!(app.doc.page_id(), second);
        }
    }
    let one = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
    assert!(one.page(first).is_some() && one.page(second).is_none());
    assert_eq!(one.models.len(), count);
    app.history(false);
    assert_eq!(app.project().rsf().unwrap(), both);
    undo_all(&mut app, &before);
}

#[test]
fn join_window_cancels_then_keeps_the_chosen_path_and_restores_both_on_undo() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::new("Исполнение", Notation::Dfd);
    let sheet = p.models[0].root;
    let [a, b] = [("Заказ", 230.), ("Ответ", 330.)].map(|(name, y)| {
        p.connect(
            sheet,
            End::Free(Point::new(120., y)),
            End::Free(Point::new(480., y)),
            name,
        )
        .unwrap()
    });
    let mut app = editor(dir.path(), p, View::Diagram);
    let arrows = [Selection::Arrow(a), Selection::Arrow(b)];
    app.doc.select_many(arrows.to_vec());
    let mut w = show(&mut app);
    let before = app.project().rsf().unwrap();
    let original = app.doc.page().unwrap().arrow(b).unwrap().ends();
    for action in ["Отмена", "Объединить"] {
        w.menu(&mut app, "Правка", "Объединить стрелки…");
        w.click(&mut app, &format!("#{b}"));
        assert!(w.shows("Исчезнут линии") && app.doc.can_undo().is_none());
        assert_eq!(app.project().rsf().unwrap(), before);
        w.click(&mut app, action);
        assert!(app.dialog.is_none());
    }
    assert_eq!(app.doc.selected(), Some(Selection::Arrow(b)));
    let copy = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
    let page = copy.page(sheet).unwrap();
    assert!(page.arrow(a).is_none());
    let edge = page.arrow(b).unwrap();
    assert_eq!(edge.ends(), original);
    assert!(edge.name.contains("Ответ") && edge.name.contains("Заказ"));
    app.history(false);
    assert_eq!(app.doc.selection(), &arrows);
    assert_eq!(app.project().rsf().unwrap(), before);
    assert!(app.doc.can_undo().is_none());
}

fn context_menu(w: &mut Window, app: &mut Editor, point: Point) {
    let center = pos2(w.size.x * 0.5, w.size.y * 0.5);
    let modifiers = Modifiers::NONE;
    w.input(app, vec![Event::PointerMoved(center)], modifiers);
    let delta = point - app.canvas.cursor.unwrap();
    let pos = center + vec2(delta.x as f32, delta.y as f32) * app.canvas.scale;
    w.input(app, vec![Event::PointerMoved(pos)], modifiers);
    assert!(app.canvas.cursor.unwrap().distance(point) < 0.02);
    for pressed in [true, false] {
        w.input(
            app,
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Secondary,
                pressed,
                modifiers,
            }],
            modifiers,
        );
    }
    w.redraw(app);
}

#[test]
fn right_click_places_a_leader_and_copies_style_only_to_matching_streams() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::new("Продажи", Notation::Idef0);
    let root = p.models[0].root;
    let q = p.add_catalog("Документы").unwrap();
    let invoice = p.add_item(q, -1, "Счёт").unwrap();
    for n in 0..3 {
        let y = 120. + 70. * f64::from(n);
        let id = p
            .connect(
                root,
                End::Free(Point::new(130., y)),
                End::Free(Point::new(540., y)),
                "Счёт",
            )
            .unwrap();
        let stream = p.page(root).unwrap().arrow(id).unwrap().stream;
        if n < 2 {
            p.set_stream_items(stream, &[(invoice, "".into())], false)
                .unwrap();
        }
    }
    let edges = &mut p.page_mut(root).unwrap().arrows;
    edges[0].color = 0xbc2233;
    edges[0].width = 2.;
    edges[1].alternative = true;
    edges[1].name = "Согласовать".into();
    let other = edges[2].clone();
    let before = p.rsf().unwrap();
    let was_leader = p.page(root).unwrap().arrow_geometry()[0].leader.is_some();
    let mut app = editor(dir.path(), p, View::Diagram);
    let mut w = show(&mut app);
    let point = Point::new(175., 120.);
    context_menu(&mut w, &mut app, point);
    w.click(&mut app, "Выноска (тильда)");
    let a = &app.doc.page().unwrap().arrows[0];
    assert!(a.label.is_some());
    assert_ne!(a.leader, was_leader);
    undo_all(&mut app, &before);
    w.redraw(&mut app);
    context_menu(&mut w, &mut app, point);
    w.click(&mut app, "Копировать оформление стрелки…");
    assert!(w.shows("Оформление стрелок"));
    w.click(&mut app, "Применить");
    let edges = &app.doc.page().unwrap().arrows;
    assert_eq!(edges[1].name, "Согласовать");
    assert_eq!(edges[1].color, 0xbc2233);
    assert_eq!(edges[1].width, 2.);
    assert_eq!(edges[2], other);
    undo_all(&mut app, &before);
}

#[test]
fn missing_connection_becomes_a_local_then_inherited_tunnel_from_the_inspector() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::demo();
    let root = p.models[0].root;
    let edge = p.page(root).unwrap().arrows[0].id;
    let first = tamus::hierarchy::Port::new(root, edge, 1);
    p.continue_arrow(first).unwrap();
    p.unlink_ports(first).unwrap();
    p.page_mut(root).unwrap().arrows[0].tunnel[1] = 0;
    let before = p.rsf().unwrap();
    let mut app = editor(dir.path(), p, View::Diagram);
    app.go(root, Some(Selection::Arrow(edge)));
    app.open_properties();
    let mut w = Window::new(&mut app, vec2(1550., 1400.));
    for (state, title, value) in [
        ("нет связи", "Локальный туннель", 3),
        ("туннель", "Туннель с учётом в отчётах", 1),
    ] {
        w.menu(&mut app, &format!("Конец  ·  {state}"), title);
        let saved = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
        assert_eq!(
            saved.page(root).unwrap().arrow(edge).unwrap().tunnel[1],
            value
        );
        assert!(app.doc.undo());
        assert!(app.doc.redo());
        w.redraw(&mut app);
    }
    undo_all(&mut app, &before);
}

#[test]
fn report_form_inserts_and_removes_one_column_or_a_whole_section() {
    use tamus::report::Section;
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::new("Склад", Notation::Idef0);
    let q = p.add_catalog("Магазины").unwrap();
    p.add_item(q, -1, "Северный").unwrap();
    let template = p.standard_report(q).unwrap();
    let id = p.add_report(-1, "Сводка", &template).unwrap();
    let before = p.rsf().unwrap();
    let mut app = editor(dir.path(), p, View::Reports);
    app.report.id = id;
    let mut w = show(&mut app);
    w.click(&mut app, "Форма");
    w.click(&mut app, "+ Таблица");
    for (button, count) in [("+ Столбец", 2), ("Убрать", 1)] {
        w.click(&mut app, button);
        assert!(w.shows(&format!("Столбцов · {count}")));
        let saved = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
        let t = saved.db.report_template(id).unwrap();
        assert_eq!(t.sections.len(), template.sections.len() + 1);
        assert!(
            matches!(t.sections.last(),Some(Section::Table{columns,..}) if columns.len()==count)
        );
    }
    w.click_from_end(&mut app, "Убрать", 1);
    let saved = app.project().db.report_template(id).unwrap();
    assert_eq!(saved.sections.len(), template.sections.len());
    undo_all(&mut app, &before);
}

#[test]
fn editing_matrix_labels_preserves_links_and_deletion_waits_for_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::empty();
    let a = p.add_catalog("Роли").unwrap();
    let b = p.add_catalog("Документы").unwrap();
    let x = p.add_item(a, -1, "Эксперт").unwrap();
    let y = p.add_item(b, -1, "Акт").unwrap();
    let attr = p.add_column(a, "Вход", "ElementList", b).unwrap();
    p.db.link(attr, x, y, Some("Согласование")).unwrap();
    let before = p.rsf().unwrap();
    let mut app = editor(dir.path(), p, View::Matrix);
    app.matrix_mode(attr, false);
    let mut w = show(&mut app);
    for title in ["Метки…", "Из связей", "+ RACI", "Применить"] {
        w.click(&mut app, title);
    }
    let labelled = app.project().rsf().unwrap();
    let copy = Project::from_rsf(&labelled).unwrap();
    let labels = copy.db.matrix_labels(attr);
    for name in ["Согласование", "R", "A", "C", "I"] {
        assert!(labels.iter().any(|s| s == name));
    }
    assert_eq!(copy.db.matrix_info()[0].tagged, 1);
    for title in [
        "Управление…",
        "Отметить найденные",
        "Удалить…",
        "Назад",
        "Удалить…",
    ] {
        w.click(&mut app, title);
        assert_eq!(app.project().rsf().unwrap(), labelled);
    }
    w.click(&mut app, "Удалить матрицы");
    let db = &app.project().db;
    assert!(db.attribute(attr).is_none());
    assert_eq!(db.label(x), "Эксперт");
    assert_eq!(db.label(y), "Акт");
    assert!(app.doc.undo());
    assert_eq!(app.project().rsf().unwrap(), labelled);
    undo_all(&mut app, &before);
}

#[test]
fn group_menu_splits_and_joins_a_nested_list_after_the_preview() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::demo();
    let q = p.add_catalog("Регионы").unwrap();
    let root = p.add_item(q, -1, "Урал").unwrap();
    let city = p.add_item(q, root, "Курган").unwrap();
    p.add_item(q, -1, "Волга").unwrap();
    let before = p.rsf().unwrap();
    let mut app = editor(dir.path(), p, View::Catalog);
    app.select_data_source(q);
    let mut w = show(&mut app);
    w.menu(&mut app, "Группы", "Поля списка классификаторов…");
    assert!(w.shows("Выбор столбцов действует"));
    w.click(&mut app, "Только выбранные");
    w.click(&mut app, "Закрыть");
    assert!(!app.doc.dirty());
    w.menu(&mut app, "Группы", "Разделить на классификаторы…");
    await_label(&mut w, &mut app, "Классификаторов —");
    assert_eq!(app.project().rsf().unwrap(), before);
    w.click(&mut app, "Создать группу");
    assert!(app.project().db.is_catalog_group(q));
    let split = app.project().rsf().unwrap();
    w.click(&mut app, "Собрать в одну таблицу…");
    await_label(&mut w, &mut app, "Классификаторов —");
    assert_eq!(app.project().rsf().unwrap(), split);
    w.click(&mut app, "Собрать таблицу");
    let copy = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
    assert_eq!(copy.db.items(q).len(), 3);
    assert_eq!(copy.db.label(city), "Курган");
    assert!(app.doc.undo());
    assert_eq!(app.project().rsf().unwrap(), split);
    undo_all(&mut app, &before);
}

#[test]
fn nested_row_copy_creates_a_new_row_only_for_the_chosen_recipient() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::demo();
    let q = p.add_catalog("Договоры").unwrap();
    let a = p.add_item(q, -1, "Расчёт").unwrap();
    let b = p.add_item(q, -1, "Расчёт 2").unwrap();
    let group = p.add_column(q, "Таблица", "Table", -1).unwrap();
    let row = p.add_table_row(a, group).unwrap();
    let before = p.rsf().unwrap();
    let mut app = editor(dir.path(), p, View::Catalog);
    app.select_data_source(q);
    app.edit_cell(a, group);
    app.catalog.item = row;
    let mut w = show(&mut app);
    w.click(&mut app, "Копировать или перенести…");
    w.click(&mut app, &format!("#{b}   Расчёт 2"));
    assert_eq!(app.project().rsf().unwrap(), before);
    w.click(&mut app, "Копировать · 1");
    let bytes = app.project().rsf().unwrap();
    let copy = Project::from_rsf(&bytes).unwrap();
    assert_eq!(copy.db.table_rows(a, group), [row]);
    let other = copy.db.table_rows(b, group);
    assert_eq!(other.len(), 1);
    assert_ne!(other[0], row);
    undo_all(&mut app, &before);
    assert!(app.doc.redo());
    assert_eq!(app.project().rsf().unwrap(), bytes);
}

#[test]
fn debugger_menu_steps_then_copies_the_actual_result_without_changing_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = editor(dir.path(), Project::demo(), View::Diagram);
    let before = app.project().rsf().unwrap();
    let mut w = show(&mut app);
    w.menu(&mut app, "Модель", "Отладчик JavaScript…");
    w.click(&mut app, "Начать");
    await_label(&mut w, &mut app, "Стек вызовов");
    w.click(&mut app, "Стек вызовов");
    assert!(w.shows("строка 1"));
    w.click(&mut app, "Шаг");
    await_label(&mut w, &mut app, "строка 2");
    w.click(&mut app, "Продолжить");
    await_label(&mut w, &mut app, "Результат");
    w.click(&mut app, "Копировать");
    assert!(w.copied.last().is_some_and(|s| !s.trim().is_empty()));
    w.click(&mut app, "К тексту");
    w.click(&mut app, "Закрыть");
    assert!(app.dialog.is_none());
    assert!(!app.doc.dirty());
    assert_eq!(app.project().rsf().unwrap(), before);
}

#[test]
fn accessible_catalog_removal_waits_for_confirmation_and_restores_the_original_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::empty();
    let q = p.add_catalog("Этапы").unwrap();
    let first = p.add_item(q, -1, "Получить заявку").unwrap();
    let item = p.add_item(q, -1, "Сверить накладную").unwrap();
    let last = p.add_item(q, -1, "Передать в архив").unwrap();
    let before = p.rsf().unwrap();
    let mut app = editor(dir.path(), p, View::Catalog);
    app.select_data_source(q);
    app.catalog.item = item;
    let mut w = show(&mut app);
    for button in ["Отмена", "Удалить"] {
        w.accessible_button(&mut app, "Удалить выбранный элемент");
        assert!(w.shows("Удалить элемент?") && w.shows("Сверить накладную"));
        w.key(&mut app, Key::Enter, Modifiers::NONE);
        assert!(w.shows("Удалить элемент?") && !app.doc.dirty());
        w.click(&mut app, button);
        if button == "Отмена" {
            assert_eq!(app.project().rsf().unwrap(), before);
            assert!(app.doc.can_undo().is_none());
        }
    }
    assert_eq!(app.project().db.children(q, -1), [first, last]);
    let reopened = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
    assert_eq!(reopened.db.children(q, -1), [first, last]);
    assert!(app.doc.undo());
    assert_eq!(app.project().db.children(q, -1), [first, item, last]);
    assert_eq!(app.project().rsf().unwrap(), before);
}
