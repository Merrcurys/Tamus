//! User preferences have a separate lifetime from the RSF document.
//! The dialog works on a draft. It never replaces recents, backup paths,
//! window visibility or the recovery nonce when applying a change.
use super::*;
use assistant::{Connection, Profiles, Setup};
use egui::{
    Align, Layout, Rect as Area, ScrollArea,
    ThemePreference::{self, Dark, Light, System},
    UiBuilder,
};

mod defaults;
mod samples;
pub(super) use defaults::{Options, Tables};

#[derive(Clone, PartialEq)]
struct Saved {
    theme: ThemePreference,
    dark_fallback: bool,
    author: String,
    ramus_keys: bool,
    keep_versions: bool,
    original_sheet: bool,
    grid: bool,
    snap: bool,
    guides: bool,
    options: Options,
}

impl Saved {
    fn read(p: &Preferences) -> Self {
        Self {
            theme: if p.follow_system {
                System
            } else if p.dark {
                Dark
            } else {
                Light
            },
            dark_fallback: p.dark,
            author: p.author.clone(),
            ramus_keys: p.ramus_keys,
            keep_versions: p.keep_versions,
            original_sheet: p.original_sheet,
            grid: p.grid,
            snap: p.snap,
            guides: p.guides,
            options: p.options.clone(),
        }
    }

    fn set(&self, p: &mut Preferences) {
        p.follow_system = self.theme == System;
        p.dark = if p.follow_system {
            self.dark_fallback
        } else {
            self.theme == Dark
        };
        p.author.clone_from(&self.author);
        p.ramus_keys = self.ramus_keys;
        p.keep_versions = self.keep_versions;
        p.original_sheet = self.original_sheet;
        p.grid = self.grid;
        p.snap = self.snap;
        p.guides = self.guides;
        p.options.clone_from(&self.options);
    }
    fn apply(&self, p: &mut Preferences) -> Result<()> {
        ensure!(
            self.options.port == 0 || self.options.port >= 1024,
            "В разделе «Запуск» укажите 0 или порт от 1024 до 65535"
        );
        let before = Self::read(p);
        self.set(p);
        if let Err(e) = p.try_persist() {
            before.set(p);
            return Err(e);
        }
        Ok(())
    }

