use super::*;

pub(super) fn usage_label(u: Usage) -> String {
    if u.reports == 0 {
        if u.requests == 0 {
            "Токены  0".into()
        } else {
            "Провайдер не сообщил расход".into()
        }
    } else {
        format!(
            "Токены  {}{}   ·   вход {}   выход {}",
            if u.reports < u.requests { "≥ " } else { "" },
            u.total(),
            u.input,
            u.output
        )
    }
}

use review::ResponseAction;

fn question(ui: &mut Ui, text: &str) {
    let c = palette();
    let w = ui.available_width();
    let width = (w * 0.78).max((w - 48.).min(280.)).min(510.);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        ui.add_space((w - width).max(0.));
        Frame::NONE
            .fill(if c.dark {
                c.edge.gamma_multiply(0.38)
            } else {
                c.board
            })
            .stroke(Stroke::new(1_f32, c.edge))
            .inner_margin(egui::Margin::symmetric(13, 10))
            .corner_radius(12)
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width((width - 28.).max(40.));
                    let hit = ui.add(
                        egui::Label::new(RichText::new(text).size(15.))
                            .selectable(true)
                            .wrap(),
                    );
                    hit.context_menu(|ui| {
                        if ui.button("Копировать").clicked() {
                            ui.ctx().copy_text(text.to_owned());
                            ui.close();
                        }
                    });
                });
            });
    });
}

fn answer_title(ui: &mut Ui, label: &str) {
    ui.horizontal(|ui| {
        let (_, rect) = ui.allocate_space(Vec2::splat(22.));
        glyph(ui.painter(), rect, palette().accent, Glyph::Logo);
        ui.label(bold("Tamus", 16.)).on_hover_text(label);
    });
}

fn send_button(ui: &mut Ui, editing: bool) -> egui::Response {
    let name = if editing {
        "Отправить уточнение"
    } else {
        "Отправить"
    };
    let (r, hit) = ui.allocate_exact_size(Vec2::splat(32.), egui::Sense::click());
    hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, hit.enabled(), name));
    ui.painter().circle_filled(
        r.center(),
        15.5,
        if hit.hovered() || hit.has_focus() {
            palette().accent
        } else {
            palette().primary
        },
    );
    glyph(ui.painter(), r.shrink(5.), Color::WHITE, Glyph::Send);
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("{name}  ·  Enter"))
}

