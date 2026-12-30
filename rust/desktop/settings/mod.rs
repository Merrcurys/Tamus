//! User preferences have a separate lifetime from the RSF document.
//! The dialog works on a draft. It never replaces recents, backup paths,
//! window visibility or the recovery nonce when applying a change.
use super::*;
use egui::ThemePreference::{self, Dark, Light, System};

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

    fn general(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Тема");
            for (choice, label) in [
                (System, "Как в системе"),
                (Light, "Светлая"),
                (Dark, "Тёмная"),
            ] {
                ui.selectable_value(&mut self.theme, choice, label);
            }
        });
        ui.horizontal(|ui| {
            ui.label("Автор новых моделей");
            ui.add(
                egui::TextEdit::singleline(&mut self.author)
                    .desired_width(315.)
                    .hint_text("Имя в рамке листа")
                    .char_limit(256),
            );
        });
        ui.checkbox(
            &mut self.keep_versions,
            "Сохранять предыдущие версии файлов RSF на этом компьютере",
        );
        section(ui, "Редактор");
        ui.horizontal_wrapped(|ui| {
            ui.label("Клавиши инструментов");
            ui.selectable_value(&mut self.ramus_keys, false, "Tamus");
            ui.selectable_value(&mut self.ramus_keys, true, "Классические");
            ui.label(subtle(if self.ramus_keys {
                "Z · X · C · V · B · N"
            } else {
                "V · B · A · L · T · G"
            }));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Двойной щелчок по процессу");
            ui.selectable_value(&mut self.options.rename_on_double, false, "Декомпозиция");
            ui.selectable_value(&mut self.options.rename_on_double, true, "Переименование");
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.grid, "Сетка");
            ui.checkbox(&mut self.snap, "Привязка к сетке");
            ui.checkbox(&mut self.guides, "Направляющие блоков");
        });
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
    Objects,
    Screen,
    Tables,
    Start,
}
pub(super) struct Form {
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
    pub(super) fn guard(&mut self) -> bool {
        self.discard = self.draft != self.old;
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
                style.rename_on_double = default.options.rename_on_double;
                self.draft = Saved {
                    options: style.clone(),
                    ..default
                };
            }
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

    pub(super) fn settings_dialog(&mut self, ui: &mut Ui, f: &mut Form) -> bool {
        let screen = ui.ctx().screen_rect();
        let width = (screen.width() - 80.).clamp(556., 770.);
        ui.set_width(width);
        ui.horizontal(|ui| {
            ui.heading("Настройки Tamus");
            ui.label(subtle("Только на этом компьютере"));
        });
        let mut close = false;
        if f.discard {
            ui.label("Закрыть настройки без сохранения изменений?");
            ui.horizontal(|ui| {
                if primary(ui, "Продолжить правку").clicked() {
                    f.discard = false;
                }
                close = ui.button("Закрыть без сохранения").clicked();
            });
            return !close;
        }
        ui.horizontal_wrapped(|ui| {
            for (tab, label) in [
                (Tab::General, "Основные"),
                (Tab::Objects, "Новые объекты"),
                (Tab::Screen, "Экран"),
                (Tab::Tables, "Таблицы и матрицы"),
                (Tab::Start, "Запуск"),
            ] {
                if ui.selectable_value(&mut f.tab, tab, label).changed() {
                    f.sample = None;
                }
            }
        });
        ui.separator();
        let height = (screen.height() - 202.).clamp(190., 345.);
        egui::ScrollArea::vertical()
            .id_salt(("settings", f.tab))
            .max_height(height)
            .show(ui, |ui| {
                ui.set_min_height(height.min(298.));
                match f.tab {
                    Tab::General => f.draft.general(ui),
                    Tab::Objects | Tab::Screen => f.appearance(ui),
                    Tab::Tables => f.tables(ui),
                    Tab::Start => f.draft.launch(ui, self.preview.is_some()),
                }
            });
        if !f.error.is_empty() {
            ui.colored_label(palette().danger, &f.error);
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if primary(ui, "Применить").clicked()
                || ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter))
            {
                match f.draft.apply(&mut self.prefs) {
                    Ok(()) => {
                        self.notify(if self.prefs.dir.is_some() {
                            "Настройки сохранены"
                        } else {
                            "Настройки действуют до выхода из Tamus"
                        });
                        ui.ctx().request_repaint();
                        close = true;
                    }
                    Err(e) => f.error = format!("{e:#}"),
                }
            }
            if ui.button("Отмена").clicked() {
                close = true;
            }
            if ui
                .button(match f.tab {
                    Tab::Objects => "Сбросить этот стиль",
                    Tab::Tables => "Сбросить эту палитру",
                    _ => "Сбросить раздел",
                })
                .clicked()
            {
                f.reset_page();
                f.error.clear();
            }
            ui.label(subtle(guide::shortcut("Ctrl+Enter")));
        });
        !close
    }
}
#[cfg(test)]
mod tests;
