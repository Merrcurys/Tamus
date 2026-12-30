//! Project-scoped conversations. Networking happens only on an explicit
//! request. API and MCP share one local review and undo path.
mod composer;
mod connections;
mod review;
mod settings;
pub(super) use connections::Connection;
use settings::Credential;
pub(super) use settings::Profiles;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Setup {
    Api,
    McpChat,
    McpInbox,
}
#[cfg(test)]
mod tests;

use super::*;
use egui::{Align, Frame, Layout, ScrollArea, TextEdit};
use review::Review;
use std::collections::BTreeMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use tamus::assistant::{
    Workspace,
    channel::Channel,
    provider::{self, Answer, Model, Profile, Progress, Turn, Usage},
};
use zeroize::Zeroizing;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Source {
    #[default]
    Api,
    Mcp,
}

#[derive(Clone, PartialEq, Eq)]
struct Choice {
    provider: String,
    id: String,
}
impl Choice {
    fn new(profile: &Profile, model: &Model) -> Self {
        Self {
            provider: profile.id.clone(),
            id: model.id.clone(),
        }
    }
    fn resolve<'a>(&self, profiles: &'a [Profile]) -> Option<(&'a Profile, &'a Model)> {
        let p = profiles.iter().find(|p| p.id == self.provider)?;
        Some((p, p.selected(&self.id)?))
    }
    fn first(profiles: &[Profile]) -> Option<Self> {
        profiles
            .iter()
            .find_map(|p| p.models.iter().find(|m| m.enabled).map(|m| Self::new(p, m)))
    }
}

enum Entry {
    User(String),
    Assistant {
        label: String,
        text: String,
        usage: Usage,
        calls: usize,
    },
    Info(String),
    Reverted(usize),
    Error(String),
}

type Version = (tamus::assistant::Snapshot, usize);

/// Inactive chats retain the validated command journal, never a project
/// clone or GPU texture. They cannot feed another provider's next turn.
struct Parked {
    version: Version,
    history: Vec<Version>,
    from_inbox: bool,
}

/// Permission belongs to this conversation and never follows a profile change.
/// An archived conversation may contain values the model read from the project.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Isolated,
    Project,
    Revoked,
    // A changed or removed endpoint must not get a pending draft or
    // a conversation belonging to its predecessor, even on an ID match.
    Archived,
}

struct Thread {
    parked: Option<Parked>,
    choice: Option<Choice>,
    source: Source,
    input: String,
    entries: Vec<Entry>,
    usage: Usage,
    access: Access,
    id: u64,
}

impl Default for Thread {
    fn default() -> Self {
        Self {
            parked: None,
            choice: None,
            source: Source::default(),
            input: String::new(),
            entries: Vec::new(),
            usage: Usage::default(),
            access: Access::Isolated,
            id: fastrand::u64(..),
        }
    }
}

impl Thread {
    fn shared(&self) -> bool {
        self.access == Access::Project
    }
    fn label(&self) -> String {
        let first = self.entries.iter().find_map(|entry| match entry {
            Entry::User(s) => Some(s),
            _ => None,
        });
        let Some(text) = first else {
            return "Новый чат".to_owned();
        };
        let mut title = text
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .chars()
            .take(35)
            .collect::<String>();
        if title.len() < text.len() {
            title.push('…');
        }
        title
    }
    fn turns(&self, input: &str) -> Vec<Turn> {
        // Keep only completed exchanges. An error, cancellation, or
        // notification must never become part of a provider's instructions.
        let mut result = vec![];
        let mut size = input.len();
        let mut end = self.entries.len();
        for (i, pair) in self.entries.windows(2).enumerate().rev() {
            if i + 1 >= end {
                continue;
            }
            if let Entry::Reverted(to) = &pair[1] {
                end = *to;
                continue;
            }
            if let [Entry::User(a), Entry::Assistant { text: b, .. }] = pair {
                size += a.len() + b.len();
                if size > 128 * 1024 || result.len() >= 24 {
                    break;
                }
                result.push(Turn::Assistant(b.clone()));
                result.push(Turn::User(a.clone()));
            }
        }
        result.reverse();
        result.push(Turn::User(input.to_owned()));
        result
    }
}

