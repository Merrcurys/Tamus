//! Project-scoped conversations. Networking happens only on an explicit
//! request. Live tools run on the editor thread, one undo transaction per change.
mod composer;
mod connections;
#[cfg(windows)]
mod credentials;
mod review;
mod settings;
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
    Action(String),
    Progress(String),
    Error(String),
}

#[derive(Default)]
struct Thread {
    choice: Option<Choice>,
    source: Source,
    input: String,
    entries: Vec<Entry>,
    usage: Usage,
    share: bool,
    id: u64,
}

impl Thread {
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
        let history: Vec<_> = self
            .entries
            .iter()
            .filter(|e| !matches!(e, Entry::Info(_) | Entry::Action(_) | Entry::Progress(_)))
            .collect();
        for pair in history.windows(2).rev() {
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
    Invoke(
        String,
        serde_json::Value,
        mpsc::Sender<Result<serde_json::Value>>,
    ),
    Done(Result<Box<Answer>>),
}
struct Worker {
    events: Receiver<Event>,
    revision: u64,
    page: Option<Id>,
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
    Settings,
    Connection,
    Review,
}

#[derive(Default)]
pub(super) struct Chat {
    pub(super) docked: bool,
    active: Thread,
    other: Vec<Thread>,
    screen: Screen,
    keys: BTreeMap<String, Zeroizing<String>>,
    settings: Option<settings::Form>,
    worker: Option<Worker>,
    channel: Option<Channel>,
    inbox: Vec<tamus::assistant::Proposal>,
    review: Option<Review>,
    error: Option<String>,
    copied: bool,
    focus: bool,
}

impl Chat {
    pub(super) fn restore(_prefs: &Preferences) -> Self {
        #[cfg(windows)]
        {
            let mut chat = Self::default();
            for profile in &_prefs.providers {
                match credentials::load(_prefs, profile) {
                    Ok(Some(key)) => {
                        chat.keys.insert(profile.id.clone(), key);
                    }
                    Ok(None) => {}
                    Err(err) => chat.error = Some(err.to_string()),
                }
            }
            chat
        }
        #[cfg(not(windows))]
        Self::default()
    }

