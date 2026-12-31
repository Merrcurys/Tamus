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
    w.submenu(&mut app, "Модель", "Сценарии", "Отладчик JavaScript…");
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
        w.click(&mut app, "Запись");
        w.accessible_button(&mut app, "Удалить элемент…");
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

#[test]
fn accessible_project_tree_exposes_every_section_and_opens_sheets_separately_from_folding() {
    use egui::accesskit::Action;
    let dir = tempfile::tempdir().unwrap();
    let mut app = editor(dir.path(), Project::demo(), View::Diagram);
    let mut w = show(&mut app);
    for (name, view) in [
        ("Классификаторы", View::Catalog),
        ("Матрицы", View::Matrix),
        ("Отчёты", View::Reports),
        ("Графики", View::Charts),
        ("Навигатор", View::Navigator),
        ("Диаграммы", View::Diagram),
    ] {
        w.accessible_button(&mut app, name);
        assert_eq!(app.view, view);
    }
    let tree = app.doc.model().unwrap().tree();
    let title = |i: usize| format!("{} · {}", tree[i].code, tree[i].name);
    assert_eq!(app.doc.page_id(), tree[0].id);
    w.accessible_action(&mut app, &title(0), Action::Collapse);
    assert!(app.folded.contains(&tree[0].id));
    assert_eq!(app.doc.page_id(), tree[0].id);
    w.accessible_action(&mut app, &title(0), Action::Expand);
    assert!(!app.folded.contains(&tree[0].id));
    w.accessible_button(&mut app, &title(1));
    assert_eq!(app.doc.page_id(), tree[1].id);
    w.accessible_button(&mut app, &title(2));
    assert_eq!(app.doc.selected(), Some(Selection::Block(tree[2].id)));
    assert!(!app.doc.dirty() && app.doc.can_undo().is_none());
}

#[test]
fn accessible_catalog_and_report_trees_select_the_requested_entries_and_keep_the_model() {
    use egui::accesskit::Action;
    use tamus::catalog::CatalogDrop;
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::demo();
    let folder = p.add_catalog("Адреса").unwrap();
    let q = p.add_catalog("Филиалы").unwrap();
    p.move_catalog(q, CatalogDrop::Inside(folder)).unwrap();
    let first = p.add_item(q, -1, "Области").unwrap();
    let sub = p.add_item(q, first, "Город").unwrap();
    let template = p.standard_report(q).unwrap();
    let report = p.add_report(-1, "Журнал", &template).unwrap();
    let child = p.add_report(report, "Каталог адресов", &template).unwrap();
    let mut app = editor(dir.path(), p, View::Catalog);
    app.select_data_source(folder);
    let mut w = show(&mut app);
    // Hover the disclosure triangle without clicking it. The separate
    // accessibility command should open the folder, not collapse it.
    w.ctx.enable_accesskit();
    let tree = w.render(&mut app, vec![], Modifiers::NONE).unwrap();
    let (_, folder_node) = tree
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some("Адреса") && n.supports_action(Action::Collapse))
        .unwrap();
    let bounds = folder_node.bounds().unwrap();
    let pos = pos2(bounds.x0 as f32 + 6., ((bounds.y0 + bounds.y1) / 2.) as f32);
    w.input(&mut app, vec![Event::PointerMoved(pos)], Modifiers::NONE);
    w.accessible_button(&mut app, "Адреса");
    w.accessible_action(&mut app, "Адреса", Action::Collapse);
    w.accessible_action(&mut app, "Адреса", Action::Expand);
    w.accessible_button(&mut app, "Филиалы");
    assert_eq!(app.catalog.q, q);
    w.accessible_action(&mut app, "Свернуть · Области", Action::Collapse);
    assert!(!w.shows("Город"));
    w.accessible_action(&mut app, "Развернуть · Области", Action::Expand);
    w.accessible_button(&mut app, "Город");
    assert_eq!(app.catalog.item, sub);
    w.click(&mut app, "Отмена");
    w.accessible_button(&mut app, "Отчёты");
    w.accessible_action(&mut app, "Журнал", Action::Collapse);
    w.accessible_action(&mut app, "Журнал", Action::Expand);
    w.accessible_button(&mut app, "Каталог адресов");
    assert_eq!(app.report.id, child);
    assert!(!app.doc.dirty() && app.doc.can_undo().is_none());
}