enum Event {
    Progress(Progress),
    Done(Result<Box<Answer>>),
}
struct Worker {
    events: Receiver<Event>,
    stop: Arc<AtomicBool>,
    progress: Progress,
    label: String,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Default, PartialEq, Eq)]
enum Screen {
    #[default]
    Chat,
    Review,
}

#[derive(Default)]
pub(super) struct Chat {
    active: Thread,
    other: Vec<Thread>,
    screen: Screen,
    keys: BTreeMap<String, Credential>,
    verified: Option<Choice>,
    setup: Option<Setup>,
    worker: Option<Worker>,
    channel: Option<Channel>,
    review: Option<Review>,
    previous: Vec<Version>,
    error: Option<String>,
    focus: bool,
}

impl Chat {
    pub(super) fn close_project(&mut self) {
        *self = Self {
            keys: std::mem::take(&mut self.keys),
            ..Default::default()
        };
    }
    pub(super) fn busy(&self) -> bool {
        self.worker.is_some() || self.channel.as_ref().is_some_and(Channel::waiting)
    }
    fn can_message(&self) -> bool {
        !self.busy()
            && matches!(self.active.access, Access::Isolated | Access::Project)
            && self.active.parked.is_none()
            && self
                .review
                .as_ref()
                .is_none_or(|r| !r.from_inbox && self.active.shared() == r.draft.edits_original())
    }
    pub(super) fn locked(&self) -> bool {
        self.busy() || self.review.is_some()
    }
    fn park(&mut self) {
        if let Some(r) = self.review.take() {
            self.active.parked = Some(Parked {
                version: (r.draft.snapshot(), r.entry_count),
                history: std::mem::take(&mut self.previous),
                from_inbox: r.from_inbox,
            });
        }
        self.show_project();
    }
    fn resume(&mut self, doc: &Session) {
        let Some(old) = self.active.parked.take() else {
            return;
        };
        match old.version.0.restore(doc.project()) {
            Ok(draft) => {
                let mut review = Review::new(draft);
                review.entry_count = old.version.1;
                review.from_inbox = old.from_inbox;
                self.previous = old.history;
                self.review = Some(review);
                self.show_draft();
            }
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }
    fn activate_thread(&mut self, index: usize) {
        if self.busy() {
            return;
        }
        self.park();
        std::mem::swap(&mut self.active, &mut self.other[index]);
        self.error = None;
    }
    fn fresh(&mut self, source: Source, choice: Option<Choice>) {
        if self.busy() {
            return;
        }
        self.park();
        let previous = std::mem::replace(
            &mut self.active,
            Thread {
                choice,
                source,
                ..Default::default()
            },
        );
        if !previous.entries.is_empty() || !previous.input.is_empty() || previous.parked.is_some() {
            self.other.insert(0, previous);
            self.other.truncate(19);
        }
        self.focus = true;
        self.screen = Screen::Chat;
        self.error = None;
    }
    fn set_access(&mut self, share: bool) {
        if self.locked() || self.active.access == Access::Archived || share == self.active.shared()
        {
            return;
        }
        if share {
            self.active.access = Access::Project;
        } else if self.active.entries.is_empty() {
            self.active.access = Access::Isolated;
        } else {
            // Preserve a readable history, but neither a project grant nor
            // prior responses can be reused by returning to the old chat.
            self.active.access = Access::Revoked;
            let input = std::mem::take(&mut self.active.input);
            self.fresh(self.active.source, self.active.choice.clone());
            self.active.input = input;
        }
    }

    fn switch_provider(&mut self, choice: Option<Choice>) {
        if self.busy() {
            return;
        }
        if self.active.access == Access::Archived {
            self.fresh(Source::Api, choice);
            return;
        }
        if self.active.choice.as_ref().map(|c| &c.provider) != choice.as_ref().map(|c| &c.provider)
            && (!self.active.entries.is_empty()
                || self.active.shared()
                || self.review.is_some()
                || self.active.parked.is_some())
        {
            let input = std::mem::take(&mut self.active.input);
            self.fresh(Source::Api, choice);
            self.active.input = input;
        } else {
            self.active.choice = choice;
        }
    }
    fn change_source(&mut self, source: Source) {
        if self.active.source == source || self.busy() {
            return;
        }
        if let Some(i) = self
            .other
            .iter()
            .position(|t| t.source == source && t.access != Access::Archived)
        {
            self.activate_thread(i);
        } else {
            self.fresh(source, self.active.choice.clone());
        }
    }
    pub(super) fn sidebar(&mut self, ui: &mut Ui) {
        ui.label(bold("Чаты проекта", 14.));
        ui.label(subtle("До закрытия проекта"));
        if self.active.source == Source::Api {
            let mut total = self.active.usage;
            if let Some(w) = &self.worker {
                total.add(w.progress.usage);
            }
            ui.label(subtle(composer::usage_label(total)));
        }
        ui.add_space(6.);
        ScrollArea::vertical().id_salt("chat-list").show(ui, |ui| {
            let title = |t: &Thread| {
                format!(
                    "{}  ·  {}",
                    if t.access == Access::Archived {
                        "Архив"
                    } else if t.source == Source::Mcp {
                        "MCP"
                    } else {
                        "ИИ"
                    },
                    t.label()
                )
            };
            ui.add(egui::Button::selectable(true, title(&self.active)).truncate());
            let mut selected = None;
            ui.add_enabled_ui(!self.busy(), |ui| {
                for (i, t) in self.other.iter().enumerate() {
                    if ui
                        .add(egui::Button::selectable(false, title(t)).truncate())
                        .on_hover_text(t.label())
                        .clicked()
                    {
                        selected = Some(i);
                    }
                }
            });
            if let Some(i) = selected {
                self.activate_thread(i);
                ui.close();
            }
        });
    }
    fn start(&mut self, ctx: &Context, doc: &Session, prefs: &Preferences) -> Result<()> {
        ensure!(
            self.can_message(),
            "Сначала завершите текущий запрос или проверьте черновик."
        );
        let message = self.active.input.trim().to_owned();
        ensure!(
            !message.is_empty() && message.len() <= 24_000,
            "Введите сообщение длиной до 24 000 байт."
        );
        let page = doc.page().map(|d| d.id);
        let shared = self.active.shared().then(|| doc.project());
        let pending = self.review.as_ref().map(|r| &r.draft);
        match self.active.source {
            Source::Mcp => {
                let channel = self
                    .channel
                    .as_mut()
                    .context("Сначала подключите агент в настройках MCP.")?;
                channel.send_with_draft(&message, shared, page, pending)?;
                ctx.request_repaint_after(Duration::from_millis(300));
            }
            Source::Api => {
                let (profile, model) = self
                    .active
                    .choice
                    .as_ref()
                    .and_then(|c| c.resolve(&prefs.providers))
                    .context("Подключите провайдера и выберите модель.")?;
                ensure!(
                    !(profile.json_only && shared.is_some()),
                    "Режим JSON использует только изолированный черновик."
                );
                let key = self.key_for(profile);
                let label = format!("{} · {}", profile.name, model.id);
                let profile = profile.clone();
                let id = model.id.clone();
                let turns = self.active.turns(&message);
                let draft = pending.cloned();
                let copy = shared.cloned();
                let stop = Arc::new(AtomicBool::new(false));
                let cancel = stop.clone();
                let (tx, events) = mpsc::channel();
                let repaint = ctx.clone();
                std::thread::Builder::new()
                    .name("tamus-chat".into())
                    .stack_size(8 * 1024 * 1024)
                    .spawn(move || {
                        let work = match (draft, copy) {
                            (Some(w), Some(p)) => w.check_base(&p).map(|_| w),
                            (Some(w), None) => Ok(w),
                            (None, Some(p)) => Workspace::attached(p, page),
                            (None, None) => Ok(Workspace::empty()),
                        };
                        let answer = work
                            .and_then(|work| {
                                provider::ask(&profile, &key, &id, &turns, work, &cancel, |event| {
                                    let _ = tx.send(Event::Progress(event));
                                    repaint.request_repaint();
                                })
                            })
                            .map(Box::new);
                        let _ = tx.send(Event::Done(answer));
                        repaint.request_repaint();
                    })
                    .context("Не удалось запустить запрос")?;
                self.worker = Some(Worker {
                    events,
                    stop,
                    progress: Progress::default(),
                    label,
                });
            }
        }
        self.active.entries.push(Entry::User(message));
        self.active.input.clear();
        self.error = None;
        self.focus = true;
        Ok(())
    }
    fn cancel(&mut self) {
        if let Some(w) = self.worker.take() {
            self.active.usage.add(w.progress.usage);
        }
        if let Some(channel) = self.channel.as_mut() {
            channel.cancel();
        }
        self.active.entries.push(Entry::Info(
            "Запрос остановлен. Изменения не применены.".into(),
        ));
        self.focus = true;
    }
    fn complete(&mut self, label: String, result: Result<Box<Answer>>, used: Usage) {
        match result {
            Ok(answer) => {
                let Answer {
                    message,
                    usage,
                    draft,
                    calls,
                } = *answer;
                self.active.usage.add(usage);
                self.active.entries.push(Entry::Assistant {
                    label,
                    text: message,
                    usage,
                    calls,
                });
                if let Some(draft) = draft {
                    if let Some(old) = self.review.take() {
                        self.previous.push((old.draft.snapshot(), old.entry_count));
                        if self.previous.len() > 10 {
                            self.previous.remove(0);
                        }
                    }
                    let mut review = Review::new(draft);
                    review.entry_count = self.active.entries.len();
                    self.review = Some(review);
                    self.show_draft();
                }
            }
            Err(e) => {
                self.active.usage.add(used);
                self.active.entries.push(Entry::Error(format!("{e:#}")));
            }
        }
    }
    fn poll(&mut self, ctx: &Context, doc: &Session) {
        if let Some(w) = &mut self.worker {
            let result = loop {
                match w.events.try_recv() {
                    Ok(Event::Progress(event)) => w.progress = event,
                    Ok(Event::Done(answer)) => break Some(answer),
                    Err(TryRecvError::Empty) => break None,
                    Err(TryRecvError::Disconnected) => {
                        break Some(Err(anyhow::anyhow!("Потеряно соединение с моделью.")));
                    }
                }
            };
            if let Some(result) = result {
                let Some(worker) = self.worker.take() else {
                    return;
                };
                if result.is_ok() {
                    self.verified = self.active.choice.clone();
                }
                self.complete(worker.label.clone(), result, worker.progress.usage);
            }
        }
        if let Some(channel) = self.channel.as_mut().filter(|c| c.waiting()) {
            match channel.receive(doc.project()) {
                Ok(None) => ctx.request_repaint_after(Duration::from_millis(400)),
                Ok(Some(reply)) => {
                    self.complete(
                        "Агент MCP".to_owned(),
                        Ok(Box::new(Answer {
                            message: reply.message,
                            usage: Usage::default(),
                            draft: reply.draft,
                            calls: 0,
                        })),
                        Usage::default(),
                    );
                }
                Err(e) => {
                    channel.cancel();
                    self.active.entries.push(Entry::Error(format!("{e:#}")));
                }
            }
        }
    }
    fn show(&mut self, ui: &mut Ui, editor: &mut Editor) {
        self.resume(&editor.doc);
        self.conversation(ui, editor);
    }
}

impl Editor {
    pub(super) fn chat_view(&mut self, ui: &mut Ui) {
        let mut chat = std::mem::take(&mut self.chat);
        chat.show(ui, self);
        self.chat = chat;
        if let Some(setup) = self.chat.setup.take() {
            self.open_ai_settings(setup);
        }
    }
    pub(super) fn poll_chat(&mut self, ctx: &Context) {
        let pending = self.chat.busy();
        if pending {
            self.chat.poll(ctx, &self.doc);
            if !self.chat.busy() && self.view == View::Chat && self.chat.has_draft() {
                self.view = View::Diagram;
                self.board.assistant = true;
                self.set_side(true, true);
            }
            if !self.chat.busy()
                && !(self.view == View::Chat
                    || self.view == View::Diagram && self.board.assistant && self.visible_sides().1)
            {
                self.notify("В чате с ИИ есть новый ответ.");
            }
        }
    }
}

#[cfg(test)]
fn sample_plan() -> serde_json::Value {
    serde_json::json!({"title":"Приём заявок","notation":"dfd",
            "blocks":[{"id":"u","kind":"external","name":"Клиент"},
                      {"id":"p","name":"Принять заявку"}],
            "flows":[{"from":"u","to":"p","name":"Заявка"},
                     {"from":"p","to":"u","name":"Ответ"}]})
}

fn action_label(name: &str) -> &'static str {
    match name {
        "inspect_diagram" => "Просмотр листа",
        "create_diagram" => "Создание схемы",
        "update_sheet" => "Изменение рамки листа",
        "update_block" => "Изменение блока",
        "add_block" => "Добавление блока",
        "update_arrow" => "Изменение стрелки",
        "connect_blocks" => "Построение стрелки",
        "decompose_block" => "Декомпозиция блока",
        _ => "Проверка команды",
    }
}