    fn theme(&mut self, ui: &mut Ui) {
        section(ui, "Тема интерфейса");
        ui.horizontal_wrapped(|ui| {
            for (choice, label, icon) in [
                (System, "Как в системе", Glyph::Display),
                (Light, "Светлая", Glyph::Sun),
                (Dark, "Тёмная", Glyph::Moon),
            ] {
                if command(ui, icon, label, label, palette().ink, self.theme == choice).clicked() {
                    self.theme = choice;
                }
            }
        });
        ui.label(subtle("Тема и сетка действуют только в приложении. Печать и экспорт сохраняют оформление документа."));
    }
    fn general(&mut self, ui: &mut Ui) {
        section(ui, "Новые модели");
        setting(ui, "Автор", 102., |ui| {
            ui.add(
                input(&mut self.author, ui.available_width())
                    .hint_text("Имя в рамке листа")
                    .char_limit(256),
            );
        });
        ui.add_space(16.);
        section(ui, "Сохранение");
        ui.checkbox(
            &mut self.keep_versions,
            "Сохранять предыдущие версии файлов RSF на этом компьютере",
        );
        ui.label(subtle(
            "Настройки действуют на этом компьютере и не записываются в проект.",
        ));
    }
    fn editor(&mut self, ui: &mut Ui) {
        section(ui, "Холст");
        ui.checkbox(&mut self.original_sheet, "Исходный лист с рамкой");
        ui.checkbox(&mut self.grid, "Сетка");
        ui.checkbox(&mut self.snap, "Привязка к сетке");
        ui.checkbox(&mut self.guides, "Направляющие блоков");
        ui.add_space(12.);
        section(ui, "Двойной щелчок по процессу");
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.options.rename_on_double, false, "Декомпозиция");
            ui.selectable_value(&mut self.options.rename_on_double, true, "Переименование");
        });
    }
    fn keys(&mut self, ui: &mut Ui) {
        section(ui, "Клавиши инструментов");
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.ramus_keys, false, "Tamus");
            ui.selectable_value(&mut self.ramus_keys, true, "Классические");
            ui.label(subtle(if self.ramus_keys {
                "Z · X · C · V · B · N"
            } else {
                "V · B · A · L · T · G"
            }));
        });
        ui.add_space(8.);
        for (keys, help) in [
            ("Ctrl+K", "Поиск команд"),
            ("Ctrl+F", "Поиск по модели"),
            ("F2", "Изменить название"),
            ("F6", "Показать путь стрелки"),
            ("F8", "Следующее замечание"),
            ("Shift+F8", "Предыдущее замечание"),
            ("Ctrl+Z", "Отменить"),
            ("Ctrl+P", "Печать"),
        ] {
            ui.horizontal(|ui| {
                ui.add_sized(
                    vec2(118., 22.),
                    egui::Label::new(RichText::new(guide::shortcut(keys)).monospace()),
                );
                ui.label(help);
            });
        }
    }

    fn launch(&mut self, ui: &mut Ui, active: bool) {
        let o = &mut self.options;
        section(ui, "При запуске Tamus");
        ui.checkbox(&mut o.reopen, "Открывать последний файл RSF");
        ui.label(subtle("Если найдены копии для восстановления, сначала откроется начальный экран. Файл, указанный при запуске, всегда имеет приоритет."));
        ui.separator();
        section(ui, "Локальный просмотр в браузере");
        ui.checkbox(
            &mut o.preview_at_start,
            "Запускать сервер просмотра при старте с файлом RSF",
        );
        ui.label(subtle("Только чтение на 127.0.0.1. Любой, кто получит ссылку на этом компьютере, увидит копию диаграмм, таблиц и отчётов без вложений. Браузер сам не откроется."));
        ui.horizontal_wrapped(|ui| {
            ui.label("Порт");
            ui.add(egui::DragValue::new(&mut o.port).range(0..=u16::MAX));
            if ui.button("Автоматически").clicked() {
                o.port = 0;
            }
            ui.label(subtle("0 для свободного порта или 1024–65535"));
        });
        if active {
            ui.label(
                bold(
                    "Сервер уже работает. Порт изменится при следующем запуске.",
                    14.,
                )
                .color(palette().accent),
            );
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Tab {
    General,
    Theme,
    Keys,
    Editor,
    Api,
    Mcp,
    Objects,
    Screen,
    Tables,
    Start,
}
pub(super) struct Form {
    query: String,
    api: Profiles,
    mcp: Option<Connection>,
    setup: Setup,
    old: Saved,
    draft: Saved,
    tab: Tab,
    dark: bool,
    brush: usize,
    sample: Option<Result<egui::TextureHandle>>,
    error: String,
    discard: bool,
}

impl Form {
    fn new(p: &Preferences) -> Self {
        let old = Saved::read(p);
        Self {
            query: String::new(),
            api: Profiles::default(),
            mcp: None,
            setup: Setup::McpInbox,
            draft: old.clone(),
            old,
            tab: Tab::General,
            dark: palette().dark,
            brush: 0,
            sample: None,
            error: String::new(),
            discard: false,
        }
    }
    fn changed(&self) -> bool {
        self.draft != self.old || self.api.changed()
    }
    pub(super) fn guard(&mut self) -> bool {
        self.discard = self.changed();
        self.discard
    }

    fn reset_page(&mut self) {
        let default = Saved::read(&Preferences::default());
        let index = usize::from(self.dark);
        let style = &mut self.draft.options;
        match self.tab {
            Tab::Objects => style.brushes[self.brush] = Default::default(),
            Tab::Tables => style.tables[index] = default.options.tables[index],
            Tab::Screen => {
                style.paper[0] = default.options.paper[0];
                style.smooth = default.options.smooth;
                style.cache = default.options.cache;
                style.secondary = default.options.secondary;
            }
            Tab::Start => {
                style.reopen = false;
                style.preview_at_start = false;
                style.port = 0;
            }
            Tab::General => {
                self.draft.author = default.author;
                self.draft.keep_versions = default.keep_versions;
            }
            Tab::Editor => {
                style.rename_on_double = default.options.rename_on_double;
                self.draft.grid = default.grid;
                self.draft.snap = default.snap;
                self.draft.guides = default.guides;
                self.draft.original_sheet = default.original_sheet;
            }
            Tab::Theme => {
                self.draft.theme = default.theme;
                self.draft.dark_fallback = default.dark_fallback;
            }
            Tab::Keys => self.draft.ramus_keys = default.ramus_keys,
            Tab::Api | Tab::Mcp => (),
        }
        self.sample = None;
    }
}

impl Editor {
    pub(super) fn launch_path(&self, file: Option<PathBuf>) -> Option<PathBuf> {
        file.or_else(|| {
            if !self.prefs.options.reopen || !self.prefs.recovery.is_empty() {
                return None;
            }
            self.prefs
                .recent
                .first()
                .filter(|p| {
                    p.extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("rsf"))
                        && p.is_file()
                })
                .cloned()
        })
    }

    pub(super) fn open_settings(&mut self) {
        self.canvas.stop();
        self.dialog = Some(Dialog::Settings(Box::new(Form::new(&self.prefs))));
    }

    #[cfg(feature = "screenshot")]
    pub(super) fn test_settings(&mut self, view: &str) {
        self.open_settings();
        if let Some(Dialog::Settings(f)) = &mut self.dialog {
            f.tab = match view {
                "settings-block" => {
                    let b = &mut f.draft.options.brushes[0];
                    b.fill = 0xd5e7ff;
                    b.ink = 0x143566;
                    b.font.size = 16;
                    b.font.style = 1;
                    Tab::Objects
                }
                "settings-screen" => Tab::Screen,
                "settings-tables" => {
                    f.draft.options.tables[usize::from(self.prefs.dark)].on = true;
                    Tab::Tables
                }
                "settings-start" => Tab::Start,
                _ => Tab::General,
            };
            f.dark = self.prefs.dark;
        }
    }

    pub(super) fn open_ai_settings(&mut self, setup: Setup) {
        self.open_settings();
        if let Some(Dialog::Settings(f)) = &mut self.dialog {
            f.tab = if setup == Setup::Api {
                Tab::Api
            } else {
                Tab::Mcp
            };
            f.setup = setup;
        }
    }

    fn save_settings(&mut self, f: &mut Form) -> Result<()> {
        let api = f.tab == Tab::Api;
        let old = if api || f.api.changed() {
            ensure!(
                !self.chat.busy(),
                "Сначала дождитесь ответа или отмените запрос в чате."
            );
            let next = f.api.prepare(api)?;
            Some(std::mem::replace(&mut self.prefs.providers, next))
        } else {
            None
        };
        if let Err(e) = f.draft.apply(&mut self.prefs) {
            if let Some(old) = old {
                self.prefs.providers = old;
            }
            return Err(e);
        }
        let archived = old.is_some_and(|old| {
            f.api
                .saved(&mut self.chat, &old, &self.prefs.providers, api)
        });
        self.notify(if archived {
            "Профиль изменён. Прежние черновики доступны в «Чатах проекта» до закрытия проекта."
        } else if self.prefs.dir.is_some() {
            "Настройки сохранены"
        } else {
            "Настройки действуют до выхода из Tamus"
        });
        Ok(())
    }

    pub(super) fn settings_dialog(&mut self, ui: &mut Ui, f: &mut Form) -> bool {
        let screen = ui.ctx().screen_rect().size();
        if f.discard {
            let mut keep = true;
            egui::Frame::NONE.inner_margin(22).show(ui, |ui| {
                ui.heading("Закрыть настройки без сохранения изменений?");
                ui.add_space(12.);
                ui.horizontal(|ui| {
                    if dialog_button(ui, None, "Продолжить правку", true).clicked()
                    {
                        f.discard = false;
                    }
                    if dialog_button(ui, None, "Закрыть без сохранения", false).clicked()
                    {
                        keep = false;
                    }
                });
            });
            return keep;
        }
        let size = vec2(
            (screen.x * 0.69).clamp(836., 1080.),
            (screen.y * 0.77).clamp(606., 774.),
        )
        .min(screen - Vec2::splat(28.));
        ui.set_width(size.x);
        let (_, area) = ui.allocate_space(size);
        let compact = area.width() <= 800. || area.height() < 580.;
        let head = area.top() + if compact { 48. } else { 58. };
        let foot = area.bottom() - if compact { 54. } else { 72. };
        let split = area.left() + (size.x * 0.278).clamp(170., 300.);
        let edge = Stroke::new(1_f32, palette().edge);
        ui.painter().hline(area.x_range(), head, edge);
        ui.painter().hline(area.shrink(16.).x_range(), foot, edge);
        ui.painter().vline(split, head..=foot, edge);
        let left = Layout::left_to_right(Align::Center);
        let down = Layout::top_down(Align::Min);
        let mut pane = |id: &str, rect: Area, layout: Layout| {
            let mut sub = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect).layout(layout));
            sub.shrink_clip_rect(rect);
            sub
        };
        let mut header = pane(
            "header",
            Area::from_min_max(area.min + vec2(23., 0.), pos2(area.right() - 15., head)),
            left,
        );
        if f.header(&mut header) && !f.guard() {
            return false;
        }
        let rail = Area::from_min_max(
            pos2(area.left() + 10., head + 10.),
            pos2(split - 10., foot - 10.),
        );
        let mut nav = pane("categories", rail, down);
        ScrollArea::vertical()
            .id_salt("categories")
            .show(&mut nav, |ui| f.navigation(ui));
        let padx = if compact { 13. } else { 22. };
        let page = Area::from_min_max(
            pos2(split + padx, head + if compact { 9. } else { 16. }),
            pos2(area.right() - padx + 8., foot - 10.),
        );
        let mut body = pane("page", page, down);
        let clean = !f.changed();
        let launch = ScrollArea::vertical()
            .id_salt(("settings", f.tab))
            .auto_shrink([false, false])
            .show(&mut body, |ui| {
                ui.set_width(ui.available_width() - 8.);
                if compact {
                    ui.spacing_mut().item_spacing.y = 4.;
                }
                ui.style_mut()
                    .text_styles
                    .insert(egui::TextStyle::Monospace, FontId::monospace(14.));
                f.content(ui, self, clean)
            })
            .inner;
        if launch {
            return false;
        }
        let rect = Area::from_min_max(pos2(area.left() + 20., foot), area.max - vec2(20., 0.));
        let mut footer = pane("actions", rect, left);
        f.actions(&mut footer, self)
    }
}

