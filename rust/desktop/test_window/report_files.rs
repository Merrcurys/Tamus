//! Exercise the path-entry option on all targets. Never use a system
//! picker or write in the current user's documents directory.
use super::{Modifiers, Window};
use crate::desktop::*;
use std::fs;
use tamus::report::Template;

impl Window {
    fn manual(&mut self, app: &mut Editor, caption: &str) {
        let pos = self
            .visible
            .iter()
            .rev()
            .find(|(t, _)| t.trim() == caption)
            .unwrap_or_else(|| panic!("Не видно команды «{caption}»"))
            .1
            .center();
        self.pointer(app, pos, Modifiers::SHIFT);
        assert!(self.shows("Путь к файлу"));
    }
}

fn reports(dir: &Path) -> (Editor, Window) {
    let mut app = Editor::new(Preferences::from_dir(dir.to_owned()));
    app.request(Request::Demo);
    app.file = Some(dir.join("Работа.rsf"));
    app.switch(View::Reports);
    let window = Window::new(&mut app, vec2(1500., 1050.));
    (app, window)
}

#[test]
fn report_xml_can_be_repaired_before_import_and_exported_without_overwriting_its_source() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let (mut app, mut w) = reports(dir);
    let original = app.project().rsf().unwrap();
    let model = app.project().models[0].qualifier;
    let template = app.project().standard_report(model).unwrap();
    let source = dir.join("Карта отдела.xml");
    fs::write(&source, "<other/>").unwrap();
    w.manual(&mut app, "Импорт XML…");
    w.text(&mut app, source.to_str().unwrap());
    w.click(&mut app, "Загрузить");
    assert!(w.shows("Ожидался XML") && !app.doc.dirty());
    assert_eq!(fs::read_to_string(&source).unwrap(), "<other/>");
    let bytes = template.xml().unwrap();
    fs::write(&source, &bytes).unwrap();
    w.click(&mut app, "Загрузить");
    assert!(matches!(app.dialog, Some(Dialog::Report(_))));
    assert!(w.shows("Карта отдела") && !app.doc.dirty());
    w.click(&mut app, "Создать");
    let id = app.report.id;
    assert!(app.dialog.is_none() && app.doc.dirty());
    let saved = app.project().db.report_template(id).unwrap();
    assert_eq!(saved, template);
    let before = app.project().rsf().unwrap();
    w.click(&mut app, "Экспорт");
    w.manual(&mut app, "Шаблон XML");
    w.click(&mut app, "Сохранить");
    assert!(w.shows("Заменить существующий файл?"));
    w.click(&mut app, "Отмена");
    assert_eq!(fs::read(&source).unwrap(), bytes);
    app.export_report("xml", true);
    let Some(Dialog::ExportPath(file)) = app.dialog.take() else {
        panic!()
    };
    assert_eq!(Template::parse(&file.into_bytes()).unwrap(), saved);
    assert_eq!(app.project().rsf().unwrap(), before);
    app.history(false);
    assert_eq!(app.project().rsf().unwrap(), original);
    assert!(!app.doc.dirty() && !dir.join("Работа.rsf").exists());
}

#[test]
fn jssp_import_rejects_bad_text_then_checks_the_draft_before_export() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let (mut app, mut w) = reports(dir);
    let initial = app.project().rsf().unwrap();
    let source = dir.join("Сводка заказов.jssp");
    fs::write(&source, [0xffu8, 0xfd]).unwrap();
    w.click(&mut app, "+ JSSP");
    w.manual(&mut app, "Из файла…");
    w.text(&mut app, source.to_str().unwrap());
    w.click(&mut app, "Загрузить");
    assert!(w.shows("Нужна кодировка UTF-8") && !app.doc.dirty());
    let body = "<h1>Заказы</h1><p>Остаток <%= 3 + 5 %></p>";
    let with_bom = format!("\u{feff}{body}");
    fs::write(&source, &with_bom).unwrap();
    w.click(&mut app, "Загрузить");
    assert!(w.shows("Текст загружен") && w.shows("Сводка заказов"));
    w.click(&mut app, "Проверить");
    assert!(w.shows("Готово") && !app.doc.dirty());
    w.click(&mut app, "Добавить в проект");
    assert!(app.dialog.is_none() && app.doc.dirty());
    let id = app.report.id;
    assert_eq!(app.project().db.jssp(id).unwrap(), body);
    let saved = app.project().rsf().unwrap();
    for ext in ["jssp", "html"] {
        app.export_report(ext, true);
        let Some(Dialog::ExportPath(file)) = app.dialog.take() else {
            panic!()
        };
        let data = String::from_utf8(file.into_bytes()).unwrap();
        if ext == "jssp" {
            assert_eq!(data, body);
        } else {
            assert!(data.contains("Заказы") && data.contains('8'));
            assert!(!data.contains("3 + 5"));
        }
    }
    assert_eq!(fs::read_to_string(&source).unwrap(), with_bom);
    assert_eq!(app.project().rsf().unwrap(), saved);
    app.history(false);
    assert_eq!(app.project().rsf().unwrap(), initial);
}

