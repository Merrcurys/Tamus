use super::*;
use crate::desktop::picker::OptionsMenu as _;

fn usage_label(u: Usage) -> String {
    if u.reports == 0 {
        return "Нет данных".into();
    }
    format!(
        "Токены  {}{}",
        if u.reports < u.requests { "≥ " } else { "" },
        u.total()
    )
}

fn usage_details(ui: &mut Ui, u: Usage, calls: usize) {
    egui::Grid::new("token-details")
        .num_columns(2)
        .spacing(egui::vec2(18., 5.))
        .show(ui, |ui| {
            for (title, value) in [
                ("Вход", u.input.to_string()),
                ("Выход", u.output.to_string()),
                ("Токены рассуждения", u.reasoning.to_string()),
                ("Вызовы функций", calls.to_string()),
            ] {
                ui.label(subtle(title));
                ui.label(value);
                ui.end_row();
            }
        });
    if u.reports < u.requests {
        ui.label(subtle(format!(
            "Данные для {} из {} запросов",
            u.reports, u.requests
        )));
    }
}

fn project_access(ui: &mut Ui, share: &mut bool) -> egui::Response {
    let button = egui::Button::new((
        egui::Atom::custom(egui::Id::NULL, egui::vec2(31., 18.)),
        "Доступ к проекту",
    ))
    .frame(false);
    let layout = button.atom_ui(ui);
    let mut hit = layout.response.clone();
    if hit.clicked() {
        *share = !*share;
        hit.mark_changed();
    }
    hit.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Checkbox,
            hit.enabled(),
            *share,
            "Доступ к проекту",
        )
    });
    if let Some(r) = layout.rect(egui::Id::NULL) {
        let t = ui
            .ctx()
            .animate_bool_with_time(hit.id.with("access"), *share, 0.15);
        let track = palette().muted.lerp_to_gamma(solid_accent(), t);
        ui.painter().rect_filled(r, 9., track);
        ui.painter().circle_filled(
            r.left_center() + egui::vec2(9. + 13. * t, 0.),
            6.5,
            Color::WHITE,
        );
    }
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn terminal_icon(ui: &mut Ui, open: f32, hit: &egui::Response) {
    let r = egui::Rect::from_center_size(hit.rect.center(), egui::Vec2::splat(15.));
    let stroke = egui::Stroke::new(
        1.3_f32,
        palette().muted.lerp_to_gamma(palette().accent, open),
    );
    let p = ui.painter();
    p.rect_stroke(r, 3., stroke, egui::StrokeKind::Inside);
    let pt = |x, y| r.min + egui::vec2(x, y);
    p.line(vec![pt(3.5, 5.), pt(6., 7.5), pt(3.5, 10.)], stroke);
    p.line_segment([pt(8., 10.), pt(11., 10.)], stroke);
}

fn send_button(ui: &mut Ui, label: &str) -> egui::Response {
    let (r, hit) = ui.allocate_exact_size(egui::Vec2::splat(32.), egui::Sense::click());
    hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, hit.enabled(), label));
    let hover = ui.ctx().animate_bool_with_time(
        hit.id.with("hover"),
        hit.hovered() || hit.has_focus(),
        0.12,
    );
    let press = ui.ctx().animate_bool_with_time(
        hit.id.with("press"),
        hit.is_pointer_button_down_on(),
        0.08,
    );
    let radius = 13. + hover - press * 2.;
    ui.painter().circle_filled(
        r.center(),
        radius,
        solid_accent().lerp_to_gamma(Color::WHITE, hover * 0.1),
    );
    glyph(
        ui.painter(),
        egui::Rect::from_center_size(r.center(), egui::Vec2::splat(radius * 1.35)),
        Color::WHITE,
        Glyph::Up,
    );
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

