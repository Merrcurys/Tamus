//! Charts are live views of project data. Keep the texture and the backing
//! table only for the selected chart and document revision.
use super::*;
use crate::desktop::picker::OptionsMenu as _;
use egui::{ComboBox, ScrollArea, TextEdit};
use std::collections::BTreeSet;
use tamus::{
    Database,
    chart::{self, Chart, Kind, Placement, Source},
    tabular::Grid,
};

#[derive(Default)]
pub(super) struct ChartUi {
    pub(super) id: Id,
    data: bool,
    zoom: f32,
    preview: Option<(u64, Result<egui::TextureHandle, String>)>,
    grid: Option<(u64, Result<Grid, String>)>,
}

impl ChartUi {
    pub(super) fn invalidate(&mut self) {
        self.preview = None;
        self.grid = None;
    }
    pub(super) fn select(&mut self, id: Id) {
        *self = Self {
            id,
            ..Default::default()
        };
    }
}

pub(super) enum ChartAction {
    Change {
        id: Id,
        name: String,
        chart: Chart,
        filter: String,
    },
    Arrange {
        id: Id,
        name: String,
        entries: Vec<Placement>,
    },
    Delete(Id),
}

fn attribute_name(db: &Database, a: Id) -> String {
    db.attribute(a)
        .map_or_else(|| format!("#{a}"), |r| r.get("ATTRIBUTE_NAME").to_string())
}

fn defaults(db: &Database, source: Source) -> Chart {
    let name = db
        .qualifier(source.qualifier)
        .map_or(-1, |r| r.id("ATTRIBUTE_FOR_NAME"));
    let key = if source.attributes.contains(&name) {
        name
    } else {
        source
            .attributes
            .iter()
            .find(|&&id| !chart::numeric(db.kind(id)))
            .copied()
            .unwrap_or(-1)
    };
    let values = source
        .attributes
        .iter()
        .copied()
        .filter(|&id| chart::numeric(db.kind(id)) && id != key)
        .take(1)
        .collect();
    Chart::new(Kind::Bar, source, key, values)
}

fn source_label(db: &Database, s: &Source) -> String {
    if let [(a, parent)] = s.filters.as_slice()
        && *a == db.attr("TableElementIdAttribute")
        && let Ok(id) = parent.parse::<Id>()
        && let Some(suffix) = db
            .qualifier(s.qualifier)
            .and_then(|q| q.get("QUALIFIER_NAME").strip_prefix("TableQualifier_"))
        && let Ok(table) = suffix.parse::<Id>()
    {
        return format!("{}  /  {}", db.label(id), attribute_name(db, table));
    }
    db.qualifier(s.qualifier).map_or_else(
        || format!("#{}", s.qualifier),
        |r| r.get("QUALIFIER_NAME").to_owned(),
    )
}

// The desktop Ramus chart format stores an ordered row selection. For a table
// belonging to one record it stores a dynamic parent filter instead.
fn choose_rows(ui: &mut Ui, db: &Database, src: &mut Source, key: Id, filter: &mut String) {
    if src.all {
        ui.label(subtle(
            "Строки по условию источника обновляются вместе с таблицей.",
        ));
        return;
    }
    let items = db.item_tree(src.qualifier);
    ui.horizontal_wrapped(|ui| {
        ui.label(format!(
            "Строки   {} из {}",
            src.elements.len(),
            items.len()
        ));
        if ui.small_button("Все").clicked() {
            src.elements = items.iter().map(|(id, _)| *id).collect();
        }
        if ui.small_button("Очистить").clicked() {
            src.elements.clear();
        }
        ui.add(
            TextEdit::singleline(filter)
                .desired_width(162.)
                .hint_text("Найти строку"),
        );
    });
    let text = filter.to_lowercase();
    let mut selected = src.elements.iter().copied().collect::<BTreeSet<_>>();
    let rows = items
        .into_iter()
        .filter_map(|(id, depth)| {
            let label = db.label(id);
            let s = if label.is_empty() {
                db.display_cell(id, key)
            } else {
                label.to_owned()
            };
            (text.is_empty() || s.to_lowercase().contains(&text)).then(|| {
                (
                    id,
                    format!("{}{}   ·   #{id}", "    ".repeat(depth.min(10)), s),
                )
            })
        })
        .collect::<Vec<_>>();
    ScrollArea::vertical()
        .id_salt("chart-items")
        .max_height(122.)
        .show_rows(ui, 23., rows.len(), |ui, range| {
            for (id, name) in &rows[range] {
                let mut active = selected.contains(id);
                if ui.checkbox(&mut active, name).changed() {
                    if active {
                        selected.insert(*id);
                        src.elements.push(*id);
                    } else {
                        selected.remove(id);
                        src.elements.retain(|v| v != id);
                    }
                }
            }
        });
}

