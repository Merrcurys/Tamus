use super::*;
use egui::{ComboBox, ScrollArea, TextEdit};
use tamus::catalog::KINDS;
use tamus::storage::{read_file, write_file};
use tamus::tabular::Grid;

mod combine;
pub(super) use combine::Draft as Combine;
mod groups;
pub(super) use groups::Draft as GroupDraft;
mod icons;
pub(super) use icons::Draft as IconDraft;
mod pairing;
mod relocate;
pub(super) use relocate::Draft as Relocation;
mod review;
mod tree;

#[derive(Default, Debug, PartialEq, Eq)]
enum ProjectionMode {
    #[default]
    Grid,
    Pair,
    List,
}

#[derive(Default)]
pub(super) struct CatalogUi {
    pub q: Id,
    pub item: Id,
    pub(super) reveal_item: bool,
    filter: String,
    pub(super) projection: Id,
    connection: String,
    mode: ProjectionMode,
    pair: pairing::Panel,
    pub(super) nested: Option<(Id, Id)>,
    rows: Option<table::Rows>,
    tree: tree::Tree,
    icons: icons::CatalogIcons,
    groups: groups::Groups,
    review: review::Review,
    matrix: Option<table::Projection>,
}

pub(super) enum Form {
    Catalog {
        q: Option<Id>,
        name: String,
    },
    Item {
        q: Id,
        parent: Id,
        name: String,
    },
    Column {
        q: Id,
        name: String,
        kind: usize,
        target: Id,
        existing: Id,
    },
    Attribute {
        q: Id,
        attr: Id,
        name: String,
        rank: usize,
    },
    Cell {
        id: Id,
        a: Id,
        text: String,
        date: String,
    },
    Link {
        attr: Id,
        pair: (Id, Id),
        text: String,
    },
    Remove(Box<review::Removal>),
    Parent {
        id: Id,
        parent: Id,
    },
    Import {
        path: String,
        name: String,
        sheet: usize,
    },
}
pub(super) fn groups(p: &Project) -> Vec<(Id, String)> {
    p.catalogs()
        .into_iter()
        .map(|q| (q.qualifier(), q.get("QUALIFIER_NAME").to_string()))
        .chain(
            p.models
                .iter()
                .map(|m| (m.qualifier, format!("Блоки · {}", m.name))),
        )
        .collect()
}
pub(super) fn combo(
    ui: &mut Ui,
    id: &str,
    value: &mut Id,
    options: &[(Id, String)],
    width: f32,
) -> bool {
    let before = *value;
    let selected = options
        .iter()
        .find(|r| r.0 == *value)
        .map_or("Выберите…", |r| r.1.as_str());
    ComboBox::from_id_salt(id)
        .width(width)
        .truncate()
        .selected_text(selected)
        .show_ui(ui, |ui| {
            for (n, title) in options {
                ui.selectable_value(value, *n, title);
            }
        });
    before != *value
}
pub(super) fn cell(
    ui: &mut Ui,
    text: &str,
    width: f32,
    depth: usize,
    active: bool,
    header: bool,
) -> egui::Response {
    let (r, s) = ui.allocate_exact_size(vec2(width, 30.), egui::Sense::click());
    if ui.is_rect_visible(r) {
        ui.painter().rect_filled(
            r,
            0.,
            if header {
                palette().board
            } else if active {
                palette().select
            } else if s.hovered() {
                palette().base
            } else {
                palette().paper
            },
        );
        ui.painter().line_segment(
            [r.right_top(), r.right_bottom()],
            Stroke::new(1_f32, palette().line),
        );
        ui.painter().line_segment(
            [r.left_bottom(), r.right_bottom()],
            Stroke::new(1_f32, palette().line),
        );
        let offset = depth.min(9) as f32 * 12.;
        if offset > 0. {
            ui.painter()
                .circle_filled(r.left_center() + vec2(offset, 0.), 2., palette().muted);
        }
        label_at(
            ui,
            r.left_center() + vec2(9. + offset, 0.),
            r.right() - 6.,
            text.lines().next().unwrap_or_default(),
            13.5,
            header,
            if active {
                palette().accent
            } else {
                palette().ink
            },
        );
    }
    s.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(text)
}
fn input(ui: &mut Ui, label: &str, text: &mut String) -> egui::Response {
    ui.label(subtle(label));
    ui.add(TextEdit::singleline(text).desired_width(f32::INFINITY))
}
pub(super) fn save_to(title: &str, ext: &str) -> Option<PathBuf> {
    let safe = title.replace(['\\', '/', ':', '?', '*', '|', '"', '<', '>'], "_");
    rfd::FileDialog::new()
        .set_title("Экспорт")
        .set_file_name(format!("{safe}.{ext}"))
        .add_filter(ext.to_uppercase(), &[ext])
        .save_file()
}
impl Editor {
    pub(super) fn select_data_source(&mut self, id: Id) {
        if self.view == View::Matrix {
            self.catalog.projection = id;
        } else {
            self.catalog.q = id;
            self.catalog.groups.reveal(id);
            self.catalog.item = -1;
            self.catalog.filter.clear();
            self.catalog.review = Default::default();
            self.catalog.nested = None;
        }
    }