#[test]
fn accessible_matrix_distinguishes_the_active_empty_cell_and_both_kinds_of_link() {
    use egui::accesskit::Toggled;
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::empty();
    let q = p.add_catalog("Роли").unwrap();
    let t = p.add_catalog("Документы").unwrap();
    let person = p.add_item(q, -1, "Эксперт").unwrap();
    p.add_item(t, -1, "Акт").unwrap();
    let note = p.add_item(t, -1, "Заявка").unwrap();
    let tag = p.add_item(t, -1, "Договор").unwrap();
    let id = p.add_column(q, "Согласование", "ElementList", t).unwrap();
    p.db.link(id, person, note, Some("")).unwrap();
    p.db.link(id, person, tag, Some("Аудит")).unwrap();
    let before = p.rsf().unwrap();
    let mut app = editor(dir.path(), p, View::Matrix);
    app.matrix_mode(id, false);
    let mut w = show(&mut app);
    w.ctx.enable_accesskit();
    let frame = w.render(&mut app, vec![], Modifiers::NONE).unwrap();
    let empty = "Эксперт → Акт · Нет связи";
    for (name, state) in [
        (empty, Toggled::False),
        ("Эксперт → Заявка · Связь без метки", Toggled::True),
        ("Эксперт → Договор · Метка Аудит", Toggled::True),
    ] {
        let (_, node) = frame
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(name))
            .unwrap_or_else(|| panic!("Нет ячейки {name}"));
        assert_eq!(node.toggled(), Some(state));
        assert!(node.description().unwrap().contains("Строка 1"));
    }
    w.accessible_button(&mut app, empty);
    let written = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
    assert_eq!(written.db.matrix_info()[0].links, 3);
    assert!(app.doc.undo());
    assert_eq!(app.project().rsf().unwrap(), before);
}

#[test]
fn accessible_value_identifies_column_and_row_for_repeated_quantities() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::empty();
    let q = p.add_catalog("Товары").unwrap();
    let count = p.add_column(q, "Количество", "Long", -1).unwrap();
    let a = p.add_item(q, -1, "Чай").unwrap();
    let b = p.add_item(q, -1, "Кофе").unwrap();
    for row in [a, b] {
        p.db.set_cell(row, count, "50").unwrap();
    }
    let mut app = editor(dir.path(), p, View::Catalog);
    app.select_data_source(q);
    let mut w = show(&mut app);
    for (label, row) in [
        ("Количество · строка 2 · 50", b),
        ("Количество · строка 1 · 50", a),
    ] {
        w.accessible_button(&mut app, label);
        assert_eq!(app.catalog.item, row);
        w.click(&mut app, "Отмена");
    }
    assert!(app.doc.can_undo().is_none() && !app.doc.dirty());
}

#[test]
fn separate_reader_checkbox_copies_the_visible_list_only_after_apply() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::demo();
    let root = p.models[0].root;
    let child = p.page(root).unwrap().blocks[0].id;
    let first = model::Reader {
        name: "Анна".into(),
        date: "2024-02-29".into(),
    };
    p.page_mut(root).unwrap().readers.push(first.clone());
    let mut app = editor(dir.path(), p, View::Diagram);
    assert!(app.doc.navigate(child));
    let before = app.project().rsf().unwrap();
    let mut w = show(&mut app);
    for apply in [false, true] {
        app.open_readers(readers::Cell::List);
        w.redraw(&mut app);
        assert!(w.shows("Читатели проекта"));
        w.click(&mut app, "Отдельный список для этого листа");
        w.redraw(&mut app);
        assert!(w.shows("Читатели листа"));
        assert!(!app.doc.dirty() && app.doc.page().unwrap().readers.is_empty());
        w.click(
            &mut app,
            if apply {
                "Применить"
            } else {
                "Отмена"
            },
        );
        assert!(app.dialog.is_none());
        assert_eq!(app.doc.dirty(), apply);
    }
    assert_eq!(app.doc.page_id(), child);
    assert_eq!(
        app.doc.page().unwrap().readers,
        std::slice::from_ref(&first)
    );
    assert_eq!(app.project().page(root).unwrap().readers, [first]);
    undo_all(&mut app, &before);
    assert!(app.doc.page().unwrap().readers.is_empty());
}