#[cfg(any(test, feature = "screenshot"))]
fn sample_order_plan() -> serde_json::Value {
    serde_json::json!({
        "notation":"idef0","title":"Обработать заказ",
        "blocks":[
            {"id":"a","name":"Принять заказ"},
            {"id":"b","name":"Собрать заказ"},
            {"id":"c","name":"Выдать заказ"}
        ],
        "flows":[
            {"from":"@input","to":"a","name":"Заказ"},
            {"from":"a","to":"b","name":"Заявка"},
            {"from":"b","to":"c","name":"Посылка"},
            {"from":"c","to":"@output","name":"Готовый заказ"},
            {"from":"@control","to":"a","name":"Регламент"},
            {"from":"@control","to":"b","name":"Правила сборки"},
            {"from":"@control","to":"c","name":"Правила выдачи"},
            {"from":"@mechanism","to":"b","name":"Сотрудник"}
        ]
    })
}

#[cfg(feature = "screenshot")]
impl Editor {
    pub(super) fn test_assistant(&mut self, view: &str) {
        if matches!(view, "assistant-settings" | "assistant-mcp") {
            self.test_tabs(false);
            if let Some(a) = self.doc.page().and_then(|p| {
                p.arrows
                    .iter()
                    .find(|a| matches!((a.a, a.b), (End::Block(..), End::Block(..))))
            }) {
                self.doc.select(Some(Selection::Arrow(a.id)));
            }
        } else {
            self.switch(View::Chat);
        }
        if view == "assistant-empty" {
            return;
        }
        if view == "assistant-mcp" {
            self.open_ai_settings(Setup::McpInbox);
            return;
        }
        let api = provider::Api::Compatible;
        let models = vec![Model::manual(api, "qwen3:8b").unwrap()];
        let p = Profile {
            id: "ollama".into(),
            name: "Ollama".into(),
            base_url: "http://127.0.0.1:11434/v1".into(),
            api,
            models,
            json_only: false,
        };
        self.prefs.providers = vec![p];
        self.chat.active.choice = Choice::first(&self.prefs.providers);
        if view == "assistant-settings" {
            let mut profile = Profile {
                id: "work".into(),
                name: "Рабочий".into(),
                api,
                base_url: api.example().into(),
                json_only: false,
                models: vec![Model::manual(api, "gpt-4.1-mini").unwrap()],
            };
            profile.models[0].enabled = true;
            self.prefs.providers.push(profile);
            self.chat.active.choice = Some(Choice::new(
                &self.prefs.providers[1],
                &self.prefs.providers[1].models[0],
            ));
            self.open_ai_settings(Setup::Api);
            return;
        }
        let mut work = Workspace::empty();
        let plan = sample_order_plan();
        work.invoke("create_diagram", &plan).unwrap();
        self.chat.active.entries.push(Entry::User(
            "Построй IDEF0 для обработки заказа. Сначала принимаем заказ, потом собираем и выдаём клиенту.".into(),
        ));
        self.chat.complete(
            "Ollama · qwen3:8b".to_owned(),
            Ok(Box::new(Answer {
                message: "Подготовил два листа. На A-0 показан весь процесс, на A0 — три работы."
                    .into(),
                usage: Usage::default(),
                draft: Some(work),
                calls: 1,
            })),
            Usage::default(),
        );
        let r = self.chat.review.as_mut().unwrap();
        let id = r.doc.page().unwrap().blocks[1].id;
        r.select(r.doc.page_id(), Some(Selection::Block(id)));
        if view == "assistant-review" {
            self.check_draft();
        }
    }
}
