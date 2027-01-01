use super::*;
use crate::desktop::picker::OptionsMenu as _;
use egui::{ComboBox, ScrollArea, TextEdit};
use tamus::catalog::{ItemPosition, KINDS};
use tamus::tabular::{Grid, MatrixAxes};

mod attachment;
mod chart_cell;
pub(super) use attachment::Draft as Attachment;
pub(super) use chart_cell::Draft as ChartCell;
mod combine;
mod currency;
pub(super) use combine::Draft as Combine;
mod description;
pub(super) use description::Draft as DescriptionDraft;
mod grouping;
pub(super) use grouping::Draft as HierarchyDraft;
mod groups;
pub(super) use groups::Draft as GroupDraft;
pub(super) mod icons;
pub(super) use icons::Draft as IconDraft;
mod library;
pub(super) use library::Draft as AttributeLibrary;
mod names;
pub(super) use names::Draft as NameDraft;
pub(super) mod matrix;
mod options;
pub(super) use options::Draft as CatalogOptions;
mod pairing;
mod prices;
pub(super) use prices::{Draft as PriceDraft, List as PriceList};
mod record;
pub(super) use record::Place as RecordPlace;
mod reference;
pub(super) use reference::Selector as ReferenceSelector;
mod relocate;
pub(super) use relocate::Draft as Relocation;
mod removal;
pub(super) use removal::Draft as RemovalDraft;
mod history;
mod review;
mod unlinked;
pub(super) use history::Draft as CellHistory;
pub(super) use review::TableFilter;
pub(super) use unlinked::Draft as Unlinked;
mod table_rows;
pub(super) use table_rows::Draft as TableTransfer;
mod tables;
mod transform;
pub(super) use transform::Draft as CatalogTransformDraft;
mod tree;
mod variants;
mod workbook;
pub(super) use workbook::Draft as WorkbookDraft;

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
    card: Option<Box<record::Card>>,
    pub(super) projection: Id,
    connection: String,
    mode: ProjectionMode,
    transposed: std::collections::BTreeSet<Id>,
    pair: pairing::Panel,
    grid: matrix::Cursor,
    pub(super) nested: Option<(Id, Id)>,
    rows: Option<table::Rows>,
    tree: tree::Tree,
    icons: icons::CatalogIcons,
    groups: groups::Groups,
    grouping: grouping::Panel,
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
        position: Option<ItemPosition>,
        name: String,
    },
    Column {
        q: Id,
        name: String,
        kind: usize,
        target: Id,
        existing: Id,
        table: Option<Box<tables::Draft>>,
        caption: Option<Id>,
        chart: Option<Id>,
        variants: Option<Box<variants::Draft>>,
        currency: Option<Box<currency::Draft>>,
    },
    Attribute {
        q: Id,
        attr: Id,
        name: String,
        rank: usize,
        caption: Option<Id>,
        chart: Option<Id>,
        variants: Option<Box<variants::Draft>>,
        currency: Option<Box<currency::Draft>>,
    },
    Cell {
        id: Id,
        a: Id,
        text: String,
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
}
impl Form {
    pub(super) fn guard(&mut self) -> bool {
        self.variants().is_some_and(variants::Draft::guard)
            || self.table().is_some_and(tables::Draft::guard)
    }
    fn table(&mut self) -> Option<&mut tables::Draft> {
        match self {
            Form::Column {
                kind,
                existing,
                table,
                ..
            } if *existing < 0 && KINDS[*kind].0 == "Table" => table.as_deref_mut(),
            _ => None,
        }
    }
    fn variants(&mut self) -> Option<&mut variants::Draft> {
        match self {
            Form::Column {
                kind,
                existing,
                variants,
                ..
            } if *existing < 0 && KINDS[*kind].0 == "Variant" => {
                Some(variants.get_or_insert_with(Default::default))
            }
            Form::Attribute { variants, .. } => variants.as_deref_mut(),
            _ => None,
        }
    }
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
        .choices(ui, crate::desktop::theme::Glyph::Rows, |ui| {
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
    shaded_cell(ui, text, width, depth, active, header, None)
}

fn spoken(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default();
    let mut chars = line.chars();
    let mut part: String = chars.by_ref().take(128).collect();
    if chars.next().is_some() || line.len() != text.len() {
        part.push('…');
    }
    part
}

fn shaded_cell(
    ui: &mut Ui,
    text: &str,
    width: f32,
    depth: usize,
    active: bool,
    header: bool,
    colors: Option<(Color, Color)>,
) -> egui::Response {
    let (r, s) = ui.allocate_exact_size(vec2(width, 30.), egui::Sense::click());
    if ui.is_rect_visible(r) {
        let line = text.lines().next().unwrap_or_default();
        s.widget_info(|| {
            let label = spoken(text);
            if header {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, s.enabled(), label)
            } else {
                egui::WidgetInfo::selected(
                    egui::WidgetType::SelectableLabel,
                    s.enabled(),
                    active,
                    label,
                )
            }
        });
        ui.painter().rect_filled(
            r,
            0.,
            if let Some((fill, _)) = colors {
                fill
            } else if header {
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
            line,
            13.5,
            header,
            if let Some((_, ink)) = colors {
                ink
            } else if active {
                palette().accent
            } else {
                palette().ink
            },
        );
    }
    s.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(text)
}
fn column_position(ui: &mut Ui, rank: &mut usize, total: usize) {
    let count = total.max(1);
    ui.label(subtle("Порядок в этом классификаторе"));
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(*rank > 1, egui::Button::new("Левее"))
            .on_hover_text("Передвинуть столбец на одну позицию влево")
            .clicked()
        {
            *rank -= 1;
        }
        let number = egui::DragValue::new(rank).range(1..=count);
        ui.add(number)
            .on_hover_text("Введите номер столбца или перетащите число");
        ui.label(subtle(format!("из {count}")));
        if ui
            .add_enabled(*rank < count, egui::Button::new("Правее"))
            .on_hover_text("Передвинуть столбец на одну позицию вправо")
            .clicked()
        {
            *rank += 1;
        }
    });
}

fn input(ui: &mut Ui, label: &str, text: &mut String) -> egui::Response {
    ui.label(subtle(label));
    ui.add(TextEdit::singleline(text).desired_width(f32::INFINITY))
}
impl Editor {
    pub(super) fn select_data_source(&mut self, id: Id) {
        if self.view == View::Matrix {
            self.catalog.projection = id;
        } else {
            self.catalog.q = id;
            self.catalog.card = None;
            self.catalog.groups.reveal(id);
            self.catalog.item = -1;
            self.catalog.filter.clear();
            self.catalog.review = Default::default();
            self.catalog.nested = None;
        }
    }