fn statistics(ui: &mut Ui, label: &str, usage: Usage, calls: usize, compact: bool) {
    if usage.requests == 0 {
        return;
    }
    let summary = usage_label(usage);
    let reasoning = format!("Токены рассуждения  {}", usage.reasoning);
    let actions = format!("Вызовы функций  {calls}");
    let caption = if compact && usage.reports > 0 {
        let prefix = if usage.reports < usage.requests {
            "≥ "
        } else {
            ""
        };
        format!("Токены  {prefix}{}", usage.total())
    } else {
        summary.clone()
    };
    ui.add(egui::Label::new(subtle(caption)).truncate())
        .on_hover_text(format!("{label}\n{summary}\n{reasoning}\n{actions}"));
    if !compact {
        ui.horizontal_wrapped(|ui| {
            if usage.reasoning > 0 {
                ui.label(subtle(reasoning));
            }
            if calls > 0 {
                ui.label(subtle(actions));
            }
        });
    }
}
impl Chat {
    pub(in crate::desktop) fn header(&mut self, ui: &mut Ui, prefs: &Preferences) {
        let w = ui.available_width();
        let unlocked = !self.busy();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let api = self.active.source == Source::Api;
            let name = if api {
                "Провайдеры"
            } else {
                "Подключение MCP"
            };
            if w > 95.
                && ui
                    .add_enabled_ui(unlocked, |ui| tool(ui, Glyph::Settings, name, false))
                    .inner
                    .clicked()
            {
                if api {
                    self.setup = Some(Setup::Api);
                } else {
                    self.connect(prefs);
                }
            }
            if w > 62. {
                let history = tool(ui, Glyph::History, "Чаты проекта", false);
                egui::Popup::menu(&history).show(|ui| {
                    ui.set_width(268.);
                    self.sidebar(ui);
                });
            }
            if w >= 31.
                && ui
                    .add_enabled_ui(unlocked, |ui| tool(ui, Glyph::Plus, "Новый чат", false))
                    .inner
                    .clicked()
            {
                self.fresh(self.active.source, self.active.choice.clone());
            }
        });
    }

    fn welcome(&mut self, ui: &mut Ui, prefs: &Preferences) {
        let api = self.active.source == Source::Api;
        ui.horizontal(|ui| {
            if tab(ui, "Модели API", Some(Glyph::Chip), api).clicked() {
                self.change_source(Source::Api);
            }
            if tab(ui, "Агент MCP", Some(Glyph::Terminal), !api).clicked() {
                self.change_source(Source::Mcp);
            }
        });
        ui.separator();
        ui.add_space(12.);
        answer_title(ui, "Ассистент Tamus");
        if api {
            ui.label("Опишите процесс. Проверьте черновик на схеме и добавьте его в проект, когда будете готовы.");
            if self.active.choice.is_none() && primary(ui, "Подключить провайдера").clicked()
            {
                self.setup = Some(Setup::Api);
            }
        } else {
            ui.label("Подключите внешний агент через stdio. Передайте запрос командой get_chat_request, ответ верните через reply_chat.");
            if primary(ui, "Настроить MCP").clicked() {
                self.connect(prefs);
            }
        }
        ui.add_space(12.);
        section(ui, "Примеры запросов");
        let examples = [
            (
                Glyph::Process,
                "Новая IDEF0",
                "Построй IDEF0 для обработки заказа. Покажи вход, управление, выход и механизм. Декомпозируй процесс на три работы.",
            ),
            (
                Glyph::Forward,
                "Потоки данных",
                "Создай DFD для библиотеки. Покажи читателя, выдачу книг и каталог.",
            ),
        ];
        let edit = self.active.shared().then_some((
            Glyph::File,
            "Правка листа",
            "На текущем листе измени формат на A3 и предложи единый стиль блоков и стрелок.",
        ));
        for (g, title, prompt) in examples.into_iter().chain(edit) {
            if theme::action(ui, g, title, "")
                .on_hover_text(prompt)
                .clicked()
            {
                self.active.input = prompt.into();
                self.focus = true;
            }
        }
        ui.add_space(8.);
        ui.label(subtle("Чаты хранятся до закрытия проекта. Проверьте, что в сообщении нет секретов и локальных путей."));
    }

    fn choose_model(&mut self, ui: &mut Ui, prefs: &Preferences) {
        let profiles = &prefs.providers;
        let mut choice = self.active.choice.clone();
        let api = self.active.source == Source::Api;
        let mut source = self.active.source;
        let name = if api {
            choice
                .as_ref()
                .and_then(|c| c.resolve(profiles))
                .map(|(p, m)| {
                    format!(
                        "{} · {}{}",
                        p.name,
                        m.id,
                        if m.reasoning {
                            " · Рассуждение"
                        } else {
                            ""
                        }
                    )
                })
                .unwrap_or_else(|| "Выбрать модель".to_string())
        } else {
            "Агент MCP".to_string()
        };
        let width = (ui.available_width() - 4.).clamp(60., 285.);
        egui::ComboBox::from_id_salt("chat-model")
            .selected_text(&name)
            .width(width)
            .truncate()
            .show_ui(ui, |ui| {
                ui.set_max_width(380.);
                for p in profiles {
                    if !p.models.iter().any(|m| m.enabled) {
                        continue;
                    }
                    ui.label(subtle(&p.name));
                    for m in p.models.iter().filter(|m| m.enabled) {
                        let label = if m.reasoning {
                            format!("{} · Рассуждение", m.id)
                        } else {
                            m.id.clone()
                        };
                        if ui
                            .selectable_label(api && choice == Some(Choice::new(p, m)), label)
                            .clicked()
                        {
                            choice = Some(Choice::new(p, m));
                            source = Source::Api;
                            ui.close();
                        }
                    }
                }
                ui.separator();
                if ui.selectable_label(!api, "Агент MCP").clicked() {
                    source = Source::Mcp;
                    ui.close();
                }
                if ui.button("Настроить модели…").clicked() {
                    self.setup = Some(Setup::Api);
                    ui.close();
                }
                if ui.button("Подключение MCP").clicked() {
                    self.connect(prefs);
                    ui.close();
                }
            })
            .response
            .on_hover_text(name);
        if source != self.active.source {
            self.change_source(source);
        }
        if source == Source::Api && choice != self.active.choice {
            self.switch_provider(choice);
        }
    }

    fn consent(&mut self, ui: &mut Ui, editor: &Editor) {
        if self.active.source == Source::Api
            && self
                .active
                .choice
                .as_ref()
                .and_then(|c| c.resolve(&editor.prefs.providers))
                .is_some_and(|(p, _)| p.json_only)
        {
            ui.label(subtle("JSON · изолированный черновик"));
            return;
        }
        let mut share = self.active.shared();
        let change = ui
            .add_enabled(
                editor.doc.page().is_some() && !self.locked(),
                egui::Checkbox::new(&mut share, "Доступ к проекту"),
            )
            .on_disabled_hover_text("Откройте диаграмму и завершите текущую операцию.")
            .on_hover_text("Разрешает читать и изменять копию диаграмм и рамок, включая ФИО. Данные листов могут попасть к провайдеру. Исходный файл остаётся у вас.")
            .changed();
        if change {
            self.set_access(share);
        }
        if self.active.access == Access::Revoked {
            ui.label(subtle("Только просмотр"));
        } else if self.active.shared() {
            ui.label(subtle("Разрешена работа с копией").color(palette().amber));
        } else if ui.available_width() > 112. {
            ui.label(subtle("Только черновик"));
        }
    }

    fn compose(&mut self, ui: &mut Ui, editor: &Editor) {
        if self.active.access == Access::Archived {
            ui.label(subtle("Профиль изменён или удалён. Архив доступен только на этом устройстве до закрытия проекта."));
            if dialog_button(ui, Some(Glyph::Plus), "Новый чат", false).clicked() {
                self.fresh(Source::Api, Choice::first(&editor.prefs.providers));
            }
            return;
        }
        let api = self.active.source == Source::Api;
        let ready = if api {
            self.active
                .choice
                .as_ref()
                .is_some_and(|c| c.resolve(&editor.prefs.providers).is_some())
        } else {
            self.channel.is_some()
        };
        let locked = self.locked();
        let mut send = false;
        if !locked || self.active.shared() {
            ui.horizontal_wrapped(|ui| self.consent(ui, editor));
        }
        if self.active.access == Access::Revoked {
            ui.label(subtle(
                "Доступ отозван. Для продолжения снова разрешите доступ или начните новый чат.",
            ));
        }
        let can_message = self.can_message();
        let c = palette();
        // Keep undo, caret and selection local to the current conversation.
        let id = ui.make_persistent_id(("chat-composer", self.active.id));
        let has_focus = ui.memory(|m| m.has_focus(id));
        if has_focus && can_message {
            send = ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, Key::Enter)
                    || i.consume_key(egui::Modifiers::COMMAND, Key::Enter)
            });
        }
        let field = Frame::NONE
            .fill(c.base)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .stroke(Stroke::new(
                1_f32,
                if has_focus { c.accent } else { c.edge },
            ))
            .corner_radius(10);
        field.show(ui, |ui| {
            ui.set_width(ui.available_width());
            let edit = TextEdit::multiline(&mut self.active.input)
                .id(id)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .char_limit(24_000)
                .frame(false)
                .hint_text(if self.review.is_some() {
                    "Что изменить в схеме?"
                } else {
                    "Опишите задачу…    Shift + Enter для новой строки"
                })
                .return_key(egui::KeyboardShortcut::new(
                    egui::Modifiers::SHIFT,
                    Key::Enter,
                ));
            ScrollArea::vertical()
                .id_salt(("chat-input-scroll", self.active.id))
                .max_height(66.)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let r = ui.add_enabled(can_message, edit);
                    if self.focus && can_message {
                        r.request_focus();
                        self.focus = false;
                    }
                });
            ui.add_space(5.);
            ui.horizontal(|ui| {
                let name = if api {
                    "Провайдеры"
                } else {
                    "Подключение MCP"
                };
                if ui
                    .add_enabled_ui(!self.busy(), |ui| tool(ui, Glyph::Settings, name, false))
                    .inner
                    .clicked()
                {
                    if api {
                        self.setup = Some(Setup::Api);
                    } else {
                        self.connect(&editor.prefs);
                    }
                }
                let space = if self.busy() { 113. } else { 42. };
                let w = (ui.available_width() - space).max(50.);
                ui.allocate_ui(vec2(w, 31.), |ui| {
                    ui.add_enabled_ui(!self.busy(), |ui| self.choose_model(ui, &editor.prefs));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.busy() {
                        if ui.button("Остановить").clicked() {
                            self.cancel();
                        }
                    } else if ui
                        .add_enabled_ui(
                            can_message && (!ready || !self.active.input.trim().is_empty()),
                            |ui| send_button(ui, self.review.is_some()),
                        )
                        .inner
                        .clicked()
                    {
                        send = true;
                    }
                });
            });
        });
        if send && can_message {
            self.send(ui.ctx(), editor);
        }
    }

    fn send(&mut self, ctx: &Context, editor: &Editor) {
        if self.active.source == Source::Api
            && !self
                .active
                .choice
                .as_ref()
                .is_some_and(|c| c.resolve(&editor.prefs.providers).is_some())
        {
            self.setup = Some(Setup::Api);
        } else if self.active.source == Source::Mcp && self.channel.is_none() {
            self.connect(&editor.prefs);
        } else if !self.active.input.trim().is_empty() {
            self.error = self
                .start(ctx, &editor.doc, &editor.prefs)
                .err()
                .map(|e| format!("{e:#}"));
        }
    }

    fn messages(&mut self, ui: &mut Ui) -> ResponseAction {
        let busy = self.busy();
        let can_message = self.can_message();
        let preview = self.screen == Screen::Review;
        let mut action = ResponseAction::None;
        let entries = &self.active.entries;
        let last = entries.len().saturating_sub(1);
        let mut draft = self.review.as_mut().filter(|_| !busy);
        for (i, entry) in entries.iter().enumerate() {
            ui.push_id(i, |ui| match entry {
                Entry::User(text) => {
                    question(ui, text);
                    ui.add_space(9.);
                }
                Entry::Assistant {
                    label,
                    text,
                    usage,
                    calls,
                } => {
                    answer_title(ui, label);
                    let card = if i == last { draft.take() } else { None };
                    let compact = card.is_some();
                    let mut card = card;
                    if let Some(r) = &mut card {
                        action = r.steps(ui);
                    }
                    if !text.trim().is_empty() {
                        ui.add(
                            egui::Label::new(RichText::new(text).size(15.))
                                .selectable(true)
                                .wrap(),
                        );
                    }
                    if let Some(r) = card {
                        ui.add_space(3.);
                        let result = r.card(ui, preview, !self.previous.is_empty(), can_message);
                        if result != ResponseAction::None {
                            action = result;
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        if tool(ui, Glyph::Copy, "Копировать ответ", false).clicked()
                        {
                            ui.ctx().copy_text(text.clone());
                        }
                        if compact
                            && can_message
                            && tool(ui, Glyph::Remove, "Отклонить черновик", false).clicked()
                        {
                            action = ResponseAction::Reject;
                        }
                        if compact {
                            statistics(ui, label, *usage, *calls, true);
                        }
                    });
                    if !compact {
                        statistics(ui, label, *usage, *calls, false);
                    }
                }
                Entry::Info(note) => {
                    ui.label(subtle(note));
                }
                Entry::Reverted(_) => {
                    ui.label(subtle("Восстановлен предыдущий вариант."));
                }
                Entry::Error(message) => {
                    ui.colored_label(palette().danger, message);
                    if can_message && i == last && ui.button("Повторить").clicked() {
                        action = ResponseAction::Retry;
                    }
                }
            });
        }
        if let Some(r) = draft {
            answer_title(
                ui,
                if r.from_inbox {
                    "Входящий черновик MCP"
                } else {
                    "Текущий черновик"
                },
            );
            let steps = r.steps(ui);
            let result = r.card(ui, preview, !self.previous.is_empty(), can_message);
            if steps != ResponseAction::None {
                action = steps;
            }
            if result != ResponseAction::None {
                action = result;
            }
            if can_message && ui.button("Отклонить").clicked() {
                action = ResponseAction::Reject;
            }
        }
        if busy {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                if let Some(w) = &self.worker {
                    let p = &w.progress;
                    let description = p
                        .action
                        .as_deref()
                        .map(action_label)
                        .unwrap_or("Модель готовит ответ");
                    ui.label(format!(
                        "{description}   ·   Шаг {}   ·   Вызовы функций {}",
                        p.request.max(1),
                        p.calls
                    ));
                    ui.label(subtle(usage_label(p.usage)));
                } else {
                    ui.label("Ждём ответ агента. Запросите get_chat_request в клиенте MCP.");
                }
            });
        }
        action
    }

    pub(super) fn conversation(&mut self, ui: &mut Ui, editor: &mut Editor) {
        if self.active.choice.is_none()
            && self.active.entries.is_empty()
            && self.active.access != Access::Archived
        {
            self.active.choice = Choice::first(&editor.prefs.providers);
        }
        if editor.view == View::Chat {
            ui.horizontal(|ui| {
                ui.heading("Ассистент");
                self.header(ui, &editor.prefs);
            });
        }
        egui::TopBottomPanel::bottom("composer")
            .frame(Frame::NONE.inner_margin(egui::Margin::symmetric(2, 9)))
            .resizable(false)
            .show_inside(ui, |ui| {
                if let Some(error) = &self.error {
                    ui.add(
                        egui::Label::new(RichText::new(error).color(palette().danger)).truncate(),
                    )
                    .on_hover_text(error);
                }
                self.compose(ui, editor);
            });
        let result = ScrollArea::vertical()
            .id_salt(("chat-messages", self.active.id))
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                let mut action = ResponseAction::None;
                Frame::NONE
                    .inner_margin(egui::Margin::symmetric(4, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 7.;
                        if self.active.entries.is_empty() && self.review.is_none() {
                            self.welcome(ui, &editor.prefs);
                        } else {
                            action = self.messages(ui);
                        }
                    });
                action
            })
            .inner;
        match result {
            ResponseAction::None => (),
            ResponseAction::Preview => self.show_draft(),
            ResponseAction::Previous => {
                self.error = self
                    .previous_version(&editor.doc)
                    .err()
                    .map(|e| format!("{e:#}"))
            }
            ResponseAction::Refine => {
                self.show_draft();
                if self.active.input.trim().is_empty() {
                    self.focus = true;
                } else {
                    self.send(ui.ctx(), editor);
                }
            }
            ResponseAction::Apply => {
                if let Err(e) = self.apply(editor) {
                    self.error = Some(format!("{e:#}"));
                }
            }
            ResponseAction::Reject => self.reject(),
            ResponseAction::Retry => {
                if let Some(text) = self.active.entries.iter().rev().find_map(|e| {
                    if let Entry::User(t) = e {
                        Some(t)
                    } else {
                        None
                    }
                }) {
                    self.active.input = text.clone();
                    self.send(ui.ctx(), editor);
                }
            }
        }
    }
}