#[test]
fn report_row_indices_are_reviewed_in_the_draft_before_one_undoable_change() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::new("Продажи", Notation::Idef0);
    let q = p.add_catalog("Магазины").unwrap();
    p.add_item(q, -1, "Южный").unwrap();
    let body = "<p><%= data.getBaseRows().getRow(0) %></p>";
    let id = p.add_jssp(-1, "Точки", body, Some(q), false).unwrap();
    let before = p.rsf().unwrap();
    let mut app = editor(dir.path(), p, View::Reports);
    app.report.id = id;
    let mut w = show(&mut app);
    w.menu(&mut app, "Дерево", "Ссылки для Ramus…");
    assert!(w.shows("Проверить · 1"));
    w.click(&mut app, &format!("Точки  ·  #{id}"));
    w.click(&mut app, "Проверить");
    assert!(w.shows("Проверьте getRow"));
    w.click(&mut app, "Индексы для Ramus");
    w.click(&mut app, "Отменить замену");
    assert!(w.shows("Индексы для Ramus"));
    w.click(&mut app, "Индексы для Ramus");
    w.click(&mut app, "Проверить");
    assert!(w.shows("Южный") && !w.shows("Проверьте getRow"));
    assert_eq!(app.project().rsf().unwrap(), before);
    w.click(&mut app, "Применить");
    let copy = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
    assert_eq!(
        copy.db.jssp(id).unwrap(),
        body.replace("getRow(0)", "get(0)")
    );
    assert!(copy.db.review_report_links().unwrap().items.is_empty());
    assert!(app.doc.undo());
    assert!(app.doc.can_undo().is_none());
    assert_eq!(app.project().rsf().unwrap(), before);
}

#[test]
fn report_editor_offers_index_conversion_only_for_actual_decimal_positions() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::new("Продажи", Notation::Idef0);
    let q = p.add_catalog("Магазины").unwrap();
    p.add_item(q, -1, "Южный").unwrap();
    let body = r#"<p>rs.getRow(0)</p><%-- rs.getRow(1) --%>
        <% var rs=data.getRows("Магазины"); var r=rs.getRow("Южный"); %>
        <p><%=rs.getRow(r.getElementId())%></p>"#;
    let id = p.add_jssp(-1, "Имена", body, Some(q), false).unwrap();
    let mut app = editor(dir.path(), p, View::Reports);
    app.open_jssp(Some(id), false);
    let mut w = show(&mut app);
    w.click(&mut app, "Проверить");
    assert!(w.shows("Южный") && !w.shows("Индексы для Ramus"));
    assert!(!w.shows("Проверьте getRow"));
    w.click(&mut app, "Закрыть");
    assert!(!app.doc.dirty());
}

#[test]
fn old_xml_connectors_are_changed_by_a_separate_button_in_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let p = Project::open(Path::new("tests/data/models/en/Enterprise activity.rsf")).unwrap();
    let before = p.rsf().unwrap();
    let mut app = editor(dir.path(), p, View::Diagram);
    let mut w = show(&mut app);
    w.menu(&mut app, "Файл", "Экспорт");
    w.click(&mut app, "Проект Ramus · .rsf…");
    w.click(&mut app, "Ссылки для Ramus…");
    assert!(matches!(app.view, View::Reports));
    assert!(w.shows("Qualifiers → Catalogs · 9"));
    w.click(&mut app, "Отмена");
    assert_eq!(app.project().rsf().unwrap(), before);
    w.menu(&mut app, "Дерево", "Ссылки для Ramus…");
    w.click(&mut app, "Stuff functions  ·  #768");
    assert_eq!(app.report.id, 768);
    assert_eq!(app.project().rsf().unwrap(), before);
    w.menu(&mut app, "Дерево", "Ссылки для Ramus…");
    w.click(&mut app, "Qualifiers → Catalogs · 9");
    let copy = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
    assert_eq!(copy.review_report_links().unwrap().xml_catalogs(), 0);
    assert!(app.doc.undo());
    assert!(app.doc.can_undo().is_none());
    assert_eq!(app.project().rsf().unwrap(), before);
}

