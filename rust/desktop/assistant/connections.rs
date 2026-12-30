//! Both configurations start the installed CLI over stdio. The inbox has
//! no project argument. A chat channel is private to the current editor.
use super::*;
use tamus::assistant::{Proposal, output_directory};

struct Config {
    command: String,
    folder: String,
    json: String,
}

fn quoted(path: &str) -> String {
    if path
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_.:/\\".contains(&b))
    {
        return path.into();
    }
    #[cfg(windows)]
    return format!("\"{path}\"");
    #[cfg(not(windows))]
    format!("'{}'", path.replace('\'', "'\\''"))
}

fn config(dir: &Path, live: bool) -> Result<Config> {
    let path = std::env::current_exe()?;
    #[cfg(windows)]
    let path = if cfg!(feature = "windowed") {
        let cli = path.with_file_name("tamus-cli.exe");
        ensure!(
            cli.is_file(),
            "Для MCP установите tamus-cli.exe рядом с Tamus.exe"
        );
        cli
    } else {
        path
    };
    let flag = if live { "--channel" } else { "--output-dir" };
    let executable = path
        .to_str()
        .context("Путь к приложению должен быть в UTF-8")?;
    let absolute = std::path::absolute(dir)?;
    let folder = absolute
        .to_str()
        .context("Путь к папке должен быть в UTF-8")?;
    let value = serde_json::json!({"mcpServers":{"tamus":{
        "command":executable,"args":["mcp",flag,folder]
    }}});
    Ok(Config {
        command: format!("{} mcp {flag} {}", quoted(executable), quoted(folder)),
        folder: folder.to_owned(),
        json: serde_json::to_string_pretty(&value)?,
    })
}

fn inbox(prefs: &Preferences) -> Result<PathBuf> {
    output_directory(prefs.dir.as_ref().map(|dir| dir.join("mcp")))
}

impl Chat {
    fn channel_path(&mut self, prefs: &Preferences) -> Result<&Path> {
        if self.channel.is_none() {
            let channel = inbox(prefs)
                .and_then(|dir| Channel::new(&dir))
                .or_else(|_| Channel::new(&std::env::temp_dir()))
                .context("Не удалось создать канал чата")?;
            self.channel = Some(channel);
        }
        Ok(self.channel.as_ref().unwrap().path())
    }
    pub(super) fn connect(&mut self, prefs: &Preferences) {
        self.error = self.channel_path(prefs).err().map(|e| format!("{e:#}"));
        self.setup = Some(Setup::McpChat);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Setup,
    Tools,
    Inbox,
}

pub(in crate::desktop) struct Connection {
    tab: Page,
    live: bool,
    config: Result<Config>,
    expanded: bool,
    copied: bool,
    proposals: Vec<(Proposal, Option<String>)>,
    issue: Option<String>,
    invalid: Option<(usize, String)>,
}

fn copy_field(ui: &mut Ui, icon: Glyph, value: &str, help: &str, folder: bool) {
    let c = palette();
    let width = (ui.available_width() - 78.).max(40.);
    let mut job =
        egui::text::LayoutJob::simple(value.to_owned(), FontId::monospace(13.), c.ink, width);
    job.wrap.max_rows = 3;
    let label = ui.painter().layout_job(job);
    let (r, hit) = ui.allocate_exact_size(
        vec2(ui.available_width(), (label.size().y + 13.).max(32.)),
        egui::Sense::click(),
    );
    hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, hit.enabled(), help));
    let hot = hit.hovered() || hit.has_focus();
    ui.painter().rect(
        r,
        5.,
        c.base,
        Stroke::new(1_f32, if hot { c.accent } else { c.edge }),
        StrokeKind::Inside,
    );
    let at = r.left_center() + vec2(11., 0.);
    glyph(
        ui.painter(),
        egui::Rect::from_center_size(at + vec2(9., 0.), Vec2::splat(18.)),
        if folder { c.amber } else { c.ink },
        icon,
    );
    ui.painter()
        .galley(at + vec2(28., -label.size().y * 0.5), label, c.ink);
    let copied = hit.clicked();
    if copied {
        ui.ctx().copy_text(value.to_owned());
    }
    let phase = ui.ctx().animate_bool(hit.id.with("copied"), copied);
    glyph(
        ui.painter(),
        egui::Rect::from_center_size(r.right_center() - vec2(19., 0.), Vec2::splat(16.)),
        if hot { c.accent } else { c.ink },
        if phase > 0. {
            Glyph::Check
        } else {
            Glyph::Copy
        },
    );
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("{help}\n{value}"));
}

