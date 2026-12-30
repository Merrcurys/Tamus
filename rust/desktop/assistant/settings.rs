//! Draft provider profiles live in the settings modal. Only non-secret
//! profile data is serializable. Credentials match the exact URL and API.
use super::*;
use provider::Api;

pub(super) struct Credential {
    url: String,
    api: Api,
    key: Zeroizing<String>,
}
impl Credential {
    pub(super) fn new(profile: &Profile, key: Zeroizing<String>) -> Self {
        Self {
            url: profile.base_url.clone(),
            api: profile.api,
            key,
        }
    }
    fn matches(&self, p: &Profile) -> bool {
        self.url == p.base_url && self.api == p.api
    }
}
impl Chat {
    pub(super) fn key_for(&self, p: &Profile) -> Zeroizing<String> {
        self.keys
            .get(&p.id)
            .filter(|k| k.matches(p))
            .map(|k| k.key.clone())
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Preset {
    Ollama,
    Studio,
    OpenAI,
    Compatible,
    Responses,
    Anthropic,
}
impl Preset {
    const LOCAL_AND_CLOUD: [Self; 3] = [Self::Ollama, Self::Studio, Self::OpenAI];
    const ALL: [Self; 6] = [
        Self::Ollama,
        Self::Studio,
        Self::OpenAI,
        Self::Compatible,
        Self::Responses,
        Self::Anthropic,
    ];
    fn name(self) -> &'static str {
        match self {
            Self::Ollama => "Ollama",
            Self::Studio => "LM Studio",
            Self::OpenAI => "OpenAI",
            Self::Compatible => "Совместимый с Chat Completions",
            Self::Responses => "OpenAI Responses",
            Self::Anthropic => "Anthropic Messages",
        }
    }
    fn id(self) -> &'static str {
        match self {
            Self::Ollama => "ollama",
            Self::Studio => "lm-studio",
            Self::OpenAI => "openai",
            Self::Compatible => "compatible",
            Self::Responses => "responses",
            Self::Anthropic => "anthropic",
        }
    }
    fn icon(self) -> Glyph {
        match self {
            Self::Ollama => Glyph::Chip,
            Self::Studio => Glyph::Layers,
            Self::OpenAI | Self::Responses => Glyph::Links,
            _ => Glyph::Plug,
        }
    }
    fn detect(p: &Profile) -> Self {
        match p.api {
            Api::Responses => Self::Responses,
            Api::Anthropic => Self::Anthropic,
            Api::Compatible => {
                let endpoint = p.endpoint().unwrap_or_default();
                if endpoint.starts_with("https://api.openai.com/") {
                    Self::OpenAI
                } else if endpoint.starts_with("http://127.0.0.1:11434/") {
                    Self::Ollama
                } else if endpoint.starts_with("http://127.0.0.1:1234/") {
                    Self::Studio
                } else {
                    Self::Compatible
                }
            }
        }
    }
    fn api(self) -> Api {
        match self {
            Self::Responses => Api::Responses,
            Self::Anthropic => Api::Anthropic,
            _ => Api::Compatible,
        }
    }
    fn url(self) -> &'static str {
        match self {
            Self::Ollama => "http://127.0.0.1:11434/v1/chat/completions",
            Self::Studio => "http://127.0.0.1:1234/v1/chat/completions",
            Self::OpenAI => "https://api.openai.com/v1/chat/completions",
            Self::Responses => "https://api.openai.com/v1/responses",
            Self::Anthropic => "https://api.anthropic.com/v1/messages",
            Self::Compatible => "",
        }
    }
}
enum Status {
    Idle,
    Waiting(Receiver<Result<Option<Vec<Model>>>>),
    Catalogue(usize),
    NoList,
    Error(String),
}
struct Fields {
    widget_id: u64,
    saved: bool,
    changed: bool,
    preset: Preset,
    profile: Profile,
    address: String,
    key: Zeroizing<String>,
    model: String,
    filter: String,
    status: Status,
    verified: Option<String>,
    confirm: bool,
    show_list: bool,
}
impl Fields {
    fn new(p: Profile, chat: Option<&Chat>) -> Self {
        let saved = chat.is_some();
        let credential = chat.map(|c| c.key_for(&p)).unwrap_or_default();
        let choice = |choice: &Choice| choice.provider == p.id && p.selected(&choice.id).is_some();
        let model = chat
            .and_then(|c| c.active.choice.as_ref())
            .filter(|c| choice(c))
            .map(|c| c.id.clone())
            .or_else(|| p.models.iter().find(|m| m.enabled).map(|m| m.id.clone()))
            .unwrap_or_default();
        let verified = chat
            .and_then(|c| c.verified.as_ref())
            .filter(|c| choice(c))
            .map(|c| c.id.clone());
        let address = p.endpoint().unwrap_or_default();
        Self {
            widget_id: fastrand::u64(..),
            saved,
            changed: false,
            preset: Preset::detect(&p),
            profile: p,
            address,
            key: credential,
            model,
            filter: String::new(),
            status: Status::Idle,
            verified,
            confirm: false,
            show_list: false,
        }
    }
    fn clear_endpoint(&mut self) {
        self.key = Zeroizing::default();
        self.verified = None;
        self.status = Status::Idle;
        self.profile.models.clear();
        self.filter.clear();
        self.changed = true;
    }
    fn use_preset(&mut self, preset: Preset) {
        if self.preset == preset {
            return;
        }
        if self.profile.name == self.preset.name() || self.profile.name.trim().is_empty() {
            self.profile.name = if preset == Preset::Compatible {
                String::new()
            } else {
                preset.name().into()
            };
        }
        self.clear_endpoint();
        self.preset = preset;
        self.profile.api = preset.api();
        self.profile.json_only = false;
        self.profile.base_url = preset.url().into();
        self.address = preset.url().into();
        self.model.clear();
    }
    fn probe(&mut self, ctx: &Context) {
        let profile = self.profile.clone();
        let key = self.key.clone();
        let (sender, receiver) = mpsc::channel();
        let repaint = ctx.clone();
        self.status = match std::thread::Builder::new()
            .name("tamus-models".into())
            .spawn(move || {
                let _ = sender.send(provider::probe(&profile, &key));
                repaint.request_repaint();
            }) {
            Ok(_) => Status::Waiting(receiver),
            Err(_) => Status::Error("Не удалось запустить проверку.".into()),
        };
    }
    fn poll(&mut self) {
        let Status::Waiting(rx) = &self.status else {
            return;
        };
        self.status = match rx.try_recv() {
            Ok(Ok(Some(mut models))) => {
                let count = models.len();
                // Some compatible servers expose only a subset. Keep manual IDs.
                for old in &self.profile.models {
                    if old.enabled && models.len() < 4096 && !models.iter().any(|m| m.id == old.id)
                    {
                        models.push(old.clone());
                    }
                }
                self.profile.models = models;
                self.filter.clear();
                Status::Catalogue(count)
            }
            Ok(Ok(None)) => Status::NoList,
            Ok(Err(e)) => Status::Error(format!("{e:#}")),
            Err(TryRecvError::Disconnected) => Status::Error("Проверка прервана.".into()),
            Err(TryRecvError::Empty) => return,
        };
    }
    fn prepared(&self) -> Result<Profile> {
        let mut p = self.profile.clone();
        p.id = p.id.trim().to_owned();
        p.name = p.name.trim().to_owned();
        p.base_url = p.base_url.trim().to_owned();
        ensure!(
            self.key.len() <= 4096 && self.key.bytes().all(|b| b.is_ascii_graphic()),
            "Укажите ключ API без пробелов и префикса Bearer."
        );
        let id = self.model.trim();
        if !id.is_empty() {
            if let Some(i) = p.models.iter().position(|m| m.id == id) {
                let mut m = p.models.remove(i);
                m.enabled = true;
                p.models.insert(0, m);
            } else {
                p.models.insert(0, Model::manual(p.api, id)?);
            }
        }
        p.validate()?;
        ensure!(
            self.key.len() < 6 || !serde_json::to_string(&p)?.contains(self.key.as_str()),
            "Ключ API можно указывать только в скрытом поле."
        );
        Ok(p)
    }
    fn select_id(&mut self, id: String) {
        self.model = id;
        self.changed = true;
    }
    fn model_field(&mut self, ui: &mut Ui) {
        let w = ui.available_width();
        let edit = input(&mut self.model, w - 30.)
            .font(egui::TextStyle::Monospace)
            .hint_text("ID модели вручную")
            .char_limit(256);
        let (hit, open) = drop_input(ui, edit, "Выбрать модель");
        self.changed |= hit.changed();
        let mut id = None;
        egui::Popup::menu(&open)
            .align(egui::RectAlign::BOTTOM_END)
            .show(|ui| {
                ui.set_width((w - 18.).max(200.));
                if self.profile.models.is_empty() {
                    ui.label(subtle("Проверьте подключение или введите ID вручную."));
                } else {
                    search_box(ui, &mut self.filter, "Поиск модели", ui.available_width());
                    let filter = self.filter.to_lowercase();
                    ScrollArea::vertical()
                        .id_salt("models-drop")
                        .max_height(240.)
                        .show(ui, |ui| {
                            for m in &self.profile.models {
                                if !m.id.to_lowercase().contains(&filter) {
                                    continue;
                                }
                                if ui
                                    .add(
                                        egui::Button::selectable(self.model == m.id, &m.id)
                                            .truncate(),
                                    )
                                    .on_hover_text(&m.id)
                                    .clicked()
                                {
                                    id = Some(m.id.clone());
                                    ui.close();
                                }
                            }
                        });
                }
            });
        if let Some(id) = id {
            self.select_id(id);
        }
    }
    fn models(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(bold("Модели в чате", 14.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                search_box(
                    ui,
                    &mut self.filter,
                    "Поиск модели",
                    ui.available_width().min(214.),
                );
            });
        });
        ui.horizontal(|ui| {
            ui.label(subtle("Доступна"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(subtle("Рассуждение"))
                    .on_hover_text("Дополнительный запрос может увеличить расход токенов.");
            });
        });
        let filter = self.filter.to_lowercase();
        let ids = self
            .profile
            .models
            .iter()
            .enumerate()
            .filter(|(_, m)| m.id.to_lowercase().contains(&filter))
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        let mut select = None;
        ScrollArea::vertical()
            .id_salt("model-picker")
            .max_height(190.)
            .show_rows(ui, 27., ids.len(), |ui, range| {
                for i in range {
                    let m = &mut self.profile.models[ids[i]];
                    ui.push_id(ids[i], |ui| {
                        ui.horizontal(|ui| {
                            let changed = ui.checkbox(&mut m.enabled, "").changed();
                            if changed {
                                self.changed = true;
                                if m.enabled && self.model.is_empty() {
                                    select = Some(m.id.clone());
                                }
                                if !m.enabled && self.model == m.id {
                                    select = Some(String::new());
                                }
                            }
                            let name = ui
                                .allocate_ui_with_layout(
                                    vec2((ui.available_width() - 62.).max(32.), 27.),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.add(
                                            egui::Label::new(RichText::new(&m.id).monospace())
                                                .truncate()
                                                .sense(egui::Sense::click()),
                                        )
                                    },
                                )
                                .inner;
                            if name.on_hover_text(&m.id).clicked() {
                                m.enabled = true;
                                select = Some(m.id.clone());
                            }
                            let capable = m.reasoning_available();
                            self.changed |= ui
                                .add_enabled(
                                    m.enabled && capable,
                                    egui::Checkbox::without_text(&mut m.reasoning),
                                )
                                .on_disabled_hover_text(if capable {
                                    "Сначала выберите модель."
                                } else {
                                    "Провайдер не подтвердил поддержку рассуждения."
                                })
                                .on_hover_text("Запрашивать рассуждение")
                                .changed();
                        })
                    });
                }
            });
        if let Some(id) = select {
            self.select_id(id);
        }
    }
}