#[test]
fn cancelled_source_and_module_removal_leave_the_last_saved_function_available() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let (mut app, mut w) = reports(dir);
    let initial = app.project().rsf().unwrap();
    let source = dir.join("Умножение.js");
    let body = "function twice(x) { return x.doubleValue() * 2; }";
    fs::write(&source, body).unwrap();
    app.open_module(None);
    w.redraw(&mut app);
    w.manual(&mut app, "Из файла…");
    w.click(&mut app, "Отмена");
    assert!(w.shows("Функции проекта") && !app.doc.dirty());
    w.manual(&mut app, "Из файла…");
    w.text(&mut app, source.to_str().unwrap());
    w.click(&mut app, "Загрузить");
    w.click(&mut app, "Добавить в проект");
    assert!(app.dialog.is_none() && app.doc.dirty());
    let name = "Умножение.js";
    let db = &app.project().db;
    assert_eq!(db.module_source(name).unwrap(), body);
    assert_eq!(db.evaluate("twice(21)").unwrap().as_text(), "42");
    let saved = app.project().rsf().unwrap();
    app.open_module(Some(name));
    w.redraw(&mut app);
    w.click(&mut app, "Удалить модуль…");
    w.click(&mut app, "Продолжить работу");
    assert_eq!(app.project().rsf().unwrap(), saved);
    w.click(&mut app, "Удалить модуль…");
    w.click(&mut app, "Удалить");
    assert!(app.dialog.is_none());
    assert!(app.project().db.module_source(name).is_err());
    app.history(false);
    assert_eq!(app.project().rsf().unwrap(), saved);
    app.history(false);
    assert_eq!(app.project().rsf().unwrap(), initial);
    assert_eq!(fs::read_to_string(&source).unwrap(), body);
}

fn diagram(dir: &Path, project: Project) -> (Editor, Window) {
    let mut app = Editor::new(Preferences::from_dir(dir.to_owned()));
    app.doc = Session::new(project, true);
    app.file = Some(dir.join("Работа.rsf"));
    app.switch(View::Diagram);
    let window = Window::new(&mut app, vec2(1580., 1240.));
    (app, window)
}

#[test]
fn shift_export_writes_idl_and_web_files_beside_the_project_and_checks_overwrites() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let (mut app, mut w) = diagram(dir, Project::demo());
    let original = app.project().rsf().unwrap();
    for (item, button) in [
        ("Диаграммы IDEF0 · IDL…", "Сохранить IDL…"),
        ("Проект для браузера · HTML…", "Сохранить HTML…"),
    ] {
        w.submenu(&mut app, "Файл", "Экспорт", "Обмен данными");
        w.click(&mut app, item);
        w.manual(&mut app, button);
        w.click(&mut app, "Экспортировать");
        assert!(app.dialog.is_none() && !app.doc.dirty(), "{item}");
    }
    let idl = dir.join("Работа.idl");
    let copy = Project::open(&idl).unwrap();
    let model = &app.project().models[0];
    let top = &copy.models[0];
    let title = &top.pages[&top.root].blocks[0].name;
    assert_eq!(title, &model.pages[&model.root].blocks[0].name);
    assert_eq!(copy.models[0].pages.len(), model.pages.len());
    let page = fs::read_to_string(dir.join("Работа.html")).unwrap();
    assert!(page.contains(&model.name) && !page.contains("<a download="));
    let before = fs::read(&idl).unwrap();
    w.submenu(&mut app, "Файл", "Экспорт", "Обмен данными");
    w.click(&mut app, "Диаграммы IDEF0 · IDL…");
    w.manual(&mut app, "Сохранить IDL…");
    w.click(&mut app, "Экспортировать");
    assert!(w.shows("Заменить существующий файл?"));
    w.click(&mut app, "Отмена");
    assert_eq!(fs::read(&idl).unwrap(), before);
    assert_eq!(app.project().rsf().unwrap(), original);
    assert!(!dir.join("Работа.rsf").exists());
}

