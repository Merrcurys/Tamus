use super::*;
use egui::{Align, Button, Frame, Layout, Margin, MenuBar, ScrollArea, SidePanel, TopBottomPanel};

fn menu(ui: &mut Ui, name: &str, key: &str, enabled: bool) -> bool {
    let response = ui.add_enabled(enabled, Button::new(name).shortcut_text(key).frame(false));
    if response.clicked() {
        ui.close();
        true
    } else {
        false
    }
}
fn panel(color: Color, x: i8, y: i8) -> Frame {
    Frame::NONE
        .fill(color)
        .inner_margin(Margin::symmetric(x, y))
        .stroke(Stroke::new(1_f32, LINE))
}
fn shortcut(ui: &mut Ui, g: Glyph, name: &str, hint: &str) -> bool {
    let (r, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 68.), egui::Sense::click());
    let p = ui.painter();
    p.rect(
        r,
        9.,
        if response.hovered() { SELECT } else { PAPER },
        Stroke::new(1_f32, if response.hovered() { ACCENT } else { LINE }),
        StrokeKind::Inside,
    );
    p.rect_filled(
        egui::Rect::from_center_size(r.left_center() + vec2(34., 0.), Vec2::splat(38.)),
        8.,
        BASE,
    );
    glyph(
        p,
        egui::Rect::from_center_size(r.left_center() + vec2(34., 0.), Vec2::splat(23.)),
        ACCENT,
        g,
    );
    label_at(
        ui,
        r.left_center() + vec2(67., -10.),
        r.right() - 30.,
        name,
        15.5,
        true,
        INK,
    );
    label_at(
        ui,
        r.left_center() + vec2(67., 12.),
        r.right() - 15.,
        hint,
        13.,
        false,
        MUTED,
    );
    glyph(
        p,
        egui::Rect::from_center_size(r.right_center() - vec2(18., 0.), Vec2::splat(15.)),
        MUTED,
        Glyph::Expand,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

impl Editor {
    pub(super) fn home(&mut self, ctx: &Context) {
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(BASE).inner_margin(24))
            .show(ctx, |ui| {
                let width = ui.available_width().min(936.);
                let offset = (ui.available_width() - width) / 2.;
                let h = ((ui.available_height() - 486.) / 2.).max(0.);
                ui.add_space(h);
                ui.horizontal_top(|ui| {
                    ui.add_space(offset);
                    ui.vertical(|ui| {
                        ui.set_width(width - 10.);
                        ui.horizontal(|ui| {
                            let (r, _) =
                                ui.allocate_exact_size(Vec2::splat(49.), egui::Sense::hover());
                            glyph(ui.painter(), r, PAPER, Glyph::Logo);
                            ui.add_space(5.);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.;
                                ui.label(bold("Tamus", 29.));
                                ui.label(
                                    RichText::new("Моделирование процессов   /   IDEF0 и DFD")
                                        .color(MUTED),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Справка").clicked() {
                                    self.dialog = Some(Dialog::Help);
                                }
                            });
                        });
                        ui.add_space(23.);
                        ui.columns(2, |cols| {
                            let left = &mut cols[0];
                            left.spacing_mut().item_spacing.y = 10.;
                            left.heading("Начало работы");
                            if shortcut(
                                left,
                                Glyph::Plus,
                                "Создать проект",
                                "Новая модель IDEF0, DFD или DFDS",
                            ) {
                                self.dialog = Some(Dialog::model(true));
                            }
                            if shortcut(
                                left,
                                Glyph::Folder,
                                "Открыть файл",
                                "Проект Ramus, Tamus или диаграммы IDL",
                            ) {
                                self.file_task(FileTask::Open);
                            }
                            if shortcut(
                                left,
                                Glyph::Tree,
                                "Открыть пример",
                                "Обработка заказа с декомпозицией",
                            ) {
                                self.request(Request::Demo);
                            }
                            if left.link("Указать путь к файлу…").clicked() {
                                self.path_dialog(FileTask::Open);
                            }
                            left.add_space(3.);
                            left.label(subtle("Можно перетащить файл в это окно."));
                            let right = &mut cols[1];
                            right.horizontal_top(|ui| {
                                ui.add_space(19.);
                                ui.vertical(|ui| {
                                    ui.set_width(ui.available_width());
                                    let recover = !self.prefs.recovery.is_empty();
                                    ui.heading(if recover {
                                        "Восстановление и недавние"
                                    } else {
                                        "Недавние проекты"
                                    });
                                    ui.add_space(5.);
                                    if self.prefs.recent.is_empty() && !recover {
                                        let (r, _) = ui.allocate_exact_size(
                                            vec2(ui.available_width(), 214.),
                                            egui::Sense::hover(),
                                        );
                                        let p = ui.painter();
                                        p.rect_filled(r, 10., Color::from_rgb(233, 240, 251));
                                        let c = r.center() - vec2(0., 13.);
                                        let shape = |at: Pos2, w, fill| {
                                            p.rect(
                                                egui::Rect::from_center_size(at, vec2(w, 36.)),
                                                6.,
                                                fill,
                                                Stroke::new(1.7_f32, ACCENT),
                                                StrokeKind::Inside,
                                            );
                                        };
                                        for (a, b) in [(-88., 0.), (0., 88.)] {
                                            let (start, end) = (
                                                c + vec2(a + 33., a * 0.56),
                                                c + vec2(b - 34., b * 0.56),
                                            );
                                            let pen = Stroke::new(2_f32, ACCENT);
                                            p.line(
                                                vec![
                                                    start,
                                                    start + vec2(10., 0.),
                                                    end - vec2(11., 0.),
                                                ],
                                                pen,
                                            );
                                            p.arrow(end - vec2(12., 0.), vec2(12., 0.), pen);
                                        }
                                        for x in [-88., 0., 88.] {
                                            let at = c + vec2(x, x * 0.56);
                                            shape(at, 67., if x == 0. { ACCENT } else { PAPER });
                                            for (y, l) in [(-4., 18.), (4., 12.)] {
                                                p.line_segment(
                                                    [at + vec2(-18., y), at + vec2(l, y)],
                                                    Stroke::new(
                                                        2_f32,
                                                        if x == 0. { PAPER } else { ACCENT },
                                                    ),
                                                );
                                            }
                                        }
                                        ui.add_space(4.);
                                        ui.label(subtle(
                                            "Здесь появятся последние открытые проекты.",
                                        ));
                                    } else {
                                        ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                                            for path in self.prefs.recovery.clone() {
                                                let hint = std::fs::metadata(&path)
                                                    .ok()
                                                    .and_then(|m| m.modified().ok())
                                                    .map(|t| {
                                                        chrono::DateTime::<chrono::Local>::from(t)
                                                            .format("%d.%m.%Y %H:%M")
                                                            .to_string()
                                                    })
                                                    .unwrap_or_default();
                                                if shortcut(
                                                    ui,
                                                    Glyph::Undo,
                                                    "Восстановить копию",
                                                    &hint,
                                                ) {
                                                    self.request(Request::Recover(path));
                                                }
                                            }
                                            for path in self.prefs.recent.clone() {
                                                let name = path
                                                    .file_name()
                                                    .unwrap_or_default()
                                                    .to_string_lossy();
                                                let hint = path
                                                    .parent()
                                                    .unwrap_or(Path::new(""))
                                                    .display()
                                                    .to_string();
                                                if shortcut(ui, Glyph::Folder, &name, &hint) {
                                                    self.request(Request::Open(path));
                                                }
                                            }
                                        });
                                    }
                                });
                            });
                        });
                        ui.add_space(16.);
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label(subtle(concat!(
                                "Tamus  ",
                                env!("CARGO_PKG_VERSION"),
                                "   ·   Rust"
                            )));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.link("О программе").clicked() {
                                    self.dialog = Some(Dialog::About);
                                }
                            });
                        });
                    });
                });
            });
    }

    fn file_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(235.);
        if menu(ui, "Новый проект…", "Ctrl+N", true) {
            self.dialog = Some(Dialog::model(true));
        }
        if menu(ui, "Открыть…", "Ctrl+O", true) {
            self.file_task(FileTask::Open);
        }
        if menu(ui, "Открыть по пути…", "Ctrl+L", true) {
            self.path_dialog(FileTask::Open);
        }
        if !self.prefs.recent.is_empty() {
            ui.menu_button("Недавние", |ui| {
                for p in self.prefs.recent.clone() {
                    if menu(
                        ui,
                        &p.file_name().unwrap_or_default().to_string_lossy(),
                        "",
                        true,
                    ) {
                        self.request(Request::Open(p));
                    }
                }
            });
        }
        ui.separator();
        if menu(ui, "Сохранить", "Ctrl+S", true) {
            self.save(false);
        }
        if menu(ui, "Сохранить как…", "Ctrl+Shift+S", true) {
            self.save(true);
        }
        ui.menu_button("Экспорт", |ui| self.export_menu(ui));
        if self.view == View::Charts {
            if menu(ui, "Печать графика в PDF…", "Ctrl+P", self.charts.id > 0) {
                self.export_chart("pdf");
            }
        } else if self.view == View::Reports && self.report.id > 0 {
            if menu(ui, "Печать отчёта в PDF…", "Ctrl+P", true) {
                self.export_report("pdf");
            }
        } else if menu(ui, "Печать в PDF…", "Ctrl+P", self.doc.page().is_some()) {
            self.file_task(FileTask::Export("pdf", true));
        }
        ui.separator();
        if menu(ui, "Закрыть проект", "", true) {
            self.request(Request::Home);
        }
        if menu(ui, "Выход", "", true) {
            self.request(Request::Quit);
        }
    }
    fn export_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(238.);
        if menu(ui, "Проект для браузера · HTML…", "", true) {
            self.dialog = Some(Dialog::Web(false));
        }
        ui.separator();
        if self.view == View::Charts && self.charts.id > 0 {
            self.chart_export_menu(ui);
            ui.separator();
        }
        let idef = self
            .doc
            .model()
            .is_some_and(|m| m.pages.values().all(|d| d.notation == Notation::Idef0));
        if menu(ui, "Диаграммы IDEF0 · IDL…", "", idef) {
            self.dialog = Some(Dialog::Idl(tamus::idl::Encoding::Windows1251));
        }
        for (name, ext, all) in [
            ("Модель целиком · PDF", "pdf", true),
            ("Текущий лист · PDF", "pdf", false),
            ("Векторная графика · SVG", "svg", false),
            ("Изображение · PNG", "png", false),
            ("Изображение · JPEG", "jpg", false),
            ("Диаграммы IDEF0 · Tamus", "tamus", false),
            ("Каталог проекта · Ramus", "ramus", false),
        ] {
            if menu(ui, name, "", ext == "ramus" || self.doc.page().is_some()) {
                self.file_task(FileTask::Export(ext, all));
            }
        }
    }
    fn edit_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(225.);
        let has = self.view == View::Diagram && !self.doc.selection().is_empty();
        for (redo, name, key, label) in [
            (false, "Отменить", "Ctrl+Z", self.doc.can_undo()),
            (true, "Повторить", "Ctrl+Shift+Z", self.doc.can_redo()),
        ] {
            let text = label.map_or_else(|| name.to_string(), |l| format!("{name} · {l}"));
            if menu(ui, &text, key, label.is_some()) {
                self.history(redo);
            }
        }
        ui.separator();
        if menu(ui, "Копировать", "Ctrl+C", has) {
            self.copy();
        }
        if menu(
            ui,
            "Вставить",
            "Ctrl+V",
            self.clip.is_some() && self.view == View::Diagram,
        ) {
            self.paste();
        }
        if menu(ui, "Дублировать", "Ctrl+D", has) {
            self.copy();
            self.paste();
        }
        if menu(ui, "Удалить", "Del", has) {
            self.delete();
        }
        if menu(ui, "Выделить всё", "Ctrl+A", self.view == View::Diagram)
            && let Some(d) = self.doc.page()
        {
            self.doc.select_many(Selection::all(d));
        }
        ui.separator();
        if menu(ui, "Найти в проекте…", "Ctrl+F", true) {
            self.switch(View::Search);
            self.focus_name = true;
        }
    }
    fn top(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let (r, s) = ui.allocate_exact_size(Vec2::splat(28.), egui::Sense::click());
            glyph(ui.painter(), r, PAPER, Glyph::Logo);
            if s.on_hover_text("Начальный экран").clicked() {
                self.request(Request::Home);
            }
            ui.label(bold("Tamus", 18.));
            ui.add_space(7.);
            MenuBar::new().ui(ui, |ui| {
                ui.menu_button("Файл", |ui| self.file_menu(ui));
                ui.menu_button("Правка", |ui| self.edit_menu(ui));
                ui.menu_button("Вид", |ui| {
                    let (mut tree, mut inspector) = self.visible_sides();
                    if ui.checkbox(&mut tree, "Дерево проекта").changed() {
                        self.set_side(false, tree)
                    }
                    if self.view == View::Diagram
                        && ui.checkbox(&mut inspector, "Свойства").changed()
                    {
                        self.set_side(true, inspector)
                    }
                    ui.checkbox(&mut self.prefs.grid, "Показать сетку");
                    ui.checkbox(&mut self.prefs.snap, "Привязка к сетке");
                    if menu(ui, "Весь лист", "Ctrl+0", true) {
                        self.canvas.fit();
                    }
                });
                ui.menu_button("Модель", |ui| {
                    if menu(ui, "Добавить модель…", "", true) {
                        self.dialog = Some(Dialog::model(false));
                    }
                    if menu(ui, "Новая папка…", "", true) {
                        self.dialog = Some(Dialog::Organize(organize::Form::Folder {
                            parent: -1,
                            name: String::new(),
                        }));
                    }
                    if menu(ui, "Вставить модель из файла…", "", true) {
                        self.file_task(FileTask::Import(None));
                    }
                    if let Some(root) = self.doc.model().map(|m| m.root) {
                        if menu(ui, "Копировать модель в файл…", "", true) {
                            self.copy_dialog(root);
                        }
                        let tree = self.project().model_tree();
                        let mut command = None;
                        if let Some(e) = tree.iter().find(|e| e.key == root) {
                            ui.menu_button("Текущая модель", |ui| {
                                organize::item_menu(ui, self.project(), e, &tree, &mut command)
                            });
                        }
                        if let Some(c) = command {
                            self.tree_command(c);
                        }
                    }
                    ui.separator();
                    if menu(
                        ui,
                        "Открыть декомпозицию",
                        "Enter",
                        matches!(self.doc.selected(), Some(Selection::Block(_))),
                    ) {
                        self.activate();
                    }
                    if menu(
                        ui,
                        "Открыть в новой вкладке",
                        "Ctrl+Enter",
                        matches!(self.doc.selected(), Some(Selection::Block(_))),
                    ) {
                        self.open_child_tab();
                    }
                    if menu(ui, "Закрыть вкладку", "Ctrl+W", self.tabs.pages.len() > 1)
                    {
                        self.close_tab(self.doc.page_id());
                    }
                    if menu(
                        ui,
                        "На уровень выше",
                        "PgUp",
                        self.doc
                            .model()
                            .is_some_and(|m| m.root != self.doc.page_id()),
                    ) {
                        self.up();
                    }
                    if menu(ui, "Проверить проект", "", true) {
                        self.switch(View::Issues);
                    }
                    if menu(ui, "Классификаторы", "", true) {
                        self.switch(View::Catalog);
                    }
                    if menu(ui, "Матрицы", "", true) {
                        self.switch(View::Matrix);
                    }
                    if menu(ui, "Отчёты", "", true) {
                        self.switch(View::Reports);
                    }
                    if menu(ui, "Графики", "", true) {
                        self.switch(View::Charts);
                    }
                });
                ui.menu_button("Справка", |ui| {
                    if menu(ui, "Управление", "", true) {
                        self.dialog = Some(Dialog::Help);
                    }
                    if menu(ui, "О программе", "", true) {
                        self.dialog = Some(Dialog::About);
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if tool(ui, Glyph::Save, "Сохранить  ·  Ctrl+S", false).clicked() {
                        self.save(false);
                    }
                    if tool(ui, Glyph::Folder, "Открыть  ·  Ctrl+O", false).clicked() {
                        self.file_task(FileTask::Open);
                    }
                    let label = format!(
                        "{}{}",
                        if self.doc.dirty() { "•  " } else { "" },
                        self.display_name()
                    );
                    ui.add(
                        egui::Label::new(RichText::new(&label).color(if self.doc.dirty() {
                            ACCENT
                        } else {
                            MUTED
                        }))
                        .truncate(),
                    )
                    .on_hover_text(label);
                });
            });
        });
    }
    fn toolbar(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.x = 3.;
        ui.horizontal_centered(|ui| {
            let (tree, inspector) = self.visible_sides();
            if tool(ui, Glyph::Tree, "Дерево проекта", tree).clicked() {
                self.set_side(false, !tree);
            }
            ui.separator();
            for (g, redo, can) in [
                (Glyph::Undo, false, self.doc.can_undo()),
                (Glyph::Redo, true, self.doc.can_redo()),
            ] {
                ui.add_enabled_ui(can.is_some(), |ui| {
                    let hint = format!(
                        "{} · {}",
                        if redo {
                            "Повторить"
                        } else {
                            "Отменить"
                        },
                        can.unwrap_or("нет действий")
                    );
                    if tool(ui, g, &hint, false).clicked() {
                        self.history(redo);
                    }
                });
            }
            ui.separator();
            if self.view == View::Diagram {
                for (g, t, name) in [
                    (Glyph::Select, Tool::Select, "Выбор и перемещение  ·  V"),
                    (Glyph::Block, Tool::Block(3), "Блок  ·  B"),
                    (Glyph::Arrow, Tool::Arrow, "Стрелка  ·  A"),
                    (Glyph::Note, Tool::Note, "Надпись  ·  T"),
                    (Glyph::Hand, Tool::Pan, "Панорамирование  ·  H"),
                ] {
                    if tool(ui, g, name, self.canvas.tool == t).clicked() {
                        self.canvas.select_tool(t);
                    }
                }
                if self
                    .doc
                    .page()
                    .is_some_and(|p| p.notation != Notation::Idef0)
                {
                    ui.menu_button("DFD", |ui| {
                        for &(kind, title) in &model::TYPES[5..] {
                            if menu(ui, title, "", true) {
                                self.canvas.select_tool(Tool::Block(kind));
                            }
                        }
                    });
                }
                ui.separator();
                if tool(ui, Glyph::Grid, "Точки сетки  ·  G", self.prefs.grid).clicked()
                {
                    self.prefs.grid = !self.prefs.grid;
                }
                if tool(ui, Glyph::Fit, "Весь лист  ·  Ctrl+0", false).clicked() {
                    self.canvas.fit();
                }
                if tool(ui, Glyph::Up, "К родителю  ·  Page Up", false).clicked() {
                    self.up();
                }
            } else if self.doc.page().is_some() && ui.button("К диаграмме").clicked() {
                self.switch(View::Diagram);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.view == View::Diagram
                    && tool(ui, Glyph::Inspect, "Свойства", inspector).clicked()
                {
                    self.set_side(true, !inspector);
                }
                if tool(
                    ui,
                    Glyph::Search,
                    "Поиск  ·  Ctrl+F",
                    self.view == View::Search,
                )
                .clicked()
                {
                    self.switch(View::Search);
                    self.focus_name = true;
                }
                if tool(
                    ui,
                    Glyph::Check,
                    "Проверка модели",
                    self.view == View::Issues,
                )
                .clicked()
                {
                    self.switch(View::Issues);
                }
                if self.view == View::Diagram && self.doc.page().is_some() {
                    ui.menu_button(RichText::new("Экспорт").color(ACCENT), |ui| {
                        self.export_menu(ui)
                    });
                }
            });
        });
    }

    // Keep the side list in the same context as the active workspace.
    fn data_tree(&mut self, ui: &mut Ui, filter: &str) {
        let (selected, rows): (Id, Vec<(Id, String, usize)>) = match self.view {
            View::Catalog => (
                self.catalog.q,
                catalog::groups(self.project())
                    .into_iter()
                    .map(|(q, name)| (q, name, 0))
                    .collect(),
            ),
            View::Matrix => (
                self.catalog.projection,
                self.projections()
                    .into_iter()
                    .map(|(id, name)| (id, name, 0))
                    .collect(),
            ),
            View::Charts => (
                self.charts.id,
                self.project()
                    .db
                    .charts()
                    .into_iter()
                    .map(|r| {
                        (
                            r.id,
                            if r.set {
                                format!("Набор · {}", r.name)
                            } else {
                                r.name
                            },
                            r.depth,
                        )
                    })
                    .collect(),
            ),
            View::Reports => (
                self.report.id,
                self.project()
                    .db
                    .reports()
                    .into_iter()
                    .map(|r| (r.id, r.name, r.depth))
                    .collect(),
            ),
            _ => return,
        };
        let mut count = 0;
        for (id, name, depth) in rows {
            if !filter.is_empty() && !name.to_lowercase().contains(filter) {
                continue;
            }
            count += 1;
            let (r, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 29.), egui::Sense::click());
            let active = id == selected;
            if active || response.hovered() {
                ui.painter()
                    .rect_filled(r, 5., if active { SELECT } else { BASE });
            }
            let x = r.left() + 10. + 12. * (depth.min(8) as f32);
            let col = if active { ACCENT } else { INK };
            ui.painter().circle_filled(
                pos2(x, r.center().y),
                2.5,
                if active { ACCENT } else { MUTED },
            );
            label_at(
                ui,
                pos2(x + 10., r.center().y),
                r.right() - 6.,
                &name,
                13.5,
                active,
                col,
            );
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(&name)
                .clicked()
            {
                if self.view == View::Reports {
                    self.report.preview(id);
                } else if self.view == View::Charts {
                    self.charts.select(id);
                } else {
                    self.select_data_source(id);
                }
            }
        }
        if count == 0 {
            ui.label(subtle(if filter.is_empty() {
                "Список пока пуст"
            } else {
                "Ничего не найдено"
            }));
        }
    }

    fn tree(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 3.;
        ui.horizontal(|ui| {
            ui.label(bold("Проект", 16.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if tool(ui, Glyph::Plus, "Добавить модель", false).clicked() {
                    self.dialog = Some(Dialog::model(false));
                }
            });
        });
        for (view, g, name) in [
            (View::Diagram, Glyph::Tree, "Диаграммы"),
            (View::Catalog, Glyph::Rows, "Классификаторы"),
            (View::Matrix, Glyph::Matrix, "Матрицы"),
            (View::Reports, Glyph::Report, "Отчёты"),
            (View::Charts, Glyph::Chart, "Графики"),
        ] {
            if nav_item(ui, g, name, self.view == view).clicked() {
                if view == View::Diagram
                    && self.doc.page().is_none()
                    && self.project().model_tree().is_empty()
                {
                    self.dialog = Some(Dialog::model(false));
                } else {
                    self.switch(view);
                }
            }
        }
        ui.add_space(8.);
        ui.separator();
        ui.add_space(4.);
        ui.add(
            egui::TextEdit::singleline(&mut self.tree_filter)
                .hint_text("Фильтр по дереву")
                .desired_width(f32::INFINITY),
        );
        let query = self.tree_filter.to_lowercase();
        ui.add_space(4.);
        ScrollArea::vertical()
            .id_salt(("tree", self.view as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if matches!(
                    self.view,
                    View::Catalog | View::Reports | View::Matrix | View::Charts
                ) {
                    self.data_tree(ui, &query);
                    return;
                }
                let mut action = None;
                let mut open_tab = None;
                let mut tree_command = None;
                let tree = self.doc.project().model_tree();
                let mut folded = usize::MAX;
                for entry in &tree {
                    if entry.depth > folded {
                        continue;
                    }
                    folded = usize::MAX;
                    if entry.qualifier.is_none() {
                        let open = !self.folded.contains(&entry.key);
                        if !open && query.is_empty() {
                            folded = entry.depth;
                        }
                        if !query.is_empty() && !entry.name.to_lowercase().contains(&query) {
                            continue;
                        }
                        let (r, s) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 29.),
                            egui::Sense::click(),
                        );
                        let x = r.left() + 4. + (entry.depth.min(6) as f32) * 12.;
                        if s.hovered() {
                            ui.painter().rect_filled(r, 5., BASE);
                        }
                        let icon = |off| {
                            egui::Rect::from_center_size(
                                pos2(x + off, r.center().y),
                                Vec2::splat(15.),
                            )
                        };
                        glyph(
                            ui.painter(),
                            icon(7.),
                            MUTED,
                            if open { Glyph::Collapse } else { Glyph::Expand },
                        );
                        glyph(ui.painter(), icon(25.), ACCENT, Glyph::Folder);
                        label_at(
                            ui,
                            pos2(x + 38., r.center().y),
                            r.right() - 3.,
                            &entry.name,
                            13.5,
                            true,
                            INK,
                        );
                        let s = s
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(&entry.name);
                        if s.clicked() {
                            if open {
                                self.folded.insert(entry.key);
                            } else {
                                self.folded.remove(&entry.key);
                            }
                        }
                        s.context_menu(|ui| {
                            organize::item_menu(
                                ui,
                                self.doc.project(),
                                entry,
                                &tree,
                                &mut tree_command,
                            )
                        });
                        continue;
                    }
                    let Some(m) = self.doc.project().model(entry.key) else {
                        continue;
                    };
                    let nodes = m.tree();
                    let mut skip = usize::MAX;
                    for n in nodes {
                        if n.depth > skip {
                            continue;
                        }
                        skip = usize::MAX;
                        let branch = m
                            .pages
                            .get(&n.id)
                            .is_some_and(|d| d.blocks.iter().any(|b| b.process()));
                        let open = !self.folded.contains(&n.id);
                        if !open && query.is_empty() {
                            skip = n.depth;
                        }
                        let selected = self.view == View::Diagram
                            && (n.id == self.doc.page_id()
                                || n.parent == self.doc.page_id()
                                    && self.doc.selected() == Some(Selection::Block(n.id)));
                        if !query.is_empty()
                            && !format!("{} {}", n.code, n.name)
                                .to_lowercase()
                                .contains(&query)
                        {
                            continue;
                        }
                        let (r, s) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 28.),
                            egui::Sense::click(),
                        );
                        if selected || s.hovered() {
                            ui.painter()
                                .rect_filled(r, 5., if selected { SELECT } else { BASE });
                        }
                        let x = r.left() + 4. + ((entry.depth + n.depth).min(6) as f32) * 12.;
                        let icon = egui::Rect::from_center_size(
                            pos2(x + 7., r.center().y),
                            Vec2::splat(14.),
                        );
                        if branch {
                            glyph(
                                ui.painter(),
                                icon,
                                MUTED,
                                if open { Glyph::Collapse } else { Glyph::Expand },
                            );
                        } else {
                            ui.painter().circle_filled(icon.center(), 2., MUTED);
                        }
                        let off = 21. + n.code.chars().count() as f32 * 7.7;
                        label_at(
                            ui,
                            pos2(x + 17., r.center().y),
                            x + off,
                            &n.code,
                            12.5,
                            true,
                            if selected { ACCENT } else { MUTED },
                        );
                        label_at(
                            ui,
                            pos2(x + off + 2., r.center().y),
                            r.right() - 4.,
                            &n.name,
                            13.5,
                            n.depth == 0,
                            if selected { ACCENT } else { INK },
                        );
                        let s = s
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(format!("{} · {}", n.code, n.name));
                        let sheet =
                            n.id == m.root || m.pages.get(&n.id).is_some_and(Page::has_content);
                        if sheet {
                            s.context_menu(|ui| {
                                if ui.button("Открыть в новой вкладке").clicked()
                                {
                                    open_tab = Some(n.id);
                                    ui.close();
                                }
                                if n.id == m.root {
                                    organize::item_menu(
                                        ui,
                                        self.doc.project(),
                                        entry,
                                        &tree,
                                        &mut tree_command,
                                    );
                                }
                            });
                        }
                        if sheet
                            && (s.middle_clicked()
                                || s.clicked() && ui.input(|i| i.modifiers.command))
                        {
                            open_tab = Some(n.id);
                        } else if s.clicked() {
                            if branch && s.interact_pointer_pos().is_some_and(|p| p.x < x + 16.) {
                                if open {
                                    self.folded.insert(n.id);
                                } else {
                                    self.folded.remove(&n.id);
                                }
                            } else if n.id == m.root
                                || m.pages.get(&n.id).is_some_and(Page::has_content)
                            {
                                action = Some((n.id, None, false));
                            } else {
                                action = Some((
                                    n.parent,
                                    Some(Selection::Block(n.id)),
                                    s.double_clicked(),
                                ));
                            }
                        }
                    }
                }
                if let Some(c) = tree_command {
                    self.tree_command(c);
                }
                if let Some(sheet) = open_tab {
                    self.show_sheet(sheet, true);
                }
                if let Some((id, s, open)) = action {
                    self.go(id, s);
                    if open {
                        self.activate();
                    }
                }
            });
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            if let Some((text, when)) = &self.status
                && when.elapsed() < Duration::from_secs(5)
            {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs(5).saturating_sub(when.elapsed()));
                ui.add(egui::Label::new(RichText::new(text).color(OCEAN)).truncate());
                return;
            }
            if self.view == View::Diagram {
                if let Some(page) = self.doc.page() {
                    let node = self
                        .doc
                        .model()
                        .and_then(|m| m.tree().into_iter().find(|n| n.id == page.id))
                        .map_or_else(String::new, |n| n.code);
                    ui.label(
                        bold(format!("{}  ·  {}", page.notation.title(), node), 13.).color(ACCENT),
                    );
                    ui.separator();
                    ui.label(subtle(format!(
                        "Блоков {}   Стрелок {}",
                        page.blocks.len(),
                        page.arrows.len()
                    )));
                }
                if ui.available_width() > 780. {
                    ui.separator();
                    ui.label(subtle(self.canvas.hint()));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("+").clicked() {
                        self.canvas.zoom(1.2);
                    }
                    if ui
                        .add(Button::new(format!("{:.0} %", self.canvas.scale * 100.)).frame(false))
                        .on_hover_text("Весь лист")
                        .clicked()
                    {
                        self.canvas.fit();
                    }
                    if ui.small_button("−").clicked() {
                        self.canvas.zoom(1. / 1.2);
                    }
                    if let Some(p) = self.canvas.cursor {
                        ui.label(subtle(format!("X {:.0}   Y {:.0}", p.x, p.y)));
                    }
                });
            } else {
                ui.label(subtle(format!(
                    "Моделей {}    Классификаторов {}",
                    self.project().models.len(),
                    self.project().catalogs().len()
                )));
            }
        });
    }

    fn list(&mut self, ui: &mut Ui) {
        let search = self.view == View::Search;
        ui.heading(if search {
            "Поиск в проекте"
        } else {
            "Проверка моделей"
        });
        if search {
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Фраза, код или название")
                    .desired_width(450.),
            );
            if self.focus_name {
                field.request_focus();
                self.focus_name = false;
            }
            if self.search.trim().is_empty() {
                return;
            }
        }
        let query = self.search.trim().to_lowercase();
        let mut rows = vec![];
        let mut items = vec![];
        for m in &self.project().models {
            let nodes = m.tree();
            if search {
                for n in nodes {
                    let Some(page) = m.pages.get(&n.id) else {
                        continue;
                    };
                    let mut add = |s: Option<Selection>, name: &str| {
                        let label = format!("{} · {}   {}", m.name, n.code, name);
                        if label.to_lowercase().contains(&query) {
                            rows.push((label, n.id, s));
                        }
                    };
                    if n.id == m.root {
                        add(None, &m.description);
                    }
                    for b in &page.blocks {
                        add(Some(Selection::Block(b.id)), &b.name);
                    }
                    for a in &page.arrows {
                        add(Some(Selection::Arrow(a.id)), &a.name);
                    }
                    for (i, note) in page.notes.iter().enumerate() {
                        add(Some(Selection::Note(i)), &note.text);
                    }
                }
            } else {
                for issue in m.issues() {
                    let code = nodes
                        .iter()
                        .find(|n| n.id == issue.page)
                        .map_or("", |n| &n.code);
                    let sel = issue.object.map(|id| {
                        if m.pages[&issue.page].block(id).is_some() {
                            Selection::Block(id)
                        } else {
                            Selection::Arrow(id)
                        }
                    });
                    rows.push((
                        format!("{} · {code}   {}", m.name, issue.message),
                        issue.page,
                        sel,
                    ));
                }
            }
        }
        if search {
            for q in self.project().catalogs() {
                for row in self.project().db.items(q.qualifier()) {
                    let label = format!(
                        "{}   ·   {}",
                        q.get("QUALIFIER_NAME"),
                        row.get("ELEMENT_NAME")
                    );
                    if label.to_lowercase().contains(&query) {
                        items.push((label, q.qualifier(), row.element()));
                    }
                }
            }
        }
        if !search && rows.is_empty() {
            ui.label(bold("Замечаний нет", 16.).color(OCEAN));
        } else {
            ui.label(subtle(format!("Найдено {}", rows.len() + items.len())));
        }
        ui.separator();
        ScrollArea::vertical().id_salt("results").show(ui, |ui| {
            for (name, page, s) in rows {
                if ui.selectable_label(false, name).clicked() {
                    self.go(page, s);
                }
            }
            for (name, q, id) in items {
                if ui.selectable_label(false, name).clicked() {
                    self.catalog.q = q;
                    self.catalog.item = id;
                    self.switch(View::Catalog);
                }
            }
        });
    }

    pub(super) fn workspace(&mut self, ctx: &Context) {
        TopBottomPanel::top("menu")
            .frame(panel(PAPER, 13, 6))
            .show(ctx, |ui| self.top(ui));
        TopBottomPanel::top("tools")
            .exact_height(43.)
            .frame(panel(BASE, 10, 5))
            .show(ctx, |ui| self.toolbar(ui));
        TopBottomPanel::bottom("status")
            .exact_height(34.)
            .frame(panel(PAPER, 12, 3))
            .show(ctx, |ui| self.status_bar(ui));
        let (tree, inspector) = self.visible_sides();
        if tree {
            SidePanel::left(if self.compact {
                "small navigator"
            } else {
                "navigator"
            })
            .resizable(true)
            .default_width(if self.compact { 198. } else { 238. })
            .width_range(162. ..=if self.compact { 270. } else { 360. })
            .frame(panel(PAPER, 10, 10))
            .show(ctx, |ui| self.tree(ui));
        }
        if inspector {
            SidePanel::right(if self.compact {
                "small properties"
            } else {
                "properties"
            })
            .resizable(true)
            .default_width(if self.compact { 238. } else { 265. })
            .width_range(214. ..=if self.compact { 300. } else { 400. })
            .frame(panel(PAPER, 13, 11))
            .show(ctx, |ui| {
                ScrollArea::vertical()
                    .id_salt("properties")
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.properties(ui));
            });
        }
        let margin = if self.view == View::Diagram { 0 } else { 18 };
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(BASE).inner_margin(margin))
            .show(ctx, |ui| match self.view {
                View::Diagram => {
                    self.sheet_tabs(ui);
                    self.diagram(ui);
                }
                View::Search | View::Issues => self.list(ui),
                View::Catalog => self.catalogue(ui),
                View::Matrix => self.matrix(ui),
                View::Reports => self.reports(ui),
                View::Charts => self.chart_view(ui),
                View::Home => {}
            });
    }
}