fn thinking(ui: &mut Ui) {
    let phase = (ui.input(|i| i.time) * 0.65).fract() as f32 * 11. - 2.;
    let mut job = egui::text::LayoutJob::default();
    let font = egui::TextStyle::Body.resolve(ui.style());
    for (i, c) in "Думаю".chars().enumerate() {
        let light = (1. - (phase - i as f32).abs() / 2.).max(0.);
        let color = palette()
            .muted
            .lerp_to_gamma(ui.visuals().text_color(), light);
        job.append(
            &c.to_string(),
            0.,
            egui::TextFormat::simple(font.clone(), color),
        );
    }
    ui.label(job);
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(40));
}

fn is_progress(entry: &Entry) -> bool {
    matches!(entry, Entry::Action(_) | Entry::Progress(_))
}

fn bubble(ui: &mut Ui, entry: &Entry) {
    let (name, text) = match entry {
        Entry::Action(_) | Entry::Progress(_) => return,
        Entry::Info(note) => {
            ui.label(subtle(note));
            return;
        }
        Entry::Error(message) => {
            ui.colored_label(palette().danger, message);
            return;
        }
        Entry::User(text) => {
            let width = ui.available_width() * 0.8;
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                Frame::NONE
                    .fill(palette().select)
                    .corner_radius(16)
                    .inner_margin(egui::Margin::symmetric(13, 9))
                    .show(ui, |ui| {
                        ui.set_max_width(width);
                        ui.add(
                            egui::Label::new(RichText::new(text).size(15.))
                                .halign(Align::Min)
                                .selectable(true)
                                .wrap(),
                        )
                        .context_menu(|ui| {
                            if ui.button("Копировать").clicked() {
                                ui.ctx().copy_text(text.clone());
                                ui.close();
                            }
                        });
                    });
            });
            ui.add_space(10.);
            return;
        }
        Entry::Assistant { label, text, .. } => (label, text),
    };
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 42.).max(20.);
        ui.allocate_ui_with_layout(
            egui::vec2(width, 24.),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_width(width);
                ui.add(egui::Label::new(subtle(name)).truncate())
                    .on_hover_text(name);
            },
        );
        if bare(ui, Glyph::Copy, "Копировать", false).clicked() {
            ui.ctx().copy_text(text.clone());
        }
    });
    ui.add(
        egui::Label::new(RichText::new(text).size(15.))
            .selectable(true)
            .wrap(),
    );
    if let Entry::Assistant { usage, calls, .. } = entry
        && usage.requests > 0
    {
        ui.add_space(6.);
        let button =
            egui::Button::new((crate::desktop::picker::mark(), subtle(usage_label(*usage))))
                .frame(false);
        let hit = crate::desktop::picker::icon_button(ui, button, Glyph::Chart, false)
            .on_hover_text("Расход за ответ");
        egui::Popup::from_toggle_button_response(&hit).show(|ui| usage_details(ui, *usage, *calls));
    }
    ui.add_space(8.);
}