    pub(super) fn invalidate_tables(&mut self) {
        self.catalog.rows = None;
        self.catalog.icons = Default::default();
        self.catalog.matrix = None;
        self.sync_catalog();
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
        if self.catalog.item < 0 {
            self.catalog.card = None;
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
            .filter(|r| r.live())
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
        self.item_form(parent, None);
    }

    fn item_form(&mut self, parent: Id, position: Option<ItemPosition>) {
        self.dialog = Some(Dialog::Data(Form::Item {
            q: self.catalog.q,
            parent,
            position,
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
            table: None,
            currency: None,
            caption: None,
            chart: None,
            variants: None,
        }));
    }
    fn export_workbook(&mut self, ui: &Ui, root: Option<Id>, title: &str) {
        let data = self.project().export_catalogs(root, "xlsx");
        if let Some(data) = self.result(data) {
            self.export_bytes(title, "xlsx", data, ui.input(|i| i.modifiers.shift));
        }
    }

    fn export_grid(&mut self, ui: &Ui, q: Id, projection: bool, ext: &str) {
        let db = &self.project().db;
        let result = if projection {
            Grid::matrix_view(db, q, self.catalog.axes(q))
                .and_then(|grid| Ok((grid.title.clone(), grid.bytes(ext)?)))
        } else {
            Grid::export_catalog(db, q, ext)
        };
        if let Some((title, data)) = self.result(result) {
            self.export_bytes(&title, ext, data, ui.input(|i| i.modifiers.shift));
        }
    }
    pub(super) fn edit_cell(&mut self, id: Id, a: Id) {
        let db = &self.project().db;
        match db.kind(a) {
            "Link" | "TableChart"
                if db
                    .attribute(a)
                    .is_some_and(|r| r.get("ATTRIBUTE_TYPE_PLUGIN_NAME") == "Chart") =>
            {
                self.dialog = Some(Dialog::ChartCell(Box::new(ChartCell::new(
                    &self.doc, id, a,
                ))));
            }
            "OtherElement" => {
                if let Some(form) = self.result(reference::Selector::new(&self.doc, id, a)) {
                    self.dialog = Some(Dialog::Reference(Box::new(form)));
                }
            }
            "File" => {
                self.dialog = Some(Dialog::Attachment(Box::new(attachment::Draft::new(
                    &self.doc, id, a,
                ))))
            }
            "HTMLText" => self.open_description(id, a),
            "Price" => self.open_prices(id, a),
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
                    text: if db.kind(a) == "Date" {
                        tamus::dates::display(&db.cell(id, a))
                    } else {
                        db.cell(id, a)
                    },
                }))
            }
        }
    }

    pub(super) fn data_form(&mut self, ui: &mut Ui, form: &mut Form) -> bool {
        if let Some(result) = form.variants().and_then(|draft| draft.confirm(ui)) {
            return result;
        }
        if let Some(result) = form.table().and_then(|draft| draft.confirm(ui)) {
            return result;
        }
        let mut submit = false;
        let mut close = false;
        let mut enter = true;
        let mut allowed = true;
        let mut valid = true;
        match form {
            Form::Catalog { q, name } => {
                ui.heading(if q.is_some() {
                    "Переименовать классификатор"
                } else {
                    "Новый классификатор"
                });
                input(ui, "Название", name).request_focus();
            }
            Form::Item {
                name,
                parent,
                position,
                ..
            } => {
                ui.heading("Новый элемент");
                if let Some(pos) = *position {
                    let (label, id) = match pos {
                        ItemPosition::Before(i) => ("Перед", i),
                        ItemPosition::After(i) => ("После", i),
                    };
                    let anchor = self.project().db.label(id);
                    ui.add(egui::Label::new(format!("{label} · #{id}  {anchor}")).truncate())
                        .on_hover_text(anchor);
                }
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
                caption,
                chart,
                currency,
                ..
            } => {
                ui.heading("Параметры атрибута");
                input(ui, "Название во всех классификаторах", name);
                if *q >= 0 {
                    self.formula_button(ui, self.column_target(*q, *attr));
                }
                let db = &self.project().db;
                if let Some(draft) = currency {
                    valid = draft.show(ui);
                    enter = !egui::Popup::is_any_open(ui.ctx());
                }
                if db.kind(*attr) == "TableChart" {
                    valid = chart_cell::column(ui, db, chart) && !name.trim().is_empty();
                    enter = !egui::Popup::is_any_open(ui.ctx());
                }
                if let Some((target, _)) = db.reference_setting(*attr) {
                    reference::column(ui, db, target, caption);
                }
                if *q >= 0 {
                    column_position(ui, rank, db.columns(*q).len());
                }
            }
            Form::Column {
                q,
                name,
                kind,
                target,
                existing,
                caption,
                chart,
                table,
                currency,
                ..
            } => {
                if *existing < 0 && KINDS[*kind].0 == "Table" {
                    ui.set_width((ui.ctx().screen_rect().width() - 60.).clamp(420., 560.));
                }
                let free = *q < 0;
                ui.heading(if free {
                    "Новый атрибут проекта"
                } else {
                    "Добавить атрибут"
                });
                if free {
                    ui.label(subtle(
                        "После создания выберите, в какие таблицы добавить поле.",
                    ));
                }
                let db = &self.project().db;
                let mut choices = vec![(-1, "Создать новый".to_owned())];
                if !free {
                    let used = db.columns(*q);
                    for a in db
                        .table_fields()
                        .filter(|a| !used.iter().any(|r| r.attr() == a.attr()))
                    {
                        let title = a.get("ATTRIBUTE_NAME");
                        let kind = library::type_label(db, a.attr());
                        choices.push((a.attr(), format!("{title} · {kind}  #{}", a.attr())));
                    }
                }
                let nested = free || db.qualifier(*q).is_some_and(|r| r.flag("QUALIFIER_SYSTEM"));
                if choices.len() > 1 {
                    combo(ui, "reuse", existing, &choices, ui.available_width());
                }
                if *existing < 0 {
                    input(ui, "Название", name);
                    if free {
                        valid = !name.trim().is_empty();
                        enter = !egui::Popup::is_any_open(ui.ctx());
                    }
                    ui.label(subtle("Тип данных"));
                    ComboBox::from_id_salt("column-kind")
                        .width(ui.available_width())
                        .height((ui.ctx().screen_rect().height() * 0.5).clamp(160., 460.))
                        .selected_text(KINDS[*kind].1)
                        .choices(ui, crate::desktop::theme::Glyph::Inspect, |ui| {
                            for (i, t) in KINDS.iter().enumerate() {
                                if nested && matches!(t.0, "Table" | "ElementList") {
                                    continue;
                                }
                                ui.selectable_value(kind, i, t.1);
                            }
                        });
                    if KINDS[*kind].0 == "TableChart" {
                        valid = chart_cell::column(ui, db, chart) && !name.trim().is_empty();
                        enter = !egui::Popup::is_any_open(ui.ctx());
                    }
                    if KINDS[*kind].0 == "Link" {
                        ui.label(subtle("В каждой записи можно выбрать отдельный график."));
                    }
                    if KINDS[*kind].0 == "Currency" {
                        valid = currency.get_or_insert_with(Default::default).show(ui)
                            && !name.trim().is_empty();
                        enter = !egui::Popup::is_any_open(ui.ctx());
                    }
                    if KINDS[*kind].0 == "Table" {
                        let draft =
                            table.get_or_insert_with(|| Box::new(tables::Draft::new(db, *q)));
                        enter = false;
                        valid = draft.show(ui) && !name.trim().is_empty();
                        submit =
                            ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
                    }
                    if matches!(KINDS[*kind].0, "ElementList" | "OtherElement") {
                        ui.label(subtle("Связанный классификатор"));
                        if combo(
                            ui,
                            "target",
                            target,
                            &groups(self.project()),
                            ui.available_width(),
                        ) {
                            *caption = None;
                        }
                        if KINDS[*kind].0 == "OtherElement" {
                            if *target < 0 {
                                valid = false;
                                ui.label(subtle("Сначала создайте связанный классификатор."));
                            } else {
                                reference::column(ui, db, *target, caption);
                            }
                        }
                    }
                }
            }
            Form::Link {
                attr,
                pair: (x, y),
                text,
            } => {
                ui.heading("Метка связи");
                let db = &self.project().db;
                ui.label(format!("{} → {}", db.label(*x), db.label(*y)));
                input(ui, "Метка", text).request_focus();
                matrix::picker(ui, db, *attr, text);
                ui.label(subtle("Пустая метка сохраняет связь."));
            }
            Form::Cell { id, a, text } => {
                let db = &self.project().db;
                if let Some(q) = db.element(*id).map(|r| r.qualifier())
                    && self.project().catalogs().iter().any(|r| r.qualifier() == q)
                    && ui
                        .add_enabled(
                            if db.kind(*a) == "Date" {
                                *text == tamus::dates::display(&db.cell(*id, *a))
                            } else {
                                *text == db.cell(*id, *a)
                            },
                            egui::Button::new("История ячейки…"),
                        )
                        .on_disabled_hover_text("Сначала примените или отмените правку")
                        .clicked()
                {
                    self.open_cell_history(q, *id, Some(*a));
                    return false;
                }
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
                    "Variant" => {
                        submit = variants::cell(ui, db, *a, text);
                    }
                    "Text" => {
                        enter = false;
                        // The modifier can already have been released by the end of the frame.
                        submit =
                            ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
                        ui.add(
                            TextEdit::multiline(text)
                                .desired_rows(3)
                                .desired_width(f32::INFINITY),
                        )
                        .request_focus();
                    }
                    "Currency" => {
                        let code = db.currency_code(*a).unwrap_or_default();
                        let label = if code.is_empty() {
                            "Сумма".into()
                        } else {
                            format!("Сумма · {code}")
                        };
                        input(ui, &label, text).request_focus();
                        let v = text.trim().replace(',', ".");
                        valid = v.is_empty() || v.parse::<f64>().is_ok_and(f64::is_finite);
                        if !valid {
                            ui.colored_label(palette().danger, "Введите число, например 1250,50.");
                        } else if !v.is_empty() {
                            ui.label(subtle(tamus::catalog::currency::display(&v, code)));
                        }
                    }
                    "Date" => {
                        ui.label(subtle("Дата"));
                        ui.horizontal(|ui| {
                            let input = ui.add(
                                TextEdit::singleline(text)
                                    .desired_width(168.)
                                    .hint_text("ДД.ММ.ГГГГ"),
                            );
                            if !egui::Popup::is_any_open(ui.ctx()) {
                                input.request_focus();
                            }
                            calendar::button(ui, &input, text);
                            if ui.button("Сегодня").clicked() {
                                *text = chrono::Local::now().format("%d.%m.%Y").to_string();
                            }
                            if ui.button("Очистить").clicked() {
                                text.clear();
                            }
                        });
                        valid = text.trim().is_empty()
                            || tamus::dates::day(text).is_some()
                            || chrono::DateTime::parse_from_rfc3339(text.trim()).is_ok();
                        if !valid {
                            ui.label(
                                RichText::new("Проверьте дату. Пример — 29.02.2028.")
                                    .color(palette().danger),
                            );
                        } else {
                            ui.label(subtle("ДД.ММ.ГГГГ или ГГГГ-ММ-ДД. Выбор дня сохраняет время исходной записи."));
                        }
                    }
                    _ => {
                        input(ui, "Значение", text).request_focus();
                    }
                }
            }
        }
        if let Some(draft) = form.variants() {
            enter = false;
            (valid, submit) = draft.show(ui);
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
                    ui.add_enabled_ui(valid, |ui| primary(ui, "Применить").clicked())
                        .inner
                        || (submit && valid)
                        || (valid && enter && ui.input(|i| i.key_pressed(Key::Enter)))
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
            if let Some(draft) = form.table()
                && matches!(self.dialog, Some(Dialog::Error(_)))
                && let Some(Dialog::Error(error)) = self.dialog.take()
            {
                draft.error = error;
                return true;
            }
            if let Some(draft) = form.variants()
                && matches!(self.dialog, Some(Dialog::Error(_)))
                && let Some(Dialog::Error(error)) = self.dialog.take()
            {
                draft.error = error;
                return true;
            }
            return false;
        }
        !close || form.guard()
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
            Form::Item {
                q,
                parent,
                position,
                name,
            } => {
                if let Some(id) = self.edit("Новый элемент", |p| match position {
                    Some(pos) => p.insert_item(*q, *parent, *pos, name),
                    None => p.add_item(*q, *parent, name),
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
                caption,
                chart,
                variants,
                currency,
            } => {
                let db = &self.project().db;
                let rename = db
                    .attribute(*attr)
                    .is_some_and(|r| r.get("ATTRIBUTE_NAME") != name);
                let mut order = db.columns(*q).iter().map(|a| a.attr()).collect::<Vec<_>>();
                let previous = order.iter().position(|a| a == attr);
                let next = rank.saturating_sub(1).min(order.len().saturating_sub(1));
                let reorder = previous.is_some_and(|i| i != next);
                let change = caption.filter(|a| {
                    db.reference_setting(*attr)
                        .is_some_and(|(_, show)| show != *a)
                });
                let options = variants
                    .as_ref()
                    .map(|d| d.options())
                    .filter(|list| db.variant_options(*attr) != *list);
                let unit = currency.as_deref().and_then(currency::Draft::changed);
                let new_chart = chart.filter(|c| {
                    db.kind(*attr) == "TableChart" && db.table_chart_id(*attr) != Some(*c)
                });
                if !rename
                    && !reorder
                    && change.is_none()
                    && options.is_none()
                    && unit.is_none()
                    && new_chart.is_none()
                {
                    return;
                }
                self.edit("Настройка атрибута", |p| {
                    if let Some(id) = new_chart {
                        p.db.set_table_chart(*attr, id)?;
                    }
                    if let Some(unit) = unit {
                        p.db.set_currency_code(*attr, unit)?;
                    }
                    if let Some(list) = options {
                        p.db.set_variant_options(*attr, list)?;
                    }
                    if let Some(show) = change {
                        p.db.set_reference_caption(*attr, show)?;
                    }
                    if rename {
                        p.db.rename_attribute(*attr, name)?;
                    }
                    if let Some(old) = previous.filter(|i| *i != next) {
                        order.remove(old);
                        order.insert(next, *attr);
                        p.db.set_column_order(*q, &order)?;
                    }
                    Ok(())
                });
            }
            Form::Column {
                q,
                name,
                kind,
                target,
                existing,
                caption,
                chart,
                variants,
                table,
                currency,
            } => {
                let new = self.edit("Добавление атрибута", |p| {
                    if *existing >= 0 {
                        p.db.attach_column(*q, *existing)?;
                        Ok(*existing)
                    } else if KINDS[*kind].0 == "Table"
                        && let Some(draft) = table
                        && !draft.use_default()
                    {
                        p.add_table(*q, name, &draft.selected)
                    } else {
                        let dest = if KINDS[*kind].0 == "TableChart" {
                            chart.context("Выберите график для поля")?
                        } else {
                            *target
                        };
                        let new = if *q < 0 {
                            p.add_attribute(name.trim(), KINDS[*kind].0, dest)?
                        } else {
                            p.add_column(*q, name, KINDS[*kind].0, dest)?
                        };
                        if KINDS[*kind].0 == "Currency"
                            && let Some(unit) =
                                currency.as_deref().and_then(currency::Draft::changed)
                        {
                            p.db.set_currency_code(new, unit)?;
                        }
                        if KINDS[*kind].0 == "Variant"
                            && let Some(draft) = variants
                        {
                            p.db.set_variant_options(new, draft.options())?;
                        }
                        if KINDS[*kind].0 == "OtherElement"
                            && let Some(show) = caption
                        {
                            p.db.set_reference_caption(new, *show)?;
                        }
                        Ok(new)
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
            Form::Cell { id, a, text } => {
                let db = &self.project().db;
                let date = db.kind(*a) == "Date";
                let value = if date { text.trim() } else { text.as_str() };
                let previous = db.cell(*id, *a);
                if previous == value || date && tamus::dates::display(&previous) == value {
                    return;
                }
                self.edit("Значение атрибута", |p| {
                    if date && let Some(d) = tamus::dates::day(value) {
                        p.db.set_calendar_day(*id, *a, d)?;
                        p.refresh_titles();
                        Ok(())
                    } else {
                        p.set_user_cell(*id, *a, value)
                    }
                });
            }
        }
        self.sync_catalog();
    }

    pub(super) fn catalogue(&mut self, ui: &mut Ui) {
        fn command(ui: &mut Ui, title: &str, icon: Glyph) -> egui::Response {
            let button = egui::Button::new((picker::mark(), title)).frame(false);
            let response = picker::icon_button(ui, button, icon, false);
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title));
            if response.clicked() {
                ui.close();
            }
            response
        }
        if self.show_record(ui) {
            return;
        }
        let groups = groups(self.project());
        let nested = self.catalog.nested;
        ui.horizontal_wrapped(|ui| {
            ui.heading("Классификаторы");
            ui.add_space(6.);
            if nested.is_none()
                && !groups.is_empty()
                && combo(ui, "catalog", &mut self.catalog.q, &groups, 225.)
            {
                self.catalog.item = -1;
                self.catalog.filter.clear();
                self.catalog.review = Default::default();
            }
            if primary(ui, "+  Классификатор").clicked() {
                self.new_catalog();
            }
            if nested.is_none() {
                self.group_menu(ui);
            }
            super::panels::submenu(ui, "Настройка", Glyph::Settings, |ui| {
                if nested.is_none() && !groups.is_empty() {
                    if let Some(root) = self
                        .project()
                        .models
                        .iter()
                        .find(|m| m.qualifier == self.catalog.q)
                        .map(|m| m.root)
                    {
                        if command(ui, "Открыть модель", Glyph::Tree).clicked() {
                            self.go(root, None);
                        }
                    } else if command(ui, "Переименовать…", Glyph::Note).clicked() {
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
                    if !self
                        .project()
                        .models
                        .iter()
                        .any(|m| m.qualifier == self.catalog.q)
                        && command(ui, "Свойства…", Glyph::Settings)
                            .on_hover_text(
                                "Поля, порядок, формулы, значки и история  ·  Ctrl+Shift+P",
                            )
                            .clicked()
                    {
                        self.open_catalog_options(false);
                    }
                    let entries = self.catalog_entries();
                    let group = entries
                        .iter()
                        .find(|e| e.qualifier == self.catalog.q && e.children > 0);
                    if group.is_none()
                        && !self
                            .project()
                            .models
                            .iter()
                            .any(|m| m.qualifier == self.catalog.q)
                        && command(ui, "Названия…", Glyph::Rows)
                            .on_hover_text("Поле подписи и связи со свойствами Ramus")
                            .clicked()
                    {
                        self.open_catalog_names(self.catalog.q);
                    }
                    ui.separator();
                }
                let title = if ui.max_rect().width() < 700. {
                    "Поля…"
                } else {
                    "Набор атрибутов…"
                };
                if command(ui, title, Glyph::Matrix)
                    .on_hover_text("Все поля проекта и их использование в таблицах")
                    .clicked()
                {
                    self.open_attribute_library();
                }
            });
            super::panels::submenu(ui, "Обмен", Glyph::Folder, |ui| {
                if command(ui, "Импорт…", Glyph::Down).clicked() {
                    self.open_workbook_import();
                }
                if nested.is_none() && !groups.is_empty() {
                    let entries = self.catalog_entries();
                    let group = entries
                        .iter()
                        .find(|e| e.qualifier == self.catalog.q && e.children > 0);
                    if let Some(group) = group
                        && ui
                            .button("Группа в Excel…")
                            .on_hover_text(
                                "Отдельный лист для каждого классификатора внутри группы",
                            )
                            .clicked()
                    {
                        self.export_workbook(ui, Some(group.qualifier), &group.name);
                    }
                    if (group.is_some()
                        || self
                            .project()
                            .db
                            .columns(self.catalog.q)
                            .iter()
                            .any(|c| self.project().db.kind(c.attr()) == "Price"))
                        && ui
                            .button("Цены…")
                            .on_hover_text("Выгрузить на дату или за все периоды")
                            .clicked()
                    {
                        self.open_price_list(self.catalog.q);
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
                                    if command(ui, &ext.to_uppercase(), Glyph::Save).clicked() {
                                        self.export_grid(ui, self.catalog.q, false, ext);
                                    }
                                }
                            },
                        );
                    }
                }
            });
        });
        if groups.is_empty() {
            ui.add_space(20.);
            ui.label("Создайте первый классификатор или импортируйте таблицу.");
            ui.label(subtle(
                "Элементы можно назначать ответственными за блоки и включать в состав потоков.",
            ));
            return;
        }
        if let Some((id, a)) = nested {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(if self.catalog.card.is_some() {
                        "←  К карточке"
                    } else {
                        "←  К классификатору"
                    })
                    .clicked()
                {
                    self.catalog.nested = None;
                    self.catalog.filter.clear();
                    self.catalog.review = Default::default();
                    self.catalog.restore_card_filter();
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
        }
        ui.separator();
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
        let mut pick_unlinked = false;
        ui.horizontal_wrapped(|ui| {
            if let Some((id, a)) = nested {
                if ui.button("+  Строка").clicked()
                    && let Some(new) = self.edit("Добавление строки", |p| {
                        p.add_table_row(id, a)
                    })
                {
                    self.catalog.item = new;
                    self.catalog.reveal_item = true;
                }
                if ui
                    .button("Копировать или перенести…")
                    .on_hover_text("Выбрать строки и другую запись того же классификатора")
                    .clicked()
                {
                    let focus = if self.catalog.filter.trim().is_empty() {
                        self.catalog.item
                    } else {
                        -1
                    };
                    self.open_table_transfer(id, a, focus);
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
                if primary(ui, "+  Элемент").clicked() {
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
            ui.separator();
            if nested.is_none() {
                super::panels::submenu(ui, "Запись", Glyph::Note, |ui| {
                    if command(ui, "Карточка", Glyph::Inspect)
                        .on_hover_text("Все атрибуты выбранной записи · F3")
                        .clicked()
                    {
                        let items = self.record_items();
                        if items.is_empty() {
                            self.notify("В таблице нет видимых записей");
                        } else {
                            self.card_key(Key::F3, &items);
                        }
                    }
                    if self.catalog.q >= 0
                        && !self
                            .project()
                            .models
                            .iter()
                            .any(|m| m.qualifier == self.catalog.q)
                        && command(ui, "История…", Glyph::Undo)
                            .on_hover_text("История записи. Alt + щелчок открывает историю ячейки.")
                            .clicked()
                    {
                        let rows = self.record_items();
                        let id = rows
                            .iter()
                            .find(|r| r.0 == self.catalog.item)
                            .or_else(|| rows.first())
                            .map_or(-1, |r| r.0);
                        self.catalog.item = id;
                        self.open_cell_history(self.catalog.q, id, None);
                    }
                    if !model {
                        if item >= 0 && command(ui, "Удалить элемент…", Glyph::Remove).clicked()
                        {
                            self.request_removal(item, None);
                        }
                        if item >= 0
                            && command(ui, "Объединить…", Glyph::Links)
                                .on_hover_text(
                                    "Присоединить другие записи к выбранной и перенести связи",
                                )
                                .clicked()
                        {
                            self.start_combine(item);
                        }
                        if item >= 0
                            && command(ui, "Перенести…", Glyph::Arrow)
                                .on_hover_text(
                                    "Перенести записи вместе с потомками в другой классификатор",
                                )
                                .clicked()
                        {
                            self.start_relocate(item);
                        }
                        if command(ui, "Значки…", Glyph::Grid)
                            .on_hover_text("Значки записей и папок классификатора")
                            .clicked()
                        {
                            self.start_icons(q, item);
                        }
                    }
                });
            }
            if nested.is_none() && !model {
                super::panels::submenu(ui, "Порядок", Glyph::Rows, |ui| {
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
                        let Some(pos) = children.iter().position(|v| *v == item) else {
                            return;
                        };
                        ui.separator();
                        for (label, place) in [
                            ("Вставить перед…", ItemPosition::Before(item)),
                            ("Вставить после…", ItemPosition::After(item)),
                        ] {
                            if ui
                                .button(label)
                                .on_hover_text(
                                    "Добавить элемент рядом с выбранным на том же уровне",
                                )
                                .clicked()
                            {
                                self.item_form(parent, Some(place));
                                ui.close();
                            }
                        }
                        ui.separator();
                        for (title, index, enabled) in [
                            ("Выше", pos.saturating_sub(1), pos > 0),
                            ("Ниже", pos + 1, pos + 1 < children.len()),
                        ] {
                            if ui.add_enabled(enabled, egui::Button::new(title)).clicked() {
                                if self
                                    .edit("Порядок", |p| p.db.move_item(item, parent, index))
                                    .is_some()
                                {
                                    self.catalog.reveal_item = true;
                                }
                                ui.close();
                            }
                        }
                        for (label, enabled, deeper) in [
                            ("На уровень выше", parent >= 0, false),
                            ("Вложить в предыдущий", pos > 0, true),
                        ] {
                            let mut response = ui.add_enabled(enabled, egui::Button::new(label));
                            if enabled {
                                let (text, id) = if deeper {
                                    ("Вложить в", children[pos - 1])
                                } else {
                                    ("Поднять на один уровень и поставить после", parent)
                                };
                                response = response.on_hover_text(format!(
                                    "{text} · #{id}  {}",
                                    self.project().db.label(id)
                                ));
                            }
                            if response.clicked() {
                                if self
                                    .edit("Изменить уровень", |p| {
                                        p.db.change_item_depth(item, deeper)
                                    })
                                    .is_some()
                                {
                                    self.catalog.reveal_item = true;
                                }
                                ui.close();
                            }
                        }
                        if ui.button("Другой родитель…").clicked() {
                            self.dialog = Some(Dialog::Data(Form::Parent { id: item, parent }));
                            ui.close();
                        }
                    }
                });
            }
            super::panels::submenu(ui, "Анализ", Glyph::Chart, |ui| {
                if command(ui, "График…", Glyph::Chart)
                    .on_hover_text("Построить график по этой таблице")
                    .clicked()
                {
                    self.new_chart(q, nested);
                }
                if !self.project().db.formula_targets().is_empty()
                    && command(ui, "Пересчитать", Glyph::Redo)
                        .on_hover_text("Обновить все формулы проекта")
                        .clicked()
                    && let Some(n) = self.edit("Пересчёт формул", Project::recalculate)
                {
                    self.notify(format!("Пересчитано ячеек · {n}"));
                }
            });
            let (group, sort) = self.catalog.view_menu(ui, &self.doc.project().db, q);
            if group {
                self.open_grouping(q);
            }
            if sort {
                self.sort_fields(q);
            }
            if nested.is_none() && !model {
                pick_unlinked = self.catalog.review_menu(ui);
            }
            let filtering = !self.catalog.filter.is_empty();
            if ui.available_width() < 160. {
                ui.end_row();
            }
            let filter_width = ui.available_width().clamp(150., 260.);
            if ui
                .add(
                    TextEdit::singleline(&mut self.catalog.filter)
                        .hint_text("Поиск по таблице")
                        .margin(egui::Margin::symmetric(8, 5))
                        .desired_width(filter_width - 16.),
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
        if pick_unlinked {
            self.dialog = Some(Dialog::Unlinked(Box::new(Unlinked::select_unlinked(
                &self.doc, q, &rows,
            ))));
        }
        let item = self.catalog.item;
        let grouped = self.catalog.grouping.display(q, &rows);
        let setup =
            nested.is_none() && self.catalog.grouping.summary(ui, db, q, grouped.as_deref());
        if grouped.is_none() {
            ui.label(subtle(format!(
                "Строк {}    ·    Ячейка — редактировать, заголовок — настроить столбец",
                rows.len()
            )));
        }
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
        let mut record = None;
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
            && let Some(n) = grouped.as_ref().map_or_else(
                || rows.iter().position(|(id, _)| *id == item),
                |d| d.position(item),
            )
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
        let total = grouped.as_ref().map_or(rows.len(), |d| d.len());
        let mut toggle = None;
        table::grid(ui, scroll, &widths, 2, total, |ui, n, col, w| {
            let item_row = if n == 0 {
                None
            } else if let Some(d) = &grouped {
                match d.slot(n - 1) {
                    slot @ grouping::Slot::Section { index, .. } => {
                        if d.heading(ui, db, slot, col, w) {
                            toggle = Some(index);
                        }
                        return;
                    }
                    grouping::Slot::Item {
                        element,
                        depth,
                        number,
                    } => Some((element, depth, number)),
                }
            } else {
                Some((rows[n - 1].0, rows[n - 1].1, n))
            };
            let shades = item_row.and_then(|(id, _, _)| {
                if id == self.catalog.item {
                    None
                } else {
                    self.prefs.options.rows().row(n)
                }
            });
            if col == 0 {
                if n == 0 {
                    cell(ui, "№", w, 0, false, true);
                } else {
                    let (id, _, ordinal) = item_row.unwrap();
                    let number = shaded_cell(
                        ui,
                        &ordinal.to_string(),
                        w,
                        0,
                        id == self.catalog.item,
                        false,
                        shades,
                    );
                    number.ctx.accesskit_node_builder(number.id, |node| {
                        node.set_label(format!("Строка {ordinal} · {}", spoken(db.label(id))));
                    });
                    if nested.is_none() {
                        if number.double_clicked() {
                            record = Some(id);
                        } else if number.clicked() {
                            self.catalog.item = id;
                        }
                        number.on_hover_text("Двойной щелчок открывает карточку записи");
                    } else {
                        if number.double_clicked() {
                            record = Some(id);
                        } else if number.clicked() {
                            self.catalog.item = id;
                        }
                        number
                            .on_hover_text("Двойной щелчок открывает копирование и перенос строк");
                    }
                }
                return;
            }
            let k = col - 1;
            let Some(a) = columns.get(k) else {
                if n > 0 && tool(ui, Glyph::Remove, "Удалить строку", false).clicked()
                {
                    delete = Some(item_row.unwrap().0);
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
                        caption: db.reference_setting(a.attr()).map(|r| r.1),
                        chart: db.table_chart_id(a.attr()),
                        variants: variants::Draft::read(db, a.attr()),
                        currency: currency::Draft::read(db, a.attr()),
                        rank: all_columns
                            .iter()
                            .position(|col| col.attr() == a.attr())
                            .unwrap_or(k)
                            + 1,
                    });
                }
            } else {
                let (id, depth, ordinal) = item_row.unwrap();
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
                    if grouped.is_some() {
                        self.catalog
                            .name_cell(ui, db, (&[(id, depth)], 0), visible, w, shades)
                    } else {
                        self.catalog
                            .name_cell(ui, db, (&rows, n - 1), visible, w, shades)
                    }
                } else {
                    let value =
                        shaded_cell(ui, visible, w, 0, id == self.catalog.item, false, shades);
                    value.ctx.accesskit_node_builder(value.id, |node| {
                        let column = spoken(a.get("ATTRIBUTE_NAME"));
                        let shown = if data.is_empty() {
                            "Пусто".into()
                        } else {
                            spoken(&data)
                        };
                        node.set_label(format!("{column} · строка {ordinal} · {shown}"));
                    });
                    value.clicked()
                };
                if clicked {
                    select = Some((id, a.attr()));
                }
            }
        });
        ui.spacing_mut().item_spacing = original_spacing;
        if let Some(index) = toggle {
            self.catalog.grouping.toggle(index);
        }
        if setup {
            self.open_grouping(q);
        }
        if let Some(id) = record {
            if let Some((owner, table)) = nested {
                self.open_table_transfer(owner, table, id);
            } else {
                self.open_card(id);
            }
        }
        if let Some((id, a)) = select {
            self.catalog.item = id;
            if ui.input(|i| i.modifiers.alt) && nested.is_none() {
                self.open_cell_history(q, id, Some(a));
            } else {
                self.edit_cell(id, a);
            }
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
            ui.heading(if compact {
                "Матрицы"
            } else {
                "Матричные проекции"
            });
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
            if !options.is_empty() {
                if ui.button("Управление…").clicked() {
                    self.open_matrices(self.catalog.projection, false);
                }
                if ui.button("Метки…").clicked() {
                    self.open_matrix_labels(self.catalog.projection);
                }
            }
            if !options.is_empty() && self.catalog.mode == ProjectionMode::Grid {
                self.exchange(ui);
            }
            if !options.is_empty() {
                self.raci_button(ui, self.catalog.projection, compact);
            }
            if compact && !options.is_empty() && ui.button("Excel…").clicked() {
                self.export_grid(ui, self.catalog.projection, true, "xlsx");
            }
        });
        if options.is_empty() {
            empty_workspace(
                ui,
                Glyph::Matrix,
                "Свяжите два классификатора",
                if groups.is_empty() {
                    "Сначала добавьте классификаторы для строк и столбцов."
                } else {
                    "Нажмите «+ Матрица», выберите строки и укажите классификатор столбцов."
                },
            );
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
            let a = self.catalog.projection;
            let swapped = self.catalog.axes(a) == MatrixAxes::Transposed;
            if ui.selectable_label(swapped, if compact {"Оси"} else {"Поменять оси"})
                .on_hover_text("Поменять местами строки и столбцы в этом окне. Порядок связей в проекте сохранится.")
                .clicked(){
                self.catalog.flip(a);
            }
            if !compact && ui.button("Excel…").clicked() {
                self.export_grid(ui, self.catalog.projection, true, "xlsx");
            }
        });
        let a = self.catalog.projection;
        let db = &self.doc.project().db;
        let Some(config) = db
            .rows("element_list_properties")
            .iter()
            .find(|r| r.live() && r.attr() == a)
        else {
            return;
        };
        let groups = (config.id("QUALIFIER1"), config.id("QUALIFIER2"));
        let axes = self.catalog.axes(a);
        let (left, right) = axes.orient(groups);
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
            matrix::picker(ui, db, a, &mut self.catalog.connection);
            if self.catalog.mode == ProjectionMode::Pair {
                ui.label(subtle("Выберите элемент и отметьте связи в другом списке"));
            } else if self.catalog.mode == ProjectionMode::Grid {
                ui.label(subtle(if compact{"Пробел · F2"}else{"Пробел — связь  ·  F2 — метка  ·  Shift + стрелки — диапазон"}))
                .on_hover_text("Пробел — поставить или снять связь. F2 — изменить метку. Shift со стрелками — выделить диапазон.");
            } else {
                ui.label(subtle("Щёлкните правой кнопкой, чтобы изменить метку"));
            }
        });
        ui.separator();
        let projection = table::Projection::get(
            &mut self.catalog.matrix,
            db,
            self.doc.revision(),
            a,
            groups,
            axes,
        );
        if self.catalog.mode != ProjectionMode::List {
            let view = pairing::View {
                db,
                projection,
                names: [group(left), group(right)],
                tag: &self.catalog.connection,
            };
            let edit = if self.catalog.mode == ProjectionMode::Pair {
                self.catalog.pair.show(ui, &view)
            } else {
                self.catalog.pair.cancel_removal();
                self.catalog.grid.show(ui, &view, self.prefs.options.rows())
            };
            if let Some(edit) = edit {
                self.commit_matrix(a, edit);
            }
            return;
        }
        self.catalog.pair.cancel_removal();
        let mut change = None;
        let spacing = ui.spacing().item_spacing;
        ui.spacing_mut().item_spacing = Vec2::ZERO;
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
                    let (pair, text) = &projection.links[row - 1];
                    if col == 3 {
                        if tool(ui, Glyph::Remove, "Удалить связь", false).clicked() {
                            change = Some(pairing::Edit::Apply(pairing::Change {
                                pairs: vec![*pair],
                                kind: None,
                            }));
                        }
                    } else {
                        let label = match col {
                            0 => db.label(pair.0),
                            1 => db.label(pair.1),
                            _ => text.as_str(),
                        };
                        let hit = cell(ui, label, w, 0, false, false);
                        if hit.secondary_clicked() || col == 2 && hit.clicked() {
                            change = Some(pairing::Edit::Rename(*pair, text.clone()));
                        }
                    }
                }
            },
        );
        ui.spacing_mut().item_spacing = spacing;
        if let Some(edit) = change {
            self.commit_matrix(a, edit);
        }
    }

    pub(super) fn report_overview(&mut self, ui: &mut Ui) {
        if ui.button("Классификаторы в Excel…").clicked() {
            self.export_workbook(ui, None, "Классификаторы");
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
    fn header_moves_shared_columns_in_both_directions_only_when_applied() {
        fn columns(p: &Project, q: Id) -> Vec<Id> {
            p.db.columns(q).iter().map(|r| r.attr()).collect()
        }

        let mut p = Project::empty();
        let q = p.add_catalog("Этапы").unwrap();
        let other = p.add_catalog("Архив").unwrap();
        let cost = p.add_column(q, "Смета", "Long", -1).unwrap();
        let days = p.add_column(q, "Срок", "Long", -1).unwrap();
        p.db.share_attributes(&[cost, days], &[other]).unwrap();
        let order = p.add_item(q, -1, "Отгрузка").unwrap();
        p.db.set_cell(order, days, "12").unwrap();
        let original = columns(&p, q);
        let shared = columns(&p, other);
        let mut swapped = original.clone();
        let i = original.iter().position(|a| *a == days).unwrap();
        swapped.swap(i, i - 1);
        let before = p.rsf().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().into()));
        app.doc = Session::new(p, true);
        app.switch(View::Catalog);
        app.select_data_source(q);
        let size = vec2(1320., 890.);
        let mut w = crate::desktop::test_window::Window::new(&mut app, size);

        w.click(&mut app, "Срок");
        assert!(w.shows("Параметры атрибута") && w.shows("Правее"));
        w.click(&mut app, "Левее");
        w.click(&mut app, "Отмена");
        assert_eq!(app.project().rsf().unwrap(), before);
        assert!(app.doc.can_undo().is_none());

        w.click(&mut app, "Срок");
        w.click(&mut app, "Левее");
        w.click(&mut app, "Применить");
        let bytes = app.project().rsf().unwrap();
        let reopened = Project::from_rsf(&bytes).unwrap();
        assert_eq!(columns(&reopened, q), swapped);
        assert_eq!(columns(&reopened, other), shared);
        assert_eq!(reopened.db.cell(order, days), "12");

        w.click(&mut app, "Срок");
        w.click(&mut app, "Правее");
        w.click(&mut app, "Применить");
        assert_eq!(columns(app.project(), q), original);
        assert_eq!(columns(app.project(), other), shared);
        app.history(false);
        assert_eq!(app.project().rsf().unwrap(), bytes);
        app.history(false);
        assert_eq!(app.project().rsf().unwrap(), before);
        assert!(!app.doc.dirty() && app.doc.can_undo().is_none());
        app.history(true);
        assert_eq!(app.project().rsf().unwrap(), bytes);
    }

    #[test]
    fn restoring_hidden_columns_keeps_the_selection_filter_and_saved_order() {
        let mut p = Project::empty();
        let q = p.add_catalog("Адреса").unwrap();
        let phone = p.add_column(q, "Телефон", "Text", -1).unwrap();
        let city = p.add_column(q, "Город", "Text", -1).unwrap();
        let item = p.add_item(q, -1, "Филиал").unwrap();
        p.db.set_cell(item, phone, "12345").unwrap();
        p.db.set_cell(item, city, "Томск").unwrap();
        let before = p.rsf().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().into()));
        app.doc = Session::new(p, true);
        app.switch(View::Catalog);
        app.select_data_source(q);
        app.catalog.item = item;
        app.catalog.filter = "Филиал".into();
        let size = vec2(1400., 930.);
        let mut w = crate::desktop::test_window::Window::new(&mut app, size);
        assert!(w.shows("Томск") && !w.shows("Вернуть столбцы"));
        w.menu(&mut app, "Вид таблицы", "Город");
        w.key(&mut app, Key::Escape, egui::Modifiers::NONE);
        assert!(!w.shows("Томск") && w.shows("12345"));
        assert_eq!(app.catalog.filter, "Филиал");
        w.click(&mut app, "Вернуть столбцы · 1");
        assert!(w.shows("Томск") && !w.shows("Вернуть столбцы"));
        assert_eq!(app.catalog.item, item);
        assert_eq!(app.catalog.filter, "Филиал");
        assert_eq!(app.project().rsf().unwrap(), before);
        assert!(app.doc.can_undo().is_none() && !app.doc.dirty());
    }

    #[test]
    fn catalog_recalculate_updates_manual_cells_and_can_be_undone_after_a_quantity_change() {
        let mut p = Project::empty();
        let q = p.add_catalog("Продажи").unwrap();
        let amount = p.add_column(q, "Количество", "Long", -1).unwrap();
        let total = p.add_column(q, "Сумма", "Double", -1).unwrap();
        let item = p.add_item(q, -1, "Чай").unwrap();
        p.db.set_cell(item, amount, "3").unwrap();
        let target = tamus::formula::Target::Cell {
            element: item,
            attribute: total,
        };
        p.set_formula(target, "[Количество]*1,25", false).unwrap();
        assert_eq!(p.db.cell(item, total), "3.75");
        p.set_user_cell(item, amount, "5").unwrap();
        assert_eq!(p.db.cell(item, total), "3.75");
        let before = p.rsf().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().into()));
        app.doc = Session::new(p, true);
        app.switch(View::Catalog);
        app.select_data_source(q);
        let size = vec2(1320., 890.);
        let mut w = crate::desktop::test_window::Window::new(&mut app, size);
        w.menu(&mut app, "Анализ", "Пересчитать");
        assert_eq!(app.project().db.cell(item, total), "6.25");
        assert_eq!(app.project().db.cell(item, amount), "5");
        assert!(app.doc.dirty() && app.dialog.is_none());
        let saved = app.project().rsf().unwrap();
        let reopened = Project::from_rsf(&saved).unwrap();
        assert_eq!(reopened.db.cell(item, total), "6.25");
        assert!(!reopened.db.formula(target).unwrap().automatic);
        app.history(false);
        assert_eq!(app.project().rsf().unwrap(), before);
        assert!(app.doc.can_undo().is_none() && !app.doc.dirty());
        app.history(true);
        assert_eq!(app.project().rsf().unwrap(), saved);
    }

    #[test]
    fn catalog_menu_reorders_and_nests_records_by_selection_then_restores_the_original() {
        let mut p = Project::empty();
        let q = p.add_catalog("Этапы").unwrap();
        let first = p.add_item(q, -1, "Получить").unwrap();
        let second = p.add_item(q, -1, "Выдать").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().to_owned()));
        app.doc = Session::new(p, true);
        app.switch(View::Catalog);
        app.select_data_source(q);
        app.catalog.item = second;
        let size = vec2(1290., 830.);
        let mut w = crate::desktop::test_window::Window::new(&mut app, size);
        let before = app.project().rsf().unwrap();
        w.click(&mut app, "+  Элемент");
        w.text(&mut app, "Архив");
        w.click(&mut app, "Применить");
        let archive = app.catalog.item;
        assert_eq!(app.project().db.children(q, -1), [first, second, archive]);
        assert_eq!(app.project().db.label(archive), "Архив");
        w.click(&mut app, "+  Дочерний");
        assert!(w.shows("Вложен в «Архив»"));
        w.text(&mut app, "Акт");
        w.click(&mut app, "Применить");
        let act = app.catalog.item;
        assert_eq!(app.project().db.children(q, archive), [act]);
        w.menu(&mut app, "Порядок", "На уровень выше");
        let roots = [first, second, archive, act];
        assert_eq!(app.project().db.children(q, -1), roots);
        w.menu(&mut app, "Порядок", "Выше");
        assert_eq!(
            app.project().db.children(q, -1),
            [first, second, act, archive]
        );
        w.menu(&mut app, "Порядок", "Ниже");
        assert_eq!(app.project().db.children(q, -1), roots);
        w.menu(&mut app, "Порядок", "Вложить в предыдущий");
        assert_eq!(app.catalog.item, act);
        let bytes = app.project().rsf().unwrap();
        let saved = Project::from_rsf(&bytes).unwrap();
        assert_eq!(saved.db.children(q, archive), [act]);
        assert_eq!(saved.db.label(act), "Акт");
        for _ in 0..6 {
            assert!(app.doc.undo());
        }
        assert!(!app.doc.dirty() && app.doc.can_undo().is_none());
        assert_eq!(app.project().rsf().unwrap(), before);
        for _ in 0..6 {
            assert!(app.doc.redo());
        }
        assert_eq!(app.project().rsf().unwrap(), bytes);
    }

    #[test]
    fn history_merge_and_relocation_can_be_dismissed_without_moving_the_selection() {
        let mut p = Project::empty();
        let q = p.add_catalog("Поставщики").unwrap();
        p.add_catalog("Покупатели").unwrap();
        let first = p.add_item(q, -1, "Север").unwrap();
        let second = p.add_item(q, -1, "Юг").unwrap();
        let column = p.add_column(q, "Адрес", "Text", -1).unwrap();
        p.set_user_cell(second, column, "Омск").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().to_owned()));
        app.doc = Session::new(p, true);
        app.switch(View::Catalog);
        app.select_data_source(q);
        app.catalog.item = second;
        let size = vec2(1280., 864.);
        let mut w = crate::desktop::test_window::Window::new(&mut app, size);
        let before = app.project().rsf().unwrap();
        for (command, title, back) in [
            ("История…", "История ячейки", "Закрыть"),
            ("Объединить…", "Объединение записей", "Отмена"),
            ("Перенести…", "Перенос записей", "Отмена"),
            ("+  Дочерний", "Вложен в «Юг»", "Отмена"),
        ] {
            if command == "+  Дочерний" {
                w.click(&mut app, command);
            } else {
                w.menu(&mut app, "Запись", command);
            }
            assert!(w.shows(title) && app.dialog.is_some(), "{command}");
            w.click(&mut app, back);
            assert!(app.dialog.is_none() && !app.doc.dirty(), "{command}");
            assert_eq!(app.catalog.item, second);
            assert_eq!(app.project().db.children(q, -1), [first, second]);
            assert_eq!(app.project().rsf().unwrap(), before);
        }
    }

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