#[test]
fn block_actions_copy_a_branch_then_preview_and_undo_inserting_it_into_another_model() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let (mut app, mut w) = diagram(dir, Project::demo());
    let before = app.project().rsf().unwrap();
    let page = app.doc.page().unwrap();
    let block = page.blocks[0].id;
    let name = page.blocks[0].name.clone();
    app.doc.select(Some(Selection::Block(block)));
    app.open_properties();
    w.redraw(&mut app);
    w.menu(&mut app, "Действия с блоком", "Копировать в файл…");
    w.manual(&mut app, "Сохранить RSF…");
    w.click(&mut app, "Копировать в файл");
    let path = dir.join("Работа — копия.rsf");
    let exported = fs::read(&path).unwrap();
    let copy = Project::from_rsf(&exported).unwrap();
    assert_eq!(copy.models[0].name, name);
    assert_eq!(app.project().rsf().unwrap(), before);
    assert!(!app.doc.dirty());

    let mut dest = Project::new("Запрос", Notation::Idef0);
    let root = dest.models[0].root;
    let point = Point::new(310., 180.);
    let id = dest.add_block(root, point, "Разобрать запрос", 1).unwrap();
    let initial = dest.rsf().unwrap();
    let (mut app, mut w) = diagram(dir, dest);
    app.doc.select(Some(Selection::Block(id)));
    app.open_properties();
    w.redraw(&mut app);
    w.click(&mut app, "Действия с блоком");
    w.manual(&mut app, "Вставить из файла…");
    let Some(Dialog::Path { text, .. }) = &mut app.dialog else {
        panic!()
    };
    *text = path.display().to_string();
    w.redraw(&mut app);
    w.click(&mut app, "Вставить из файла");
    assert!(matches!(app.dialog, Some(Dialog::Transfer(_))));
    assert_eq!(app.project().rsf().unwrap(), initial);
    w.click(&mut app, "Вставить");
    assert!(app.dialog.is_none() && app.doc.dirty());
    let changed = app.project().rsf().unwrap();
    let reopened = Project::from_rsf(&changed).unwrap();
    assert!(reopened.page(id).is_some_and(Page::has_content));
    app.history(false);
    assert_eq!(app.project().rsf().unwrap(), initial);
    app.history(true);
    assert_eq!(app.project().rsf().unwrap(), changed);
    assert_eq!(fs::read(&path).unwrap(), exported);
}

#[test]
fn chart_xml_and_set_edits_keep_the_same_live_source_through_deletion_and_undo() {
    let dir = tempfile::tempdir().unwrap();
    let mut project = Project::empty();
    let q = project.add_catalog("Объёмы").unwrap();
    let amount = project.add_column(q, "Итого", "Double", -1).unwrap();
    let row = project.add_item(q, -1, "Товар").unwrap();
    project.db.set_cell(row, amount, "5").unwrap();
    let mut app = Editor::new(Preferences::from_dir(dir.path().into()));
    app.doc = Session::new(project, true);
    app.switch(View::Charts);
    let mut w = Window::new(&mut app, vec2(1400., 1000.));
    w.click(&mut app, "+  График");
    assert!(w.shows("Новый график"));
    w.click(&mut app, "Создать");
    let chart = app.charts.id;
    let db = &app.project().db;
    let xml = db.export_chart(chart, "xml").unwrap();
    let path = dir.path().join("По товарам.xml");
    fs::write(&path, &xml).unwrap();
    w.manual(&mut app, "Импорт XML…");
    w.text(&mut app, path.to_str().unwrap());
    w.click(&mut app, "Загрузить");
    assert!(w.shows("По товарам") && w.shows("Новый график"));
    w.click(&mut app, "Создать");
    let copy = app.charts.id;
    assert_ne!(chart, copy);
    let db = &app.project().db;
    let plot = db.chart(chart).unwrap();
    assert_eq!(db.chart(copy).unwrap(), plot);
    assert_eq!(plot.sources[0].qualifier, q);
    assert!(plot.values.contains(&amount));
    w.click(&mut app, "+  Набор");
    w.click(&mut app, "Создать");
    let group = app.charts.id;
    let db = &app.project().db;
    let layout = db.placements(group).unwrap();
    assert_eq!(layout.len(), 2);
    let before = app.project().rsf().unwrap();
    for target in [group, copy] {
        let action = charts::ChartAction::Delete(target);
        app.dialog = Some(Dialog::Chart(Box::new(action)));
        w.redraw(&mut app);
        w.click(&mut app, "Удалить");
        let db = &app.project().db;
        assert!(db.charts().iter().all(|c| c.id != target));
        if target == copy {
            let remaining = db.placements(group).unwrap();
            assert_eq!(remaining.len(), 1);
            assert_eq!(remaining[0].chart, chart);
        }
        assert_eq!(db.chart(chart).unwrap(), plot);
        app.history(false);
        assert_eq!(app.project().rsf().unwrap(), before);
        assert_eq!(app.project().db.placements(group).unwrap(), layout);
    }
    assert_eq!(fs::read(path).unwrap(), xml);
}

