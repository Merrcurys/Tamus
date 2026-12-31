use super::*;
use crate::desktop::picker::OptionsMenu as _;

fn usage_label(u: Usage) -> String {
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

fn bubble(ui: &mut Ui, entry: &Entry) {
    let (own, name, text, fill, accent) = match entry {
        Entry::Info(note) => {
            ui.label(subtle(note));
            return;
        }
        Entry::Error(message) => {
            ui.colored_label(palette().danger, message);
            return;
        }
        Entry::User(text) => (true, "Вы", text, palette().select, palette().accent),
        Entry::Assistant { label, text, .. } => (
            false,
            label.as_str(),
            text,
            palette().paper,
            palette().ocean,
        ),
    };
    let width = ui.available_width();
    let margin = (width * 0.09).clamp(12., 100.);
    ui.horizontal_top(|ui| {
        if own {
            ui.add_space(margin);
        }
        Frame::NONE
            .fill(fill)
            .corner_radius(13)
            .inner_margin(egui::Margin::symmetric(16, 12))
            .stroke(Stroke::new(1_f32, if own { fill } else { palette().line }))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width((width - margin - 44.).max(40.));
                    ui.horizontal(|ui| {
                        ui.add(egui::Label::new(bold(name, 13.).color(accent)).truncate())
                            .on_hover_text(name);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("Копировать").clicked() {
                                ui.ctx().copy_text(text.to_owned());
                            }
                        });
                    });
                    ui.add_space(3.);
                    ui.add(
                        egui::Label::new(RichText::new(text).size(15.))
                            .selectable(true)
                            .wrap(),
                    );
                    if let Entry::Assistant { usage, calls, .. } = entry
                        && usage.requests > 0
                    {
                        ui.add_space(6.);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(subtle(usage_label(*usage)));
                            if usage.reasoning > 0 {
                                ui.label(subtle(format!(
                                    "·   Токены рассуждения  {}",
                                    usage.reasoning
                                )));
                            }
                            if *calls > 0 {
                                ui.label(subtle(format!("·   Вызовы функций  {calls}")));
                            }
                        });
                    }
                });
            });
    });
    ui.add_space(8.);
}