    pub(super) fn sync_catalog(&mut self) {
        let list = groups(self.project());
        if !list.iter().any(|r| r.0 == self.catalog.q) {
            self.catalog.q = list.first().map_or(-1, |e| e.0);
            self.catalog.item = -1;
        }
        if !self
            .project()
            .db
            .element(self.catalog.item)
            .is_some_and(|r| r.qualifier() == self.catalog.q)
        {
            self.catalog.item = -1;
        }
        if self.catalog.nested.is_some_and(|(id, a)| {
            self.project().db.element(id).is_none() || self.project().db.table_group(a) < 0
        }) {
            self.catalog.nested = None;
        }
        let matrices = self.projections();
        if !matrices.iter().any(|r| r.0 == self.catalog.projection) {
            self.catalog.projection = matrices.first().map_or(-1, |r| r.0);
        }
    }
    pub(super) fn projections(&self) -> Vec<(Id, String)> {
        self.project()
            .db
            .rows("element_list_properties")
            .iter()
            .filter_map(|r| {
                let a = self.project().db.attribute(r.attr())?;
                (!a.flag("ATTRIBUTE_SYSTEM"))
                    .then(|| (a.attr(), a.get("ATTRIBUTE_NAME").to_owned()))
            })
            .collect()
    }
    fn new_catalog(&mut self) {
        self.dialog = Some(Dialog::Data(Form::Catalog {
            q: None,
            name: String::new(),
        }));
    }
    fn new_item(&mut self, parent: Id) {
        self.dialog = Some(Dialog::Data(Form::Item {
            q: self.catalog.q,
            parent,
            name: String::new(),
        }));
    }
    fn new_column(&mut self, q: Id, kind: usize) {
        let target = groups(self.project())
            .iter()
            .find(|r| r.0 != q)
            .map_or(q, |r| r.0);
        self.dialog = Some(Dialog::Data(Form::Column {
            q,
            name: String::new(),
            kind,
            target,
            existing: -1,
        }));
    }
    fn export_workbook(&mut self, root: Option<Id>, title: &str) {
        let Some(mut path) = save_to(title, "xlsx") else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension("xlsx");
        }
        let result = self
            .project()
            .export_catalogs(root, "xlsx")
            .and_then(|bytes| write_file(&path, &bytes));
        if self.result(result).is_some() {
            self.notify(format!("Сохранено · {}", path.display()));
        }
    }

    fn export_grid(&mut self, q: Id, projection: bool, ext: &str) {
        let db = &self.project().db;
        let result = if projection {
            Grid::matrix(db, q)
        } else {
            Grid::catalog(db, q)
        };
        let Some(grid) = self.result(result) else {
            return;
        };
        if let Some(path) = save_to(&grid.title, ext) {
            let path = if path.extension().is_none() {
                path.with_extension(ext)
            } else {
                path
            };
            let result = grid.bytes(ext).and_then(|b| write_file(&path, &b));
            if self.result(result).is_some() {
                self.notify(format!("Сохранено · {}", path.display()));
            }
        }
    }
    pub(super) fn edit_cell(&mut self, id: Id, a: Id) {
        let db = &self.project().db;
        match db.kind(a) {
            "ElementList" => {
                self.catalog.projection = a;
                self.switch(View::Matrix);
            }
            "Table" => {
                self.catalog.nested = Some((id, a));
                self.catalog.filter.clear();
                self.catalog.review = Default::default();
                self.switch(View::Catalog);
            }
            _ => {
                self.dialog = Some(Dialog::Data(Form::Cell {
                    id,
                    a,
                    text: db.cell(id, a),
                    date: chrono::Local::now().date_naive().to_string(),
                }))
            }
        }
    }

    pub(super) fn data_form(&mut self, ui: &mut Ui, form: &mut Form) -> bool {
        let mut submit = false;
        let mut close = false;
        let mut enter = true;
        let mut allowed = true;
        match form {
            Form::Catalog { q, name } => {
                ui.heading(if q.is_some() {
                    "Переименовать классификатор"
                } else {
                    "Новый классификатор"
                });
                input(ui, "Название", name).request_focus();
            }
            Form::Item { name, parent, .. } => {
                ui.heading("Новый элемент");
                if *parent >= 0 {
                    ui.label(subtle(format!(
                        "Вложен в «{}»",
                        self.project().db.label(*parent)
                    )));
                }
                input(ui, "Название", name).request_focus();
            }
            Form::Parent { id, parent } => {
                ui.heading("Переместить элемент");
                let db = &self.project().db;
                let Some(row) = db.element(*id) else {
                    return false;
                };
                let mut options = vec![(-1, "В корень".to_owned())];
                options.extend(
                    db.item_tree(row.qualifier())
                        .into_iter()
                        .filter(|(n, _)| n != id)
                        .map(|(n, depth)| {
                            (n, format!("{}{}", "  ".repeat(depth.min(8)), db.label(n)))
                        }),
                );
                combo(ui, "parent", parent, &options, ui.available_width());
            }
            Form::Remove(action) => {
                allowed = self.removal_form(ui, action);
            }
            Form::Attribute {
                name,
                rank,
                q,
                attr,
            } => {
                ui.heading("Параметры атрибута");
                input(ui, "Название во всех классификаторах", name);
                self.formula_button(ui, self.column_target(*q, *attr));
                ui.horizontal(|ui| {
                    ui.label("Порядок в этом классификаторе");
                    ui.add(
                        egui::DragValue::new(rank)
                            .range(1..=self.project().db.columns(*q).len().max(1)),
                    );
                });
            }
            Form::Column {
                q,
                name,
                kind,
                target,
                existing,
            } => {
                ui.heading("Добавить атрибут");
                let db = &self.project().db;
                let mut choices = vec![(-1, "Создать новый".to_owned())];
                let used = db.columns(*q);
                for a in db.rows("attributes") {
                    if a.live()
                        && !a.flag("ATTRIBUTE_SYSTEM")
                        && !matches!(db.kind(a.attr()), "Table" | "ElementList")
                        && !used.iter().any(|r| r.attr() == a.attr())
                    {
                        choices.push((a.attr(), a.get("ATTRIBUTE_NAME").to_owned()));
                    }
                }
                let nested = db.qualifier(*q).is_some_and(|r| r.flag("QUALIFIER_SYSTEM"));
                if choices.len() > 1 {
                    combo(ui, "reuse", existing, &choices, ui.available_width());
                }
                if *existing < 0 {
                    input(ui, "Название", name);
                    ui.label(subtle("Тип данных"));
                    ComboBox::from_id_salt("column-kind")
                        .width(ui.available_width())
                        .selected_text(KINDS[*kind].1)
                        .show_ui(ui, |ui| {
                            for (i, t) in KINDS.iter().enumerate() {
                                if nested && matches!(t.0, "Table" | "ElementList") {
                                    continue;
                                }
                                ui.selectable_value(kind, i, t.1);
                            }
                        });
                    if matches!(KINDS[*kind].0, "ElementList" | "OtherElement") {
                        ui.label(subtle("Связанный классификатор"));
                        combo(
                            ui,
                            "target",
                            target,
                            &groups(self.project()),
                            ui.available_width(),
                        );
                    }
                }
            }
            Form::Link {
                pair: (x, y), text, ..
            } => {
                ui.heading("Метка связи");
                let db = &self.project().db;
                ui.label(format!("{} → {}", db.label(*x), db.label(*y)));
                input(ui, "Метка", text).request_focus();
                ui.label(subtle("Пустая метка сохраняет связь."));
            }
            Form::Cell { id, a, text, date } => {
                self.formula_button(
                    ui,
                    tamus::formula::Target::Cell {
                        element: *id,
                        attribute: *a,
                    },
                );
                let db = &self.project().db;
                let Some(col) = db.attribute(*a) else {
                    return false;
                };
                ui.heading(col.get("ATTRIBUTE_NAME"));
                ui.label(subtle(db.label(*id)));
                match db.kind(*a) {
                    "Boolean" => {
                        ui.horizontal(|ui| {
                            for s in ["Да", "Нет", ""] {
                                ui.selectable_value(
                                    text,
                                    s.to_owned(),
                                    if s.is_empty() { "Не задано" } else { s },
                                );
                            }
                        });
                    }
                    "File" => {
                        ui.label(if text.is_empty() {
                            "Нет вложения"
                        } else {
                            text.as_str()
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Прикрепить…").clicked()
                                && let Some(path) = rfd::FileDialog::new().pick_file()
                            {
                                close = self
                                    .edit("Вложение", |p| {
                                        p.db.attach_file(
                                            *id,
                                            *a,
                                            &path.file_name().unwrap_or_default().to_string_lossy(),
                                            read_file(&path)?,
                                        )
                                    })
                                    .is_some();
                            }
                            if !text.is_empty() && ui.button("Сохранить копию…").clicked()
                            {
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_file_name(text.as_str())
                                    .save_file()
                                {
                                    let result = self
                                        .project()
                                        .db
                                        .file(&format!("elements/{id}/{a}/Core/file"))
                                        .context("Вложение не найдено")
                                        .and_then(|data| write_file(&path, data));
                                    self.result(result);
                                }
                                close = true;
                            }
                            if !text.is_empty() && ui.button("Убрать").clicked() {
                                text.clear();
                            }
                        });
                    }
                    "OtherElement" => {
                        let group = db
                            .rows("other_element_properties")
                            .iter()
                            .find(|r| r.id("ATTRIBUTE") == *a)
                            .map_or(-1, |r| r.id("QUALIFIER"));
                        let mut choices = vec![(-1, "Нет связи".to_string())];
                        choices.extend(db.items(group).into_iter().map(|e| {
                            (
                                e.element(),
                                format!("{}   #{}", e.get("ELEMENT_NAME"), e.element()),
                            )
                        }));
                        let mut current = text
                            .strip_prefix('#')
                            .and_then(|v| v.parse().ok())
                            .or_else(|| {
                                db.value("other_elements", *id, *a)
                                    .map(|r| r.id("OTHER_ELEMENT"))
                            })
                            .unwrap_or(-1);
                        if text.is_empty() {
                            current = -1;
                        }
                        if combo(
                            ui,
                            "reference",
                            &mut current,
                            &choices,
                            ui.available_width(),
                        ) {
                            *text = if current < 0 {
                                String::new()
                            } else {
                                format!("#{current}")
                            };
                        }
                    }
                    "Variant" => {
                        input(ui, "Значение", text);
                        ScrollArea::vertical().max_height(150.).show(ui, |ui| {
                            for v in db
                                .rows("variant_properties")
                                .iter()
                                .filter(|r| r.id("ATTRIBUTE") == *a)
                            {
                                ui.selectable_value(
                                    text,
                                    v.get("VALUE").to_owned(),
                                    v.get("VALUE"),
                                );
                            }
                        });
                    }
                    "Price" => {
                        input(ui, "Цена", text);
                        input(ui, "Действует с (ГГГГ-ММ-ДД)", date);
                        ScrollArea::vertical().max_height(140.).show(ui, |ui| {
                            for row in db
                                .rows("prices")
                                .iter()
                                .filter(|r| r.element() == *id && r.attr() == *a)
                            {
                                let day =
                                    row.get("START_DATE").chars().take(10).collect::<String>();
                                if ui
                                    .link(format!("{}    {}", day, row.get("VALUE")))
                                    .clicked()
                                {
                                    *date = day;
                                    *text = row.get("VALUE").to_owned();
                                }
                            }
                        });
                    }
                    "HTMLText" | "Text" => {
                        enter = false;
                        ui.add(
                            TextEdit::multiline(text)
                                .desired_rows(if db.kind(*a) == "HTMLText" { 10 } else { 3 })
                                .desired_width(f32::INFINITY),
                        )
                        .request_focus();
                    }
                    t => {
                        let hint = if t == "Date" {
                            "Дата (ГГГГ-ММ-ДД)"
                        } else {
                            "Значение"
                        };
                        input(ui, hint, text).request_focus();
                    }
                }
            }
            Form::Import { path, name, sheet } => {
                ui.heading("Импорт таблицы");
                input(ui, "CSV, TSV, Excel или ODS", path);
                if ui.button("Выбрать файл…").clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .add_filter("Таблица", &["xlsx", "xls", "xlsb", "ods", "csv", "tsv"])
                        .pick_file()
                {
                    *path = p.display().to_string();
                    *name = p
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                }
                input(ui, "Новый классификатор", name);
                ui.horizontal(|ui| {
                    ui.label("Номер листа");
                    ui.add(egui::DragValue::new(sheet).range(1..=10000));
                });
                ui.label(subtle(
                    "Первая строка содержит заголовки. Первый столбец задаёт названия элементов.",
                ));
            }
        }
        if close {
            return false;
        }
        ui.separator();
        ui.horizontal(|ui| {
            if allowed {
                submit = if matches!(form, Form::Remove(_)) {
                    ui.add(
                        egui::Button::new(bold("Удалить", 14.).color(palette().paper))
                            .min_size(vec2(0., 30.))
                            .fill(palette().danger)
                            .stroke(Stroke::NONE),
                    )
                    .clicked()
                } else {
                    primary(ui, "Применить").clicked()
                        || ui.input(|i| i.key_pressed(Key::Enter) && (enter || i.modifiers.command))
                };
            }
            close = ui
                .button(if allowed {
                    "Отмена"
                } else {
                    "Закрыть"
                })
                .clicked();
        });
        if submit {
            self.apply_data(form);
            return false;
        }
        !close
    }

    fn apply_data(&mut self, form: &Form) {
        match form {
            Form::Link {
                attr,
                pair: (x, y),
                text,
            } => {
                if self
                    .catalog
                    .matrix
                    .as_ref()
                    .is_some_and(|m| m.attribute == *attr && m.value(*x, *y) == Some(text.as_str()))
                {
                    return;
                }
                self.edit("Метка связи", |p| {
                    p.db.link(*attr, *x, *y, Some(text))
                });
            }
            Form::Catalog { q, name } => {
                if let Some(q) = q {
                    self.edit("Название классификатора", |p| {
                        p.rename_catalog(*q, name)
                    });
                } else if let Some(q) = self.edit("Новый классификатор", |p| {
                    p.add_catalog(name)
                }) {
                    self.catalog.q = q;
                    self.catalog.item = -1;
                    self.catalog.filter.clear();
                    self.catalog.review = Default::default();
                    self.catalog.nested = None;
                }
            }
            Form::Item { q, parent, name } => {
                if let Some(id) = self.edit("Новый элемент", |p| {
                    p.add_item(*q, *parent, name)
                }) {
                    self.catalog.item = id;
                    self.catalog.filter.clear();
                    self.catalog.review = Default::default();
                    self.catalog.reveal_item = true;
                }
            }
            Form::Attribute {
                attr,
                name,
                q,
                rank,
            } => {
                self.edit("Настройка атрибута", |p| {
                    p.db.rename_attribute(*attr, name)?;
                    let mut order =
                        p.db.columns(*q)
                            .iter()
                            .map(|v| v.attr())
                            .filter(|a| a != attr)
                            .collect::<Vec<_>>();
                    order.insert(rank.saturating_sub(1).min(order.len()), *attr);
                    p.db.set_column_order(*q, &order)
                });
            }
            Form::Column {
                q,
                name,
                kind,
                target,
                existing,
            } => {
                let new = self.edit("Добавление атрибута", |p| {
                    if *existing >= 0 {
                        p.db.attach_column(*q, *existing)?;
                        Ok(*existing)
                    } else {
                        p.add_column(*q, name, KINDS[*kind].0, *target)
                    }
                });
                if let Some(a) = new
                    && self.project().db.kind(a) == "ElementList"
                {
                    self.catalog.projection = a;
                }
            }
            Form::Parent { id, parent } => {
                self.edit("Перемещение элемента", |p| {
                    p.db.move_item(*id, *parent, usize::MAX)
                });
                self.catalog.reveal_item = true;
            }
            Form::Remove(action) => {
                if let Some((parent, a)) = action.table {
                    self.edit("Удаление строки", |p| {
                        p.delete_table_row(parent, a, action.id)
                    });
                } else {
                    self.edit("Удаление элемента", |p| {
                        p.delete_item(action.id)
                    });
                }
            }
            Form::Cell { id, a, text, date } => {
                self.edit("Значение атрибута", |p| {
                    match p.db.kind(*a) {
                        "Price" if !text.is_empty() => p.db.set_price(
                            *id,
                            *a,
                            date,
                            text.trim().replace(',', ".").parse::<f64>()?,
                        )?,
                        "File" if !text.is_empty() => return Ok(()),
                        _ => return p.set_user_cell(*id, *a, text),
                    }
                    p.refresh_titles();
                    Ok(())
                });
            }
            Form::Import { path, name, sheet } => {
                if let Some(q) = self.edit("Импорт таблицы", |p| {
                    let grid = Grid::open(Path::new(path), sheet.saturating_sub(1))?;
                    p.import_grid(
                        &grid,
                        if name.trim().is_empty() {
                            &grid.title
                        } else {
                            name
                        },
                    )
                }) {
                    self.catalog.q = q;
                    self.catalog.item = -1;
                    self.catalog.nested = None;
                    self.catalog.filter.clear();
                    self.catalog.review = Default::default();
                }
            }
        }
        self.sync_catalog();
    }

    pub(super) fn catalogue(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.heading("Классификаторы");
            ui.add_space(12.);
            if primary(ui, "+  Классификатор").clicked() {
                self.new_catalog();
            }
            if !self.project().db.formula_targets().is_empty()
                && ui
                    .button("Пересчитать")
                    .on_hover_text("Обновить все формулы проекта")
                    .clicked()
                && let Some(n) = self.edit("Пересчёт формул", Project::recalculate)
            {
                self.notify(format!("Пересчитано ячеек · {n}"));
            }
            if ui.button("Импорт…").clicked() {
                self.dialog = Some(Dialog::Data(Form::Import {
                    path: String::new(),
                    name: String::new(),
                    sheet: 1,
                }));
            }
            if self.catalog.nested.is_none() {
                self.group_menu(ui);
            }
        });
        let groups = groups(self.project());
        if groups.is_empty() {
            ui.add_space(20.);
            ui.label("Создайте первый классификатор или импортируйте таблицу.");
            ui.label(subtle(
                "Элементы можно назначать ответственными за блоки и включать в состав потоков.",
            ));
            return;
        }
        let nested = self.catalog.nested;
        if let Some((id, a)) = nested {
            ui.horizontal_wrapped(|ui| {
                if ui.button("←  К классификатору").clicked() {
                    self.catalog.nested = None;
                    self.catalog.filter.clear();
                    self.catalog.review = Default::default();
                    self.catalog.item = id;
                    self.catalog.reveal_item = true;
                }
                ui.label(bold(
                    format!(
                        "{}   /   {}",
                        self.project().db.label(id),
                        self.project()
                            .db
                            .attribute(a)
                            .map_or("", |r| r.get("ATTRIBUTE_NAME"))
                    ),
                    15.,
                ));
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                if combo(ui, "catalog", &mut self.catalog.q, &groups, 265.) {
                    self.catalog.item = -1;
                    self.catalog.filter.clear();
                    self.catalog.review = Default::default();
                }
                if let Some(root) = self
                    .project()
                    .models
                    .iter()
                    .find(|m| m.qualifier == self.catalog.q)
                    .map(|m| m.root)
                {
                    if ui.button("Открыть модель").clicked() {
                        self.go(root, None);
                    }
                } else if ui.button("Переименовать…").clicked() {
                    let name = self
                        .project()
                        .db
                        .qualifier(self.catalog.q)
                        .map_or("", |r| r.get("QUALIFIER_NAME"))
                        .to_string();
                    self.dialog = Some(Dialog::Data(Form::Catalog {
                        q: Some(self.catalog.q),
                        name,
                    }));
                }
                let entries = self.catalog_entries();
                let group = entries
                    .iter()
                    .find(|e| e.qualifier == self.catalog.q && e.children > 0);
                if let Some(group) = group
                    && ui
                        .button("Группа в Excel…")
                        .on_hover_text("Отдельный лист для каждого классификатора внутри группы")
                        .clicked()
                {
                    self.export_workbook(Some(group.qualifier), &group.name);
                }
                if group.is_none_or(|e| e.records > 0) {
                    ui.menu_button(
                        if group.is_some() {
                            "Свои записи"
                        } else {
                            "Экспорт"
                        },
                        |ui| {
                            for ext in ["xlsx", "csv", "tsv"] {
                                if ui.button(ext.to_uppercase()).clicked() {
                                    self.export_grid(self.catalog.q, false, ext);
                                    ui.close();
                                }
                            }
                        },
                    );
                }
            });
        }
        let q = nested.map_or(self.catalog.q, |(_, a)| self.project().db.table_group(a));
        let model = self.project().models.iter().any(|m| m.qualifier == q);
        if nested.is_none() && !model && self.group_page(ui, q) {
            return;
        }
        if nested.is_none() && !model {
            self.catalog
                .review
                .update(self.doc.project(), self.doc.revision(), q);
        } else {
            self.catalog.review = Default::default();
        }
        let item = self.catalog.active_item(&self.project().db);
        ui.horizontal_wrapped(|ui| {
            if let Some((id, a)) = nested {
                if ui.button("+  Строка").clicked() {
                    self.edit("Добавление строки", |p| {
                        p.add_table_row(id, a)
                    });
                }
            } else if model {
                let target = self
                    .project()
                    .models
                    .iter()
                    .find(|m| m.qualifier == q)
                    .and_then(|m| m.pages.values().find(|d| d.block(item).is_some()))
                    .map(|d| d.id);
                if ui
                    .add_enabled(target.is_some(), egui::Button::new("К блоку на схеме"))
                    .clicked()
                    && let Some(page) = target
                {
                    self.go(page, Some(Selection::Block(item)));
                }
            } else {
                if ui.button("+  Элемент").clicked() {
                    self.new_item(-1);
                }
                if ui
                    .add_enabled(item >= 0, egui::Button::new("+  Дочерний"))
                    .clicked()
                {
                    self.new_item(item);
                }
            }
            if ui.button("+  Атрибут").clicked() {
                self.new_column(q, 0);
            }
            if ui
                .button("График…")
                .on_hover_text("Построить график по этой таблице")
                .clicked()
            {
                self.new_chart(q, nested);
            }
            if nested.is_none() && !model {
                ui.menu_button("Порядок", |ui| {
                    if ui.button("По алфавиту на каждом уровне").clicked() {
                        self.edit("Сортировка", |p| {
                            p.db.sort_children(q);
                            Ok(())
                        });
                        ui.close();
                    }
                    if item >= 0 {
                        let parent = self.project().db.parent(item);
                        let children = self.project().db.children(q, parent);
                        let pos = children.iter().position(|v| *v == item).unwrap_or_default();
                        for (title, index) in [("Выше", pos.saturating_sub(1)), ("Ниже", pos + 1)]
                        {
                            if ui.button(title).clicked() {
                                self.edit("Порядок", |p| {
                                    p.db.move_item(item, parent, index)
                                });
                                ui.close();
                            }
                        }
                        if ui.button("Другой родитель…").clicked() {
                            self.dialog = Some(Dialog::Data(Form::Parent { id: item, parent }));
                            ui.close();
                        }
                    }
                });
                if item >= 0
                    && tool(ui, Glyph::Remove, "Удалить выбранный элемент", false).clicked()
                {
                    self.request_removal(item, None);
                }
                if item >= 0
                    && ui
                        .button("Объединить…")
                        .on_hover_text("Присоединить другие записи к выбранной и перенести связи")
                        .clicked()
                {
                    self.start_combine(item);
                }
                if item >= 0
                    && ui
                        .button("Перенести…")
                        .on_hover_text("Перенести записи вместе с потомками в другой классификатор")
                        .clicked()
                {
                    self.start_relocate(item);
                }
                if ui
                    .button("Значки…")
                    .on_hover_text("Значки записей и папок классификатора")
                    .clicked()
                {
                    self.start_icons(q, item);
                }
            }
            self.catalog.view_menu(ui, &self.doc.project().db, q);
            if nested.is_none() && !model {
                self.catalog.review_menu(ui);
            }
            let filtering = !self.catalog.filter.is_empty();
            if ui
                .add(
                    TextEdit::singleline(&mut self.catalog.filter)
                        .hint_text("Фильтр")
                        .desired_width(140.),
                )
                .changed()
                && filtering
                && self.catalog.filter.is_empty()
            {
                self.catalog.reveal_item = true;
            }
        });
        self.catalog
            .review
            .update(self.doc.project(), self.doc.revision(), q);
        self.catalog.review_header(ui);
        let db = &self.doc.project().db;
        self.catalog.icons.refresh(db, self.doc.revision(), q);
        let all_columns = db.columns(q);
        let columns = self.catalog.tree.columns(q, &all_columns);
        let rows = self.catalog.filtered(db, self.doc.revision(), q, &columns);
        let item = self.catalog.item;
        ui.label(subtle(format!(
            "Строк {}     Нажмите на ячейку для редактирования или на заголовок для настройки",
            rows.len()
        )));
        ui.separator();
        let mut select = None;
        let formulas = db
            .formula_targets()
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>();
        let calculated: Vec<bool> = columns
            .iter()
            .map(|a| formulas.contains(&self.column_target(q, a.attr())))
            .collect();
        let mut settings = None;
        let mut delete = None;
        let original_spacing = ui.spacing().item_spacing;
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let spare =
            (ui.available_width() - 75. - 255. - 166. * columns.len().saturating_sub(1) as f32)
                .max(0.);
        let width = |k| {
            if k == 0 {
                255. + (spare * 0.68).min(390.)
            } else {
                166. + (spare * 0.32 / (columns.len().saturating_sub(1).max(1) as f32)).min(210.)
            }
        };
        let mut scroll = ScrollArea::both()
            .id_salt(("items", q))
            .auto_shrink([false, false]);
        if (nested.is_none() || self.catalog.nested.is_some())
            && std::mem::take(&mut self.catalog.reveal_item)
            && let Some(n) = rows.iter().position(|(id, _)| *id == item)
        {
            scroll = scroll.vertical_scroll_offset(
                (30. * (n + 1) as f32 - ui.available_height() / 2.).max(0.),
            );
        }
        let mut widths = vec![49.];
        widths.extend((0..columns.len()).map(width));
        if nested.is_some() {
            widths.push(38.);
        }
        table::grid(ui, scroll, &widths, 2, rows.len(), |ui, n, col, w| {
            if col == 0 {
                if n == 0 {
                    cell(ui, "№", w, 0, false, true);
                } else {
                    let id = rows[n - 1].0;
                    if cell(ui, &n.to_string(), w, 0, id == self.catalog.item, false).clicked()
                        && nested.is_none()
                    {
                        self.catalog.item = id;
                    }
                }
                return;
            }
            let k = col - 1;
            let Some(a) = columns.get(k) else {
                if n > 0 && tool(ui, Glyph::Remove, "Удалить строку", false).clicked()
                {
                    delete = Some(rows[n - 1].0);
                }
                return;
            };
            if n == 0 {
                let title = a.get("ATTRIBUTE_NAME");
                let label = if calculated[k] {
                    format!("ƒ  {title}")
                } else {
                    title.to_owned()
                };
                if cell(ui, &label, w, 0, false, true).clicked() {
                    settings = Some(Form::Attribute {
                        attr: a.attr(),
                        name: title.into(),
                        q,
                        rank: all_columns
                            .iter()
                            .position(|col| col.attr() == a.attr())
                            .unwrap_or(k)
                            + 1,
                    });
                }
            } else {
                let (id, _) = rows[n - 1];
                let data = db.display_cell(id, a.attr());
                let data = if formulas.contains(&tamus::formula::Target::Cell {
                    element: id,
                    attribute: a.attr(),
                }) {
                    format!("ƒ  {data}")
                } else {
                    data
                };
                let visible = if data.is_empty() { "—" } else { &data };
                let clicked = if k == 0 && nested.is_none() {
                    self.catalog.name_cell(ui, db, &rows, n - 1, visible, w)
                } else {
                    cell(ui, visible, w, 0, id == self.catalog.item, false).clicked()
                };
                if clicked {
                    select = Some((id, a.attr()));
                }
            }
        });
        ui.spacing_mut().item_spacing = original_spacing;
        if let Some((id, a)) = select {
            if nested.is_none() {
                self.catalog.item = id;
            }
            self.edit_cell(id, a);
        }
        if let Some(form) = settings {
            self.dialog = Some(Dialog::Data(form));
        }
        if let (Some((id, a)), Some(row)) = (nested, delete) {
            self.request_removal(row, Some((id, a)));
        }
    }

    pub(super) fn matrix(&mut self, ui: &mut Ui) {
        let compact = ui.available_width() < 720.;
        if compact {
            ui.spacing_mut().item_spacing = vec2(5., 4.);
        }
        let groups = groups(self.project());
        let options = self.projections();
        ui.horizontal_wrapped(|ui| {
            ui.heading("Матричные проекции");
            if groups.is_empty() {
                if ui.button("Добавить классификатор").clicked() {
                    self.switch(View::Catalog);
                    self.new_catalog();
                }
            } else if ui
                .menu_button("+  Матрица", |ui| {
                    ui.label(subtle("Классификатор строк"));
                    for (id, title) in &groups {
                        if ui.button(title).clicked() {
                            self.new_column(*id, 10);
                            ui.close();
                        }
                    }
                })
                .response
                .clicked()
            {
                self.doc.end_group();
            }
            if compact && !options.is_empty() && ui.button("Excel…").clicked() {
                self.export_grid(self.catalog.projection, true, "xlsx");
            }
        });
        if options.is_empty() {
            ui.add_space(15.);
            ui.label("Матрица показывает связи между двумя классификаторами.");
            ui.label(subtle(
                "Создайте атрибут «Матричная проекция» и укажите классификатор столбцов.",
            ));
            return;
        }
        ui.horizontal_wrapped(|ui| {
            combo(
                ui,
                "projection",
                &mut self.catalog.projection,
                &options,
                if compact { 145. } else { 235. },
            );
            ui.selectable_value(&mut self.catalog.mode, ProjectionMode::Grid, "Матрица");
            ui.selectable_value(&mut self.catalog.mode, ProjectionMode::Pair, "Два списка");
            ui.selectable_value(
                &mut self.catalog.mode,
                ProjectionMode::List,
                "Список связей",
            );
            if !compact && ui.button("Excel…").clicked() {
                self.export_grid(self.catalog.projection, true, "xlsx");
            }
        });
        let a = self.catalog.projection;
        let db = &self.doc.project().db;
        let Some(config) = db
            .rows("element_list_properties")
            .iter()
            .find(|r| r.attr() == a)
        else {
            return;
        };
        let left = config.id("QUALIFIER1");
        let right = config.id("QUALIFIER2");
        let group = |q| db.qualifier(q).map_or("—", |r| r.get("QUALIFIER_NAME"));
        ui.horizontal_wrapped(|ui| {
            if !compact || self.catalog.mode != ProjectionMode::Pair {
                ui.label(bold(format!("{} × {}", group(left), group(right)), 14.));
            }
            ui.add(
                TextEdit::singleline(&mut self.catalog.connection)
                    .hint_text("Метка связи")
                    .desired_width(130.),
            );
            if self.catalog.mode == ProjectionMode::Pair {
                ui.label(subtle("Выберите элемент и отметьте связи в другом списке"));
            } else {
                ui.label(subtle("Щелчок добавляет или удаляет связь"));
            }
        });
        ui.separator();
        let projection = table::Projection::get(
            &mut self.catalog.matrix,
            db,
            self.doc.revision(),
            a,
            left,
            right,
        );
        if self.catalog.mode == ProjectionMode::Pair {
            let view = pairing::View {
                db,
                projection,
                names: [group(left), group(right)],
                tag: &self.catalog.connection,
            };
            match self.catalog.pair.show(ui, &view) {
                Some(pairing::Edit::Apply(change)) => {
                    self.edit("Матричные связи", |p| {
                        p.db.link_many(a, &change.pairs, change.kind.as_deref())
                    });
                }
                Some(pairing::Edit::Rename(pair, text)) => {
                    self.dialog = Some(Dialog::Data(Form::Link {
                        attr: a,
                        pair,
                        text,
                    }));
                }
                None => {}
            }
            return;
        }
        self.catalog.pair.cancel_removal();
        let mut change = None;
        let spacing = ui.spacing().item_spacing;
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if self.catalog.mode == ProjectionMode::List {
            let headings = [group(left), group(right), "Тип", ""];
            let scroll = ScrollArea::both().id_salt(("links", a));
            table::grid(
                ui,
                scroll,
                &[240., 240., 140., 38.],
                1,
                projection.links.len(),
                |ui, row, col, w| {
                    if row == 0 {
                        cell(ui, headings[col], w, 0, false, true);
                    } else {
                        let ((x, y), t) = &projection.links[row - 1];
                        if col == 3 {
                            if tool(ui, Glyph::Remove, "Удалить связь", false).clicked()
                            {
                                change = Some((*x, *y, None));
                            }
                        } else {
                            let label = match col {
                                0 => db.label(*x),
                                1 => db.label(*y),
                                _ => t.as_str(),
                            };
                            cell(ui, label, w, 0, false, false);
                        }
                    }
                },
            );
        } else {
            let mut widths = vec![110.; projection.columns.len() + 1];
            widths[0] = 205.;
            let scroll = ScrollArea::both().id_salt(("projection-body", a));
            table::grid(
                ui,
                scroll,
                &widths,
                1,
                projection.rows.len(),
                |ui, i, j, w| {
                    if j == 0 {
                        if i == 0 {
                            cell(ui, group(left), w, 0, false, true);
                        } else {
                            let (x, depth) = projection.rows[i - 1];
                            cell(ui, db.label(x), w, depth, false, true);
                        }
                        return;
                    }
                    let y = projection.columns[j - 1].0;
                    if i == 0 {
                        cell(ui, db.label(y), w, 0, false, true);
                        return;
                    }
                    let x = projection.rows[i - 1].0;
                    let value = projection.value(x, y);
                    let mark = value.map_or("", |v| if v.is_empty() { "×" } else { v });
                    if cell(ui, mark, w, 0, value.is_some(), false)
                        .on_hover_text(format!("{} → {}", db.label(x), db.label(y)))
                        .clicked()
                    {
                        change = Some((
                            x,
                            y,
                            if value.is_some() {
                                None
                            } else {
                                Some(self.catalog.connection.clone())
                            },
                        ));
                    }
                },
            );
        }
        ui.spacing_mut().item_spacing = spacing;
        if let Some((x, y, value)) = change {
            self.edit("Матричная связь", |p| {
                p.db.link(a, x, y, value.as_deref())
            });
        }
    }

    pub(super) fn report_overview(&mut self, ui: &mut Ui) {
        if ui.button("Классификаторы в Excel…").clicked() {
            self.export_workbook(None, "Классификаторы");
        }
        ui.separator();
        for m in &self.project().models {
            ui.label(bold(&m.name, 16.));
            ui.label(subtle(format!("{}   ·   {}", m.author, m.project)));
            for n in m.tree() {
                ui.label(format!(
                    "{}{}   {}",
                    "    ".repeat(n.depth.min(8)),
                    n.code,
                    n.name
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tamus::editing::Session;
    #[test]
    fn block_cells_graph_and_reports_share_undo() {
        let mut p = Project::demo();
        let m = &p.models[0];
        let root = m.root;
        let q = m.qualifier;
        let id = m.pages[&root].blocks[0].id;
        let name = p.db.qualifier(q).unwrap().id("ATTRIBUTE_FOR_NAME");
        let t = p.standard_report(q).unwrap();
        let report = p.add_report(-1, "Блоки", &t).unwrap();
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(p, true);
        app.open_model_table(root, id);
        assert_eq!(app.catalog.q, q);
        assert_eq!(app.catalog.item, id);
        assert!(!app.doc.dirty() && app.doc.can_undo().is_none());
        let check = |app: &Editor, title: &str| {
            let p = app.project();
            assert_eq!(p.db.cell(id, name), title);
            assert_eq!(p.page(root).unwrap().block(id).unwrap().name, title);
            assert!(
                p.generate_report(report, &[])
                    .unwrap()
                    .html()
                    .contains(title)
            );
        };
        let original = app.project().db.cell(id, name);
        check(&app, &original);
        app.apply_data(&Form::Cell {
            id,
            a: name,
            text: "Подготовить чертёж".into(),
            date: String::new(),
        });
        check(&app, "Подготовить чертёж");
        app.history(false);
        check(&app, &original);
        app.history(true);
        check(&app, "Подготовить чертёж");
        app.go(root, Some(Selection::Block(id)));
        assert_eq!(app.doc.selected(), Some(Selection::Block(id)));
        let copy = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
        assert_eq!(copy.db.cell(id, name), "Подготовить чертёж");
    }
}