impl Fields {
    fn show(&mut self, ui: &mut Ui) {
        self.poll();
        let col = (ui.available_width() * 0.219).clamp(112., 152.);
        let height = ui.ctx().screen_rect().height();
        let short = height < 660.;
        ui.spacing_mut().item_spacing.y = if short {
            5.
        } else if height < 840. {
            8.
        } else {
            11.
        };
        ui.spacing_mut().interact_size.y = 30.;
        setting(ui, "Провайдер", col, |ui| {
            let mut selected = self.preset;
            egui::ComboBox::from_id_salt("provider-kind")
                .width(ui.available_width())
                .selected_text(self.preset.name())
                .truncate()
                .show_ui(ui, |ui| {
                    for preset in Preset::ALL {
                        ui.selectable_value(&mut selected, preset, preset.name());
                    }
                });
            self.use_preset(selected);
        });
        setting(ui, "Адрес API", col, |ui| {
            let w = ui.available_width();
            if ui
                .add(
                    input(&mut self.address, w)
                        .font(egui::TextStyle::Monospace)
                        .char_limit(2048)
                        .hint_text("https://…/v1/chat/completions"),
                )
                .changed()
            {
                self.clear_endpoint();
                self.profile.base_url = self.address.clone();
            }
        });
        setting(ui, "Модель", col, |ui| self.model_field(ui));
        setting(ui, "Ключ API", col, |ui| {
            let w = ui.available_width();
            // The address is part of the text edit id, so Undo cannot
            // resurrect a previous provider's secret in a new form.
            let field = input(&mut self.key, w)
                .password(true)
                .hint_text(match self.preset {
                    Preset::OpenAI | Preset::Responses | Preset::Anthropic => "Введите ключ API",
                    _ => "Необязательно для локальных моделей",
                })
                .id_salt((
                    "provider-key",
                    self.profile.id.as_str(),
                    self.address.as_str(),
                    self.profile.api.label(),
                ))
                .char_limit(4096);
            let mut output = field.show(ui);
            // egui's undo history stores unmasked input. Never retain a
            // password there, even after this form has been discarded.
            output.state.clear_undoer();
            output.state.store(ui.ctx(), output.response.id);
            if output.response.changed() {
                self.changed = true;
                self.status = Status::Idle;
                self.verified = None;
            }
        });
        ui.spacing_mut().item_spacing.y = if short { 2. } else { 6. };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            ui.add_space(col - 6.);
            let (_, r) = ui.allocate_space(Vec2::splat(16.));
            glyph(ui.painter(), r, palette().muted, Glyph::Lock);
            ui.label(subtle("Ключ используется только в этом сеансе."));
        });
        if self.profile.api == Api::Compatible {
            setting(ui, "", col, |ui| {
                self.changed|=ui.checkbox(&mut self.profile.json_only,"JSON без вызова функций")
                    .on_hover_text("Только изолированный план. Недоступны вызовы инструментов и чтение открытой схемы.")
                    .changed();
            });
        }
        if height >= 840. {
            ui.add_space(6.);
        }
        setting(ui, "", col, |ui| {
            let ready =
                !self.address.trim().is_empty() && !matches!(self.status, Status::Waiting(_));
            if ui
                .add_enabled_ui(ready, |ui| {
                    dialog_button(ui, Some(Glyph::Plug), "Проверить подключение", false)
                })
                .inner
                .on_hover_text("Только GET списка моделей. Генерация не запускается.")
                .clicked()
            {
                self.probe(ui.ctx());
            }
            if matches!(self.status, Status::Waiting(_)) {
                ui.spinner();
                if ui.small_button("Стоп").clicked() {
                    self.status = Status::Idle;
                }
            } else if matches!(self.status, Status::NoList | Status::Catalogue(_))
                && ui.available_width() > 97.
            {
                let (_, r) = ui.allocate_space(Vec2::splat(18.));
                glyph(ui.painter(), r, palette().success, Glyph::Check);
                ui.label(RichText::new("Доступно").color(palette().success));
            }
        });
        if !matches!(self.status, Status::Idle | Status::Waiting(_)) || self.verified.is_some() {
            ui.horizontal_top(|ui| {
                ui.add_space(col - 6.);
                ui.vertical(|ui| {
                    match &self.status {
                        Status::Catalogue(n) => {
                            ui.label(subtle(format!("Сервер ответил. Получено моделей — {n}.")));
                        }
                        Status::NoList => {
                            ui.label(subtle(
                                "Сервер ответил без списка моделей. Укажите ID вручную.",
                            ));
                        }
                        Status::Error(e) => {
                            ui.colored_label(palette().danger, e);
                        }
                        _ => (),
                    }
                    if self.verified.as_ref() == Some(&self.model) {
                        ui.colored_label(palette().ocean, "Модель ответила в этом сеансе.");
                    } else if matches!(self.status, Status::Catalogue(_) | Status::NoList) {
                        ui.label(subtle("Работу модели подтвердит ответ в чате."));
                    }
                });
            });
        }
        {
            ui.horizontal(|ui| {
                if ui
                    .add(egui::Button::new("Модели и параметры").frame(false))
                    .on_hover_text("Доступность моделей, рассуждение и идентификатор профиля")
                    .clicked()
                {
                    self.show_list = !self.show_list;
                }
                let (_, r) = ui.allocate_space(Vec2::splat(15.));
                glyph(
                    ui.painter(),
                    r,
                    palette().muted,
                    if self.show_list {
                        Glyph::Collapse
                    } else {
                        Glyph::Expand
                    },
                );
            });
            if self.show_list {
                ui.separator();
                if self.saved {
                    ui.label(subtle(format!("ID профиля · {}", self.profile.id)));
                } else {
                    setting(ui, "ID профиля", col, |ui| {
                        let width = ui.available_width();
                        self.changed |= ui
                            .add(
                                input(&mut self.profile.id, width)
                                    .font(FontId::monospace(14.))
                                    .char_limit(64),
                            )
                            .changed();
                    });
                }
                if !self.profile.models.is_empty() {
                    self.models(ui);
                }
            }
        }
    }
}