fn source_fields(ui: &mut Ui, p: &Project, c: &mut Chart, filter: &mut String) {
    let db = &p.db;
    let mut used = c
        .sources
        .iter()
        .map(|s| s.qualifier)
        .collect::<BTreeSet<_>>();
    let groups = p
        .report_sources()
        .into_iter()
        .map(|q| (q.qualifier(), q.get("QUALIFIER_NAME").to_string()))
        .collect::<Vec<_>>();
    let mut remove = None;
    let single = c.sources.len() == 1;
    let mut reset = None;
    for (i, s) in c.sources.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Источник");
                if s.all {
                    ui.label(bold(source_label(db, s), 14.));
                } else {
                    let mut q = s.qualifier;
                    let choices = groups
                        .iter()
                        .filter(|(id, _)| *id == q || !used.contains(id))
                        .cloned()
                        .collect::<Vec<_>>();
                    if catalog::combo(ui, "chart-source", &mut q, &choices, 295.)
                        && let Ok(src) = Source::new(db, q)
                    {
                        used.remove(&s.qualifier);
                        used.insert(q);
                        if single {
                            reset = Some(defaults(db, src));
                        } else {
                            *s = src;
                        }
                        filter.clear();
                    }
                }
                if !single && ui.small_button("Убрать").clicked() {
                    remove = Some(i);
                }
            });
            ui.collapsing(
                if s.all {
                    "Связь с таблицей".to_string()
                } else {
                    format!("Выбор строк  ·  {}", s.elements.len())
                },
                |ui| {
                    choose_rows(ui, db, s, c.key, filter);
                },
            );
        });
    }
    if let Some(chart) = reset {
        let kind = c.kind;
        *c = chart;
        c.kind = kind;
    }
    if let Some(i) = remove {
        c.sources.remove(i);
    }
    if groups.iter().any(|(q, _)| !used.contains(q)) {
        ui.menu_button("+  Ещё один источник", |ui| {
            for (q, name) in &groups {
                if !used.contains(q)
                    && ui.button(name).clicked()
                    && let Ok(source) = Source::new(db, *q)
                {
                    c.sources.push(source);
                    ui.close();
                }
            }
        });
    }
    let mut all = BTreeSet::new();
    let mut fields = Vec::new();
    for s in &c.sources {
        for r in db.columns(s.qualifier) {
            if all.insert(r.attr()) {
                fields.push((r.attr(), r.get("ATTRIBUTE_NAME").to_string()));
            }
        }
    }
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.label("Категории");
        catalog::combo(ui, "chart-key", &mut c.key, &fields, 284.);
    });
    ui.label(if c.kind == Kind::Pie {
        "Показатель"
    } else {
        "Показатели"
    });
    let numeric = fields
        .iter()
        .filter(|(a, _)| chart::numeric(db.kind(*a)))
        .collect::<Vec<_>>();
    if numeric.is_empty() {
        ui.colored_label(
            palette().amber,
            "Добавьте в источник поле с числом или ценой.",
        );
    }
    ui.horizontal_wrapped(|ui| {
        for (a, name) in numeric {
            ui.push_id(a, |ui| {
                if c.kind == Kind::Pie {
                    if ui.radio(c.values.first() == Some(a), name).clicked() {
                        c.values = vec![*a];
                    }
                } else {
                    let mut active = c.values.contains(a);
                    if ui.checkbox(&mut active, name).changed() {
                        if active {
                            c.values.push(*a);
                        } else {
                            c.values.retain(|v| v != a);
                        }
                    }
                }
            });
        }
    });
    c.values.retain(|a| all.contains(a));
    if c.kind != Kind::Pie {
        ui.horizontal(|ui| {
            ui.label("Подписи осей");
            ui.add(
                TextEdit::singleline(&mut c.x_label)
                    .hint_text("Категории")
                    .desired_width(157.),
            );
            ui.add(
                TextEdit::singleline(&mut c.y_label)
                    .hint_text("Значения")
                    .desired_width(157.),
            );
        });
    }
    for source in &mut c.sources {
        let columns = db.columns(source.qualifier);
        for &a in std::iter::once(&c.key).chain(&c.values) {
            if columns.iter().any(|col| col.attr() == a) && !source.attributes.contains(&a) {
                source.attributes.push(a);
            }
        }
    }
}