#[test]
fn legacy_passport_can_preview_the_owner_catalog_before_a_single_undoable_change() {
    let dir = tempfile::tempdir().unwrap();
    let p = Project::open(Path::new("tests/data/models/ru/Пример модели.rsf")).unwrap();
    let before = p.rsf().unwrap();
    let mut app = editor(dir.path(), p, View::Reports);
    app.report.id = 767;
    let mut w = show(&mut app);
    w.menu(&mut app, "Файл", "Экспорт");
    w.click(&mut app, "Проект Ramus · .rsf…");
    w.click(&mut app, "Проверить ответственных…");
    assert!(w.shows("Проверить для Java Ramus · 22"));
    w.click(&mut app, "Трудовые ресурсы");
    assert!(!w.shows("Проверить для Java Ramus · 22"));
    w.click(&mut app, "Отмена");
    assert_eq!(app.project().rsf().unwrap(), before);
    assert!(!app.doc.dirty());
    w.submenu(
        &mut app,
        "Модель",
        "Разделы проекта",
        "Ответственные по механизмам…",
    );
    w.click(&mut app, "Трудовые ресурсы");
    w.click(&mut app, "Применить");
    let copy = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
    assert_eq!(copy.owner_catalogs().unwrap(), [15].into());
    assert_eq!(copy.ramus_review().unwrap().manual_owners, 0);
    assert!(app.doc.undo());
    assert!(app.doc.can_undo().is_none());
    assert_eq!(app.project().rsf().unwrap(), before);
}

#[test]
fn new_sheet_tab_keeps_the_parent_and_its_selection_when_the_child_closes() {
    let dir = tempfile::tempdir().unwrap();
    let p = Project::demo();
    let root = p.models[0].root;
    let block = p.page(root).unwrap().blocks[0].id;
    let before = p.rsf().unwrap();
    let mut app = editor(dir.path(), p, View::Diagram);
    app.go(root, Some(Selection::Block(block)));
    app.open_properties();
    let mut w = show(&mut app);
    w.menu(&mut app, "Действия с блоком", "Открыть в новой вкладке");
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.doc.page_id(), block);
    w.key(&mut app, Key::W, Modifiers::COMMAND);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.doc.page_id(), root);
    assert_eq!(app.doc.selected(), Some(Selection::Block(block)));
    assert_eq!(app.project().rsf().unwrap(), before);
    assert!(!app.doc.dirty() && app.doc.can_undo().is_none());
}

#[test]
fn arrow_label_background_switch_in_properties_survives_reopen_and_undo() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::new("Продажи", Notation::Idef0);
    let root = p.models[0].root;
    let id = p
        .connect(
            root,
            End::Free(Point::new(130., 120.)),
            End::Free(Point::new(540., 120.)),
            "Счёт",
        )
        .unwrap();
    let before = p.rsf().unwrap();
    let saved = p.page(root).unwrap().arrow(id).unwrap().transparent;
    let mut app = editor(dir.path(), p, View::Diagram);
    app.go(root, Some(Selection::Arrow(id)));
    app.open_properties();
    let mut w = show(&mut app);
    w.click(&mut app, "Прозрачный фон");
    let copy = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
    let arrow = copy.page(root).unwrap().arrow(id).unwrap();
    assert_eq!(arrow.transparent, !saved);
    assert_eq!(arrow.name, "Счёт");
    assert!(app.doc.undo() && app.doc.can_undo().is_none());
    assert_eq!(app.project().rsf().unwrap(), before);
}

#[test]
fn report_form_label_is_a_separate_persisted_section_and_an_undo_step() {
    use tamus::report::Section;
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::new("Склад", Notation::Idef0);
    let q = p.add_catalog("Магазины").unwrap();
    let mut template = p.standard_report(q).unwrap();
    let id = p.add_report(-1, "Отгрузки", &template).unwrap();
    let before = p.rsf().unwrap();
    let mut app = editor(dir.path(), p, View::Reports);
    app.report.id = id;
    let mut w = show(&mut app);
    w.click(&mut app, "Форма");
    w.click(&mut app, "+ Надпись");
    template.sections.push(Section::label("Новая надпись"));
    let saved = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
    assert_eq!(saved.db.report_template(id).unwrap(), template);
    assert!(app.doc.undo() && app.doc.can_undo().is_none());
    assert_eq!(app.project().rsf().unwrap(), before);
}

