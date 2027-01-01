use super::*;
mod docking;
pub(super) use docking::LayoutState;
use egui::{Align, Button, Frame, Layout, Margin, MenuBar, ScrollArea, SidePanel, TopBottomPanel};

fn menu(ui: &mut Ui, name: &str, key: &str, enabled: bool) -> bool {
    let button = Button::new((picker::mark(), name))
        .shortcut_text(guide::shortcut(key))
        .frame(false);
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            picker::icon_button(ui, button, picker::symbol(name, Glyph::Block), false)
        })
        .inner;
    if response.clicked() {
        ui.close();
        true
    } else {
        false
    }
}
pub(super) fn submenu(ui: &mut Ui, name: &str, icon: Glyph, contents: impl FnOnce(&mut Ui)) {
    let hit = ui.menu_button((picker::mark(), name), contents).response;
    let pos = hit.rect.left_center() + vec2(ui.spacing().button_padding.x + 8.5, 0.);
    glyph(
        ui.painter(),
        egui::Rect::from_center_size(pos, Vec2::splat(17.)),
        palette().muted,
        icon,
    );
}

fn panel(color: Color, x: i8, y: i8) -> Frame {
    Frame::NONE
        .fill(color)
        .corner_radius(15.)
        .shadow(egui::epaint::Shadow {
            offset: [0, 2],
            blur: 5,
            spread: 0,
            color: Color::from_black_alpha(if palette().dark { 36 } else { 12 }),
        })
        .inner_margin(Margin::symmetric(x, y))
        .stroke(Stroke::new(1_f32, palette().line))
}
fn capsule(ui: &mut Ui, buttons: impl FnOnce(&mut Ui)) {
    panel(palette().paper, 5, 5)
        .corner_radius(14.)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                buttons(ui);
            });
        });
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
        submenu(ui, "Открыть пример", Glyph::Folder, |ui| {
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
        submenu(ui, "Команда", Glyph::Chat, |ui| {
            if menu(ui, "Совместная работа…", "Ctrl+Shift+J", true) {
                self.open_team();
            }
            if menu(ui, "Участники и группы…", "", !self.team.writing()) {
                self.open_admin();
            }
        });
        if !self.prefs.recent.is_empty() {
            submenu(ui, "Недавние", Glyph::Rows, |ui| {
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
        submenu(ui, "Версии и сравнение", Glyph::Copy, |ui| {
            if menu(ui, "Пробное сохранение…", "", true) {
                self.trial_dialog(ui.ctx());
            }
            if menu(ui, "История версий…", "Ctrl+Shift+H", true) {
                self.open_versions();
            }
            if menu(ui, "Сравнить с файлом…", "", true) {
                self.pick_task(ui, FileTask::Compare);
            }
        });
        submenu(ui, "Просмотр", Glyph::Display, |ui| {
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
        });
        submenu(ui, "Импорт", Glyph::Folder, |ui| {
            if menu(ui, "Импорт классификаторов…", "", true) {
                self.pick_task(ui, FileTask::ImportCatalogs);
            }
            if menu(ui, "Перенести проект из H2…", "", true) {
                self.open_h2();
            }
        });
        submenu(ui, "Экспорт", Glyph::Save, |ui| self.export_menu(ui));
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
        submenu(ui, "Текущий лист", Glyph::Report, |ui| {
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
        });
        ui.separator();
        ui.label(subtle("Несколько листов"));
        if menu(ui, "Листы в изображения…", "", self.doc.model().is_some()) {
            self.open_images();
        }
        if menu(ui, "Модель целиком · PDF…", "", sheet) {
            self.pick_task(ui, FileTask::Export("pdf", true));
        }
        ui.separator();
        submenu(ui, "Обмен данными", Glyph::Links, |ui| {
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
        });
        if self.view == View::Charts && self.charts.id > 0 {
            ui.separator();
            self.chart_export_menu(ui);
        }
    }

    fn save_button(&mut self, ui: &mut Ui) {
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
        let response = bare(ui, icon, "Сохранить  ·  Ctrl+S", self.saved_at.is_some());
        egui::Popup::menu(&response).show(|ui| {
            if menu(ui, "Сохранить", "Ctrl+S", true) {
                self.save(false);
            }
            if menu(ui, "Сохранить как…", "Ctrl+Shift+S", true) {
                self.save(true);
            }
            ui.separator();
            self.export_menu(ui);
        });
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
    fn model_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(265.);
        ui.spacing_mut().item_spacing.y = 3.;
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
                submenu(ui, "Текущая модель", Glyph::Inspect, |ui| {
                    organize::item_menu(ui, self.project(), e, &tree, &mut command)
                });
            }
            if let Some(c) = command {
                self.tree_command(c);
            }
        }
        ui.separator();
        submenu(ui, "Вкладки и уровни", Glyph::Tree, |ui| {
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
        });
        if menu(
            ui,
            "Добавить уровень для всего листа…",
            "",
            self.view == View::Diagram && self.doc.page().is_some_and(Page::has_content),
        ) {
            self.open_wrap();
        }
        submenu(ui, "Шаблоны", Glyph::Copy, |ui| {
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
        });
        ui.separator();
        if menu(ui, "Потоки проекта…", "", true) {
            self.open_register();
        }
        submenu(
            ui,
            "Расположение стрелок",
            Glyph::Arrow,
            |ui| {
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
                    self.view == View::Diagram
                        && self.doc.page().is_some_and(|p| p.arrows.len() > 1),
                ) {
                    self.separate_lines();
                }
                if menu(
                    ui,
                    "Разместить подписи стрелок заново",
                    "",
                    self.view == View::Diagram
                        && self.doc.page().is_some_and(|p| !p.arrows.is_empty()),
                ) {
                    self.edit_page("Разместить подписи стрелок", Page::reflow_captions);
                    self.notify("Подписи на листе размещены автоматически");
                }
            },
        );
        if menu(ui, "Проверить проект", "", true) {
            self.switch(View::Issues);
        }
        ui.separator();
        submenu(ui, "Разделы проекта", Glyph::Matrix, |ui| {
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
            if menu(ui, "Отчёты", "", true) {
                self.switch(View::Reports);
            }
            if menu(ui, "Графики", "", true) {
                self.switch(View::Charts);
            }
            ui.separator();
            if menu(
                ui,
                "Ответственные по механизмам…",
                "",
                !self.project().catalogs().is_empty(),
            ) {
                self.open_owners();
            }
        });
        submenu(ui, "Сценарии", Glyph::Note, |ui| {
            if menu(ui, "Выполнить команду…", "", true) {
                self.open_console();
            }
            if menu(ui, "Отладчик JavaScript…", "", true) {
                self.open_debugger();
            }
            if menu(ui, "Функции проекта…", "", true) {
                self.open_module(None);
            }
        });
    }
    pub(super) fn top(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let (r, s) = ui.allocate_exact_size(Vec2::splat(28.), egui::Sense::click());
            s.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, s.enabled(), "Начальный экран"));
            glyph(ui.painter(), r, palette().paper, Glyph::Logo);
            if s.on_hover_text("Начальный экран").clicked() {
                self.request(Request::Home);
            }
            ui.label(bold("Tamus", 18.));
            compact_corners(ui);
            ui.add_space(3.);
            MenuBar::new().ui(ui, |ui| {
 compact_corners(ui);
                ui.menu_button("Файл", |ui| self.file_menu(ui));
                ui.menu_button("Правка", |ui| self.edit_menu(ui));
                ui.menu_button("Вид", |ui| {
                    for (forward, title, key) in
                        [(false, "Назад", "Alt+←"), (true, "Вперёд", "Alt+→")]
                    {
                        if menu(ui, title, key, self.visited.can(forward)) {
                            self.navigate_history(forward);
                        }
                    }
                    ui.separator();
                    if self.team.connected()&&menu(ui,"Обновить с сервера","Ctrl+Shift+R",!self.team.writing()){
                        self.reload_shared(ui.ctx());
                    }
                    if menu(ui,"Обновить лист","F5",self.view==View::Diagram && self.doc.page().is_some()){
                        self.reload_sheet();
                    }
                    let (mut tree, mut inspector) = self.visible_sides();
                    if ui.checkbox(&mut tree, "Дерево проекта").changed() {
                        self.set_side(false, tree)
                    }
                    if self.view==View::Diagram{
                        submenu(ui,"Ветки моделей", Glyph::Tree,|ui|{
                            if menu(ui,"Свернуть все","",true){self.fold_models(true);}
                            if menu(ui,"Развернуть все","",true){self.fold_models(false);}
                            if menu(ui,"Показать текущее место","",self.doc.page().is_some()){self.locate_in_tree();}
                        });
                    }
                    if self.view == View::Diagram
                        && ui.checkbox(&mut inspector, "Свойства").changed()
                    {
                        self.set_side(true, inspector)
                    }
                    self.window_modes(ui);
                    if menu(ui,"Настройки Tamus…","Ctrl+,",true){self.open_settings();}
                    submenu(ui,"Тема", Glyph::Sun, |ui| self.theme_menu(ui));
                    submenu(ui,"Инструменты и сетка", Glyph::Grid, |ui| {
let mut keys=self.prefs.ramus_keys;
                    if ui.checkbox(&mut keys,"Классические клавиши").on_hover_text("Z · X · C · V · B · N для инструментов и сетки. Ctrl + щелчок для перехода между уровнями.").changed(){self.set_ramus_keys(keys);}
                    ui.checkbox(&mut self.prefs.grid, "Показать сетку");
                    ui.checkbox(&mut self.prefs.snap, "Привязка к сетке");
                    ui.checkbox(&mut self.prefs.guides, "Направляющие блоков")
                        .on_hover_text(
                            "Совмещать края и центры блоков. Alt временно отключает привязки",
                        );
                    });
                    if menu(ui, "Весь лист", "Ctrl+0", true) {
                        self.canvas.fit();
                    }
                });
                ui.menu_button("Модель", |ui| self.model_menu(ui));
                ui.menu_button("Справка", |ui| {
                    if menu(ui, "Руководство", "F1", true) {
                        self.dialog = Some(Dialog::Help(guide::Guide::new(self.view)));
                    }
                    if menu(ui, "О программе", "", true) {
                        self.dialog = Some(Dialog::About);
                    }
                });
                self.quick_button(ui);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x=3.;
                    if bare(ui,Glyph::Settings,"Настройки",false).clicked(){self.open_settings();}
                    if bare(ui,Glyph::Github,"GitHub",false).clicked(){ui.ctx().open_url(egui::OpenUrl::new_tab("https://github.com/Merrcurys/Tamus"));}
                    let (_,rect)=ui.allocate_space(Vec2::splat(30.));
                    self.theme_button(ui,rect);
                    self.save_button(ui);
                    self.update_button(ui);
                    let label = format!(
                        "{}{}",
                        if self.doc.dirty() { "•  " } else { "" },
                        self.display_name()
                    );
                    if self.custom_frame {
                        self.caption(ui, &label);
                        return;
                    }
                    ui.add(
                        egui::Label::new(RichText::new(&label).color(if self.doc.dirty() {
                            palette().accent
                        } else {
                            palette().muted
                        }))
                        .truncate(),
                    )
                    .on_hover_text(label);
                });
            });
        });
    }
    fn toolbar(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.x = 8.;
        let width = ui.available_width();
        ui.horizontal_centered(|ui| {
            let (tree, inspector) = self.visible_sides();
            capsule(ui, |ui| {
                if tool(ui, Glyph::Tree, "Дерево проекта", tree).clicked() {
                    self.set_side(false, !tree);
                }
                for (g, redo, can) in [(Glyph::Undo, false, self.doc.can_undo()), (Glyph::Redo, true, self.doc.can_redo())] {
                    ui.add_enabled_ui(can.is_some(), |ui| {
                        let hint = format!("{} · {}", if redo { "Повторить" } else { "Отменить" }, can.unwrap_or("нет действий"));
                        if tool(ui, g, &hint, false).clicked() {
                            self.history(redo);
                        }
                    });
                }
            });
            if self.view == View::Diagram {
                let extra = self.doc.page().is_some_and(|p| p.notation != Notation::Idef0);
                let center = if extra { 471. } else { 388. };
                let start = (width - center) * 0.5;
                ui.add_space((start - 120.).min(width - center - 335.).max(0.));
                capsule(ui, |ui| {
                    for (key, t, g, name) in self.prefs.tool_keys() {
                        let hint = format!("{name}  ·  {}", key.name());
                        if tool(ui, g, &hint, self.canvas.tool == t).clicked() {
                            self.canvas.select_tool(t);
                        }
                    }
                    let brush = self.canvas.tool == Tool::Brush;
                    let label = if brush {
                        "Завершить перенос оформления  ·  Esc"
                    } else {
                        "Оформление по образцу  ·  I\nВыберите объект и щёлкните по получателям. Shift сохранит их размер."
                    };
                    if tool(ui, Glyph::Brush, label, brush).clicked() {
                        self.toggle_brush();
                    }
                    if let Some(notation) = self.doc.page().map(|p| p.notation)
                        && notation != Notation::Idef0
                    {
                        ui.menu_button(notation.title(), |ui| {
                            for &(kind, title) in notation.objects() {
                                if menu(ui, title, "", true) {
                                    self.canvas.select_tool(Tool::Block(kind));
                                }
                            }
                        });
                    }
                });
                capsule(ui, |ui| {
                    if tool(ui, Glyph::Grid, &format!("Точки сетки  ·  {}", self.prefs.grid_key().name()), self.prefs.grid).clicked() {
                        self.prefs.grid = !self.prefs.grid;
                    }
                    if tool(ui, Glyph::Fit, "Весь лист  ·  Ctrl+0", false).clicked() {
                        self.canvas.fit();
                    }
                    if tool(ui, Glyph::Up, "К родителю  ·  Page Up", false).clicked() {
                        self.up();
                    }
                    if tool(ui,Glyph::Down,"К дочернему элементу",false).clicked() && let Some(page)=self.doc.page(){
                        let mut blocks=page.blocks.iter().filter(|b|b.process());
                        let child=match self.doc.selected(){
                            Some(Selection::Block(id))=>page.block(id).filter(|b|b.process()).map(|b|b.id),
                            _=>blocks.next().filter(|_|blocks.next().is_none()).map(|b|b.id)
                        };
                        if let Some(id)=child{self.descend(id,page.notation);}else{self.notify("Выберите блок процесса");}
                    }
                });
                if self.flow.is_none()
                    && matches!(self.doc.selected(), Some(Selection::Arrow(_)))
                    && ui.available_width() > 320.
                    && ui.button("Путь потока").on_hover_text("Показать источники и получателей  ·  F6").clicked()
                {
                    self.trace_selected();
                }
            } else if self.doc.page().is_some() && ui.button("К диаграмме").clicked() {
                self.switch(View::Diagram);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                capsule(ui, |ui| {
                    if self.view == View::Diagram && tool(ui, Glyph::Inspect, "Свойства", inspector).clicked() {
                        self.set_side(true, !inspector);
                    }
                    if tool(ui, Glyph::Search, "Поиск  ·  Ctrl+F", self.view == View::Search).clicked() {
                        self.open_search();
                    }
                    if tool(ui,Glyph::Robot,"Чат с ИИ",self.chat.docked||self.view==View::Chat).clicked(){
                        let open=self.view!=View::Diagram||!self.chat.docked;
                        if self.view!=View::Diagram {self.switch(View::Diagram);}
                        self.chat.docked=open;
                    }

                });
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
        if self.view == View::Versions {
            self.version_tree(ui);
            return;
        }
        ui.spacing_mut().item_spacing.y = 3.;
        ui.horizontal(|ui| {
            ui.label(bold("Проект", 17.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if tool(ui, Glyph::Plus, "Добавить модель", false).clicked() {
                    self.dialog = Some(Dialog::model(false));
                }
            });
        });
        let sections = [
            (View::Diagram, Glyph::Tree, "Диаграммы"),
            (View::Catalog, Glyph::Rows, "Классификаторы"),
            (View::Matrix, Glyph::Matrix, "Матрицы"),
            (View::Reports, Glyph::Report, "Отчёты"),
            (View::Charts, Glyph::Chart, "Графики"),
            (View::Navigator, Glyph::Links, "Навигатор"),
        ];
        let current = sections.iter().find(|(view, _, _)| self.view == *view);
        ui.add_space(2.);
        ui.horizontal(|ui| {
            let count = sections.len() as f32;
            let width = ui.available_width();
            let size = ((width - 2. * (count - 1.)) / count).clamp(10., 30.);
            ui.spacing_mut().item_spacing.x = ((width - size * count) / (count - 1.)).max(0.);
            for (view, g, name) in sections {
                if sized_tool(ui, g, name, self.view == view, size).clicked() {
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
        });
        ui.add_space(4.);
        ui.separator();
        if let Some((_, _, name)) = current {
            ui.label(bold(*name, 14.));
            ui.add_space(3.);
        }
        if self.view == View::Chat {
            self.chat.sidebar(ui);
            return;
        }
        if self.view == View::Navigator {
            self.map_tree(ui);
            return;
        }
        compact_corners(ui);
        let right = if self.tree_filter.is_empty() { 6 } else { 26 };
        let field = ui.add(
            egui::TextEdit::singleline(&mut self.tree_filter)
                .hint_text("Фильтр по дереву")
                .margin(Margin {
                    left: 28,
                    right,
                    top: 6,
                    bottom: 6,
                })
                .desired_width(f32::INFINITY),
        );
        let icon = egui::Rect::from_center_size(
            field.rect.left_center() + vec2(14., 0.),
            Vec2::splat(16.),
        );
        glyph(
            ui.painter(),
            icon,
            if field.has_focus() {
                palette().accent
            } else {
                palette().muted
            },
            Glyph::Search,
        );
        if !self.tree_filter.is_empty() {
            let clear = egui::Rect::from_center_size(
                field.rect.right_center() - vec2(13., 0.),
                Vec2::splat(22.),
            );
            if ui
                .put(clear, egui::Button::new("×").frame(false))
                .on_hover_text("Сбросить фильтр")
                .clicked()
            {
                self.tree_filter.clear();
                field.request_focus();
            }
        }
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
                let mut action = None;
                let mut open_tab = None;
                let mut open_inner = None;
                let mut tree_command = None;
                let focus_in_tree = self.tree_focus.take();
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
                        s.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                s.enabled(),
                                &entry.name,
                            )
                        });
                        let toggle = query.is_empty() && disclosure(&s, open);
                        let x = r.left() + 4. + (entry.depth.min(6) as f32) * 12.;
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
                        glyph(ui.painter(), icon(25.), palette().accent, Glyph::Folder);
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
                        let x = r.left() + 4. + ((entry.depth + n.depth).min(6) as f32) * 12.;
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
                        } else {
                            ui.painter()
                                .circle_filled(icon.center(), 2., palette().muted);
                        }
                        let off = 21. + n.code.chars().count() as f32 * 7.7;
                        label_at(
                            ui,
                            pos2(x + 17., r.center().y),
                            x + off,
                            &n.code,
                            12.5,
                            true,
                            if selected {
                                palette().accent
                            } else {
                                palette().muted
                            },
                        );
                        label_at(
                            ui,
                            pos2(x + off + 2., r.center().y),
                            r.right() - 4.,
                            &n.name,
                            13.5,
                            n.depth == 0,
                            if selected {
                                palette().accent
                            } else {
                                palette().ink
                            },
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
            });
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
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
                if ui.available_width() > 590. {
                    ui.separator();
                    ui.label(subtle(self.canvas.hint()));
                }
                if ui.available_width() > 156.
                    && let Some(p) = self.canvas.cursor
                {
                    ui.label(subtle(format!("X {:.0}   Y {:.0}", p.x, p.y)));
                }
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
                .show_separator_line(false)
                .frame(
                    Frame::NONE
                        .fill(palette().board)
                        .inner_margin(Margin::symmetric(13, 6)),
                )
                .show(ctx, |ui| self.top(ui));
        }
        TopBottomPanel::top("tools")
            .exact_height(55.)
            .show_separator_line(false)
            .frame(
                Frame::NONE
                    .fill(palette().board)
                    .inner_margin(Margin::symmetric(9, 5)),
            )
            .show(ctx, |ui| self.toolbar(ui));
        TopBottomPanel::bottom("status")
            .exact_height(50.)
            .show_separator_line(false)
            .frame(Frame::NONE.inner_margin(Margin::symmetric(9, 5)))
            .show(ctx, |ui| {
                panel(palette().paper, 10, 5).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        if self.view == View::Diagram {
                            let width = (ui.available_width() - 145.).max(200.);
                            ui.allocate_ui(vec2(width, 26.), |ui| self.status_bar(ui));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("+").on_hover_text("Увеличить").clicked() {
                                    self.canvas.zoom(1.2);
                                }
                                if ui
                                    .add(
                                        Button::new(format!("{:.0} %", self.canvas.scale * 100.))
                                            .frame(false),
                                    )
                                    .on_hover_text("Весь лист")
                                    .clicked()
                                {
                                    self.canvas.fit();
                                }
                                if ui.button("−").on_hover_text("Уменьшить").clicked() {
                                    self.canvas.zoom(1. / 1.2);
                                }
                            });
                        } else {
                            self.status_bar(ui);
                        }
                    });
                });
            });
        if self.view == View::Diagram && self.doc.page().is_some() && self.checks.open {
            self.sheet_issues(ctx);
        }
        let room = ctx.available_rect();
        if self.chat.docked && self.view == View::Diagram {
            quiet_side(
                ctx,
                SidePanel::right("chat-side")
                    .resizable(true)
                    .default_width(430.)
                    .width_range(340. ..=(room.width() * 0.55).max(340.))
                    .show_separator_line(false)
                    .frame(panel(palette().paper, 12, 10).outer_margin(Margin::symmetric(7, 3))),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.label(bold("Чат с ИИ", 17.));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.;
                            if tool(ui, Glyph::Close, "Закрыть чат", false).clicked() {
                                self.chat.docked = false;
                            }
                            if tool(ui, Glyph::Maximize, "Развернуть", false).clicked() {
                                self.switch(View::Chat);
                            }
                            self.chat.chat_actions(ui, &self.prefs);
                        });
                    });
                    ui.separator();
                    self.chat_view(ui);
                },
            );
        }
        self.docked_panes(ctx);
        let margin = if self.view == View::Diagram { 0 } else { 18 };
        egui::CentralPanel::default()
            .frame(if margin == 0 {
                Frame::NONE.fill(palette().board)
            } else {
                panel(palette().paper, margin, margin).outer_margin(4)
            })
            .show(ctx, |ui| match self.view {
                View::Diagram => {
                    self.sheet_tabs(ui);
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

// SidePanel paints its resize line with the parent UI's foreground stroke.
// Keep the resize hit area and cursor, restoring normal strokes for the contents.
fn quiet_side(ctx: &Context, panel: SidePanel, body: impl FnOnce(&mut Ui)) {
    let style = ctx.style();
    ctx.style_mut(|s| {
        s.visuals.widgets.hovered.fg_stroke = egui::Stroke::NONE;
        s.visuals.widgets.active.fg_stroke = egui::Stroke::NONE;
    });
    panel.show(ctx, |ui| {
        ctx.set_style(style.clone());
        ui.set_style(style);
        body(ui);
    });
}