impl Tab {
    fn category(self) -> Self {
        match self {
            Self::Objects => Self::Editor,
            Self::Tables | Self::Screen => Self::Theme,
            Self::Start => Self::General,
            t => t,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::General => "Общие",
            Self::Theme => "Внешний вид",
            Self::Editor => "Редактор",
            Self::Keys => "Горячие клавиши",
            Self::Api => "Модели API",
            Self::Mcp => "Агент MCP",
            Self::Objects => "Новые объекты",
            Self::Start => "Запуск",
            Self::Screen => "Экран",
            Self::Tables => "Таблицы и матрицы",
        }
    }
    fn pages(self) -> &'static [(Self, &'static str)] {
        match self.category() {
            Self::General => &[(Self::General, "Основные"), (Self::Start, "Запуск")],
            Self::Theme => &[
                (Self::Theme, "Тема"),
                (Self::Screen, "Экран"),
                (Self::Tables, "Таблицы и матрицы"),
            ],
            Self::Editor => &[(Self::Editor, "Холст"), (Self::Objects, "Новые объекты")],
            _ => &[],
        }
    }
    fn keywords(self) -> &'static str {
        match self {
            Self::General => "автор версии сохранение rsf основные",
            Self::Start => "сервер порт последний файл браузер просмотр",
            Self::Theme => "тема тёмная темная светлая система",
            Self::Screen => "бумага цвет оформление фон сглаживание кэш масштаб dfds",
            Self::Tables => "палитра строки ссылки маркер",
            Self::Editor => {
                "холст сетка сетке сетку сетки привязка направляющие щелчок декомпозиция переименование исходный лист рамка"
            }
            Self::Objects => "заливка блок стрелка работа хранилище сущность шрифт надпись стиль",
            Self::Keys => "инструменты сочетания клавиатура классические",
            Self::Api => {
                "ии ai искусственный интеллект провайдер профиль адрес url ключ модель модели ollama lm studio openai anthropic json"
            }
            Self::Mcp => {
                "ии ai искусственный интеллект сервер агент чат stdio конфигурация папка черновики подключение инструменты json"
            }
        }
    }
}
impl Form {
    fn header(&mut self, ui: &mut Ui) -> bool {
        let (_, r) = ui.allocate_space(Vec2::splat(22.));
        glyph(ui.painter(), r, palette().ink, Glyph::Settings);
        ui.add_space(3.);
        ui.label(bold("Настройки", 19.));
        let width = (ui.max_rect().width() * 0.36).clamp(230., 332.);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let close = tool(ui, Glyph::Close, "Закрыть настройки", false).clicked();
            ui.add_space(9.);
            ui.allocate_ui_with_layout(
                vec2(width, 32.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    search_box(ui, &mut self.query, "Поиск по настройкам", width);
                },
            );
            close
        })
        .inner
    }
    fn select(&mut self, tab: Tab) {
        self.tab = tab;
        self.sample = None;
        self.error.clear();
    }
    fn navigation(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 3.;
        ui.spacing_mut().interact_size.y = if ui.available_height() > 385. {
            37.
        } else {
            32.
        };
        let filter = self.query.trim().to_lowercase();
        let mut found = false;
        for (page, icon) in [
            (Tab::General, Glyph::Settings),
            (Tab::Start, Glyph::Clock),
            (Tab::Theme, Glyph::Display),
            (Tab::Screen, Glyph::Sun),
            (Tab::Tables, Glyph::Matrix),
            (Tab::Editor, Glyph::Code),
            (Tab::Objects, Glyph::Process),
            (Tab::Keys, Glyph::Keyboard),
            (Tab::Api, Glyph::Chip),
            (Tab::Mcp, Glyph::Plug),
        ] {
            if filter.is_empty() {
                if page != page.category() {
                    continue;
                }
                if page == Tab::Api {
                    ui.add_space(5.);
                    ui.separator();
                    ui.add_space(4.);
                    ui.horizontal(|ui| {
                        ui.add_space(7.);
                        ui.add(egui::Label::new(subtle("Искусственный интеллект")).wrap());
                    });
                    ui.add_space(2.);
                }
            } else {
                let text = format!("{} {}", page.name().to_lowercase(), page.keywords());
                if !filter.split_whitespace().all(|word| text.contains(word)) {
                    continue;
                }
            }
            found = true;
            let active = if filter.is_empty() {
                self.tab.category() == page
            } else {
                self.tab == page
            };
            if nav_item(ui, icon, page.name(), active)
                .on_hover_text(page.name())
                .clicked()
            {
                self.select(page);
            }
        }
        if !found {
            ui.label(subtle("Ничего не найдено"));
        }
    }
    fn content(&mut self, ui: &mut Ui, editor: &mut Editor, clean: bool) -> bool {
        match self.tab {
            Tab::Api => self.api.show(ui, &editor.chat, &editor.prefs),
            Tab::Mcp => {
                let connection = self
                    .mcp
                    .get_or_insert_with(|| Connection::new(self.setup == Setup::McpChat, editor));
                return connection.show(ui, editor, clean);
            }
            page => {
                ui.heading(page.category().name());
                ui.add_space(7.);
                ui.horizontal_wrapped(|ui| {
                    for &(p, name) in page.pages() {
                        if tab(ui, name, None, p == page).clicked() {
                            self.select(p);
                        }
                    }
                });
                ui.separator();
                ui.add_space(9.);
                match self.tab {
                    Tab::General => self.draft.general(ui),
                    Tab::Theme => self.draft.theme(ui),
                    Tab::Keys => self.draft.keys(ui),
                    Tab::Editor => self.draft.editor(ui),
                    Tab::Objects | Tab::Screen => self.appearance(ui),
                    Tab::Tables => self.tables(ui),
                    Tab::Start => self.draft.launch(ui, editor.preview.is_some()),
                    _ => unreachable!(),
                }
            }
        }
        false
    }
    fn actions(&mut self, ui: &mut Ui, editor: &mut Editor) -> bool {
        let clean = !self.changed();
        let mcp = self.tab == Tab::Mcp;
        let mut close = false;
        if !self.error.is_empty() {
            let error = self.error.clone();
            let width = (ui.available_width() - if mcp { 402. } else { 310. }).max(108.);
            ui.allocate_ui_with_layout(
                vec2(width, ui.available_height()),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add(egui::Label::new(RichText::new(&error).color(palette().danger)).wrap())
                        .on_hover_text(error);
                },
            );
        } else if mcp {
            if let Some(connection) = &mut self.mcp {
                close = connection.footer(ui, editor, clean);
            }
        } else if self.tab == Tab::Api {
            self.api.footer(ui);
        } else if ui
            .button(match self.tab {
                Tab::Objects => "Сбросить этот стиль",
                Tab::Tables => "Сбросить эту палитру",
                _ => "Сбросить раздел",
            })
            .clicked()
        {
            self.reset_page();
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 12.;
            if mcp && clean {
                if let Some(connection) = &mut self.mcp {
                    connection.copy(ui);
                }
                close |= dialog_button(ui, None, "Закрыть", false).clicked();
            } else {
                let label = if self.tab == Tab::Api {
                    "Сохранить профиль"
                } else {
                    "Применить"
                };
                if dialog_button(ui, None, label, true)
                    .on_hover_text(guide::shortcut("Ctrl+Enter"))
                    .clicked()
                    || ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter))
                {
                    match editor.save_settings(self) {
                        Ok(()) => {
                            close = true;
                            ui.ctx().request_repaint();
                        }
                        Err(e) => self.error = format!("{e:#}"),
                    }
                }
                close |= dialog_button(ui, None, "Отмена", false).clicked();
            }
        });
        !close
    }
}
#[cfg(test)]
mod tests;
