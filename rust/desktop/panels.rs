use super::*;
mod docking;
pub(super) use docking::LayoutState;
use egui::{Align, Button, Frame, Layout, Margin, ScrollArea, SidePanel, TopBottomPanel};

fn menu_list(ui: &mut Ui, id: &str, body: impl FnOnce(&mut Ui)) {
    ui.spacing_mut().interact_size.y = 23.;
    ui.spacing_mut().button_padding.y = 2.;
    ui.spacing_mut().item_spacing.y = 1.;
    ui.set_min_width(355.);
    let height = ui.ctx().screen_rect().height();
    if height < if id == "model-menu" { 820. } else { 595. } {
        ScrollArea::vertical()
            .id_salt(id)
            .min_scrolled_height(height - 26.)
            .max_height(height - 26.)
            .show(ui, body);
    } else {
        body(ui)
    }
}
fn menu(ui: &mut Ui, name: &str, key: &str, enabled: bool) -> bool {
    let response = ui.add_enabled(
        enabled,
        Button::new(name)
            .shortcut_text(guide::shortcut(key))
            .frame(false),
    );
    if response.clicked() {
        ui.close();
        true
    } else {
        false
    }
}
pub(super) fn tree_row(
    ui: &mut Ui,
    depth: usize,
    name: &str,
    g: Glyph,
    color: Color,
    open: Option<bool>,
    selected: bool,
) -> egui::Response {
    let (r, hit) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), egui::Sense::click());
    selectable_name(&hit, name, selected);
    if selected || hit.hovered() || hit.has_focus() {
        ui.painter().rect_filled(
            r,
            4.,
            if selected {
                palette().select
            } else {
                palette().board
            },
        );
    }
    let origin = r.left_center() + vec2(10. + depth as f32 * 16., 0.);
    if let Some(open) = open {
        glyph(
            ui.painter(),
            egui::Rect::from_center_size(origin, Vec2::splat(14.)),
            palette().ink,
            if open { Glyph::Collapse } else { Glyph::Expand },
        );
    }
    glyph(
        ui.painter(),
        egui::Rect::from_center_size(origin + vec2(22., 0.), Vec2::splat(17.)),
        color,
        g,
    );
    let short = label_at(
        ui,
        origin + vec2(38., 0.),
        r.right() - 3.,
        name,
        14.,
        depth == 0 || selected,
        palette().ink,
    );
    let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
    if short { hit.on_hover_text(name) } else { hit }
}
pub(super) fn panel(color: Color, x: i8, y: i8) -> Frame {
    Frame::NONE
        .fill(color)
        .inner_margin(Margin::symmetric(x, y))
        .stroke(Stroke::new(1_f32, palette().line))
}
impl Editor {
    pub(super) fn set_ramus_keys(&mut self, ramus: bool) {
        self.prefs.ramus_keys = ramus;
        self.prefs.persist();
        self.notify(if ramus {
            "Классические клавиши    Z · X · C · V · B · N"
        } else {
            "Клавиши Tamus    V · B · A · L · T · G"
        });
    }
    fn file_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(235.);
        if menu(ui, "Новый проект…", "Ctrl+N", true) {
            self.dialog = Some(Dialog::model(true));
        }
        ui.menu_button("Открыть пример", |ui| {
            for example in tamus::templates::Example::ALL {
                if menu(ui, example.title(), "", true) {
                    self.request(Request::Example(example));
                }
            }
            ui.separator();
            if menu(ui, "Минимальный IDEF0", "", true) {
                self.request(Request::Demo);
            }
        });
        if menu(ui, "Открыть…", "Ctrl+O", true) {
            self.pick_task(ui, FileTask::Open);
        }
        if self.view != View::Home && menu(ui, "Данные в новом окне", "Ctrl+Shift+N", true)
        {
            self.open_table_window();
        }
        if menu(ui, "Открыть по пути…", "Ctrl+L", true) {
            self.path_dialog(FileTask::Open);
        }
        if menu(ui, "Совместная работа…", "Ctrl+Shift+J", true) {
            self.open_team();
        }
        if menu(ui, "Участники и группы…", "", !self.team.writing()) {
            self.open_admin();
        }
        if !self.prefs.recent.is_empty() {
            ui.menu_button("Недавние", |ui| {
                for p in self.prefs.home_files() {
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
        if menu(ui, "Пробное сохранение…", "", true) {
            self.trial_dialog(ui.ctx());
        }
        if menu(ui, "История версий…", "Ctrl+Shift+H", true) {
            self.open_versions();
        }
        if menu(ui, "Сравнить с файлом…", "", true) {
            self.pick_task(ui, FileTask::Compare);
        }
        if menu(ui, "Просмотр страниц…", "", true) {
            self.open_browser();
        }
        let view = if self.preview.is_some() {
            "Локальный сервер · работает…"
        } else {
            "Локальный просмотр в браузере…"
        };
        if menu(ui, view, "", true) {
            self.open_preview();
        }
        if menu(ui, "Импорт классификаторов…", "", true) {
            self.pick_task(ui, FileTask::ImportCatalogs);
        }
        if menu(ui, "Перенести проект из H2…", "", true) {
            self.open_h2();
        }
        ui.menu_button("Экспорт", |ui| self.export_menu(ui));
        if self.view == View::Charts {
            if menu(ui, "Печать графика в PDF…", "Ctrl+P", self.charts.id > 0) {
                self.export_chart("pdf", ui.input(|i| i.modifiers.shift));
            }
        } else if self.view == View::Reports && self.report.id > 0 {
            if menu(ui, "Печать отчёта в PDF…", "Ctrl+P", true) {
                self.export_report("pdf", ui.input(|i| i.modifiers.shift));
            }
        } else if menu(
            ui,
            "Предпросмотр и печать…",
            "Ctrl+P",
            self.doc.page().is_some(),
        ) {
            self.open_print();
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
        ui.set_min_width(248.);
        let sheet = self.doc.page().is_some();
        ui.label(subtle("Копия всего проекта"));
        if menu(ui, "Проект Tamus · .tamus…", "", true) {
            self.pick_task(ui, FileTask::Export("tamus", false));
        }
        if menu(ui, "Проект Ramus · .rsf…", "", true) {
            self.open_ramus_copy();
        }
        ui.separator();
        ui.label(subtle("Текущий лист"));
        for (name, ext) in [
            ("Фото · JPEG…", "jpg"),
            ("Векторная графика · SVG…", "svg"),
            ("Изображение · PNG…", "png"),
            ("Документ · PDF…", "pdf"),
        ] {
            if menu(ui, name, "", sheet) {
                self.pick_task(ui, FileTask::Export(ext, false));
            }
        }
        ui.separator();
        ui.label(subtle("Несколько листов"));
        if menu(ui, "Листы в изображения…", "", self.doc.model().is_some()) {
            self.open_images();
        }
        if menu(ui, "Модель целиком · PDF…", "", sheet) {
            self.pick_task(ui, FileTask::Export("pdf", true));
        }
        ui.separator();
        ui.label(subtle("Обмен данными"));
        if menu(ui, "Проект для браузера · HTML…", "", true) {
            self.dialog = Some(Dialog::Web(false));
        }
        let idef = self
            .doc
            .model()
            .is_some_and(|m| m.pages.values().all(|d| d.notation == Notation::Idef0));
        if menu(ui, "Диаграммы IDEF0 · IDL…", "", idef) {
            self.dialog = Some(Dialog::Idl(tamus::idl::Encoding::Windows1251));
        }
        if menu(
            ui,
            "Классификаторы · RSF…",
            "",
            !self.project().catalogs().is_empty(),
        ) {
            self.begin_exchange(None);
        }
        if menu(ui, "Каталог проекта · Ramus…", "", true) {
            self.pick_task(ui, FileTask::Export("ramus", false));
        }
        if self.view == View::Charts && self.charts.id > 0 {
            ui.separator();
            self.chart_export_menu(ui);
        }
    }

    fn save_button(&mut self, ui: &mut Ui, labels: bool) {
        if self.doc.dirty()
            || self
                .saved_at
                .as_ref()
                .is_some_and(|(t, _)| t.elapsed() >= Duration::from_secs(3))
        {
            self.saved_at = None;
        }
        let icon = if self.saved_at.is_some() {
            Glyph::Check
        } else {
            Glyph::Save
        };
        let response = command(
            ui,
            icon,
            if labels { "Сохранить" } else { "" },
            "Сохранить  ·  Ctrl+S",
            if self.saved_at.is_some() {
                palette().success
            } else {
                palette().ink
            },
            false,
        );
        if response.clicked() {
            self.save(false);
        }
        if let Some((then, time)) = &self.saved_at {
            ui.ctx()
                .request_repaint_after(Duration::from_secs(3).saturating_sub(then.elapsed()));
            let palette = palette();
            egui::Area::new("save-finished".into())
                .order(egui::Order::Foreground)
                .interactable(false)
                .pivot(egui::Align2::RIGHT_TOP)
                .fixed_pos(response.rect.right_bottom() + vec2(0., 6.))
                .show(ui.ctx(), |ui| {
                    Frame::NONE
                        .fill(palette.mint)
                        .corner_radius(8.)
                        .stroke(Stroke::new(1_f32, palette.ocean.gamma_multiply(0.5)))
                        .inner_margin(Margin::symmetric(12, 7))
                        .show(ui, |ui| {
                            ui.label(bold(format!("Сохранено в {time}"), 14.).color(palette.ocean));
                        });
                });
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
        if self.matrix_grid_mode() {
            let enabled = self.matrix_ready();
            if menu(ui, "Копировать", "Ctrl+C", enabled) {
                self.copy_matrix(ui.ctx(), false);
            }
            if menu(ui, "Вставить диапазон…", "Ctrl+V", enabled) {
                self.request_matrix_paste(ui.ctx());
            }
            if menu(ui, "Снять связи…", "Del", enabled) {
                self.remove_matrix_range();
            }
            if menu(ui, "Выделить всё", "Ctrl+A", enabled) {
                self.select_matrix();
            }
        } else {
            self.diagram_edit_actions(ui, has);
        }
        ui.separator();
        if menu(ui, "Быстрый переход…", "Ctrl+K", true) {
            self.quick_open("");
        }
        if menu(ui, "Найти в проекте…", "Ctrl+F", true) {
            self.open_search();
        }
    }
    fn diagram_edit_actions(&mut self, ui: &mut Ui, has: bool) {
        if menu(ui, "Перенести на другой лист", "Ctrl+X", has) {
            self.cut(ui.ctx());
        }
        if menu(ui, "Копировать", "Ctrl+C", has) {
            self.copy(ui.ctx());
        }
        if menu(
            ui,
            "Вставить",
            "Ctrl+V",
            (self.pending_move.is_some() || self.clip.is_some()) && self.view == View::Diagram,
        ) {
            self.paste();
        }
        if menu(
            ui,
            "Процессы из списка…",
            "",
            self.view == View::Diagram && self.doc.page().is_some(),
        ) {
            self.open_processes(String::new());
        }
        if menu(ui, "Объединить стрелки…", "", self.can_join()) {
            self.open_join();
        }
        if menu(ui, "Дублировать", "Ctrl+D", has) {
            self.duplicate();
        }
        if menu(ui, "Удалить", "Del", has) {
            self.delete();
        }
        if menu(ui, "Выделить всё", "Ctrl+A", self.view == View::Diagram)
            && let Some(d) = self.doc.page()
        {
            self.doc.select_many(Selection::all(d));
        }
    }
    pub(super) fn top(&mut self, ui: &mut Ui) {
        let c = palette();
        let width = ui.available_width();
        let labels = width >= 790.;
        let label = |s| if labels { s } else { "" };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = if width > 1100. { 9. } else { 3. };
            let (r, hit) = ui.allocate_exact_size(Vec2::splat(25.), egui::Sense::click());
            hit.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    hit.enabled(),
                    "Начальный экран",
                )
            });
            glyph(ui.painter(), r, c.accent, Glyph::Logo);
            if hit.on_hover_text("Начальный экран").clicked() {
                self.request(Request::Home);
            }
            ui.label(bold("Tamus", 18.));
            ui.add_space(5.);
            ui.separator();
            if command(
                ui,
                Glyph::Folder,
                label("Открыть"),
                "Открыть  ·  Ctrl+O",
                c.ink,
                false,
            )
            .clicked()
            {
                self.pick_task(ui, FileTask::Open);
            }
            let draft = self.in_draft();
            ui.add_enabled_ui(!draft, |ui| self.save_button(ui, labels))
                .response
                .on_disabled_hover_text("Сохранение доступно на вкладке проекта");
            if command(
                ui,
                Glyph::Check,
                label("Проверить"),
                "Проверка модели",
                c.ink,
                self.view == View::Issues,
            )
            .clicked()
            {
                if draft {
                    self.chat.check_draft();
                } else {
                    self.switch(View::Issues);
                }
            }
            let export = ui
                .add_enabled_ui(!draft, |ui| {
                    command(ui, Glyph::Export, label("Экспорт"), "Экспорт", c.ink, false)
                })
                .inner
                .on_disabled_hover_text("Экспорт доступен на вкладке проекта");
            egui::Popup::menu(&export).show(|ui| self.export_menu(ui));
            let more = command(ui, Glyph::More, "Ещё", "Ещё", c.ink, false);
            egui::Popup::menu(&more).show(|ui| {
                ui.set_min_width(210.);
                if draft {
                    if menu(ui, "Вернуться к проекту", "Ctrl+W", true) {
                        self.chat.show_project();
                    }
                    if menu(ui, "Проверка черновика", "", true) {
                        self.chat.check_draft();
                    }
                    if menu(ui, "Настройки Tamus…", "Ctrl+,", true) {
                        self.open_settings();
                    }
                } else {
                    self.more_menu(ui);
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if tool(ui, Glyph::Settings, "Настройки Tamus  ·  Ctrl+,", false).clicked()
                {
                    self.open_settings();
                }
                let panels = tool(ui, Glyph::Inspect, "Панели", false);
                egui::Popup::menu(&panels).show(|ui| self.panel_menu(ui));
                let (_, r) = ui.allocate_space(Vec2::splat(30.));
                self.theme_button(ui, r);
                if ui.available_width() > 75. {
                    self.update_button(ui);
                }
                if ui.available_width() > 210.
                    && self.view == View::Diagram
                    && !draft
                    && tool(ui, Glyph::Search, "Быстрый переход  ·  Ctrl+K", false).clicked()
                {
                    self.quick_open("");
                }
                if self.custom_frame {
                    self.caption(
                        ui,
                        &format!(
                            "{}{}",
                            if self.doc.dirty() { "•  " } else { "" },
                            self.display_name()
                        ),
                    );
                } else if self.doc.dirty() && ui.available_width() > 100. {
                    ui.add(egui::Label::new(subtle("●  Изменено").color(c.accent)).truncate())
                        .on_hover_text(self.display_name());
                }
            });
        });
    }

    fn panel_menu(&mut self, ui: &mut Ui) {
        let (mut tree, mut inspector) = self.visible_sides();
        if ui.checkbox(&mut tree, "Дерево проекта").changed() {
            self.set_side(false, tree);
        }
        if self.view == View::Diagram {
            if ui
                .checkbox(&mut inspector, "Свойства и ассистент")
                .changed()
            {
                self.set_side(true, inspector);
            }
            if self.in_draft() {
                ui.checkbox(&mut self.board.focus, "Фокус на схеме");
                ui.checkbox(&mut self.prefs.grid, "Точки сетки");
                return;
            }
            let mut list = !self.board.collapsed;
            if ui.checkbox(&mut list, "Таблица под схемой").changed() {
                self.board.collapsed = !list;
                self.checks.open = false;
            }
            ui.checkbox(&mut self.board.focus, "Фокус на схеме");
            ui.checkbox(&mut self.prefs.original_sheet, "Исходный лист с рамкой");
            ui.checkbox(&mut self.prefs.grid, "Точки сетки");
            if menu(ui, "Схема с ИИ…", "", true) {
                self.switch(View::Chat);
            }
        }
        self.window_modes(ui);
    }

    fn view_menu(&mut self, ui: &mut Ui) {
        for (forward, title, key) in [(false, "Назад", "Alt+←"), (true, "Вперёд", "Alt+→")]
        {
            if menu(ui, title, key, self.visited.can(forward)) {
                self.navigate_history(forward);
            }
        }
        ui.separator();
        if self.team.connected()
            && menu(
                ui,
                "Обновить с сервера",
                "Ctrl+Shift+R",
                !self.team.writing(),
            )
        {
            self.reload_shared(ui.ctx());
        }
        if menu(
            ui,
            "Обновить лист",
            "F5",
            self.view == View::Diagram && self.doc.page().is_some(),
        ) {
            self.reload_sheet();
        }
        let (mut tree, mut inspector) = self.visible_sides();
        if ui.checkbox(&mut tree, "Дерево проекта").changed() {
            self.set_side(false, tree)
        }
        if self.view == View::Diagram {
            ui.menu_button("Ветки моделей", |ui| {
                if menu(ui, "Свернуть все", "", true) {
                    self.fold_models(true);
                }
                if menu(ui, "Развернуть все", "", true) {
                    self.fold_models(false);
                }
                if menu(ui, "Показать текущее место", "", self.doc.page().is_some())
                {
                    self.locate_in_tree();
                }
            });
        }
        if self.view == View::Diagram && ui.checkbox(&mut inspector, "Свойства").changed() {
            self.set_side(true, inspector)
        }
        self.window_modes(ui);
        if menu(ui, "Настройки Tamus…", "Ctrl+,", true) {
            self.open_settings();
        }
        ui.menu_button("Тема", |ui| self.theme_menu(ui));
        let mut keys = self.prefs.ramus_keys;
        if ui.checkbox(&mut keys,"Классические клавиши").on_hover_text("Z · X · C · V · B · N для инструментов и сетки. Ctrl + щелчок для перехода между уровнями.").changed(){self.set_ramus_keys(keys);}
        ui.checkbox(&mut self.prefs.original_sheet, "Исходный лист с рамкой");
        ui.checkbox(&mut self.prefs.grid, "Показать сетку");
        ui.checkbox(&mut self.prefs.snap, "Привязка к сетке");
        ui.checkbox(&mut self.prefs.guides, "Направляющие блоков")
            .on_hover_text("Совмещать края и центры блоков. Alt временно отключает привязки");
        if menu(ui, "Весь лист", "Ctrl+0", true) {
            self.canvas.fit();
        }
    }
    fn model_menu(&mut self, ui: &mut Ui) {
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
            self.pick_task(ui, FileTask::Import(None));
        }
        if let Some(root) = self.doc.model().map(|m| m.root) {
            if menu(ui, "Параметры проекта…", "", true) {
                self.project_options();
            }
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
        if menu(
            ui,
            "Открыть во внутренней вкладке",
            "Ctrl+Shift+Enter",
            matches!(self.doc.selected(),Some(Selection::Block(id)) if self.doc.page().and_then(|d| d.block(id)).is_some_and(|b|b.process())),
        ) {
            self.open_as(tabs::Destination::Inner);
        }
        if menu(ui, "Закрыть вкладку", "Ctrl+W", self.tabs.len() > 1) {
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
        if menu(
            ui,
            "Добавить уровень для всего листа…",
            "",
            self.view == View::Diagram && self.doc.page().is_some_and(Page::has_content),
        ) {
            self.open_wrap();
        }
        if menu(
            ui,
            "Сохранить лист как шаблон…",
            "",
            self.view == View::Diagram && self.doc.page().is_some_and(Page::has_content),
        ) {
            self.save_sheet_dialog();
        }
        if menu(ui, "Мои шаблоны…", "", true) {
            let result = self.open_templates(None);
            self.result(result);
        }
        if menu(ui, "Потоки проекта…", "", true) {
            self.open_register();
        }
        if menu(
            ui,
            "Центрировать все стрелки",
            "Alt+C",
            self.view == View::Diagram
                && self.doc.page().is_some_and(|p| {
                    p.arrows
                        .iter()
                        .any(|a| a.ends().iter().any(|e| e.block().is_some()))
                }),
        ) {
            self.center_connections(None);
        }
        if menu(
            ui,
            "Развести линии стрелок",
            "",
            self.view == View::Diagram && self.doc.page().is_some_and(|p| p.arrows.len() > 1),
        ) {
            self.separate_lines();
        }
        if menu(
            ui,
            "Разместить подписи стрелок заново",
            "",
            self.view == View::Diagram && self.doc.page().is_some_and(|p| !p.arrows.is_empty()),
        ) {
            self.edit_page("Разместить подписи стрелок", Page::reflow_captions);
            self.notify("Подписи на листе размещены автоматически");
        }
        if menu(ui, "Проверить проект", "", true) {
            self.switch(View::Issues);
        }
        if menu(ui, "Чат с ИИ", "", true) {
            self.switch(View::Chat);
        }
        if menu(ui, "Навигатор", "F4", true) {
            self.switch(View::Navigator);
        }
        if menu(ui, "Классификаторы", "", true) {
            self.switch(View::Catalog);
        }
        if menu(ui, "Матрицы", "", true) {
            self.switch(View::Matrix);
        }
        if menu(
            ui,
            "Ответственные по механизмам…",
            "",
            !self.project().catalogs().is_empty(),
        ) {
            self.open_owners();
        }
        if menu(ui, "Выполнить команду…", "", true) {
            self.open_console();
        }
        if menu(ui, "Отладчик JavaScript…", "", true) {
            self.open_debugger();
        }
        if menu(ui, "Функции проекта…", "", true) {
            self.open_module(None);
        }
        if menu(ui, "Отчёты", "", true) {
            self.switch(View::Reports);
        }
        if menu(ui, "Графики", "", true) {
            self.switch(View::Charts);
        }
    }
    fn more_menu(&mut self, ui: &mut Ui) {
        ui.menu_button("Файл", |ui| {
            menu_list(ui, "file-menu", |ui| self.file_menu(ui))
        });
        ui.menu_button("Правка", |ui| self.edit_menu(ui));
        ui.menu_button("Вид", |ui| self.view_menu(ui));
        ui.menu_button("Модель", |ui| {
            menu_list(ui, "model-menu", |ui| self.model_menu(ui))
        });
        ui.menu_button("Справка", |ui| {
            if menu(ui, "Руководство", "F1", true) {
                self.dialog = Some(Dialog::Help(guide::Guide::new(self.view)));
            }
            if menu(ui, "О программе", "", true) {
                self.dialog = Some(Dialog::About);
            }
        });
        if menu(ui, "Схема с ИИ…", "", true) {
            self.switch(View::Chat);
        }
        if menu(ui, "Поиск по проекту", "Ctrl+F", true) {
            self.open_search();
        }
        if menu(ui, "Быстрый переход", "Ctrl+K", true) {
            self.quick_open("");
        }
        ui.separator();
        self.nav_buttons(ui);
        self.update_button(ui);
    }

    fn tools(&mut self, ui: &mut Ui) {
        let w = ui.available_width();
        ui.spacing_mut().item_spacing = vec2(if w >= 750. { 8. } else { 3. }, 0.);
        ui.horizontal_centered(|ui| {
            if self.view != View::Diagram {
                if tool(ui, Glyph::Tree, "Дерево проекта", self.visible_sides().0).clicked()
                {
                    self.set_side(false, !self.visible_sides().0);
                }
                if self.doc.page().is_some() && ui.button("К диаграмме").clicked() {
                    self.switch(View::Diagram);
                }
                ui.separator();
            } else {
                let keys = self.prefs.tool_keys();
                for i in [0, 5, 1, 2, 4] {
                    let (key, t, g, name) = keys[i];
                    if tool(
                        ui,
                        g,
                        &format!("{name}  ·  {}", key.name()),
                        self.canvas.tool == t,
                    )
                    .clicked()
                    {
                        self.canvas.select_tool(t);
                    }
                }
                ui.separator();
            }
            if w >= 395. || self.view != View::Diagram {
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
            }
            if self.view != View::Diagram {
                self.quick_button(ui);
                if tool(
                    ui,
                    Glyph::Search,
                    "Поиск  ·  Ctrl+F",
                    self.view == View::Search,
                )
                .clicked()
                {
                    self.open_search();
                }
                return;
            }
            if w >= 915. {
                if tool(ui, Glyph::Up, "К родителю  ·  Page Up", false).clicked() {
                    self.up();
                }
                if tool(
                    ui,
                    Glyph::Brush,
                    "Оформление по образцу  ·  I",
                    self.canvas.tool == Tool::Brush,
                )
                .clicked()
                {
                    self.toggle_brush();
                }
            }
            let extra = tool(ui, Glyph::More, "Инструменты листа", false);
            egui::Popup::menu(&extra).show(|ui| {
                let (key, t, _, name) = self.prefs.tool_keys()[3];
                if menu(ui, name, key.name(), true) {
                    self.canvas.select_tool(t);
                }
                if menu(ui, "Оформление по образцу", "I", true) {
                    self.toggle_brush();
                }
                if menu(ui, "К родителю", "Page Up", true) {
                    self.up();
                }
                if menu(
                    ui,
                    "Проследить поток",
                    "F6",
                    matches!(self.doc.selected(), Some(Selection::Arrow(_))),
                ) {
                    self.trace_selected();
                }
                if menu(ui, "Весь лист", "Ctrl+0", true) {
                    self.canvas.fit();
                }
                if let Some(notation) = self.doc.page().map(|p| p.notation) {
                    for &(kind, title) in notation.objects() {
                        if menu(ui, title, "", true) {
                            self.canvas.select_tool(Tool::Block(kind));
                        }
                    }
                }
                ui.separator();
                if command(
                    ui,
                    Glyph::Grid,
                    "Точки сетки",
                    "Точки сетки",
                    palette().ink,
                    self.prefs.grid,
                )
                .clicked()
                {
                    self.prefs.grid = !self.prefs.grid;
                }
                ui.checkbox(&mut self.prefs.original_sheet, "Исходный лист с рамкой");
                ui.checkbox(&mut self.board.focus, "Фокус на схеме");
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.available_width() >= 37.
                    && tool(ui, Glyph::Focus, "Фокус на схеме", self.board.focus).clicked()
                {
                    self.board.focus = !self.board.focus;
                }
                if ui.available_width() >= 145. {
                    if tool(ui, Glyph::Plus, "Увеличить  ·  Ctrl++", false).clicked() {
                        self.canvas.zoom(1.2);
                    }
                    ui.menu_button(format!("{:.0} %", self.canvas.scale * 100.), |ui| {
                        if menu(ui, "Весь лист", "Ctrl+0", true) {
                            self.canvas.fit();
                        }
                        for percent in [25, 50, 75, 100, 125, 150, 200, 300] {
                            if menu(ui, &format!("{percent} %"), "", true) {
                                self.canvas.zoom(percent as f32 / 100. / self.canvas.scale);
                            }
                        }
                    });
                    if tool(ui, Glyph::Minus, "Уменьшить  ·  Ctrl+−", false).clicked() {
                        self.canvas.zoom(1. / 1.2);
                    }
                }
                if ui.available_width() >= 88.
                    && let Some(n) = self.doc.page().map(|p| p.notation)
                {
                    ui.separator();
                    ui.menu_button(n.title(), |ui| {
                        for &(kind, title) in n.objects() {
                            if menu(ui, title, "", true) {
                                self.canvas.select_tool(Tool::Block(kind));
                            }
                        }
                        if menu(ui, "Свойства листа", "", true) {
                            self.doc.select(None);
                            self.open_properties();
                        }
                    });
                }
            });
        });
    }

    // Keep the side list in the same context as the active workspace.
    pub(super) fn data_tree(&mut self, ui: &mut Ui, filter: &str) {
        let (selected, rows): (Id, Vec<(Id, String, usize)>) = match self.view {
            View::Catalog => return self.catalog_sidebar(ui, filter),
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
            View::Reports => return self.report_sidebar(ui, filter),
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
            selectable_name(&response, &name, active);
            if active || response.hovered() {
                ui.painter().rect_filled(
                    r,
                    5.,
                    if active {
                        palette().select
                    } else {
                        palette().base
                    },
                );
            }
            let x = r.left() + 10. + 12. * (depth.min(8) as f32);
            let col = if active {
                palette().accent
            } else {
                palette().ink
            };
            ui.painter().circle_filled(
                pos2(x, r.center().y),
                2.5,
                if active {
                    palette().accent
                } else {
                    palette().muted
                },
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
            if self.view == View::Matrix {
                response.context_menu(|ui| self.matrix_context(ui, id));
            }
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(&name)
                .clicked()
            {
                if self.view == View::Charts {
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
        if self.in_draft() {
            self.chat.draft_tree(ui);
            return;
        }
        if self.view == View::Versions {
            self.version_tree(ui);
            return;
        }
        let diagram = self.view == View::Diagram;
        ui.spacing_mut().item_spacing.y = 2.;
        ui.horizontal(|ui| {
            ui.add_space(5.);
            ui.label(bold(
                if diagram {
                    "Модели"
                } else {
                    "Проект"
                },
                15.,
            ));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 1.;
                if diagram && ui.available_width() >= 95. {
                    if tool(ui, Glyph::Refresh, "Обновить лист  ·  F5", false).clicked()
                    {
                        self.reload_sheet();
                    }
                    if tool(ui, Glyph::FolderClosed, "Новая папка…", false).clicked() {
                        self.dialog = Some(Dialog::Organize(organize::Form::Folder {
                            parent: -1,
                            name: String::new(),
                        }));
                    }
                }
                if tool(ui, Glyph::Plus, "Добавить модель", false).clicked() {
                    self.dialog = Some(Dialog::model(false));
                }
            });
        });
        if !diagram {
            for (view, g, name) in [
                (View::Diagram, Glyph::Tree, "Диаграммы"),
                (View::Catalog, Glyph::Rows, "Классификаторы"),
                (View::Matrix, Glyph::Matrix, "Матрицы"),
                (View::Reports, Glyph::Report, "Отчёты"),
                (View::Charts, Glyph::Chart, "Графики"),
                (View::Navigator, Glyph::Links, "Навигатор"),
                (View::Chat, Glyph::Chat, "Чат с ИИ"),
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
            if self.view == View::Chat {
                self.chat.sidebar(ui);
                return;
            }
            if self.view == View::Navigator {
                self.map_tree(ui);
                return;
            }
        }
        ui.add_space(4.);
        search_box(
            ui,
            &mut self.tree_filter,
            if diagram {
                "Поиск по модели"
            } else {
                "Фильтр по дереву"
            },
            ui.available_width(),
        );
        if self.view == View::Reports {
            self.report_tree_header(ui);
        }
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
                if diagram {
                    let name = self
                        .file
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().to_string())
                        .or_else(|| self.team.title())
                        .or_else(|| {
                            self.doc
                                .model()
                                .map(|p| p.project.clone())
                                .filter(|s| !s.is_empty())
                        })
                        .unwrap_or_else(|| self.display_name());
                    if tree_row(
                        ui,
                        0,
                        &name,
                        Glyph::File,
                        palette().accent,
                        Some(!self.board.hide_root),
                        false,
                    )
                    .clicked()
                    {
                        self.board.hide_root = !self.board.hide_root;
                    }
                    if self.board.hide_root && query.is_empty() {
                        return;
                    }
                    if tree_row(
                        ui,
                        1,
                        "Диаграммы",
                        Glyph::FolderClosed,
                        palette().amber,
                        Some(!self.board.hide_models),
                        false,
                    )
                    .clicked()
                    {
                        self.board.hide_models = !self.board.hide_models;
                    }
                }
                let mut action = None;
                let mut open_tab = None;
                let mut open_inner = None;
                let mut tree_command = None;
                let focus_in_tree = self.tree_focus.take();
                let tree = self.doc.project().model_tree();
                let mut folded = usize::MAX;
                for entry in &tree {
                    if diagram && self.board.hide_models && query.is_empty() {
                        break;
                    }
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
                            vec2(ui.available_width(), ROW_HEIGHT),
                            egui::Sense::click(),
                        );
                        s.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                s.enabled(),
                                &entry.name,
                            )
                        });
                        let toggle = query.is_empty() && disclosure(&s, open);
                        let x = r.left() + 32. + (entry.depth.min(6) as f32) * 13.;
                        if s.hovered() {
                            ui.painter().rect_filled(r, 5., palette().base);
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
                            palette().muted,
                            if open { Glyph::Collapse } else { Glyph::Expand },
                        );
                        glyph(
                            ui.painter(),
                            icon(25.),
                            palette().amber,
                            Glyph::FolderClosed,
                        );
                        label_at(
                            ui,
                            pos2(x + 38., r.center().y),
                            r.right() - 3.,
                            &entry.name,
                            13.5,
                            true,
                            palette().ink,
                        );
                        let s = s
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(&entry.name);
                        if toggle || s.clicked() {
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
                        let selected = diagram
                            && match self.doc.selected() {
                                Some(Selection::Block(id)) => {
                                    n.id == id && n.parent == self.doc.page_id()
                                }
                                Some(Selection::Arrow(_)) => false,
                                _ => n.id == self.doc.page_id(),
                            };
                        if !query.is_empty()
                            && !format!("{} {}", n.code, n.name)
                                .to_lowercase()
                                .contains(&query)
                        {
                            continue;
                        }
                        let (r, s) = ui.allocate_exact_size(
                            vec2(ui.available_width(), ROW_HEIGHT),
                            egui::Sense::click(),
                        );
                        if focus_in_tree == Some(n.id) {
                            ui.scroll_to_rect(r, Some(egui::Align::Center));
                        }
                        if selected || s.hovered() {
                            ui.painter().rect_filled(
                                r,
                                5.,
                                if selected {
                                    palette().select
                                } else {
                                    palette().base
                                },
                            );
                        }
                        let x = r.left() + 32. + ((entry.depth + n.depth).min(6) as f32) * 13.;
                        let icon = egui::Rect::from_center_size(
                            pos2(x + 7., r.center().y),
                            Vec2::splat(14.),
                        );
                        if branch {
                            glyph(
                                ui.painter(),
                                icon,
                                palette().muted,
                                if open { Glyph::Collapse } else { Glyph::Expand },
                            );
                        }
                        glyph(
                            ui.painter(),
                            egui::Rect::from_center_size(
                                pos2(x + 25., r.center().y),
                                Vec2::splat(16.),
                            ),
                            palette().success,
                            Glyph::File,
                        );
                        let off = 39. + n.code.chars().count() as f32 * 8.6;
                        label_at(
                            ui,
                            pos2(x + 37., r.center().y),
                            x + off + 1.,
                            &n.code,
                            13.5,
                            false,
                            palette().ink,
                        );
                        label_at(
                            ui,
                            pos2(x + off + 3., r.center().y),
                            r.right() - 3.,
                            &n.name,
                            13.5,
                            selected,
                            palette().ink,
                        );
                        let title = format!("{} · {}", n.code, n.name);
                        selectable_name(&s, &title, selected);
                        let toggle = branch && query.is_empty() && disclosure(&s, open);
                        let s = s
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(title);
                        let sheet =
                            n.id == m.root || m.pages.get(&n.id).is_some_and(Page::has_content);
                        if sheet {
                            s.context_menu(|ui| {
                                if ui.button("Открыть в новой вкладке").clicked()
                                {
                                    open_tab = Some(n.id);
                                    ui.close();
                                }
                                if n.id != self.doc.page_id()
                                    && ui.button("Открыть во внутренней вкладке").clicked()
                                {
                                    open_inner = Some(n.id);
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
                        } else if toggle || s.clicked() {
                            if toggle
                                || branch && s.interact_pointer_pos().is_some_and(|p| p.x < x + 16.)
                            {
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
                if let Some(sheet) = open_inner {
                    self.show_destination(sheet, tabs::Destination::Inner);
                }
                if let Some((id, s, open)) = action {
                    self.go(id, s);
                    if open {
                        self.activate();
                    }
                }
                if diagram {
                    if tree_row(
                        ui,
                        1,
                        "Стрелки",
                        Glyph::FolderClosed,
                        palette().amber,
                        Some(!self.board.hide_arrows),
                        false,
                    )
                    .clicked()
                    {
                        self.board.hide_arrows = !self.board.hide_arrows;
                    }
                    let mut pick = None;
                    if (!self.board.hide_arrows || !query.is_empty())
                        && let Some(page) = self.doc.page()
                    {
                        let mut arrows = page.arrows.iter().collect::<Vec<_>>();
                        arrows.sort_by_key(|a| objects::order(a, page.notation));
                        for a in arrows {
                            if !query.is_empty() && !a.name.to_lowercase().contains(&query) {
                                continue;
                            }
                            let selection = Selection::Arrow(a.id);
                            let name = if a.name.trim().is_empty() {
                                "Без названия"
                            } else {
                                &a.name
                            };
                            let selected = self.doc.selection().contains(&selection);
                            let response = ui
                                .push_id((page.id, a.id), |ui| {
                                    tree_row(
                                        ui,
                                        2,
                                        name,
                                        Glyph::Forward,
                                        palette().accent,
                                        None,
                                        selected,
                                    )
                                })
                                .inner;
                            if response
                                .on_hover_text(format!("{name} · #{}", a.id))
                                .clicked()
                            {
                                pick = Some(selection);
                            }
                        }
                        if page.arrows.is_empty() {
                            ui.label(subtle("       На листе нет стрелок"));
                        }
                    }
                    if let Some(target) = pick {
                        self.doc.select(Some(target));
                        if !self.canvas.fitted() {
                            self.canvas.locate(target);
                        }
                    }
                    ui.add_space(7.);
                    for (view, name) in [
                        (View::Catalog, "Классификаторы"),
                        (View::Matrix, "Матрицы"),
                        (View::Reports, "Отчёты"),
                        (View::Charts, "Графики"),
                        (View::Navigator, "Навигатор"),
                        (View::Chat, "Чат с ИИ"),
                    ] {
                        let (icon, color) = match view {
                            View::Navigator => (Glyph::Links, palette().accent),
                            View::Chat => (Glyph::Chat, palette().accent),
                            _ => (Glyph::FolderClosed, palette().amber),
                        };
                        if tree_row(ui, 1, name, icon, color, Some(false), false).clicked() {
                            self.switch(view);
                        }
                    }
                }
            });
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        if self.in_draft() {
            self.chat.draft_status(ui);
            return;
        }
        ui.horizontal_centered(|ui| {
            if self.view == View::Diagram && self.doc.page().is_some() {
                self.checks.refresh(&self.doc);
                self.checks.badge(ui);
                ui.separator();
            }
            if self.view == View::Diagram
                && let Some(pending) = &self.pending_move
            {
                let on_source = pending.source() == self.doc.page_id();
                let n = pending.selection().len();
                ui.label(bold(format!("Перенос · {n}"), 13.).color(palette().accent));
                if on_source {
                    ui.label("Выберите другой лист");
                } else if ui.button("Перенести сюда   Ctrl+V").clicked() {
                    self.paste();
                }
                if ui.button("Отмена   Esc").clicked() {
                    self.cancel_move();
                }
                return;
            }
            if let Some(label) = self.preview_label() {
                if ui
                    .link(bold(label, 13.).color(palette().ocean))
                    .on_hover_text(
                        "Локальный просмотр работает. Открыть, обновить или остановить сервер",
                    )
                    .clicked()
                {
                    self.open_preview();
                }
                ui.separator();
            }
            if let Some(mut label) = self.team.badge(self.doc.revision()) {
                let mut hint = String::from("Совместная работа · Ctrl+Shift+J");
                if let Some((scope, about)) = self.team.scope_hint(
                    self.view,
                    self.doc.model(),
                    self.catalog.q,
                    self.catalog.nested.is_some(),
                ) {
                    label.push_str(" · ");
                    label.push_str(scope);
                    hint.push('\n');
                    hint.push_str(about);
                }
                if ui
                    .link(bold(label, 13.).color(palette().accent))
                    .on_hover_text(hint)
                    .clicked()
                {
                    self.open_team();
                }
                ui.separator();
            }
            if let Some((text, when)) = &self.status
                && when.elapsed() < Duration::from_secs(5)
            {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs(5).saturating_sub(when.elapsed()));
                ui.add(egui::Label::new(RichText::new(text).color(palette().ocean)).truncate());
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
                        bold(format!("{}  ·  {}", page.notation.title(), node), 13.)
                            .color(palette().accent),
                    );
                    ui.separator();
                    ui.label(subtle(format!(
                        "Блоков {}   Стрелок {}",
                        page.blocks.len(),
                        page.arrows.len()
                    )));
                }
                if ui.available_width() > 780. && self.canvas.tool != Tool::Select {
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
                    if ui.available_width() > 122.
                        && let Some(p) = self.canvas.cursor
                    {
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

    pub(super) fn workspace(&mut self, ctx: &Context) {
        if !self.custom_frame {
            TopBottomPanel::top("menu")
                .exact_height(BAR_HEIGHT)
                .frame(panel(palette().paper, 12, 5))
                .show(ctx, |ui| self.top(ui));
        }
        TopBottomPanel::bottom("status")
            .exact_height(34.)
            .frame(panel(palette().paper, 12, 3))
            .show(ctx, |ui| self.status_bar(ui));
        let room = ctx.available_rect();
        self.docked_panes(ctx);
        if self.in_draft() {
            self.draft_workspace(ctx);
            self.free_panes(ctx, room);
            return;
        }
        if self.view == View::Diagram && self.doc.page().is_some() && !self.board.focus {
            self.object_panel(ctx);
        }
        let empty = self.view == View::Diagram && self.doc.page().is_none();
        if self.view == View::Diagram && (!empty || self.chat.has_draft())
            || self.view == View::Matrix && self.board.matrix
        {
            TopBottomPanel::top("documents")
                .frame(panel(palette().paper, 0, 0))
                .show(ctx, |ui| {
                    if self.view == View::Diagram && self.chat.has_draft() {
                        ui.horizontal(|ui| {
                            let w = (ui.available_width() - 151.).max(60.);
                            ui.allocate_ui(vec2(w, TAB_HEIGHT), |ui| self.sheet_tabs(ui));
                            if command(
                                ui,
                                Glyph::File,
                                "Черновик",
                                "Открыть черновик",
                                palette().amber,
                                false,
                            )
                            .clicked()
                            {
                                self.switch(View::Chat);
                                self.chat.show_draft();
                            }
                        });
                    } else {
                        self.sheet_tabs(ui)
                    }
                });
        }
        if !empty {
            TopBottomPanel::top("tools")
                .exact_height(39.)
                .frame(panel(palette().paper, 9, 3))
                .show(ctx, |ui| self.tools(ui));
        }
        let margin = if self.view == View::Diagram { 0 } else { 18 };
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(palette().base).inner_margin(margin))
            .show(ctx, |ui| match self.view {
                View::Diagram => {
                    self.diagram(ui);
                }
                View::Navigator => self.map_panel(ui),
                View::Chat => self.chat_view(ui),
                View::Versions => self.version_panel(ui),
                View::Search => self.search_results(ui),
                View::Issues => self.project_issues(ui),
                View::Catalog => self.catalogue(ui),
                View::Matrix => self.matrix(ui),
                View::Reports => self.reports(ui),
                View::Charts => self.chart_view(ui),
                View::Home => {}
            });
        self.free_panes(ctx, room);
    }
}