fn arrange(ui: &mut Ui, db: &Database, entries: &mut Vec<Placement>) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Состав набора");
        if ui.button("Выровнять по сетке").clicked() {
            *entries = chart::layout(&entries.iter().map(|p| p.chart).collect::<Vec<_>>());
        }
    });
    for item in db.charts().into_iter().filter(|e| !e.set) {
        ui.push_id(item.id, |ui| {
            let mut active = entries.iter().any(|p| p.chart == item.id);
            if ui.checkbox(&mut active, item.name).changed() {
                if active {
                    let x = entries
                        .iter()
                        .map(|p| p.rect.max().x + 20.)
                        .fold(0., f64::max);
                    entries.push(Placement {
                        chart: item.id,
                        rect: Rect::new(x, 0., 800., 520.),
                    });
                } else {
                    entries.retain(|p| p.chart != item.id);
                }
            }
            if let Some(p) = entries.iter_mut().find(|p| p.chart == item.id) {
                let Rect { x, y, w, h } = &mut p.rect;
                ui.horizontal_wrapped(|ui| {
                    for (field, v, min) in [
                        ("X", x, -100000.),
                        ("Y", y, -100000.),
                        ("Ширина", w, 1.),
                        ("Высота", h, 1.),
                    ] {
                        ui.label(subtle(field));
                        ui.add(egui::DragValue::new(v).speed(1.).range(min..=100000.));
                    }
                });
            }
        });
    }
    ui.label(subtle(
        "Координаты отсчитываются от левого верхнего угла набора.",
    ));
}