#[test]
fn report_overview_exports_a_whole_workbook_and_preserves_a_nested_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Project::empty();
    let q = p.add_catalog("Этапы").unwrap();
    let head = p.add_item(q, -1, "Отгрузить").unwrap();
    p.add_item(q, head, "Сверить накладную").unwrap();
    let q = p.add_catalog("Партнёры").unwrap();
    p.add_item(q, -1, "Склад").unwrap();
    let expected = p.catalog_grids(None).unwrap();
    assert_eq!(expected.len(), 2);
    let initial = p.rsf().unwrap();
    let mut app = Editor::new(Preferences::from_dir(dir.path().to_owned()));
    app.doc = Session::new(p, true);
    app.file = Some(dir.path().join("Склад.rsf"));
    app.switch(View::Reports);
    let mut w = Window::new(&mut app, vec2(1400., 960.));
    w.manual(&mut app, "Классификаторы в Excel…");
    w.click(&mut app, "Сохранить");
    assert!(app.dialog.is_none());
    let path = dir.path().join("Классификаторы.xlsx");
    let mut book = tamus::tabular::TableFile::open(&path).unwrap();
    let grids = book.read_visible().unwrap();
    assert_eq!(grids.len(), expected.len());
    for (got, original) in grids.iter().zip(&expected) {
        assert_eq!(got.title, original.title);
        assert_eq!(got.headers, original.headers);
        assert_eq!(got.rows, original.rows);
    }
    let bytes = fs::read(&path).unwrap();
    w.manual(&mut app, "Классификаторы в Excel…");
    w.click(&mut app, "Сохранить");
    assert!(w.shows("Заменить существующий файл?"));
    w.click(&mut app, "Отмена");
    assert_eq!(fs::read(path).unwrap(), bytes);
    assert_eq!(app.project().rsf().unwrap(), initial);
    assert!(!app.doc.dirty() && !app.file.as_ref().unwrap().exists());
}

#[test]
fn comparing_two_versions_shows_extension_evidence_without_the_confidential_cells() {
    mod review {
        include!("../../../tests/support/review.rs");
    }

    let dir = tempfile::tempdir().unwrap();
    let before = review::plugin(&Project::demo(), "VARCHAR", "Сумма по заявке");
    let current = review::plugin(&before, "VARCHAR", "Сумма по договору");
    let source = before.rsf().unwrap();
    let path = dir.path().join("Основание.rsf");
    fs::write(&path, &source).unwrap();
    let bytes = current.rsf().unwrap();
    let (mut app, mut w) = diagram(dir.path(), current);
    w.menu(&mut app, "Файл", "Версии и сравнение");
    w.manual(&mut app, "Сравнить с файлом…");
    let Some(Dialog::Path { text, .. }) = &mut app.dialog else {
        panic!()
    };
    *text = path.display().to_string();
    w.redraw(&mut app);
    w.click(&mut app, "Выберите предыдущую версию проекта");
    assert_eq!(app.view, View::Versions);
    assert!(w.shows("Данные модуля") && w.shows("review_log"));
    assert!(w.shows("XML целиком") && w.shows("SHA-256"));
    assert!(!w.shows("Сумма по заявке") && !w.shows("Сумма по договору"));
    assert_eq!(app.project().rsf().unwrap(), bytes);
    assert_eq!(fs::read(path).unwrap(), source);
    assert!(!app.doc.dirty() && w.copied.is_empty());
}