impl Connection {
    pub(in crate::desktop) fn new(live: bool, editor: &mut Editor) -> Self {
        let dir = inbox(&editor.prefs);
        let config = if live {
            editor
                .chat
                .channel_path(&editor.prefs)
                .and_then(|d| config(d, true))
        } else {
            dir.and_then(|d| config(&d, false))
        };
        let mut connection = Self {
            tab: Page::Setup,
            live,
            config,
            expanded: false,
            copied: false,
            proposals: vec![],
            issue: None,
            invalid: None,
        };
        connection.refresh(&editor.prefs);
        connection
    }
    fn refresh(&mut self, prefs: &Preferences) {
        self.invalid = None;
        self.issue = None;
        match inbox(prefs).and_then(|dir| Proposal::list(&dir).map(|list| (dir, list))) {
            Ok((dir, list)) => {
                self.proposals = list
                    .into_iter()
                    .map(|p| {
                        let caption = if self.tab == Page::Inbox {
                            p.caption(&dir).ok()
                        } else {
                            None
                        };
                        (p, caption)
                    })
                    .collect();
            }
            Err(e) => {
                self.proposals.clear();
                self.issue = Some(format!("Не удалось прочитать папку черновиков. {e:#}"));
            }
        }
    }
    pub(in crate::desktop) fn show(
        &mut self,
        ui: &mut Ui,
        editor: &mut Editor,
        clean: bool,
    ) -> bool {
        ui.horizontal(|ui| {
            ui.set_height(34.);
            ui.heading("Агент MCP");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(subtle("stdio"));
                let (_, r) = ui.allocate_space(Vec2::splat(18.));
                glyph(ui.painter(), r, palette().ink, Glyph::Terminal);
            });
        });
        ui.add_space(3.);
        settings_tabs(ui, |ui| {
            for (page, name, icon) in [
                (Page::Setup, "Подключение", Glyph::Plug),
                (Page::Tools, "Инструменты", Glyph::Sliders),
                (Page::Inbox, "Черновики", Glyph::File),
            ] {
                if tab(ui, name, Some(icon), self.tab == page).clicked() {
                    self.tab = page;
                    if page == Page::Inbox {
                        self.refresh(&editor.prefs);
                    }
                }
            }
            if !self.proposals.is_empty() {
                let (_, r) = ui.allocate_space(vec2(21., 19.));
                ui.painter().rect_filled(r, 5., palette().primary);
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    self.proposals.len(),
                    FontId::proportional(12.),
                    Color::WHITE,
                );
            }
        });
        match self.tab {
            Page::Setup => self.setup(ui, editor),
            Page::Tools => self.tools(ui),
            Page::Inbox => return self.proposals(ui, editor, clean),
        }
        false
    }
    fn setup(&mut self, ui: &mut Ui, editor: &mut Editor) {
        ui.label(if self.live {
            "Внешний агент получает сообщения из чата Tamus. Канал действует до закрытия проекта."
        } else {
            "Внешний агент запускает Tamus и передаёт черновики в редактор."
        });
        let short = ui.ctx().screen_rect().height() < 660.;
        ui.add_space(if short { 4. } else { 10. });
        let col = (ui.available_width() * 0.26).clamp(150., 176.);
        ui.spacing_mut().item_spacing.y = if short { 6. } else { 11. };
        ui.spacing_mut().interact_size.y = 30.;
        setting(ui, "Сервер", col, |ui| {
            let mut live = self.live;
            egui::ComboBox::from_id_salt("mcp-kind")
                .width(ui.available_width())
                .truncate()
                .selected_text(if live {
                    "tamus  ·  Чат с агентом"
                } else {
                    "tamus  ·  Папка черновиков"
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut live, false, "tamus  ·  Папка черновиков");
                    ui.selectable_value(&mut live, true, "tamus  ·  Чат с агентом");
                });
            if live != self.live {
                *self = Self::new(live, editor);
            }
        });
        let config = match &self.config {
            Ok(c) => c,
            Err(e) => {
                ui.colored_label(palette().danger, format!("{e:#}"));
                return;
            }
        };
        setting(ui, "Команда", col, |ui| {
            copy_field(
                ui,
                Glyph::Terminal,
                &config.command,
                "Скопировать команду",
                false,
            )
        });
        setting(
            ui,
            if self.live {
                "Канал чата"
            } else {
                "Папка черновиков"
            },
            col,
            |ui| {
                copy_field(
                    ui,
                    Glyph::FolderClosed,
                    &config.folder,
                    "Скопировать путь к папке",
                    true,
                )
            },
        );
        ui.add_space(7.);
        let c = palette();
        let panel = Frame::NONE
            .inner_margin(egui::Margin::symmetric(14, 12))
            .corner_radius(6.)
            .stroke(Stroke::new(1_f32, c.edge));
        panel.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 7.;
            ui.horizontal(|ui| {
                let (_, r) = ui.allocate_space(Vec2::splat(18.));
                glyph(ui.painter(), r, c.ink, Glyph::Code);
                ui.label(bold("Конфигурация клиента", 14.));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (_, r) = ui.allocate_space(Vec2::splat(15.));
                    let icon = if self.expanded {
                        Glyph::Collapse
                    } else {
                        Glyph::Chevron
                    };
                    glyph(ui.painter(), r, c.accent, icon);
                    let label = if self.expanded {
                        "Скрыть JSON"
                    } else {
                        "Показать JSON"
                    };
                    let link = ui.link(label);
                    let arrow = ui.interact(r, link.id.with("arrow"), egui::Sense::click());
                    if link.union(arrow).clicked() {
                        self.expanded = !self.expanded;
                    }
                });
            });
            ui.separator();
            if self.expanded {
                let code = RichText::new(&config.json).monospace().size(12.);
                ui.add(egui::Label::new(code).wrap().selectable(true));
                ui.separator();
            }
            ui.label("1.   Добавьте сервер в mcpServers вашего клиента.");
            ui.label("2.   Перезапустите подключение в клиенте.");
            if self.live {
                ui.label(concat!(
                    "3.   Отправьте сообщение в Tamus. Попросите агента вызвать ",
                    "get_chat_request и вернуть результат через reply_chat."
                ));
            }
        });
        ui.horizontal(|ui| {
            let (_, r) = ui.allocate_space(Vec2::splat(16.));
            glyph(ui.painter(), r, c.muted, Glyph::Lock);
            ui.label(subtle(if self.live {
                "Содержимое схемы доступно только с разрешения в чате."
            } else {
                "Сервер работает локально через stdio."
            }));
        });
    }
    fn tools(&self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 8.;
        ui.label("Агент работает с отдельной копией. Только вы можете добавить результат в открытый проект.");
        let describe = |ui: &mut Ui, name: &str, body: &str| {
            ui.separator();
            ui.label(RichText::new(name).monospace().color(palette().accent));
            ui.label(body);
        };
        describe(
            ui,
            "preview_diagram",
            "Строит и проверяет план в памяти без записи файлов.",
        );
        if self.live {
            describe(
                ui,
                "get_chat_request",
                "Получает сообщение и доступ к черновику. Доступ к копии проекта требует отдельного разрешения в чате.",
            );
            describe(
                ui,
                "create_diagram",
                "Готовит новую модель IDEF0 или DFD в текущем черновике.",
            );
            describe(
                ui,
                "reply_chat",
                "Передаёт ответ и изменения для просмотра в Tamus.",
            );
        } else {
            describe(
                ui,
                "propose_diagram",
                "Помещает план новой модели во входящие черновики.",
            );
            describe(
                ui,
                "create_diagram",
                "Создаёт отдельный .tamus или файл Ramus .rsf при выборе format = \"rsf\".",
            );
            describe(
                ui,
                "propose_changes",
                "Передаёт сделанные в сеансе правки в папку черновиков.",
            );
            describe(
                ui,
                "save_project",
                "Сохраняет копию в новом файле без перезаписи существующих.",
            );
        }
        describe(
            ui,
            "inspect_diagram",
            "Показывает элементы и связи листа рабочей копии.",
        );
        ui.label(subtle(
            "Полный список команд доступен в MCP-клиенте через tools/list.",
        ));
    }
    fn proposals(&mut self, ui: &mut Ui, editor: &mut Editor, clean: bool) -> bool {
        ui.horizontal(|ui| {
            ui.label(bold("Входящие черновики", 15.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if dialog_button(ui, Some(Glyph::Refresh), "Обновить список", false).clicked()
                {
                    self.refresh(&editor.prefs);
                }
            });
        });
        if let Some(error) = &self.issue {
            ui.colored_label(palette().danger, error);
        } else if self.proposals.is_empty() {
            ui.label("Черновиков пока нет.");
            ui.label(subtle("Подключите сервер в режиме «Папка черновиков» и вызовите propose_diagram в клиенте."));
        } else {
            ui.label(subtle("Последние 50 предложений из папки черновиков. Файлы остаются на диске после просмотра."));
        }
        if !clean {
            ui.label("Сначала сохраните или отмените изменения настроек.");
        }
        if editor.chat.busy() {
            ui.label("Дождитесь ответа или отмените запрос в чате.");
        }
        for (i, (p, caption)) in self.proposals.iter().enumerate() {
            ui.separator();
            let open = ui
                .horizontal(|ui| {
                    let time = chrono::DateTime::<chrono::Local>::from(p.modified);
                    let (_, icon) = ui.allocate_space(Vec2::splat(18.));
                    let c = palette();
                    glyph(ui.painter(), icon, c.amber, Glyph::File);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let open = ui
                            .add_enabled(
                                clean && !editor.chat.busy(),
                                egui::Button::new("Предпросмотр"),
                            )
                            .clicked();
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 3.;
                            let heading = match caption {
                                Some(text) => bold(text, 14.),
                                None => bold("Проверьте файл черновика", 14.).color(c.amber),
                            };
                            let detail = format!("{} · {}", time.format("%d.%m.%Y %H:%M"), p.file);
                            ui.add(egui::Label::new(heading).truncate())
                                .on_hover_text(caption.as_ref().unwrap_or(&p.file));
                            ui.add(egui::Label::new(subtle(&detail)).truncate())
                                .on_hover_text(detail);
                        });
                        open
                    })
                    .inner
                })
                .inner;
            if open {
                match inbox(&editor.prefs).and_then(|dir| p.workspace(&dir, editor.project())) {
                    Ok(w) => {
                        let mut review = Review::new(w);
                        review.from_inbox = true;
                        editor.chat.fresh(Source::Mcp, None);
                        editor.chat.review = Some(review);
                        editor.chat.show_draft();
                        editor.switch(View::Diagram);
                        editor.board.assistant = true;
                        editor.board.focus = false;
                        editor.set_side(true, true);
                        return true;
                    }
                    Err(e) => {
                        self.invalid = Some((i, format!("Не удалось открыть черновик. {e:#}")))
                    }
                }
            }
            if let Some((index, error)) = &self.invalid
                && *index == i
            {
                ui.colored_label(palette().danger, error);
            }
        }
        false
    }
    pub(in crate::desktop) fn footer(
        &mut self,
        ui: &mut Ui,
        editor: &mut Editor,
        clean: bool,
    ) -> bool {
        if self.live && clean && self.config.is_ok() {
            if ui
                .add_enabled(!editor.chat.busy(), egui::Button::new("Перейти в чат"))
                .clicked()
            {
                editor.chat.change_source(Source::Mcp);
                editor.chat.focus = true;
                editor.switch(View::Chat);
                return true;
            }
        } else if self.copied {
            ui.colored_label(palette().success, "Скопировано");
        }
        false
    }
    pub(in crate::desktop) fn copy(&mut self, ui: &mut Ui) {
        if let Ok(config) = &self.config {
            let label = if self.copied && self.live {
                "Конфигурация скопирована"
            } else {
                "Скопировать конфигурацию"
            };
            if dialog_button(ui, Some(Glyph::Copy), label, true).clicked() {
                ui.ctx().copy_text(config.json.clone());
                self.copied = true;
            }
        }
    }
}
