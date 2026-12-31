use super::*;
use crate::desktop::picker::OptionsMenu as _;
use provider::Api;

#[derive(Default)]
pub(super) struct Form {
    original: Option<String>,
    profile: Profile,
    key: Zeroizing<String>,
    filter: String,
    manual: String,
    loading: Option<Receiver<Result<Vec<Model>>>>,
    error: Option<String>,
    confirm: bool,
}

impl Form {
    fn new(profile: Option<&Profile>, keys: &BTreeMap<String, Zeroizing<String>>) -> Self {
        if let Some(p) = profile {
            Self {
                original: Some(p.id.clone()),
                profile: p.clone(),
                key: keys.get(&p.id).cloned().unwrap_or_default(),
                ..Default::default()
            }
        } else {
            Self::default()
        }
    }
    fn clear_endpoint(&mut self) {
        // A saved credential must never follow an edit to a different host.
        self.key = Zeroizing::default();
        self.profile.models.clear();
        self.filter.clear();
        self.error = None;
        self.loading = None;
    }
    fn load(&mut self, ctx: &Context) {
        let profile = self.profile.clone();
        let key = self.key.clone();
        let (sender, receiver) = mpsc::channel();
        let repaint = ctx.clone();
        self.error = None;
        match std::thread::Builder::new()
            .name("tamus-models".into())
            .spawn(move || {
                let _ = sender.send(provider::discover(&profile, &key));
                repaint.request_repaint();
            }) {
            Ok(_) => self.loading = Some(receiver),
            Err(_) => self.error = Some("Не удалось запустить загрузку моделей.".into()),
        }
    }
    fn poll(&mut self) {
        let Some(rx) = &self.loading else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(list) => list,
            Err(TryRecvError::Disconnected) => {
                Err(anyhow::anyhow!("Потеряно соединение с сервером."))
            }
            Err(TryRecvError::Empty) => return,
        };
        self.loading = None;
        match result {
            Ok(models) => {
                self.profile.models = models;
                self.filter.clear();
                self.error = None;
            }
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }
    fn manual_model(&mut self) -> Result<()> {
        let model = Model::manual(self.profile.api, &self.manual)?;
        if let Some(old) = self.profile.models.iter_mut().find(|m| m.id == model.id) {
            old.enabled = true;
        } else {
            ensure!(self.profile.models.len() < 4096, "Достигнут лимит моделей.");
            self.profile.models.insert(0, model);
        }
        self.manual.clear();
        self.filter.clear();
        Ok(())
    }
    fn fields(&mut self, ui: &mut Ui) {
        ui.columns(2, |cols| {
            cols[0].label(bold("ID провайдера", 14.));
            cols[0].add_enabled(
                self.original.is_none(),
                TextEdit::singleline(&mut self.profile.id)
                    .hint_text("local")
                    .desired_width(f32::INFINITY)
                    .char_limit(64),
            );
            cols[1].label(bold("Отображаемое имя", 14.));
            cols[1].add(
                TextEdit::singleline(&mut self.profile.name)
                    .hint_text("Моя модель")
                    .desired_width(f32::INFINITY)
                    .char_limit(128),
            );
        });
        ui.add_space(6.);
        ui.columns(2, |cols| {
            let old = self.profile.api;
            cols[0].label(bold("Provider API", 14.));
            egui::ComboBox::from_id_salt("provider-api")
                .selected_text(self.profile.api.label())
                .width(cols[0].available_width())
                .choices(&mut cols[0], crate::desktop::theme::Glyph::Chat, |ui| {
                    for api in Api::ALL {
                        ui.selectable_value(&mut self.profile.api, api, api.label());
                    }
                });
            if old != self.profile.api {
                if self.profile.base_url == old.example() {
                    self.profile.base_url = self.profile.api.example().to_owned();
                }
                self.clear_endpoint();
            }
            cols[1].label(bold("Базовый URL", 14.));
            if cols[1]
                .add(
                    TextEdit::singleline(&mut self.profile.base_url)
                        .hint_text(self.profile.api.example())
                        .desired_width(f32::INFINITY),
                )
                .changed()
            {
                self.clear_endpoint();
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(subtle("Быстрая настройка"));
            for (name, api, url) in [
                ("OpenAI", Api::Responses, Api::Responses.example()),
                ("Anthropic", Api::Anthropic, Api::Anthropic.example()),
                ("Ollama", Api::Compatible, "http://127.0.0.1:11434/v1"),
                ("LM Studio", Api::Compatible, "http://127.0.0.1:1234/v1"),
            ] {
                if ui.link(name).clicked() {
                    self.clear_endpoint();
                    self.profile.api = api;
                    self.profile.base_url = url.to_string();
                    if self.original.is_none() {
                        self.profile.id = name.to_lowercase().replace(' ', "-");
                        self.profile.name = name.to_owned();
                    }
                }
            }
        });
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            ui.label(bold("API-ключ", 14.));
            ui.label(subtle(if cfg!(windows) {
                "Сохраняется в хранилище Windows"
            } else {
                "Хранится в памяти до выхода из Tamus"
            }));
        });
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 167.).max(60.);
            ui.add(
                TextEdit::singleline(&mut *self.key)
                    .password(true)
                    .hint_text("Можно оставить пустым для локальных моделей")
                    .char_limit(4096)
                    .desired_width(width),
            );
            if ui
                .add_enabled(
                    !self.profile.base_url.trim().is_empty(),
                    egui::Button::new("Получить модели"),
                )
                .clicked()
            {
                self.load(ui.ctx());
            }
        });
    }
    fn model_list(&mut self, ui: &mut Ui, height: f32) {
        let count = self.profile.models.len();
        let on = self.profile.models.iter().filter(|m| m.enabled).count();
        ui.horizontal(|ui| {
            ui.label(bold("Модели", 16.));
            ui.label(subtle(format!("Выбрано {on} из {count}")));
            if count != 0 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(
                        TextEdit::singleline(&mut self.filter)
                            .hint_text("Поиск модели")
                            .desired_width(180.),
                    );
                });
            }
        });
        if count > 0 {
            ui.horizontal(|ui|{
                ui.label(subtle("Использовать в чате"));
                ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                    ui.label(subtle("Рассуждение")).on_hover_text("Дополнительный запрос на рассуждение может увеличить расход токенов. Без галочки работают настройки провайдера.");
                });
            });
            let filter = self.filter.to_lowercase();
            let matches: Vec<_> = self
                .profile
                .models
                .iter()
                .enumerate()
                .filter(|(_, m)| filter.is_empty() || m.id.to_lowercase().contains(&filter))
                .map(|(i, _)| i)
                .collect();
            let row = ui.spacing().interact_size.y.max(25.);
            ScrollArea::vertical()
                .id_salt("model-picker")
                .max_height(height)
                .auto_shrink([false, false])
                .show_rows(ui, row, matches.len(), |ui, range| {
                    for idx in range {
                        let m = &mut self.profile.models[matches[idx]];
                        ui.push_id(matches[idx], |ui| {
                            ui.horizontal(|ui| {
                                ui.set_min_height(row);
                                ui.checkbox(&mut m.enabled, "");
                                let label = ui
                                    .allocate_ui_with_layout(
                                        vec2((ui.available_width() - 66.).max(40.), row),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            ui.add(
                                                egui::Label::new(&m.id)
                                                    .truncate()
                                                    .sense(egui::Sense::click()),
                                            )
                                        },
                                    )
                                    .inner;
                                if label.on_hover_text(&m.id).clicked() {
                                    m.enabled = !m.enabled;
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.add_space(20.);
                                    let capable = m.reasoning_available();
                                    ui.add_enabled(
                                        capable && m.enabled,
                                        egui::Checkbox::without_text(&mut m.reasoning),
                                    )
                                    .on_disabled_hover_text(if capable {
                                        "Сначала выберите модель."
                                    } else {
                                        "Провайдер не подтвердил поддержку рассуждения."
                                    })
                                    .on_hover_text("Запрашивать рассуждение");
                                });
                            });
                        });
                    }
                });
        } else {
            ui.label(subtle(
                "Загрузите список у провайдера или укажите точный ID модели вручную.",
            ));
            ui.add_space(8.);
        }
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.manual)
                    .hint_text("ID модели вручную")
                    .desired_width((ui.available_width() - 118.).max(60.)),
            );
            if ui
                .add_enabled(
                    !self.manual.trim().is_empty(),
                    egui::Button::new("Добавить"),
                )
                .clicked()
            {
                self.error = self.manual_model().err().map(|e| e.to_string());
            }
        });
    }
    fn persist(&mut self, prefs: &mut Preferences, remove: bool) -> Result<Option<Choice>> {
        let mut next = prefs.providers.clone();
        let p = &mut self.profile;
        p.id = p.id.trim().to_owned();
        p.name = p.name.trim().to_owned();
        p.base_url = p.base_url.trim().to_owned();
        if let Some(original) = self.original.as_ref() {
            next.retain(|other| &other.id != original);
        }
        let mut choice = None;
        if !remove {
            p.validate()?;
            ensure!(
                self.key.len() <= 4096 && self.key.bytes().all(|b| b.is_ascii_graphic()),
                "Укажите API-ключ без пробелов и префикса Bearer."
            );
            ensure!(
                next.iter().all(|other| other.id != p.id),
                "Такой ID уже используется другим провайдером."
            );
            ensure!(next.len() < 64, "Можно настроить до 64 провайдеров.");
            choice = p
                .models
                .iter()
                .find(|m| m.enabled)
                .map(|m| Choice::new(p, m));
            next.push(p.clone());
        }
        let old = std::mem::replace(&mut prefs.providers, next);
        if let Err(e) = prefs.try_persist() {
            prefs.providers = old;
            return Err(e);
        }
        #[cfg(windows)]
        if let Err(error) = super::credentials::update(
            prefs,
            old.iter().find(|q| q.id == p.id),
            p,
            &self.key,
            remove,
        ) {
            prefs.providers = old;
            prefs.try_persist()?;
            return Err(error);
        }
        Ok(choice)
    }
}