#[derive(Default)]
pub(in crate::desktop) struct Profiles {
    fields: Vec<Fields>,
    active: usize,
    removed: bool,
    init: bool,
}

impl Profiles {
    pub(in crate::desktop) fn changed(&self) -> bool {
        self.removed || self.fields.iter().any(|f| f.changed)
    }
    fn add(&mut self, preset: Preset) {
        let mut id = preset.id().to_owned();
        let mut next = 1;
        while self.fields.iter().any(|f| f.profile.id == id) {
            next += 1;
            id = format!("{}-{next}", preset.id());
        }
        let name = if preset == Preset::Compatible {
            String::new()
        } else if next > 1 {
            format!("{} {next}", preset.name())
        } else {
            preset.name().into()
        };
        let mut form = Fields::new(
            Profile {
                id,
                name,
                api: preset.api(),
                base_url: preset.url().into(),
                ..Default::default()
            },
            None,
        );
        form.preset = preset;
        self.active = self.fields.len();
        self.fields.push(form);
    }
    fn tab(&mut self, preset: Preset) {
        if let Some(i) = self.fields.iter().position(|f| f.preset == preset) {
            self.active = i;
        } else {
            self.add(preset);
        }
    }
    pub(in crate::desktop) fn show(&mut self, ui: &mut Ui, chat: &Chat, prefs: &Preferences) {
        if !self.init {
            self.fields = prefs
                .providers
                .iter()
                .cloned()
                .map(|p| Fields::new(p, Some(chat)))
                .collect();
            self.active = chat
                .active
                .choice
                .as_ref()
                .and_then(|c| self.fields.iter().position(|f| f.profile.id == c.provider))
                .unwrap_or_default();
            if self.fields.is_empty() {
                self.add(Preset::Ollama);
            }
            self.init = true;
        }
        ui.horizontal(|ui| {
            ui.heading("Модели API");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if dialog_button(ui, Some(Glyph::Plus), "Добавить", false)
                    .on_hover_text("Создать именованный профиль")
                    .clicked()
                {
                    self.add(Preset::Compatible);
                }
            });
        });
        ui.add_space(3.);
        let preset = self.fields[self.active].preset;
        settings_tabs(ui, |ui| {
            for p in Preset::LOCAL_AND_CLOUD {
                if tab(ui, p.name(), Some(p.icon()), p == preset).clicked() {
                    self.tab(p);
                }
            }
            if !Preset::LOCAL_AND_CLOUD.contains(&preset) {
                tab(ui, "Другой", Some(Glyph::Plug), true);
            }
        });
        let col = (ui.available_width() * 0.219).clamp(112., 152.);
        setting(ui, "Профиль", col, |ui| {
            let width = ui.available_width();
            let multiple = self.fields.len() > 1;
            let f = &mut self.fields[self.active];
            let entry = input(
                &mut f.profile.name,
                if multiple { width - 30. } else { width },
            )
            .hint_text("Имя профиля")
            .char_limit(128)
            .id_salt(("profile-name", f.widget_id));
            if !multiple {
                f.changed |= ui.add(entry).changed();
            } else {
                let (hit, open) = drop_input(ui, entry, "Сменить профиль");
                f.changed |= hit.changed();
                egui::Popup::menu(&open)
                    .align(egui::RectAlign::BOTTOM_END)
                    .show(|ui| {
                        ui.set_min_width(218.);
                        for (i, f) in self.fields.iter().enumerate() {
                            let name = if f.profile.name.trim().is_empty() {
                                "Новый профиль"
                            } else {
                                &f.profile.name
                            };
                            if ui
                                .selectable_label(i == self.active, name)
                                .on_hover_text(&f.profile.id)
                                .clicked()
                            {
                                self.active = i;
                                ui.close();
                            }
                        }
                    });
            }
        });
        let f = &mut self.fields[self.active];
        ui.add_space(3.);
        ui.push_id(f.widget_id, |ui| f.show(ui));
    }
    pub(in crate::desktop) fn footer(&mut self, ui: &mut Ui) {
        let single = self.fields.len() == 1;
        let Some(f) = self.fields.get_mut(self.active) else {
            return;
        };
        if !f.saved && !f.changed && single {
            return;
        }
        if f.confirm {
            if ui
                .button(RichText::new("Подтвердить удаление").color(palette().danger))
                .clicked()
            {
                self.removed |= f.saved;
                self.fields.remove(self.active);
                self.active = 0;
                if self.fields.is_empty() {
                    self.add(Preset::Ollama);
                }
            } else if ui.button("Оставить").clicked() {
                f.confirm = false;
            }
        } else if tool(ui, Glyph::Remove, "Удалить профиль", false).clicked() {
            f.confirm = true;
        }
    }
    pub(in crate::desktop) fn prepare(&self, current: bool) -> Result<Vec<Profile>> {
        let mut next = Vec::<Profile>::new();
        for (i, f) in self.fields.iter().enumerate() {
            if !f.saved && !f.changed && !(current && i == self.active && !self.removed) {
                continue;
            }
            let p = f.prepared()?;
            ensure!(
                !next.iter().any(|old| old.id == p.id),
                "Укажите уникальный ID провайдера."
            );
            next.push(p);
        }
        ensure!(next.len() <= 64, "Можно настроить до 64 профилей.");
        Ok(next)
    }
    pub(in crate::desktop) fn saved(
        &mut self,
        chat: &mut Chat,
        old: &[Profile],
        next: &[Profile],
        select: bool,
    ) -> bool {
        let active = self
            .fields
            .get(self.active)
            .map(|f| f.profile.id.trim().to_owned());
        let valid = |id: &str| {
            old.iter().find(|p| p.id == id).is_some_and(|p| {
                next.iter().any(|n| {
                    n.id == p.id
                        && n.base_url == p.base_url
                        && n.api == p.api
                        && n.json_only == p.json_only
                })
            })
        };
        let lost_endpoint = |t: &Thread| {
            t.source == Source::Api && t.choice.as_ref().is_some_and(|c| !valid(&c.provider))
        };
        // Preserve the reviewed version locally on an endpoint change,
        // including a draft in a background conversation. Do not retain
        // a provider ID which may later be reused for a different server.
        if lost_endpoint(&chat.active) {
            if chat.has_draft() || chat.active.parked.is_some() {
                chat.fresh(Source::Api, None);
            } else {
                chat.active = Thread::default();
                chat.error = None;
                chat.show_project();
            }
        }
        let mut archived = false;
        chat.other.retain_mut(|t| {
            if !lost_endpoint(t) {
                return true;
            }
            if t.parked.is_none() {
                return false;
            }
            t.choice = None;
            t.access = Access::Archived;
            archived = true;
            true
        });
        if chat.verified.as_ref().is_some_and(|c| {
            !valid(&c.provider)
                || !self
                    .fields
                    .iter()
                    .any(|f| f.profile.id == c.provider && f.verified.as_ref() == Some(&c.id))
        }) {
            chat.verified = None;
        }
        chat.keys.clear();
        for f in &mut self.fields {
            if !f.key.is_empty()
                && let Some(p) = next.iter().find(|p| p.id == f.profile.id.trim())
            {
                chat.keys
                    .insert(p.id.clone(), Credential::new(p, std::mem::take(&mut f.key)));
            }
        }
        if chat.active.source == Source::Api
            && (select
                || chat
                    .active
                    .choice
                    .as_ref()
                    .is_none_or(|c| c.resolve(next).is_none()))
        {
            let choice = active
                .and_then(|id| next.iter().find(|p| p.id == id))
                .and_then(|p| {
                    p.models
                        .iter()
                        .find(|m| m.enabled)
                        .map(|m| Choice::new(p, m))
                })
                .or_else(|| Choice::first(next));
            chat.switch_provider(choice);
            chat.focus = true;
        }
        archived
    }
}