impl Chat {
    pub(in crate::desktop) fn chat_actions(&mut self, ui: &mut Ui, prefs: &Preferences) {
        if !matches!(self.screen, Screen::Chat) {
            return;
        }
        ui.add_enabled_ui(!self.locked(), |ui| {
            if tool(ui, Glyph::Settings, "Провайдеры", false).clicked() {
                self.configure(&prefs.providers);
            }
            if self.active.source == Source::Mcp
                && tool(ui, Glyph::Links, "Подключение MCP", false).clicked()
            {
                self.connect(prefs);
            }
            if tool(ui, Glyph::Plus, "Новый чат", false).clicked() {
                self.fresh(self.active.source, self.active.choice.clone());
            }
        });
    }
    fn header(&mut self, ui: &mut Ui, prefs: &Preferences, docked: bool) {
        if !docked {
            ui.horizontal(|ui| {
                ui.label(bold("Чат с ИИ", 18.));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.chat_actions(ui, prefs)
                });
            });
        }
        ui.add_enabled_ui(!self.locked(), |ui| {
            let width = ui.available_width();
            let (r, _) = ui.allocate_exact_size(egui::vec2(width, 34.), egui::Sense::hover());
            let p = ui.painter();
            p.rect_filled(r, 8., palette().base);
            let t = ui.ctx().animate_bool_with_time(
                ui.id().with("chat-mode"),
                self.active.source == Source::Mcp,
                0.16,
            );
            let half = width / 2.;
            let cell = |x: f32| {
                egui::Rect::from_min_size(r.min + egui::vec2(x * half, 0.), egui::vec2(half, 34.))
            };
            p.rect_filled(cell(t).shrink(2.), 6., palette().select);
            for (i, (mode, label)) in [(Source::Api, "Чат"), (Source::Mcp, "MCP")]
                .into_iter()
                .enumerate()
            {
                let rect = cell(i as f32);
                let hit = ui
                    .interact(rect, ui.id().with(("mode", i)), egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let active = self.active.source == mode;
                hit.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        hit.enabled(),
                        active,
                        label,
                    )
                });
                if hit.has_focus() {
                    p.rect_stroke(
                        rect.shrink(1.),
                        7.,
                        egui::Stroke::new(1_f32, palette().accent),
                        egui::StrokeKind::Inside,
                    );
                }
                p.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    label,
                    egui::FontId::proportional(14.),
                    if active {
                        palette().accent
                    } else if hit.hovered() {
                        palette().ink
                    } else {
                        palette().muted
                    },
                );
                if hit.clicked() && !active {
                    self.change_source(mode);
                }
            }
        });
        ui.add_space(4.);
    }
    fn welcome(&mut self, ui: &mut Ui, prefs: &Preferences) {
        let api = self.active.source == Source::Api;
        let top = (ui.available_height() * 0.10).clamp(4., 54.);
        ui.add_space(top);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(32., 32.), egui::Sense::hover());
            glyph(ui.painter(), r, palette().accent, Glyph::Robot);
            ui.label(bold(
                if api {
                    "Чем помочь с моделью?"
                } else {
                    "Агент MCP"
                },
                18.,
            ));
        });
        ui.add_space(4.);
        if api {
            if self
                .active
                .choice
                .as_ref()
                .and_then(|c| c.resolve(&prefs.providers))
                .is_none()
            {
                ui.label(subtle("Подключите модель, чтобы начать диалог."));
                ui.add_space(5.);
                if primary(ui, "Подключить провайдера").clicked() {
                    self.configure(&prefs.providers);
                }
            } else {
                ui.label(subtle(if self.active.share {
                    "Изменения появятся на открытом листе. Отмена — Ctrl+Z."
                } else {
                    "Для изменения открытого листа включите доступ к проекту."
                }));
            }
        } else {
            ui.label(subtle(
                "Подключите внешний агент для обмена сообщениями с Tamus.",
            ));
            if self.channel.is_none() && primary(ui, "Настроить MCP").clicked() {
                self.connect(prefs);
            }
        }
        ui.add_space(18.);
        ui.label(bold("Примеры запросов", 13.).color(palette().muted));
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
        for ((title, prompt), icon) in
            examples
                .into_iter()
                .zip([Glyph::Tree, Glyph::Arrow, Glyph::Note])
        {
            let button = egui::Button::new((picker::mark(), title))
                .min_size(vec2(ui.available_width().min(480.), 36.))
                .corner_radius(8.);
            if picker::icon_button(ui, button, icon, false)
                .on_hover_text(prompt)
                .clicked()
            {
                self.active.input = prompt.to_owned();
                self.focus = true;
            }
        }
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
        let w = (ui.available_width() - ui.spacing().item_spacing.x - 30.).clamp(100., 395.);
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
            if ready || !self.active.entries.is_empty() {
                ui.horizontal(|ui| {
                    if api {
                        let mut usage = self.active.usage;
                        if let Some(worker) = &self.worker {
                            usage.add(worker.progress.usage);
                        }
                        ui.add_enabled_ui(!locked, |ui| {
                            self.choose_model(ui, &editor.prefs.providers)
                        });
                        if usage.requests > 0 {
                            let hit = bare(ui, Glyph::Chart, "Расход за весь чат", false);
                            egui::Popup::from_toggle_button_response(&hit).show(|ui| {
                                ui.label(bold("За весь чат", 15.));
                                ui.label(usage_label(usage));
                                let calls = self
                                    .active
                                    .entries
                                    .iter()
                                    .filter(|e| matches!(e, Entry::Action(_)))
                                    .count();
                                usage_details(ui, usage, calls);
                            });
                        }
                    } else {
                        ui.label(bold("Агент MCP", 14.).color(palette().ocean));
                        ui.label(subtle("Расход токенов учитывает внешний клиент."));
                    }
                });
                ui.add_space(4.);
            }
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
                    "Опишите задачу…"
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
                    let r = ui
                        .add_enabled(can_message, edit)
                        .on_hover_text("Enter — отправить · Shift+Enter — новая строка");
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
                let changed=ui.add_enabled_ui(can_share && !locked,|ui|project_access(ui,&mut share)).inner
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
                        if self.active.entries.is_empty() {
                            ui.add_enabled_ui(false,|ui|send_button(ui,"Отправить")).inner.on_disabled_hover_text("Сначала подключите модель или агента.");
                        } else if primary(ui,if api{"Настроить"}else{"Подключить"}).clicked(){send=true;}
                    }else if ui.add_enabled_ui(!self.active.input.trim().is_empty(),|ui|send_button(ui,if self.review.is_some(){"Уточнить"}else{"Отправить"})).inner.clicked(){send=true;}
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
        self.header(
            ui,
            &editor.prefs,
            self.docked && editor.view == View::Diagram,
        );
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
        ScrollArea::vertical()
            .id_salt(("chat-messages", self.active.id))
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                if self.active.entries.is_empty() {
                    self.welcome(ui, &editor.prefs);
                    return;
                }
                ui.add_space(10.);
                let mut index = 0;
                for group in self
                    .active
                    .entries
                    .chunk_by(|a, b| is_progress(a) && is_progress(b))
                {
                    if is_progress(&group[0]) {
                        let count = group
                            .iter()
                            .filter(|e| matches!(e, Entry::Action(_)))
                            .count();
                        let title = if count == 0 {
                            "Ход работы".to_owned()
                        } else {
                            format!("Действия  ·  {count}")
                        };
                        egui::CollapsingHeader::new(subtle(title))
                            .icon(terminal_icon)
                            .id_salt(("progress", self.active.id, index))
                            .show(ui, |ui| {
                                for e in group {
                                    if let Entry::Action(line) | Entry::Progress(line) = e {
                                        ui.add(
                                            egui::Label::new(subtle(line)).selectable(true).wrap(),
                                        );
                                    }
                                }
                            });
                    } else {
                        ui.push_id(index, |ui| bubble(ui, &group[0]));
                    }
                    index += group.len();
                }
                if self.busy() {
                    if self.worker.is_some() {
                        thinking(ui);
                    } else {
                        ui.label(
                            "Ждём ответ внешнего агента. Запросите get_chat_request в клиенте MCP.",
                        );
                    }
                }
                if let Some(review) = &self.review
                    && !self.busy()
                {
                    let summary = review.summary();
                    card(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(bold("Черновик", 16.).color(palette().accent));
                            ui.label(subtle(summary));
                        });
                        ui.horizontal_wrapped(|ui| {
                            if primary(ui, "Проверить изменения").clicked() {
                                self.screen = Screen::Review;
                            }
                            if ui.button("Отклонить").clicked() {
                                self.reject();
                            }
                        });
                    });
                }
            });
    }
}