    pub(super) fn close_project(&mut self) {
        *self = Self {
            keys: std::mem::take(&mut self.keys),
            ..Default::default()
        };
    }
    fn busy(&self) -> bool {
        self.worker.is_some() || self.channel.as_ref().is_some_and(Channel::waiting)
    }
    fn can_message(&self) -> bool {
        !self.busy()
            && self
                .review
                .as_ref()
                .is_none_or(|r| !r.from_inbox && self.active.share == r.draft.edits_original())
    }
    pub(super) fn locked(&self) -> bool {
        self.busy() || self.review.is_some()
    }
    fn fresh(&mut self, source: Source, choice: Option<Choice>) {
        if self.locked() {
            return;
        }
        let previous = std::mem::replace(
            &mut self.active,
            Thread {
                choice,
                source,
                id: fastrand::u64(..),
                ..Default::default()
            },
        );
        if !previous.entries.is_empty() || !previous.input.is_empty() {
            self.other.insert(0, previous);
            self.other.truncate(19);
        }
        self.focus = true;
        self.screen = Screen::Chat;
        self.error = None;
    }
    fn switch_provider(&mut self, choice: Option<Choice>) {
        if self.active.choice.as_ref().map(|c| &c.provider) != choice.as_ref().map(|c| &c.provider)
            && !self.active.entries.is_empty()
        {
            let input = std::mem::take(&mut self.active.input);
            self.fresh(Source::Api, choice);
            self.active.input = input;
        } else {
            self.active.choice = choice;
        }
    }
    fn change_source(&mut self, source: Source) {
        if self.active.source == source || self.locked() {
            return;
        }
        if let Some(i) = self.other.iter().position(|t| t.source == source) {
            std::mem::swap(&mut self.active, &mut self.other[i]);
            self.error = None;
        } else {
            self.fresh(source, self.active.choice.clone());
        }
    }
    pub(super) fn sidebar(&mut self, ui: &mut Ui) {
        ui.label(bold("Чаты проекта", 14.));
        ui.label(subtle("До закрытия проекта"));
        ui.add_space(6.);
        ScrollArea::vertical().id_salt("chat-list").show(ui, |ui| {
            let title = |t: &Thread| {
                format!(
                    "{}  ·  {}",
                    if t.source == Source::Mcp {
                        "MCP"
                    } else {
                        "ИИ"
                    },
                    t.label()
                )
            };
            ui.add(egui::Button::selectable(true, title(&self.active)).truncate());
            let mut selected = None;
            ui.add_enabled_ui(!self.locked() && self.screen == Screen::Chat, |ui| {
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
                std::mem::swap(&mut self.active, &mut self.other[i]);
                self.error = None;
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
        let shared = self.active.share.then(|| doc.project());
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
                let key = self.keys.get(&profile.id).cloned().unwrap_or_default();
                let label = format!("{} · {}", profile.name, model.id);
                let profile = profile.clone();
                let id = model.id.clone();
                let turns = self.active.turns(&message);
                let draft = pending.cloned();
                let live = shared.is_some() && draft.is_none();
                let copy = shared.filter(|_| !live).cloned();
                let stop = Arc::new(AtomicBool::new(false));
                let cancel = stop.clone();
                let (tx, events) = mpsc::channel();
                let repaint = ctx.clone();
                std::thread::Builder::new()
                    .name("tamus-chat".into())
                    .stack_size(8 * 1024 * 1024)
                    .spawn(move || {
                        let mut invoke = |name: &str, args: &serde_json::Value| {
                            let (reply, result) = mpsc::channel();
                            tx.send(Event::Invoke(name.to_owned(), args.clone(), reply))
                                .map_err(|_| anyhow::anyhow!("Чат закрыт"))?;
                            repaint.request_repaint();
                            result.recv().context("Запрос остановлен")?
                        };
                        let answer = (|| {
                            let target = if live {
                                provider::Target::Open(&mut invoke)
                            } else {
                                let draft = draft.unwrap_or_else(Workspace::empty);
                                if let Some(p) = copy {
                                    draft.check_base(&p)?;
                                }
                                draft.into()
                            };
                            provider::ask(&profile, &key, &id, &turns, target, &cancel, |event| {
                                let _ = tx.send(Event::Progress(event));
                                repaint.request_repaint();
                            })
                        })()
                        .map(Box::new);
                        let _ = tx.send(Event::Done(answer));
                        repaint.request_repaint();
                    })
                    .context("Не удалось запустить запрос")?;
                self.worker = Some(Worker {
                    events,
                    revision: doc.revision(),
                    page,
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
            "Запрос остановлен. Уже выполненные правки можно отменить через Ctrl+Z.".into(),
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
                    self.review = Some(Review::new(draft));
                }
            }
            Err(e) => {
                self.active.usage.add(used);
                self.active.entries.push(Entry::Error(format!("{e:#}")));
            }
        }
    }
    fn poll(&mut self, ctx: &Context, editor: &mut Editor) {
        if let Some(w) = &mut self.worker {
            let result = loop {
                match w.events.try_recv() {
                    Ok(Event::Progress(mut event)) => {
                        if event.request != w.progress.request {
                            self.active.entries.push(Entry::Progress(format!(
                                "Шаг {} · Запрос к модели",
                                event.request
                            )));
                        }
                        if let Some(note) = event.note.take() {
                            self.active.entries.push(Entry::Progress(note));
                        }
                        if let Some(action) = &event.action {
                            self.active.entries.push(Entry::Action(format!(
                                "Шаг {} · Действие {} · {}",
                                event.request,
                                event.calls,
                                action_label(action)
                            )));
                        }
                        w.progress = event;
                    }
                    Ok(Event::Invoke(name, args, reply)) => {
                        if w.revision != editor.doc.revision() {
                            break Some(Err(anyhow::anyhow!(
                                "Проект изменился во время запроса. Чат остановлен, чтобы сохранить ваши правки."
                            )));
                        }
                        let result = w.page.context("Откройте диаграмму").and_then(|current| {
                            if name == "inspect_diagram" {
                                return tamus::assistant::inspect_open(
                                    editor.project(),
                                    current,
                                    &args,
                                );
                            }
                            let (page, data) =
                                editor.doc.edit("Изменения из чата", |p| {
                                    tamus::assistant::edit_open(p, current, &name, &args)
                                })?;
                            w.page = Some(page);
                            w.revision = editor.doc.revision();
                            if editor.view == View::Chat {
                                self.docked = true;
                            }
                            let moved = editor.doc.page_id() != page;
                            editor.go_tab(page, None, true);
                            if moved || name == "create_diagram" {
                                editor.canvas.fit();
                            }
                            Ok(data)
                        });
                        let message = match &result {
                            Ok(data) => {
                                let page = data["sheet"]["page"]
                                    .as_i64()
                                    .and_then(|id| editor.project().page(id));
                                let status = if name == "inspect_diagram" {
                                    "Прочитан"
                                } else {
                                    "Применено"
                                };
                                if let Some(page) = page {
                                    format!(
                                        "{status} · Лист №{} · Блоков {} · Стрелок {}",
                                        page.id,
                                        page.blocks.len(),
                                        page.arrows.len()
                                    )
                                } else {
                                    status.to_owned()
                                }
                            }
                            Err(e) => format!("Команда не выполнена · {e}"),
                        };
                        self.active.entries.push(Entry::Progress(message));
                        let _ = reply.send(result);
                        ctx.request_repaint();
                        break None;
                    }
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
                self.complete(worker.label.clone(), result, worker.progress.usage);
            }
        }
        if let Some(channel) = self.channel.as_mut().filter(|c| c.waiting()) {
            match channel.receive(editor.project()) {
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
        match self.screen {
            Screen::Settings => self.settings_view(ui, &mut editor.prefs),
            Screen::Connection => self.connection_view(ui, editor),
            Screen::Review => self.review_view(ui, editor),
            Screen::Chat => self.conversation(ui, editor),
        }
    }
}

impl Editor {
    pub(super) fn chat_view(&mut self, ui: &mut Ui) {
        let mut chat = std::mem::take(&mut self.chat);
        chat.show(ui, self);
        self.chat = chat;
    }
    pub(super) fn poll_chat(&mut self, ctx: &Context) {
        let pending = self.chat.busy();
        if pending {
            let mut chat = std::mem::take(&mut self.chat);
            chat.poll(ctx, self);
            self.chat = chat;
            if !self.chat.busy() && self.view != View::Chat && !self.chat.docked {
                self.notify("В чате с ИИ есть новый ответ.");
            }
        }
    }
}

#[cfg(any(test, feature = "screenshot"))]
fn sample_plan() -> serde_json::Value {
    serde_json::json!({"title":"Приём заявок","notation":"dfd",
            "blocks":[{"id":"u","kind":"external","name":"Клиент"},
                      {"id":"p","name":"Принять заявку"}],
            "flows":[{"from":"u","to":"p","name":"Заявка"},
                     {"from":"p","to":"u","name":"Ответ"}]})
}

fn card(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    Frame::NONE
        .fill(palette().paper)
        .stroke(Stroke::new(1_f32, palette().line))
        .corner_radius(12)
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            contents(ui);
        });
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
        "branch_control" => "Разветвление управления внутри листа",
        "decompose_block" => "Декомпозиция блока",
        _ => "Проверка команды",
    }
}

#[cfg(feature = "screenshot")]
impl Editor {
    pub(super) fn test_assistant(&mut self, view: &str) {
        self.switch(View::Chat);
        if view == "assistant-empty" {
            return;
        }
        if view == "assistant-mcp" {
            self.chat.active.source = Source::Mcp;
            self.chat.connect(&self.prefs);
            return;
        }
        let api = provider::Api::Compatible;
        let mut models = vec![];
        for name in ["gpt-5", "gpt-5-mini", "gpt-4.1", "o3", "o4-mini"] {
            let mut m = Model::manual(api, name).unwrap();
            m.enabled = models.len() < 2;
            m.reasoning = models.is_empty();
            models.push(m);
        }
        let p = Profile {
            id: "example".into(),
            name: "Пример".into(),
            base_url: api.example().into(),
            api,
            models,
        };
        self.prefs.providers = vec![p];
        self.chat.active.choice = Choice::first(&self.prefs.providers);
        if view == "assistant-settings" {
            self.chat.configure(&self.prefs.providers);
            return;
        }
        let mut work = Workspace::empty();
        work.invoke("create_diagram", &sample_plan()).unwrap();
        self.chat.active.entries.push(Entry::User(
            "Построй DFD приёма заявок. Клиент отправляет заявку и получает ответ.".into(),
        ));
        self.chat
            .active
            .entries
            .push(Entry::Action("Шаг 1 · Действие 1 · Просмотр листа".into()));
        let usage = Usage {
            input: 562,
            output: 174,
            requests: 2,
            reports: 2,
            reasoning: 32,
        };
        self.chat.complete("Пример · gpt-5".to_owned(),Ok(Box::new(Answer{
            message:"В черновике два объекта и два потока данных. Проверьте названия на диаграмме перед добавлением в проект.".into(),
            usage,draft:Some(work),calls:1
        })),usage);
        if view == "assistant-review" {
            self.chat.screen = Screen::Review;
        }
    }
}