impl Editor {
    #[cfg(feature = "screenshot")]
    pub(super) fn open_test_chart(&mut self, view: &str) {
        if let Some(item) = self
            .project()
            .db
            .charts()
            .into_iter()
            .find(|e| e.set == (view == "chart-set"))
        {
            self.charts.select(item.id);
            self.charts.data = view == "chart-data";
            if view == "chart-edit" {
                self.edit_chart(item.id, false);
            }
        }
    }
    pub(super) fn new_chart(&mut self, q: Id, nested: Option<(Id, Id)>) {
        let db = &self.project().db;
        let result = if let Some((id, a)) = nested {
            Source::table(db, id, a)
        } else {
            Source::new(db, q)
        };
        if let Some(src) = self.result(result) {
            let name = source_label(&self.project().db, &src);
            let chart = defaults(&self.project().db, src);
            self.dialog = Some(Dialog::Chart(Box::new(ChartAction::Change {
                id: -1,
                name,
                chart,
                filter: String::new(),
            })));
        }
    }
    fn edit_chart(&mut self, id: Id, duplicate: bool) {
        let db = &self.project().db;
        let name = if duplicate {
            format!("{} · копия", db.chart_name(id))
        } else {
            db.chart_name(id).to_string()
        };
        let target = if duplicate { -1 } else { id };
        let result = if db.is_chart_set(id) {
            db.placements(id).map(|entries| ChartAction::Arrange {
                id: target,
                name,
                entries,
            })
        } else {
            db.chart(id).map(|chart| ChartAction::Change {
                id: target,
                name,
                chart,
                filter: String::new(),
            })
        };
        if let Some(a) = self.result(result) {
            self.dialog = Some(Dialog::Chart(Box::new(a)));
        }
    }
    pub(super) fn chart_dialog(&mut self, ui: &mut Ui, a: &mut ChartAction) -> bool {
        ui.set_width(490.);
        let mut keep = true;
        if let ChartAction::Delete(id) = a {
            let id = *id;
            let db = &self.project().db;
            let group = db.is_chart_set(id);
            ui.heading(format!("Удалить «{}»?", db.chart_name(id)));
            ui.label(if group {
                "Отдельные графики сохранятся."
            } else {
                "График будет удалён из всех наборов. Данные в таблицах сохранятся."
            });
            ui.horizontal(|ui| {
                if ui
                    .button(RichText::new("Удалить").color(palette().danger))
                    .clicked()
                {
                    if self
                        .edit("Удаление графика", |p| p.delete_chart(id))
                        .is_some()
                    {
                        self.charts = Default::default();
                    }
                    keep = false;
                }
                if ui.button("Отмена").clicked() {
                    keep = false;
                }
            });
            return keep;
        }
        let group = matches!(a, ChartAction::Arrange { .. });
        let (id, name) = match a {
            ChartAction::Change { id, name, .. } | ChartAction::Arrange { id, name, .. } => {
                (*id, name)
            }
            _ => unreachable!(),
        };
        ui.heading(match (group, id < 0) {
            (true, true) => "Набор графиков",
            (true, false) => "Расположение графиков",
            (false, true) => "Новый график",
            (false, false) => "Параметры графика",
        });
        ui.add(
            TextEdit::singleline(name)
                .hint_text("Название")
                .desired_width(f32::INFINITY),
        );
        let named = !name.trim().is_empty();
        let height = (ui.ctx().screen_rect().height() - 216.).clamp(170., 550.);
        let ready = ScrollArea::vertical()
            .id_salt("chart-controls")
            .max_height(height)
            .show(ui, |ui| match a {
                ChartAction::Arrange { entries, .. } => {
                    arrange(ui, &self.project().db, entries);
                    !entries.is_empty()
                }
                ChartAction::Change { chart, filter, .. } => {
                    ui.horizontal_wrapped(|ui| {
                        for kind in Kind::ALL {
                            if ui
                                .selectable_value(&mut chart.kind, kind, kind.label())
                                .changed()
                                && kind == Kind::Pie
                            {
                                chart.values.truncate(1);
                            }
                        }
                    });
                    source_fields(ui, self.project(), chart, filter);
                    chart.key >= 0
                        && !chart.values.is_empty()
                        && chart
                            .sources
                            .iter()
                            .any(|s| s.all || !s.elements.is_empty())
                }
                _ => false,
            })
            .inner;
        ui.separator();
        ui.horizontal(|ui| {
            if ui
                .add_enabled_ui(ready && named, |ui| {
                    primary(
                        ui,
                        if id < 0 {
                            "Создать"
                        } else {
                            "Применить"
                        },
                    )
                })
                .inner
                .clicked()
            {
                let result = self.edit("Параметры графика", |p| {
                    match a {
                        ChartAction::Arrange { name, entries, .. } => {
                            if id < 0 {
                                return p.add_chart_set(name, entries);
                            }
                            p.update_chart_set(id, name, entries)?;
                        }
                        ChartAction::Change { name, chart, .. } => {
                            if id < 0 {
                                return p.add_chart(name, chart);
                            }
                            p.update_chart(id, name, chart)?;
                        }
                        _ => unreachable!(),
                    }
                    Ok(id)
                });
                if let Some(id) = result {
                    self.charts.select(id);
                    self.switch(View::Charts);
                }
                keep = false
            }
            if ui.button("Отмена").clicked() {
                keep = false
            }
        });
        keep
    }
    pub(super) fn export_chart(&mut self, ext: &str, manual: bool) {
        let id = self.charts.id;
        let db = &self.project().db;
        let name = db.chart_name(id).to_owned();
        let data = db.export_chart(id, ext);
        if let Some(data) = self.result(data) {
            self.export_bytes(&name, ext, data, manual);
        }
    }
    pub(super) fn chart_export_menu(&mut self, ui: &mut Ui) {
        let group = self.project().db.is_chart_set(self.charts.id);
        for (name, ext) in [
            ("Печать в PDF", "pdf"),
            ("Изображение PNG", "png"),
            ("Векторный SVG", "svg"),
            ("Изображение JPEG", "jpg"),
            ("Данные Excel", "xlsx"),
            ("Таблица CSV", "csv"),
            ("Таблица TSV", "tsv"),
            ("Настройки Ramus", "xml"),
        ] {
            if group && matches!(ext, "xml" | "csv" | "tsv") {
                continue;
            }
            if ui.button(name).clicked() {
                ui.close();
                self.export_chart(ext, ui.input(|i| i.modifiers.shift));
            }
        }
    }