#[cfg(test)]
mod position_tests {
    use super::*;
    #[test]
    fn insert_key_targets_the_selected_record_instead_of_the_filtered_index() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut p = Project::new("Заказы", Notation::Idef0);
        let q = p.add_catalog("Отделы").unwrap();
        let parent = p.add_item(q, -1, "Регионы").unwrap();
        let first = p.add_item(q, parent, "Север").unwrap();
        let second = p.add_item(q, parent, "Юг").unwrap();
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(p, true);
        app.view = View::Catalog;
        app.catalog.q = q;
        app.catalog.item = second;
        app.catalog.filter = "Юг".into();
        let event = egui::Event::Key {
            key: Key::Insert,
            physical_key: Some(Key::Insert),
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        let _ = ctx.run(
            egui::RawInput {
                events: vec![event],
                ..Default::default()
            },
            |ctx| app.catalog_keys(ctx),
        );
        let Some(Dialog::Data(mut draft)) = app.dialog.take() else {
            panic!("Нет окна добавления")
        };
        let Form::Item { name, position, .. } = &mut draft else {
            panic!("Ожидался выбор элемента")
        };
        assert_eq!(*position, Some(ItemPosition::Before(second)));
        *name = "Центр".into();
        assert!(!app.doc.dirty());
        app.apply_data(&draft);
        let id = app.catalog.item;
        assert!(app.catalog.filter.is_empty());
        assert_eq!(app.project().db.children(q, parent), [first, id, second]);
        assert!(app.doc.undo() && !app.doc.dirty());
        assert_eq!(app.project().db.children(q, parent), [first, second]);
    }
}