impl Chat {
    pub(super) fn configure(&mut self, profiles: &[Profile]) {
        let selected = self
            .active
            .choice
            .as_ref()
            .and_then(|c| profiles.iter().find(|p| p.id == c.provider))
            .or_else(|| profiles.first());
        self.settings = Some(Form::new(selected, &self.keys));
        self.screen = Screen::Settings;
        self.error = None;
    }

    pub(super) fn settings_view(&mut self, ui: &mut Ui, prefs: &mut Preferences) {
        let Some(mut f) = self.settings.take() else {
            self.screen = Screen::Chat;
            return;
        };
        f.poll();
        let mut back = false;
        let mut save = false;
        let mut remove = false;
        let room = ui.available_height();
        ScrollArea::vertical()
            .id_salt("provider-setup")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(bold("Провайдеры", 21.));
                    ui.add_space(10.);
                    if !prefs.providers.is_empty() {
                        let current = f
                            .original
                            .as_ref()
                            .and_then(|id| prefs.providers.iter().find(|p| p.id == *id))
                            .map_or("Новый провайдер", |p| p.name.as_str());
                        egui::ComboBox::from_id_salt("provider-switch")
                            .width(176.)
                            .selected_text(current)
                            .choices(ui, crate::desktop::theme::Glyph::Chat, |ui| {
                                for p in &prefs.providers {
                                    if ui
                                        .selectable_label(
                                            f.original.as_ref() == Some(&p.id),
                                            &p.name,
                                        )
                                        .clicked()
                                    {
                                        f = Form::new(Some(p), &self.keys);
                                    }
                                }
                            });
                        if ui.button("+ Добавить провайдера").clicked() {
                            f = Form::default();
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        back = ui.button("К чату").clicked();
                    });
                });
                ui.add_space(12.);
                card(ui, |ui| {
                    ui.add_enabled_ui(f.loading.is_none(), |ui| f.fields(ui));
                    if f.loading.is_some() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(subtle("Загружаем список моделей…"));
                            if ui.link("Отменить").clicked() {
                                f.loading = None;
                            }
                        });
                        ui.ctx().request_repaint_after(Duration::from_millis(300));
                    }
                });
                ui.add_space(10.);
                card(ui, |ui| {
                    ui.add_enabled_ui(f.loading.is_none(), |ui| {
                        f.model_list(ui, (room - 485.).clamp(100., 520.))
                    });
                });
                ui.add_space(8.);
                if let Some(err) = &f.error {
                    ui.colored_label(palette().danger, err);
                }
                ui.horizontal_wrapped(|ui| {
                    save = ui
                        .add_enabled_ui(f.loading.is_none(), |ui| {
                            primary(ui, "Сохранить провайдера")
                        })
                        .inner
                        .clicked();
                    if ui.button("Отмена").clicked() {
                        back = true;
                    }
                    if f.original.is_some() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if f.confirm {
                                remove = ui
                                    .button(
                                        RichText::new("Подтвердить удаление")
                                            .color(palette().danger),
                                    )
                                    .clicked();
                                if ui.button("Оставить").clicked() {
                                    f.confirm = false;
                                }
                            } else if ui.button("Удалить").clicked() {
                                f.confirm = true;
                            }
                        });
                    }
                });
            });
        if save || remove {
            let endpoint_changed = f
                .original
                .as_ref()
                .and_then(|id| prefs.providers.iter().find(|p| p.id == *id))
                .is_some_and(|p| p.api != f.profile.api || p.base_url != f.profile.base_url);
            match f.persist(prefs, remove) {
                Ok(choice) => {
                    if remove || f.key.is_empty() {
                        self.keys.remove(&f.profile.id);
                    } else {
                        self.keys
                            .insert(f.profile.id.clone(), std::mem::take(&mut f.key));
                    }
                    if remove || endpoint_changed {
                        // A conversation for one endpoint must not be sent to a different server
                        // reusing the same profile ID.
                        let linked = |t: &Thread| {
                            t.choice
                                .as_ref()
                                .is_some_and(|c| c.provider == f.profile.id)
                        };
                        self.other.retain(|t| !linked(t));
                        if linked(&self.active) {
                            self.active = Thread::default();
                        }
                    }
                    self.switch_provider(choice.or_else(|| Choice::first(&prefs.providers)));
                    self.focus = true;
                    back = true;
                }
                Err(e) => f.error = Some(format!("{e:#}")),
            }
        }
        if back {
            self.screen = Screen::Chat;
        } else {
            self.settings = Some(f);
        }
    }
}