    fn import_chart(&mut self, manual: bool) {
        if let Some(source) = files::Source::pick(files::SourceKind::Chart, manual) {
            self.dialog = Some(Dialog::ChartSource(source));
        }
    }

    pub(super) fn chart_source_dialog(&mut self, ui: &mut Ui, source: &mut files::Source) -> bool {
        match source.show(ui, |bytes| Chart::parse(&bytes)) {
            files::Opening::Pending => true,
            files::Opening::Cancelled => false,
            files::Opening::Ready(name, chart) => {
                self.dialog = Some(Dialog::Chart(Box::new(ChartAction::Change {
                    id: -1,
                    name,
                    chart,
                    filter: String::new(),
                })));
                false
            }
        }
    }
    pub(super) fn chart_view(&mut self, ui: &mut Ui) {
        let list = self.project().db.charts();
        let q = self
            .project()
            .report_sources()
            .into_iter()
            .min_by_key(|r| {
                (
                    !self
                        .project()
                        .db
                        .columns(r.qualifier())
                        .iter()
                        .any(|a| chart::numeric(self.project().db.kind(a.attr()))),
                    r.qualifier() != self.catalog.q,
                )
            })
            .map(|r| r.qualifier());
        let count = list.iter().filter(|e| !e.set).count();
        ui.horizontal_wrapped(|ui| {
            ui.heading("Графики");
            ui.add_space(6.);
            if ui
                .add_enabled_ui(q.is_some(), |ui| primary(ui, "+  График"))
                .inner
                .clicked()
                && let Some(q) = q
            {
                self.new_chart(q, None);
            }
            if count > 0
                && ui
                    .button("+  Набор")
                    .on_hover_text("Расположить несколько графиков на одном листе")
                    .clicked()
            {
                let entries = chart::layout(
                    &list
                        .iter()
                        .filter(|e| !e.set)
                        .map(|e| e.id)
                        .take(4)
                        .collect::<Vec<_>>(),
                );
                self.dialog = Some(Dialog::Chart(Box::new(ChartAction::Arrange {
                    id: -1,
                    name: "Набор графиков".into(),
                    entries,
                })));
            }
            if ui
                .button("Импорт XML…")
                .on_hover_text("Настройки графика. С Shift можно ввести путь вручную.")
                .clicked()
            {
                self.import_chart(ui.input(|i| i.modifiers.shift));
            }
        });
        if list.is_empty() {
            self.charts = Default::default();
            empty_workspace(
                ui,
                Glyph::Chart,
                "Постройте первый график",
                if q.is_some() {
                    "Нажмите «+ График» и выберите категории и числовые показатели."
                } else {
                    "Создайте классификатор или импортируйте таблицу Excel или CSV."
                },
            );
            ui.vertical_centered(|ui| {
                ui.add_space(8.);
                if ui.button("К классификаторам").clicked() {
                    self.switch(View::Catalog);
                }
            });
            return;
        }
        let current = list
            .iter()
            .find(|r| r.id == self.charts.id)
            .unwrap_or(&list[0]);
        if current.id != self.charts.id {
            self.charts.select(current.id);
        }
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_id_salt("chart-list")
                .width((ui.available_width() - 285.).clamp(155., 335.))
                .truncate()
                .selected_text(&current.name)
                .choices(ui, crate::desktop::theme::Glyph::Chart, |ui| {
                    for r in &list {
                        let tab = if r.set { "Набор  ·  " } else { "" };
                        if ui
                            .selectable_label(
                                r.id == current.id,
                                format!("{}{}{}", "  ".repeat(r.depth.min(12)), tab, r.name),
                            )
                            .clicked()
                        {
                            self.charts.select(r.id);
                        }
                    }
                });
            if ui.button("Параметры…").clicked() {
                self.edit_chart(current.id, false);
            }
            if tool(ui, Glyph::Copy, "Создать копию", false).clicked() {
                self.edit_chart(current.id, true);
            }
            if tool(ui, Glyph::Remove, "Удалить", false).clicked() {
                self.dialog = Some(Dialog::Chart(Box::new(ChartAction::Delete(current.id))));
            }
            ui.separator();
            ui.menu_button(
                RichText::new("Экспорт").color(palette().accent),
                |ui| self.chart_export_menu(ui),
            );
        });
        if self.charts.id != current.id {
            return;
        }
        ui.add_space(3.);
        ui.horizontal_wrapped(|ui| {
            if !current.set {
                ui.selectable_value(&mut self.charts.data, false, "График");
                ui.selectable_value(&mut self.charts.data, true, "Данные");
                ui.separator();
            }
            if self.charts.data {
                if let Ok(chart) = self.project().db.chart(current.id) {
                    for s in &chart.sources {
                        let name = source_label(&self.project().db, s);
                        if ui.button(format!("Источник  ·  {name}")).clicked() {
                            self.goto_source(s);
                        }
                    }
                }
            } else {
                ui.selectable_value(&mut self.charts.zoom, 0., "Целиком");
                for scale in [1., 1.5, 2.] {
                    ui.selectable_value(
                        &mut self.charts.zoom,
                        scale,
                        format!("{} %", (scale * 100.) as u32),
                    );
                }
            }
        });
        ui.add_space(8.);
        if self.charts.data {
            self.chart_grid(ui)
        } else {
            self.chart_image(ui)
        }
    }
    fn goto_source(&mut self, s: &Source) {
        let db = &self.project().db;
        let q = s.qualifier;
        if let Some(root) = self
            .project()
            .models
            .iter()
            .find(|m| m.qualifier == q)
            .map(|m| m.root)
        {
            self.go(root, None);
            return;
        }
        if let [(attr, parent)] = s.filters.as_slice()
            && *attr == db.attr("TableElementIdAttribute")
            && let Ok(parent) = parent.parse::<Id>()
            && let Some(entry) = db.element(parent)
            && let Some(a) = db
                .qualifier(q)
                .and_then(|q| q.get("QUALIFIER_NAME").strip_prefix("TableQualifier_"))
                .and_then(|a| a.parse::<Id>().ok())
        {
            let group = entry.qualifier();
            self.switch(View::Catalog);
            self.select_data_source(group);
            self.catalog.nested = Some((parent, a));
        } else {
            self.switch(View::Catalog);
            self.select_data_source(q);
        }
    }
    fn chart_grid(&mut self, ui: &mut Ui) {
        let id = self.charts.id;
        let revision = self.doc.revision();
        if self
            .charts
            .grid
            .as_ref()
            .is_none_or(|(v, _)| *v != revision)
        {
            let db = &self.project().db;
            let grid = db
                .chart(id)
                .and_then(|c| c.data(db))
                .map(|d| d.grid(db.chart_name(id)))
                .map_err(|e| format!("{e:#}"));
            self.charts.grid = Some((revision, grid));
        }
        let grid = match &self.charts.grid.as_ref().unwrap().1 {
            Ok(g) => g,
            Err(e) => {
                ui.colored_label(palette().amber, e);
                return;
            }
        };
        let row = |ui: &mut Ui, cells: &[String], header: bool| {
            ui.horizontal(|ui| {
                for (i, s) in cells.iter().enumerate() {
                    let text = if !header && i > 0 {
                        tamus::catalog::for_display("Double", s.clone()).replace('.', ",")
                    } else {
                        s.clone()
                    };
                    catalog::cell(
                        ui,
                        &text,
                        if i == 0 { 235. } else { 170. },
                        0,
                        false,
                        header,
                    );
                }
            });
        };
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ScrollArea::both()
            .id_salt(("chart-grid", id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                row(ui, &grid.headers, true);
                for cells in &grid.rows {
                    row(ui, cells, false);
                }
            });
    }
    fn chart_image(&mut self, ui: &mut Ui) {
        let id = self.charts.id;
        let revision = self.doc.revision();
        if self
            .charts
            .preview
            .as_ref()
            .is_none_or(|(v, _)| *v != revision)
        {
            let result = self
                .project()
                .db
                .chart_svg(id)
                .and_then(|svg| {
                    let limit = ui.input(|i| i.max_texture_side.min(4096) as u32);
                    let pix = render::pixmap_bounded(&svg, 2., limit)?;
                    let image = egui::ColorImage::from_rgba_premultiplied(
                        [pix.width() as usize, pix.height() as usize],
                        pix.data(),
                    );
                    Ok(ui
                        .ctx()
                        .load_texture("chart", image, egui::TextureOptions::LINEAR))
                })
                .map_err(|e| format!("{e:#}"));
            self.charts.preview = Some((revision, result));
        }
        let texture = match &self.charts.preview.as_ref().unwrap().1 {
            Ok(t) => t,
            Err(e) => {
                ui.colored_label(palette().amber, e);
                return;
            }
        };
        let available = ui.available_size().max(vec2(120., 72.));
        let base = texture.size_vec2() * 0.5;
        let zoom = self.charts.zoom;
        let size = if zoom > 0. {
            base * zoom
        } else {
            base * (available.x / base.x).min(available.y / base.y)
        };
        ScrollArea::both()
            .id_salt(("chart-image", id, zoom.to_bits()))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add(
                        egui::Image::new((texture.id(), size))
                            .fit_to_exact_size(size)
                            .corner_radius(6),
                    );
                });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chart_and_table_refresh_after_edits() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut p = Project::empty();
        let q = p.add_catalog("Источники").unwrap();
        let amount = p.add_column(q, "Итого", "Double", -1).unwrap();
        let row = p.add_item(q, -1, "Товар").unwrap();
        p.db.set_cell(row, amount, "5").unwrap();
        let chart = defaults(&p.db, Source::new(&p.db, q).unwrap());
        let id = p.add_chart("По товарам", &chart).unwrap();
        let set = p.add_chart_set("Отчёт", &chart::layout(&[id])).unwrap();
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(p, true);
        app.switch(View::Charts);
        let draw = |app: &mut Editor| {
            let res = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(820., 560.))),
                    focused: true,
                    ..Default::default()
                },
                |ctx| app.frame(ctx),
            );
            assert!(!res.shapes.is_empty());
            assert!(!matches!(app.dialog, Some(Dialog::Error(_))));
        };
        draw(&mut app);
        assert_eq!(app.charts.id, id);
        assert!(app.charts.preview.as_ref().unwrap().1.is_ok());
        app.charts.data = true;
        draw(&mut app);
        assert!(!app.doc.dirty());
        assert_eq!(
            app.charts.grid.as_ref().unwrap().1.as_ref().unwrap().rows[0][1],
            "5"
        );
        app.doc
            .edit("Изменить сумму", |p| {
                p.db.set_cell(row, amount, "7")
            })
            .unwrap();
        draw(&mut app);
        assert_eq!(
            app.charts.grid.as_ref().unwrap().1.as_ref().unwrap().rows[0][1],
            "7"
        );
        app.charts.data = false;
        draw(&mut app);
        assert_eq!(app.charts.preview.as_ref().unwrap().0, app.doc.revision());
        app.edit_chart(id, false);
        draw(&mut app);
        app.dialog = None;
        app.charts.select(set);
        draw(&mut app);
        assert!(app.charts.preview.as_ref().unwrap().1.is_ok());
        app.edit_chart(set, true);
        draw(&mut app);
    }
}