impl Chat {
    fn header(&mut self, ui: &mut Ui, prefs: &Preferences) {
        let wide = ui.available_width() > 660.;
        ui.horizontal_wrapped(|ui| {
            if wide {
                ui.label(bold("Чат с ИИ", 22.));
                ui.add_space(12.);
            }
            ui.add_enabled_ui(!self.locked(), |ui| {
                if ui
                    .selectable_label(self.active.source == Source::Api, "Модель")
                    .clicked()
                {
                    self.change_source(Source::Api);
                }
                if ui
                    .selectable_label(self.active.source == Source::Mcp, "Агент MCP")
                    .clicked()
                {
                    self.change_source(Source::Mcp);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button("+ Новый чат")
                        .on_hover_text(
                            "Текущий чат останется в боковой панели до закрытия проекта.",
                        )
                        .clicked()
                    {
                        self.fresh(self.active.source, self.active.choice.clone());
                    }
                    if self.active.source == Source::Api {
                        if ui.button("Провайдеры").clicked() {
                            self.configure(&prefs.providers);
                        }
                    } else if ui.button("Подключение MCP").clicked() {
                        self.connect(prefs);
                    }
                });
            });
        });
        ui.add_space(8.);
        ui.separator();
    }
    fn welcome(&mut self, ui: &mut Ui, prefs: &Preferences) {
        let api = self.active.source == Source::Api;
        ui.add_space((ui.available_height() * 0.13).clamp(4., 72.));
        ui.vertical_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(54., 54.), egui::Sense::hover());
            ui.painter().rect_filled(
                r,
                15.,
                if api {
                    palette().select
                } else {
                    palette().mint
                },
            );
            glyph(
                ui.painter(),
                r.shrink(12.),
                if api {
                    palette().accent
                } else {
                    palette().ocean
                },
                Glyph::Chat,
            );
            ui.add_space(13.);
            ui.label(bold(
                if api {
                    "Что построим?"
                } else {
                    "Чат с агентом MCP"
                },
                23.,
            ));
            ui.add_space(5.);
            if api {
                ui.label("Создайте диаграмму или опишите изменения на открытом листе.");
                ui.label(subtle(
                    "Включите доступ к проекту для правок на открытом листе. Ctrl+Z отменяет последнее действие.",
                ));
                if self.active.choice.is_none() {
                    ui.add_space(12.);
                    if primary(ui, "Подключить провайдера").clicked() {
                        self.configure(&prefs.providers);
                    }
                }
            } else {
                ui.label("Подключите внешний агент к Tamus через стандартный ввод и вывод.");
                ui.label(subtle(
                    "Агент получает сообщения через get_chat_request и отвечает через reply_chat.",
                ));
                ui.add_space(10.);
                if primary(ui, "Настроить MCP").clicked() {
                    self.connect(prefs);
                }
            }
        });
        ui.add_space(24.);
        let examples = [
            (
                "Новая IDEF0",
                "Построй IDEF0 для обработки заказа. Покажи вход, управление, выход и механизм. Декомпозируй процесс на три работы.",
            ),
            (
                "Потоки данных",
                "Создай DFD для библиотеки. Покажи читателя, выдачу книг и каталог.",
            ),
            (
                "Правка листа",
                "На текущем листе измени формат на A3 и предложи единый стиль блоков и стрелок.",
            ),
        ];
        ui.columns(3, |columns| {
            for (ui, (title, prompt)) in columns.iter_mut().zip(examples) {
                if ui
                    .add_sized(
                        [ui.available_width(), 42.],
                        egui::Button::new(bold(title, 13.))
                            .fill(palette().paper)
                            .stroke(Stroke::new(1_f32, palette().line))
                            .corner_radius(10),
                    )
                    .on_hover_text(prompt)
                    .clicked()
                {
                    self.active.input = prompt.to_owned();
                    self.focus = true;
                }
            }
        });
    }
    fn choose_model(&mut self, ui: &mut Ui, profiles: &[Profile]) {
        let mut choice = self.active.choice.clone();
        let name = choice
            .as_ref()
            .and_then(|c| c.resolve(profiles))
            .map(|(p, m)| {
                format!(
                    "{}  /  {}{}",
                    p.name,
                    m.id,
                    if m.reasoning {
                        "  ·  Рассуждение"
                    } else {
                        ""
                    }
                )
            })
            .unwrap_or_else(|| "Выбрать модель".to_owned());
        let w = (ui.available_width() * 0.48).clamp(125., 395.);
        egui::ComboBox::from_id_salt("chat-model")
            .selected_text(&name)
            .width(w)
            .truncate()
            .choices(ui, crate::desktop::theme::Glyph::Chat, |ui| {
                ui.set_max_width(430.);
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
                        ui.selectable_value(&mut choice, Some(Choice::new(p, m)), label);
                    }
                }
                ui.separator();
                if ui.button("Настроить модели…").clicked() {
                    self.configure(profiles);
                    ui.close();
                }
            })
            .response
            .on_hover_text(name);
        if choice != self.active.choice {
            self.switch_provider(choice);
        }
    }
    fn compose(&mut self, ui: &mut Ui, editor: &Editor) {
        let api = self.active.source == Source::Api;
        let mut send = false;
        let ready = if api {
            self.active
                .choice
                .as_ref()
                .is_some_and(|c| c.resolve(&editor.prefs.providers).is_some())
        } else {
            self.channel.is_some()
        };
        let locked = self.locked();
        let can_message = self.can_message();
        card(ui, |ui| {
            ui.horizontal(|ui|{
                if api{
                    ui.add_enabled_ui(!locked,|ui|self.choose_model(ui,&editor.prefs.providers));
                    let mut usage=self.active.usage;
                    if let Some(worker)=&self.worker{usage.add(worker.progress.usage);}
                    ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                        let label=usage_label(usage);
                        ui.add(egui::Label::new(subtle(&label)).truncate()).on_hover_text(format!("{label}\nСуммарно за этот чат, включая обращения к функциям. Данные об использовании получены для {} из {} запросов.",usage.reports,usage.requests));
                    });
                }else{ui.label(bold("Агент MCP",14.).color(palette().ocean));ui.label(subtle("Расход токенов учитывает внешний клиент."));}
            });
            ui.add_space(4.);
            let id = ui.make_persistent_id("chat-composer");
            let has_focus = ui.memory(|m| m.has_focus(id));
            if has_focus && can_message {
                send = ui.input_mut(|i| {
                    i.consume_key(egui::Modifiers::NONE, Key::Enter)
                        || i.consume_key(egui::Modifiers::COMMAND, Key::Enter)
                });
            }
            let edit = TextEdit::multiline(&mut self.active.input)
                .id(id)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .char_limit(24_000)
                .frame(false)
                .hint_text(if self.review.is_some() {
                    "Что изменить в черновике?"
                } else {
                    "Опишите задачу…    Shift + Enter для новой строки"
                })
                .return_key(egui::KeyboardShortcut::new(
                    egui::Modifiers::SHIFT,
                    Key::Enter,
                ));
            ScrollArea::vertical()
                .id_salt("chat-input-scroll")
                .max_height(66.)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let r = ui.add_enabled(can_message, edit);
                    if self.focus && can_message {
                        r.request_focus();
                        self.focus = false;
                    }
                });
            ui.add_space(3.);
            ui.separator();
            ui.horizontal(|ui|{
                let can_share=editor.doc.page().is_some();
                let mut share=self.active.share;
                let changed=ui.add_enabled(can_share && !locked,egui::Checkbox::new(&mut share,"Доступ к проекту"))
                    .on_disabled_hover_text("Откройте диаграмму и завершите текущую операцию.")
                    .on_hover_text("Данные листов и рамок, включая ФИО, могут попасть к провайдеру. Модель меняет открытый проект сразу. Сохранение файла вручную.")
                    .changed();
                if changed {
                    if !share && !self.active.entries.is_empty(){
                        let input=std::mem::take(&mut self.active.input);
                        self.fresh(self.active.source,self.active.choice.clone());self.active.input=input;
                    }
                    self.active.share=share;
                }
                if ui.available_width()>405.{
                    let text=if self.active.share && api && self.review.is_none() {"Правки сразу · Ctrl+Z"}else if self.active.share{"Работа с копией"}else{"Только переписка"};
                    ui.label(subtle(text));
                }
                ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                    if self.busy(){
                        if ui.button("Остановить").clicked(){self.cancel();}
                    }else if self.review.is_some() && !can_message{
                        if primary(ui,"Просмотреть").clicked(){self.screen=Screen::Review;}
                    }else if !ready{
                        if primary(ui,if api{"Настроить"}else{"Подключить"}).clicked(){send=true;}
                    }else if ui.add_enabled_ui(!self.active.input.trim().is_empty(),|ui|primary(ui,if self.review.is_some(){"Уточнить"}else{"Отправить"})).inner.clicked(){send=true;}
                });
            });
        });
        if send && can_message {
            if !ready {
                if api {
                    self.configure(&editor.prefs.providers);
                } else {
                    self.connect(&editor.prefs);
                }
            } else if !self.active.input.trim().is_empty() {
                self.error = self
                    .start(ui.ctx(), &editor.doc, &editor.prefs)
                    .err()
                    .map(|e| format!("{e:#}"));
            }
        }
    }
    pub(super) fn conversation(&mut self, ui: &mut Ui, editor: &mut Editor) {
        if self.active.choice.is_none() && self.active.entries.is_empty() {
            self.active.choice = Choice::first(&editor.prefs.providers);
        }
        self.header(ui, &editor.prefs);
        egui::TopBottomPanel::bottom("composer")
            .frame(Frame::NONE.inner_margin(egui::Margin {
                left: 0,
                right: 0,
                top: 8,
                bottom: 0,
            }))
            .resizable(false)
            .show_inside(ui, |ui| {
                if let Some(error) = &self.error {
                    ui.colored_label(palette().danger, error);
                }
                self.compose(ui, editor);
            });
        ScrollArea::vertical().id_salt(("chat-messages",self.active.id)).auto_shrink([false,false]).stick_to_bottom(true).show(ui,|ui|{
            if self.active.entries.is_empty(){self.welcome(ui,&editor.prefs);return;}
            ui.add_space(10.);
            for (i,entry) in self.active.entries.iter().enumerate(){ui.push_id(i,|ui|bubble(ui,entry));}
            if self.busy(){
                ui.horizontal_wrapped(|ui|{
                    ui.spinner();
                    if let Some(w)=&self.worker{
                        let p=&w.progress;
                        let description=p.action.as_deref().map(action_label).unwrap_or("Модель готовит ответ");
                        ui.label(format!("{description}   ·   Шаг {}   ·   Вызовы функций {}",p.request.max(1),p.calls));
                    }else{ui.label("Ждём ответ внешнего агента. Запросите get_chat_request в клиенте MCP.");}
                });
            }
            if let Some(review)=&self.review && !self.busy(){
                let summary=review.summary();
                card(ui,|ui|{
                    ui.horizontal_wrapped(|ui|{
                        ui.label(bold("Черновик",16.).color(palette().accent));
                        ui.label(subtle(summary));
                    });
                    ui.horizontal_wrapped(|ui|{
                        if primary(ui,"Проверить изменения").clicked(){self.screen=Screen::Review;}
                        if ui.button("Отклонить").clicked(){self.reject();}
                    });
                });
            }
        });
    }
}