#[test]
fn matrix_menu_creates_a_relation_with_the_chosen_row_source_and_can_undo_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::empty();
    let a = p.add_catalog("Роли").unwrap();
    let b = p.add_catalog("Документы").unwrap();
    p.add_item(a, -1, "Эксперт").unwrap();
    p.add_item(b, -1, "Акт").unwrap();
    let before = p.rsf().unwrap();
    let mut app = editor(dir.path(), p, View::Matrix);
    let mut w = show(&mut app);
    w.menu(&mut app, "+  Матрица", "Роли");
    assert!(w.shows("Связанный классификатор"));
    let label = w
        .visible
        .iter()
        .rev()
        .find(|(t, _)| t == "Название")
        .unwrap()
        .1;
    let next = w
        .visible
        .iter()
        .rev()
        .find(|(t, _)| t == "Тип данных")
        .unwrap()
        .1;
    w.click_at(
        &mut app,
        pos2(label.center().x, (label.bottom() + next.top()) * 0.5),
    );
    w.text(&mut app, "Согласуют");
    w.click(&mut app, "Применить");
    assert!(app.dialog.is_none());
    let saved = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
    let info = saved.db.matrix_info();
    assert_eq!(info.len(), 1);
    let m = &info[0];
    assert_eq!(
        (m.left, m.right, m.name.as_str(), m.links),
        (a, b, "Согласуют", 0)
    );
    assert!(app.doc.undo() && app.doc.can_undo().is_none());
    assert_eq!(app.project().rsf().unwrap(), before);
}

#[test]
fn applying_dfds_role_style_filters_by_shared_member_and_keeps_other_dimensions() {
    use tamus::catalog::{StreamMember, StreamSource};
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::new("Склад", Notation::Dfds);
    let root = p.models[0].root;
    let q = p.add_catalog("Сотрудники").unwrap();
    let who = p.add_item(q, -1, "Курьер").unwrap();
    let other = p.add_item(q, -1, "Бухгалтер").unwrap();
    let mut ids = Vec::new();
    for (i, person) in [who, who, other].into_iter().enumerate() {
        let id = p
            .add_block(root, Point::new(90. + i as f64 * 240., 175.), "Роль", 1003)
            .unwrap();
        p.apply_role_members(
            root,
            id,
            &[StreamMember {
                source: StreamSource::Record(person),
                status: "На смене".into(),
            }],
            true,
        )
        .unwrap();
        ids.push(id);
    }
    let blocks = &mut p.page_mut(root).unwrap().blocks;
    blocks[0].fill = 0xff6600;
    blocks[0].ink = 0x667799;
    blocks[0].font.size = 16;
    blocks[0].rect.w = 180.;
    let mut expected = blocks.clone();
    expected[1].fill = expected[0].fill;
    expected[1].ink = expected[0].ink;
    expected[1].font = expected[0].font.clone();
    let before = p.rsf().unwrap();
    let mut app = editor(dir.path(), p, View::Diagram);
    app.go(root, Some(Selection::Block(ids[0])));
    app.open_properties();
    let mut w = show(&mut app);
    w.menu(&mut app, "Действия с блоком", "Копировать оформление роли…");
    w.click(&mut app, "Применить");
    assert_eq!(app.doc.page().unwrap().blocks, expected);
    assert!(app.doc.undo() && app.doc.can_undo().is_none());
    assert_eq!(app.project().rsf().unwrap(), before);
}

#[test]
fn chart_preferences_keep_the_live_series_when_the_type_changes_and_undo_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::empty();
    let q = p.add_catalog("Объёмы").unwrap();
    let amount = p.add_column(q, "Итого", "Double", -1).unwrap();
    let row = p.add_item(q, -1, "Товар").unwrap();
    p.db.set_cell(row, amount, "5").unwrap();
    let mut app = editor(dir.path(), p, View::Charts);
    let mut w = show(&mut app);
    w.click(&mut app, "+  График");
    w.click(&mut app, "Создать");
    let id = app.charts.id;
    let before = app.project().rsf().unwrap();
    let mut expected = app.project().db.chart(id).unwrap();
    assert_eq!(expected.kind, tamus::chart::Kind::Bar);
    for button in ["Параметры…", "Линейчатая", "Применить"] {
        w.click(&mut app, button);
    }
    assert!(app.dialog.is_none());
    let saved = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
    expected.kind = tamus::chart::Kind::Horizontal;
    assert_eq!(saved.db.chart(id).unwrap(), expected);
    assert!(app.doc.undo());
    assert_eq!(app.project().rsf().unwrap(), before);
}

#[test]
fn report_link_action_keeps_the_caption_and_can_be_undone() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::demo();
    let target = p
        .add_jssp(-1, "Точки", "<p>Карта</p>", None, false)
        .unwrap();
    let literal = format!(r##"data.getReport("#{target}")"##);
    let source = format!("<p>{literal}</p><%= {literal} %>");
    let caller = p.add_jssp(-1, "Договор", &source, None, false).unwrap();
    let before = p.rsf().unwrap();
    let mut app = editor(dir.path(), p, View::Reports);
    let mut w = show(&mut app);
    w.menu(&mut app, "Дерево", "Ссылки для Ramus…");
    assert!(w.shows("Можно заменить · 1"));
    w.click(&mut app, "Заменить номера на имена");
    assert!(!w.shows("Заменить номера на имена"));
    let copy = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
    assert_eq!(
        copy.db.jssp(caller).unwrap(),
        format!(r#"<p>{literal}</p><%= data.getReport("Точки") %>"#)
    );
    assert_eq!(copy.db.jssp(target).unwrap(), "<p>Карта</p>");
    assert!(app.doc.undo());
    assert_eq!(app.project().rsf().unwrap(), before);
}

#[test]
fn report_link_action_explains_a_missing_template_without_creating_one() {
    use std::io::Cursor;
    let dir = tempfile::tempdir().unwrap();
    let original = include_bytes!("../../../tests/data/models/en/Enterprise activity.rsf");
    let mut source = zip::ZipArchive::new(Cursor::new(original)).unwrap();
    let mut broken = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..source.len() {
        let entry = source.by_index(i).unwrap();
        if entry.name() != "elements/767/17/report.1.xml" {
            broken.raw_copy_file(entry).unwrap();
        }
    }
    let p = Project::from_rsf(&broken.finish().unwrap().into_inner()).unwrap();
    let path = p.db.report_path(767);
    let before = p.rsf().unwrap();
    let mut app = editor(dir.path(), p, View::Reports);
    let mut w = show(&mut app);
    w.menu(&mut app, "Дерево", "Ссылки для Ramus…");
    assert!(w.shows("Qualifiers → Catalogs · 2"));
    w.click(&mut app, "Process ditails  ·  #767");
    assert!(w.shows(&path));
    w.click(&mut app, "Отмена");
    assert!(app.doc.can_undo().is_none());
    assert_eq!(app.project().rsf().unwrap(), before);
}

#[test]
fn naming_hint_opens_the_block_and_refreshes_when_edited_and_undone() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = editor(dir.path(), Project::demo(), View::Diagram);
    let mut w = show(&mut app);
    assert!(w.shows("Ошибок нет"));
    let block = app.doc.page().unwrap().blocks[0].id;
    app.edit_page("Черновик", |d| {
        d.blocks[0].name = "Проверка данных".into()
    });
    w.redraw(&mut app);
    w.click(&mut app, "Подсказки · 1");
    assert!(w.shows("Проверить данные"));
    w.click(&mut app, "Изменить имя");
    assert_eq!(app.doc.selected(), Some(Selection::Block(block)));
    assert_eq!(app.doc.page().unwrap().blocks[0].name, "Проверка данных");
    w.text(&mut app, "Проверить данные");
    assert_eq!(app.doc.page().unwrap().blocks[0].name, "Проверить данные");
    assert!(w.shows("Ошибок нет") && w.shows("Смысловую корректность"));
    app.history(false);
    w.redraw(&mut app);
    assert!(w.shows("Проверить данные") && w.shows("Подсказки · 1"));
    w.click(&mut app, "Проверить весь проект");
    assert!(w.shows("Проверить данные"));
    w.click(&mut app, "Скопировать список");
    assert!(w.copied.last().unwrap().contains("Подсказка"));
}
