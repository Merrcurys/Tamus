//! Explicit publication for shared projects. Credentials live for the current
//! connection only. All network and archive operations run off the UI thread.
use super::*;
use egui::{Align, Frame, Layout, ScrollArea, TextEdit};
mod branches;
mod copies;
mod personal;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use tamus::merge::{self, Choices, Conflict, Outcome, Pick};
use tamus::{
    compare::Diff,
    team::{Client, Info, Key as AccessKey, Problem, Revision, Role},
};

mod refresh;
struct Link {
    client: Client,
    info: Info,
    recent: Vec<Revision>,
    base: Revision,
    original: Project,
    saved_at: Option<u64>,
}
impl Link {
    fn load(client: Client) -> Result<Self> {
        let info = client.info()?;
        let original = client.open(&info.head)?;
        let recent = client.history(info.head.number.checked_add(1))?;
        ensure!(recent.first() == Some(&info.head), Problem::Corrupt);
        Ok(Self {
            client,
            base: info.head.clone(),
            info,
            recent,
            original,
            saved_at: None,
        })
    }
    fn behind(&self) -> bool {
        self.info.head.number > self.base.number
    }
    fn edited(&self, revision: u64) -> bool {
        self.saved_at != Some(revision)
    }
    fn title(&self) -> String {
        if self.info.branch == 0 {
            self.info.title.clone()
        } else {
            format!("{} · ветка №{}", self.info.title, self.info.branch)
        }
    }
    fn can_publish(&self) -> bool {
        self.info.member.active
            && self.info.member.role == Role::Editor
            && (self.info.branch == 0 || self.info.groups.is_empty())
            && !self.behind()
            && (self.info.groups.is_empty()
                || self.original.models.iter().any(|m| self.info.can_edit(m))
                || self
                    .original
                    .catalogs()
                    .iter()
                    .any(|q| self.info.can_edit_catalog(q.qualifier())))
    }
}
struct Outgoing {
    project: Project,
    data: Vec<u8>,
    diff: Diff,
    revision: u64,
    base: u64,
}
impl Outgoing {
    fn prepare(old: &Project, new: Project, revision: u64, base: u64) -> Result<Self> {
        let data = new.rsf()?;
        let project = Project::from_rsf(&data)?;
        let diff = old.compare(&project)?;
        Ok(Self {
            project,
            data,
            diff,
            revision,
            base,
        })
    }
}
struct Proposal {
    remote: Project,
    head: Revision,
    choices: Choices,
    conflicts: Vec<Conflict>,
    reassigned: std::collections::BTreeMap<Id, Id>,
    prepared: Option<(Box<Project>, Diff, Diff)>,
}
impl Proposal {
    fn build(
        base: &Project,
        mine: &Project,
        remote: Project,
        head: Revision,
        choices: Choices,
    ) -> Result<Self> {
        let proposed = merge::prepare(base, mine, &remote, &choices)?;
        let mut plan = Self {
            remote,
            head,
            choices,
            conflicts: vec![],
            reassigned: proposed.reassigned,
            prepared: None,
        };
        match proposed.outcome {
            Outcome::Review(items) => plan.conflicts = items,
            Outcome::Ready(p) => {
                let received = proposed.normalized.as_deref().unwrap_or(mine).compare(&p)?;
                let written = plan.remote.compare(&p)?;
                plan.prepared = Some((p, received, written));
            }
        }
        Ok(plan)
    }
}
enum Reply {
    ReviewSaved,
    Branches(branches::Form),
    Comment(tamus::team::Branch),
    Reloaded(Box<refresh::Received>),
    Combined(Box<Proposal>),
    Join(Box<Link>),
    Updated(Info, Option<Vec<Revision>>),
    Older(Vec<Revision>),
    Fetched(Revision, Box<Project>, bool),
    Prepared(Box<Outgoing>),
    ChangedKey(Box<(Client, Info)>),
    Unconfirmed(String),
    Sent(Revision, Box<Project>, u64),
}
struct Task {
    label: &'static str,
    writing: bool,
    result: Receiver<Result<Reply>>,
}
#[derive(Default)]
pub(super) struct Desk {
    address: String,
    key_file: String,
    ca_file: String,
    personal: Option<personal::Form>,
    copies: Option<copies::Form>,
    branches: Option<branches::Form>,
    error: Option<String>,
    task: Option<Task>,
    staged: Option<Box<Link>>,
    live: Option<Box<Link>>,
    outgoing: Option<Box<Outgoing>>,
    proposal: Option<Box<Proposal>>,
    message: String,
    incoming: Option<(Revision, Box<Project>)>,
    disconnect: bool,
    reconnect: bool,
    more: bool,
    last_check: Option<Instant>,
    offline: bool,
}

impl Desk {
    pub(super) fn allows_rename(&self, project: &Project, page: Id, stream: Option<Id>) -> bool {
        let Some(link) = self.live.as_ref() else {
            return true;
        };
        let info = &link.info;
        info.member.active
            && info.member.role == Role::Editor
            && (info.groups.is_empty()
                || info.branch == 0
                    && project.models.iter().all(|m| {
                        let affected = m.pages.contains_key(&page)
                            || stream.is_some_and(|s| {
                                m.pages.values().any(|d| {
                                    d.arrows.iter().any(|a| a.stream == s && !a.alternative)
                                })
                            });
                        !affected || info.can_edit(m)
                    }))
    }
    pub(super) fn title(&self) -> Option<String> {
        self.live.as_ref().map(|l| l.title())
    }
    pub(super) fn badge(&self, rev: u64) -> Option<String> {
        let l = self.live.as_ref()?;
        let mark = if self.offline {
            "  ·  нет связи".to_string()
        } else if l.behind() {
            format!("  →  №{}", l.info.head.number)
        } else if l.edited(rev) {
            "  •".into()
        } else {
            String::new()
        };
        let active = if l.info.branch == 0 {
            "Команда".to_owned()
        } else {
            format!("Ветка №{}", l.info.branch)
        };
        Some(format!("{active}  ·  №{}{mark}", l.base.number))
    }
    pub(super) fn scope_hint(
        &self,
        view: View,
        model: Option<&tamus::Model>,
        catalog: Id,
        nested: bool,
    ) -> Option<(&'static str, &'static str)> {
        let link = self.live.as_ref()?;
        let info = &link.info;
        if info.member.role == Role::Viewer || !info.member.active {
            return Some((
                "Только чтение",
                "Ваши изменения можно сохранить в локальной копии. Для публикации нужен доступ редактора.",
            ));
        }
        if info.groups.is_empty() {
            return None;
        }
        if info.branch != 0 {
            return Some((
                "Только чтение",
                "Права группы действуют в главной ветке. В других ветках публикация доступна редакторам всего проекта.",
            ));
        }
        match view {
            View::Diagram if model.is_some_and(|m| info.can_edit(m)) => Some((
                "Правка модели",
                "Можно публиковать изменения этой модели. Для правки общего потока нужны права на все модели, в которых он используется.",
            )),
            View::Catalog if !nested && info.can_edit_catalog(catalog) => Some((
                "Правка полей",
                "Можно публиковать значения обычных полей существующих записей. Изменения структуры, формул, вложений, матриц и истории цен останутся локальными.",
            )),
            View::Diagram | View::Catalog | View::Matrix | View::Reports | View::Charts => Some((
                "Только локально",
                "В этом разделе изменения можно сохранить в личной копии. Группа не даёт прав на их публикацию.",
            )),
            _ => None,
        }
    }
    pub(super) fn writing(&self) -> bool {
        self.task.as_ref().is_some_and(|t| t.writing)
    }
    pub(super) fn record_version(&mut self, revision: u64) {
        if let Some(l) = &mut self.live {
            l.saved_at = Some(revision);
        }
    }
    pub(super) fn take_staged(&mut self) -> Option<Project> {
        let link = self.staged.take()?;
        let p = link.original.clone();
        *self = Self {
            more: link.recent.len() >= 100,
            live: Some(link),
            last_check: Some(Instant::now()),
            ..Default::default()
        };
        Some(p)
    }
    fn start(
        &mut self,
        ctx: &Context,
        label: &'static str,
        writing: bool,
        job: impl FnOnce() -> Result<Reply> + Send + 'static,
    ) {
        if self.task.is_some() {
            return;
        }
        self.error = None;
        let (sender, result) = mpsc::channel();
        let wake = ctx.clone();
        let worker = std::thread::Builder::new()
            .name("tamus-team".into())
            .spawn(move || {
                let _ = sender.send(job());
                wake.request_repaint();
            });
        if let Err(e) = worker {
            self.error = Some(e.to_string());
            return;
        }
        self.task = Some(Task {
            label,
            writing,
            result,
        });
    }
    fn poll(&mut self) -> Option<Result<Reply>> {
        let result = match self.task.as_ref()?.result.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!(
                "Проверить состояние проекта не удалось. Обновите журнал."
            )),
            Err(TryRecvError::Empty) => return None,
        };
        self.task = None;
        Some(result)
    }
    fn join(&mut self, ctx: &Context) {
        let path = PathBuf::from(self.key_file.trim());
        let addr = self.address.clone();
        let authority =
            (!self.ca_file.trim().is_empty()).then(|| PathBuf::from(self.ca_file.trim()));
        self.start(ctx, "Получаю проект", false, move || {
            let key = AccessKey::read(&path)?;
            Ok(Reply::Join(Box::new(Link::load(Client::with_ca(
                &addr,
                key,
                authority.as_deref(),
            )?)?)))
        });
    }
    fn refresh(&mut self, ctx: &Context) {
        let Some(link) = &self.live else {
            return;
        };
        let c = link.client.clone();
        let current = link.recent.first().cloned();
        self.last_check = Some(Instant::now());
        self.start(ctx, "Проверяю журнал", false, move || {
            let info = c.info()?;
            let recent = if current.as_ref() == Some(&info.head) {
                None
            } else {
                let rows = c.history(info.head.number.checked_add(1))?;
                anyhow::ensure!(rows.first() == Some(&info.head), Problem::Corrupt);
                Some(rows)
            };
            Ok(Reply::Updated(info, recent))
        });
    }
    fn older(&mut self, ctx: &Context) {
        let Some(link) = &self.live else {
            return;
        };
        let c = link.client.clone();
        let Some(before) = link.recent.last().map(|r| r.number) else {
            return;
        };
        self.start(
            ctx,
            "Получаю предыдущие версии",
            false,
            move || Ok(Reply::Older(c.history(Some(before))?)),
        );
    }
    fn fetch(&mut self, ctx: &Context, r: Revision, compare: bool) {
        let Some(link) = &self.live else {
            return;
        };
        let c = link.client.clone();
        self.start(ctx, "Открываю версию", false, move || {
            let p = c.open(&r)?;
            Ok(Reply::Fetched(r, Box::new(p), compare))
        });
    }
    fn combine(&mut self, ctx: &Context, project: Project) {
        let Some(link) = self.live.as_ref().filter(|l| l.behind()) else {
            return;
        };
        let base = link.original.clone();
        let client = link.client.clone();
        let head = link.info.head.clone();
        let previous = self.proposal.take().filter(|v| v.head == head);
        self.start(ctx, "Объединяю правки", false, move || {
            let (remote, choices) = if let Some(plan) = previous {
                (plan.remote, plan.choices)
            } else {
                (client.open(&head)?, Choices::new())
            };
            Ok(Reply::Combined(Box::new(Proposal::build(
                &base, &project, remote, head, choices,
            )?)))
        });
    }
    fn prepare(&mut self, ctx: &Context, project: Project, rev: u64) {
        let Some(link) = self.live.as_ref().filter(|l| l.can_publish()) else {
            return;
        };
        let old = link.original.clone();
        let base = link.base.number;
        let info = link.info.clone();
        self.start(ctx, "Сверяю изменения", false, move || {
            let out = Outgoing::prepare(&old, project, rev, base)?;
            info.check_publication(&old, &out.data)?;
            Ok(Reply::Prepared(Box::new(out)))
        });
    }
    fn publish(&mut self, ctx: &Context, revision: u64) {
        let Some(link) = self.live.as_ref().filter(|l| l.can_publish()) else {
            return;
        };
        let Some(out) = self.outgoing.take() else {
            return;
        };
        if out.revision != revision || link.base.number != out.base {
            self.error = Some("Проект изменился. Проверьте правки ещё раз.".into());
            return;
        }
        let c = link.client.clone();
        let message = self.message.clone();
        self.start(ctx, "Публикую версию", true, move || match c
            .publish(out.base, &message, &out.data)
        {
            Ok(r) => Ok(Reply::Sent(r, Box::new(out.project), revision)),
            Err(e) if e.downcast_ref::<Problem>().is_none() => {
                Ok(Reply::Unconfirmed(format!("{e:#}")))
            }
            Err(e) => Err(e),
        });
    }
}

fn stamp(rev: &Revision) -> String {
    rev.time
        .with_timezone(&chrono::Local)
        .format("%d.%m.%Y  ·  %H:%M")
        .to_string()
}
fn line(ui: &mut Ui, label: RichText) {
    let full = label.text().to_owned();
    ui.add(egui::Label::new(label).truncate())
        .on_hover_text(full);
}
fn card(ui: &mut Ui, color: Color, contents: impl FnOnce(&mut Ui)) {
    Frame::NONE
        .fill(color)
        .inner_margin(10)
        .corner_radius(8.)
        .stroke(Stroke::new(1.0_f32, palette().line))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.;
            contents(ui);
        });
}
fn pick_button(ui: &mut Ui, title: &str, chosen: bool) -> bool {
    let resp = ui.add_sized(
        [ui.available_width(), ui.spacing().interact_size.y],
        egui::Button::new(title).selected(chosen),
    );
    if chosen {
        let center = resp.rect.left_center() + vec2(16., 0.);
        glyph(
            ui.painter(),
            egui::Rect::from_center_size(center, Vec2::splat(16.)),
            palette().accent,
            Glyph::Check,
        );
    }
    resp.clicked()
}

fn order_choices(
    ui: &mut Ui,
    db: &tamus::Database,
    key: &str,
    order: &merge::OrderReview,
    choices: &mut Choices,
) {
    let per_page = if ui.ctx().screen_rect().height() < 660. {
        4
    } else {
        6
    };
    let count = order.rows.len();
    let pages = count.div_ceil(per_page);
    let id = ui.make_persistent_id(("order-review", key));
    let mut page = ui
        .data(|d| d.get_temp::<usize>(id))
        .unwrap_or_else(|| {
            order
                .rows
                .iter()
                .position(|row| row[1] != row[2])
                .unwrap_or(0)
                / per_page
        })
        .min(pages.saturating_sub(1));
    if pages > 1 {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(page > 0, egui::Button::new("Назад").small())
                .clicked()
            {
                page -= 1;
            }
            if ui
                .add_enabled(page + 1 < pages, egui::Button::new("Далее").small())
                .clicked()
            {
                page += 1;
            }
            ui.label(subtle(format!("Страница {} из {pages}", page + 1)));
        });
        ui.data_mut(|d| d.insert_temp(id, page));
    }
    let from = page * per_page;
    let visible = &order.rows[from..(from + per_page).min(count)];
    let mut selection = None;
    ui.columns(3, |columns| {
        for (i, (side, title)) in [
            (None, "Было"),
            (Some(Pick::Local), "У меня"),
            (Some(Pick::Remote), "На сервере"),
        ]
        .into_iter()
        .enumerate()
        {
            let ui = &mut columns[i];
            let width = ui.available_width();
            ui.spacing_mut().item_spacing.y = 2.;
            let row_height = ui.spacing().interact_size.y;
            let chosen = side.is_some() && choices.get(key).copied() == side;
            if let Some(side) = side {
                if pick_button(ui, title, chosen) {
                    selection = Some(side);
                }
            } else {
                ui.add_sized([width, row_height], egui::Label::new(subtle(title)));
            }
            for (offset, row) in visible.iter().enumerate() {
                let name = db.label(row[i]).replace(['\r', '\n', '\t'], " ");
                let pos = order.first + from + offset;
                let caption = if name.trim().is_empty() {
                    format!("#{}", row[i])
                } else {
                    name
                };
                let full = format!("{pos}. {caption}  ·  #{}", row[i]);
                let label = format!("{pos}. {caption}");
                let changed = row[i] != row[0];
                if let Some(side) = side {
                    let text = RichText::new(label).size(13.).color(if changed {
                        palette().accent
                    } else {
                        palette().ink
                    });
                    let resp = ui
                        .add_sized(
                            [width, row_height],
                            egui::Button::selectable(chosen, text).truncate(),
                        )
                        .on_hover_text(full);
                    if resp.clicked() {
                        selection = Some(side);
                    }
                } else {
                    ui.add_sized(
                        [width, row_height],
                        egui::Label::new(subtle(label)).truncate(),
                    )
                    .on_hover_text(full);
                }
            }
        }
    });
    if let Some(pick) = selection {
        choices.insert(key.to_owned(), pick);
    }
}

fn revision_row(ui: &mut Ui, r: &Revision, base: bool) -> bool {
    let mut compare = false;
    card(
        ui,
        if base {
            palette().select
        } else {
            palette().paper
        },
        |ui| {
            ui.horizontal(|ui| {
                ui.label(bold(format!("№{}", r.number), 15.).color(palette().accent));
                ui.label(subtle(stamp(r)));
                if base {
                    ui.label(bold("Ваша версия", 13.).color(palette().accent));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    compare = ui.small_button("Сравнить").clicked();
                });
            });
            line(ui, bold(&r.message, 15.));
            line(ui, subtle(&r.author));
        },
    );
    compare
}

impl Editor {
    pub(super) fn clean_team_dialog(&mut self) {
        if !matches!(self.dialog, Some(Dialog::Confirm(Request::Shared)))
            && !matches!(self.after_save, Some(Request::Shared))
        {
            self.team.staged = None;
        }
        if !matches!(self.dialog, Some(Dialog::Team)) && !self.team.writing() {
            self.team.task = None;
            self.team.proposal = None;
            self.team.incoming = None;
            self.team.outgoing = None;
            self.team.personal = None;
            self.team.copies = None;
            self.team.branches = None;
            self.team.key_file.clear();
            self.team.ca_file.clear();
        }
    }

    /// Check only a connected project's metadata. Receiving the model or
    /// publishing changes always takes a separate, explicit user action.
    pub(super) fn check_team(&mut self, ctx: &Context) {
        const INTERVAL: Duration = Duration::from_secs(60);
        if self.team.live.is_none() || self.dialog.is_some() {
            return;
        }
        if let Some(reply) = self.team.poll() {
            match reply {
                Ok(Reply::Updated(info, log)) => {
                    let alert = self
                        .team
                        .live
                        .as_ref()
                        .filter(|l| l.info.head.number < info.head.number)
                        .map(|_| {
                            format!(
                                "Новая версия №{} · {} · Ctrl+Shift+J для сравнения",
                                info.head.number, info.head.author
                            )
                        });
                    self.apply_reply(ctx, Ok(Reply::Updated(info, log)));
                    if let Some(message) = alert {
                        self.notify(message);
                    }
                }
                Err(e) => {
                    if !self.team.offline {
                        self.notify(format!("Не удалось обновить журнал · {e}"));
                    }
                    self.team.offline = true;
                }
                Ok(_) => {}
            }
            self.team.last_check = Some(Instant::now());
        }
        if self.team.task.is_none() {
            let last = *self.team.last_check.get_or_insert_with(Instant::now);
            let delay = INTERVAL.saturating_sub(last.elapsed());
            if delay.is_zero() {
                self.team.refresh(ctx);
            } else {
                ctx.request_repaint_after(delay);
            }
        }
    }
    pub(super) fn open_team(&mut self) {
        if self.team.writing() {
            self.dialog = Some(Dialog::Team);
            return;
        }
        self.team.task = None;
        self.team.error = self.team.offline.then(|| {
            "Не удалось связаться с сервером. Обновите журнал для повторной проверки.".into()
        });
        self.team.outgoing = None;
        self.team.incoming = None;
        self.team.staged = None;
        self.team.proposal = None;
        self.team.disconnect = false;
        self.team.reconnect = false;
        self.team.personal = None;
        self.team.copies = None;
        self.team.branches = None;
        if self.team.address.is_empty() {
            self.team.address = format!("http://{}", tamus::team::DEFAULT_ADDRESS);
        }
        self.dialog = Some(Dialog::Team);
    }
    // A worker never changes the active session. Check its result on the UI
    // thread and use the normal unsaved-changes prompt for a new document.
    fn apply_reply(&mut self, ctx: &Context, result: Result<Reply>) -> bool {
        let reply = match result {
            Ok(reply) => reply,
            Err(e) => {
                if self.team.branches.is_some()
                    && e.downcast_ref::<Problem>() == Some(&Problem::Conflict)
                {
                    self.team.error = Some("Ветка уже изменилась. Скопируйте свой текст, вернитесь к списку и обновите его перед повторной попыткой.".into());
                    return true;
                }
                if e.downcast_ref::<Problem>() == Some(&Problem::Conflict) {
                    self.team.refresh(ctx);
                }
                self.team.error = Some(format!("{e:#}"));
                return true;
            }
        };
        match reply {
            Reply::ReviewSaved => {
                if let Some(f) = &mut self.team.copies {
                    f.saved = true;
                }
            }
            Reply::Branches(form) => self.team.branches = Some(form),
            Reply::Comment(branch) => self.branch_annotated(branch),
            Reply::Reloaded(received) => return self.received(*received),
            Reply::Combined(plan) => self.team.proposal = Some(plan),
            Reply::Join(link) => {
                self.team.staged = Some(link);
                self.request(Request::Shared);
                return false;
            }
            Reply::Prepared(out) => {
                self.team.outgoing = Some(out);
            }
            Reply::Updated(info, log) => {
                if let Some(link) = self.team.live.as_mut() {
                    self.team.offline = false;
                    if let Some(log) = log {
                        self.team.more = log.len() >= 100;
                        link.recent = log;
                    }
                    link.info = info;
                }
            }
            Reply::ChangedKey(pair) => {
                return self.changed_key(ctx, *pair);
            }
            Reply::Older(mut rows) => {
                if let Some(link) = self.team.live.as_mut() {
                    self.team.more = rows.len() >= 100;
                    link.recent.append(&mut rows);
                }
            }
            Reply::Fetched(r, p, true) => {
                return !self.compare_remote(
                    *p,
                    format!("№{}  ·  {}  ·  {}", r.number, r.author, r.message),
                );
            }
            Reply::Fetched(r, p, false) => {
                self.team.incoming = Some((r, p));
            }
            Reply::Unconfirmed(message) => {
                // A disconnected proxy might have forwarded the request.
                // Query metadata only. Never retry a PUT or mark the draft
                // as saved without a verified server acknowledgement.
                self.team.refresh(ctx);
                self.team.error = Some(message);
            }
            Reply::Sent(r, p, rev) => {
                if let Some(link) = self.team.live.as_mut() {
                    self.team.offline = false;
                    link.base = r.clone();
                    link.original = *p;
                    link.saved_at = Some(rev);
                    if link.info.head.number != r.number {
                        link.recent.insert(0, r.clone());
                    }
                    link.info.head = r.clone();
                    if self.working.is_none() && self.doc.revision() == rev {
                        self.doc.mark_saved();
                        self.clear_backup();
                    }
                    self.team.message.clear();
                    self.notify(format!("Опубликована версия №{} · {}", r.number, r.author));
                }
                return false;
            }
        }
        true
    }
    fn accept_incoming(&mut self) -> bool {
        let Some((r, p)) = self.team.incoming.take() else {
            return false;
        };
        let updated = (*p).clone();
        self.keep_location(|e| e.replace_document(*p, "Получить версию с сервера"));
        if let Some(link) = self.team.live.as_mut() {
            link.base = r.clone();
            link.original = updated;
            link.saved_at = Some(self.doc.revision());
        }
        if self.working.is_none() {
            self.doc.mark_saved();
            self.clear_backup();
        }
        self.versions = Default::default();
        self.notify(format!("Открыта версия №{} · Ctrl+Z для отмены", r.number));
        true
    }

    pub(super) fn team_dialog(&mut self, ui: &mut Ui) -> bool {
        let w = (ui.ctx().screen_rect().width() - 86.).clamp(380., 558.);
        ui.set_width(w);
        if let Some(result) = self.team.poll() {
            if !self.apply_reply(ui.ctx(), result) {
                return false;
            }
            ui.ctx()
                .request_discard("Получен ответ для окна совместной работы");
        }
        if let Some(task) = &self.team.task {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.heading(task.label);
            });
            if self.team.copies.is_some() {
                ui.label(subtle(
                    "Дождитесь записи ZIP. Черновик останется в редакторе.",
                ));
            } else if task.writing {
                ui.label(subtle(
                    "Дождитесь подтверждения сервера. Локальные правки остаются у вас.",
                ));
            } else if ui.button("Отмена").clicked() {
                self.team.task = None;
            }
            return true;
        }
        let max_h = ui.ctx().screen_rect().height() - 46.;
        ScrollArea::vertical().id_salt("team-dialog-scroll").max_height(max_h).auto_shrink([false,true]).show(ui,|ui|{
            if let Some(error)=self.team.error.as_ref() {
                ui.colored_label(palette().danger,error);
            }
            if self.team.live.is_none() || self.team.reconnect {
                return self.connect_form(ui);
            }
            if self.team.personal.is_some(){ return self.personal_form(ui); }
            if self.team.copies.is_some(){ return self.copies_form(ui); }
            if self.team.branches.is_some(){ return self.branch_form(ui); }
            if self.team.disconnect {
                ui.heading("Отключиться от общего проекта?");
                ui.label("Текущая модель останется в редакторе. Для повторного подключения понадобится ключ.");
                return ui.horizontal(|ui|{
                    if ui.button("Назад").clicked(){self.team.disconnect=false;}
                    if ui.button("Отключиться").clicked() {
                        self.team=Desk::default();
                        self.notify("Отключено · для записи локальной копии используйте Ctrl+Shift+S");
                        return false;
                    }
                    true
                }).inner;
            }
            if self.team.proposal.is_some(){ return self.merge_form(ui); }
            if self.team.incoming.is_some() {return self.incoming_form(ui);}
            if self.team.outgoing.is_some() {return self.publish_form(ui);}
            self.team_activity(ui)
        }).inner
    }
    fn connect_form(&mut self, ui: &mut Ui) -> bool {
        ui.horizontal_wrapped(|ui| {
            ui.heading("Открыть общий проект");
            if ui
                .link("Участники и группы…")
                .on_hover_text("Управление правами на компьютере сервера")
                .clicked()
            {
                self.open_admin();
            }
        });
        ui.label("Введите адрес сервера Tamus и выберите личный ключ, который вам передал владелец проекта.");
        section(ui, "Адрес проекта");
        ui.add(
            TextEdit::singleline(&mut self.team.address)
                .hint_text("https://…")
                .desired_width(f32::INFINITY),
        );
        section(ui, "Файл ключа");
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.team.key_file)
                    .desired_width((ui.available_width() - 100.).max(100.))
                    .hint_text("Путь к файлу .tamus-key"),
            );
            if ui.button("Выбрать…").clicked() {
                #[cfg(target_os = "linux")]
                if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
                    self.team.error =
                        Some("Диалог недоступен. Вставьте путь к файлу ключа.".into());
                    return;
                }
                if let Some(p) = rfd::FileDialog::new()
                    .set_title("Личный ключ Tamus")
                    .add_filter("Ключ участника", &["tamus-key"])
                    .pick_file()
                {
                    self.team.key_file = p.display().to_string();
                }
            }
        });
        if self
            .team
            .address
            .trim_start()
            .to_ascii_lowercase()
            .starts_with("https://")
        {
            ui.collapsing("Сертификат организации", |ui| {
                ui.label(subtle("Для внутреннего центра сертификации укажите путь к его открытому сертификату PEM. Оставьте поле пустым для обычной проверки HTTPS."));
                ui.add(TextEdit::singleline(&mut self.team.ca_file)
                    .hint_text("Путь к файлу .pem")
                    .desired_width(f32::INFINITY));
            });
        } else {
            self.team.ca_file.clear();
        }
        ui.label(subtle(
            "Ключ не записывается в настройки или проект. Для внешнего сервера нужен HTTPS.",
        ));
        ui.separator();
        let mut keep = true;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(
                !self.team.key_file.trim().is_empty() && !self.team.address.trim().is_empty(),
                |ui| {
                    if primary(ui, "Подключиться").clicked() {
                        self.team.join(ui.ctx());
                    }
                },
            );
            if ui.button("Отмена").clicked() {
                if self.team.live.is_some() {
                    self.team.reconnect = false;
                    self.team.error = None;
                } else {
                    keep = false;
                }
            }
        });
        keep
    }
    fn publish_form(&mut self, ui: &mut Ui) -> bool {
        let Some(out) = self.team.outgoing.as_ref() else {
            return true;
        };
        let Some(l) = self.team.live.as_ref() else {
            return false;
        };
        ui.heading("Публикация изменений");
        line(
            ui,
            subtle(format!(
                "{}    ·    {}    ·    На основе №{}",
                l.title(),
                l.info.member.name,
                out.base
            )),
        );
        if out.data.len() as u64 == l.base.bytes && l.base.verify(&out.data).is_ok() {
            ui.label("Эта версия уже на сервере.");
            if ui.button("К журналу").clicked() {
                self.team.outgoing = None;
            }
            return true;
        }
        if out.diff.changes.is_empty() {
            ui.label("У объектов модели нет видимых изменений. Отличаться могут внутренние данные или параметры проекта.");
        } else {
            ui.label(bold(out.diff.summary(), 15.));
            ScrollArea::vertical()
                .id_salt("upload")
                .auto_shrink([false, true])
                .max_height(122.)
                .show(ui, |ui| {
                    for change in out.diff.changes.iter().take(100) {
                        line(
                            ui,
                            RichText::new(format!(
                                "{}   ·   {}   ·   {}",
                                change.state.title(),
                                change.kind.title(),
                                change.title
                            )),
                        );
                    }
                    if out.diff.changes.len() > 100 {
                        ui.label(subtle("Полный список доступен через сравнение версий."));
                    }
                });
        }
        section(ui, "Описание для команды");
        ui.add(
            TextEdit::singleline(&mut self.team.message)
                .hint_text("Что изменилось и зачем")
                .char_limit(320)
                .desired_width(f32::INFINITY),
        );
        ui.label(subtle(format!(
            "Участники смогут скачать весь проект с вложениями ({:.1} КБ).",
            out.data.len() as f64 / 1024.
        )));
        ui.separator();
        let mut compare = false;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!self.team.message.trim().is_empty(), |ui| {
                if primary(ui, "Опубликовать").clicked() {
                    self.team.publish(ui.ctx(), self.doc.revision());
                }
            });
            if ui.button("Назад").clicked() {
                self.team.outgoing = None;
            }
            compare = ui.link("Посмотреть разницу").clicked();
        });
        if compare && let Some(l) = self.team.live.as_ref() {
            let (p, label) = (
                l.original.clone(),
                format!("Общая версия №{}", l.base.number),
            );
            self.team.outgoing = None;
            return !self.compare_remote(p, label);
        }
        true
    }
    fn incoming_form(&mut self, ui: &mut Ui) -> bool {
        let Some((r, _)) = self.team.incoming.as_ref() else {
            return true;
        };
        ui.heading(format!("Получить версию №{}?", r.number));
        line(ui, bold(&r.message, 16.));
        line(ui, subtle(format!("{}   ·   {}", r.author, stamp(r))));
        ui.label("Редактор заменит текущую модель версией с сервера. Вернуться к прежним правкам можно через Ctrl+Z.");
        if self
            .team
            .live
            .as_ref()
            .is_some_and(|l| l.edited(self.doc.revision()))
        {
            ui.colored_label(
                palette().amber,
                "У вас есть свои правки. Сравните их или сохраните локальную копию перед заменой.",
            );
        }
        ui.horizontal(|ui| {
            if ui.button("Отмена").clicked() {
                self.team.incoming = None;
            }
            if ui.button("Сравнить").clicked()
                && let Some((r, p)) = self.team.incoming.take()
            {
                return !self.compare_remote(*p, format!("Общая версия №{}", r.number));
            }
            if primary(ui, "Принять версию").clicked() {
                return !self.accept_incoming();
            }
            true
        })
        .inner
    }
    fn apply_merge(&mut self) -> bool {
        let Some(mut plan) = self.team.proposal.take() else {
            return false;
        };
        let Some((merged, _, _)) = plan.prepared.take() else {
            return false;
        };
        let page = plan.reassigned.get(&self.doc.page_id()).copied();
        self.replace_document(*merged, "Объединить версии");
        if let Some(page) = page {
            self.doc.navigate(page);
        }
        // An old local number can now identify a different author's object.
        if !plan.reassigned.is_empty() {
            self.visited = Default::default();
        }
        if let Some(link) = self.team.live.as_mut() {
            link.base = plan.head;
            link.original = plan.remote;
            link.saved_at = None;
        }
        self.versions = Default::default();
        self.notify(
            "Правки объединены в редакторе · Ctrl+Z для отмены · Ctrl+Shift+J для публикации",
        );
        true
    }
    fn merge_form(&mut self, ui: &mut Ui) -> bool {
        let Some(plan) = self.team.proposal.as_mut() else {
            return false;
        };
        let compact = ui.ctx().screen_rect().height() < 660.;
        if compact {
            ui.spacing_mut().item_spacing.y = 5.;
        }
        ui.heading(format!("Объединить с версией №{}", plan.head.number));
        line(
            ui,
            subtle(format!(
                "{}    ·    {}",
                plan.head.author, plan.head.message
            )),
        );
        let mut cancel = false;
        let mut resolve = false;
        let mut apply = false;
        if let Some((merged, received, written)) = &plan.prepared {
            if !plan.reassigned.is_empty() {
                ui.menu_button(format!("Новые номера ваших объектов ({})", plan.reassigned.len()), |ui| {
                    ui.set_max_width(360.);
                    ui.label(subtle("Номера сервера сохранятся. Ваши ссылки и вложения перейдут к новым номерам."));
                    ui.separator();
                    let all = plan.reassigned.iter().collect::<Vec<_>>();
                    ScrollArea::vertical().max_height(155.).show_rows(ui, 21., all.len(), |ui, range| {
                        for i in range {
                            let (before, after) = all[i];
                            let name = merged.db.label(*after);
                            line(ui, RichText::new(format!("#{before}  →  #{after}    {name}")));
                        }
                    });
                });
            }
            let mut rows = |title: &str, diff: &Diff| {
                section(ui, title);
                if diff.changes.is_empty() {
                    ui.label(subtle("Нет видимых изменений"));
                    return;
                }
                ui.label(bold(diff.summary(), 14.));
                ScrollArea::vertical()
                    .id_salt(title)
                    .auto_shrink([false, true])
                    .max_height(if compact { 51. } else { 90. })
                    .show(ui, |ui| {
                        for c in diff.changes.iter().take(100) {
                            line(
                                ui,
                                RichText::new(format!(
                                    "{} · {} · {}",
                                    c.state.title(),
                                    c.kind.title(),
                                    c.title
                                )),
                            );
                        }
                    });
            };
            rows("Что изменится у вас", received);
            rows("Ваши правки относительно сервера", written);
            ui.label(subtle(
                "Публикация выполняется отдельно. Отмена объединения — Ctrl+Z.",
            ));
            ui.horizontal(|ui| {
                apply = primary(ui, "Применить в редакторе").clicked();
                cancel = ui.button("Отмена").clicked();
            });
        } else {
            let db = &self
                .team
                .live
                .as_ref()
                .map_or(&plan.remote, |link| &link.original)
                .db;
            let order = plan.conflicts.iter().any(|c| c.order.is_some());
            ui.label(if order {
                "Выберите порядок строк. Правки полей сохраняются отдельно."
            } else {
                "Поля изменены с обеих сторон. Выберите значение для каждого совпадения."
            });
            let height = (ui.ctx().screen_rect().height() - 287.).clamp(145., 360.);
            ScrollArea::vertical()
                .id_salt("resolve-fields")
                .auto_shrink([false, true])
                .max_height(height)
                .show(ui, |ui| {
                    for c in &plan.conflicts {
                        card(ui, palette().base, |ui| {
                            line(ui, bold(&c.title, 15.));
                            if let Some(order) = &c.order {
                                order_choices(ui, db, &c.key, order, &mut plan.choices);
                                return;
                            }
                            line(ui, subtle(format!("Было    ·    {}", c.original)));
                            ui.columns(2, |cols| {
                                for (i, (side, title, value)) in [
                                    (Pick::Local, "У меня", &c.local),
                                    (Pick::Remote, "На сервере", &c.remote),
                                ]
                                .into_iter()
                                .enumerate()
                                {
                                    let ui = &mut cols[i];
                                    let chosen = plan.choices.get(&c.key) == Some(&side);
                                    if pick_button(ui, title, chosen) {
                                        plan.choices.insert(c.key.clone(), side);
                                    }
                                    ui.add(egui::Label::new(value).wrap());
                                }
                            });
                        });
                    }
                });
            let total = plan.conflicts.len();
            let count = plan
                .conflicts
                .iter()
                .filter(|x| plan.choices.contains_key(&x.key))
                .count();
            ui.horizontal(|ui| {
                ui.add_enabled_ui(count == total, |ui| {
                    resolve = primary(ui, "Проверить результат").clicked();
                });
                cancel = ui.button("Отмена").clicked();
                ui.label(subtle(format!("Выбрано {count} из {total}")));
            });
        }
        if cancel {
            self.team.proposal = None;
        }
        if resolve {
            self.team.combine(ui.ctx(), self.project().clone());
        }
        if apply {
            return !self.apply_merge();
        }
        true
    }
    fn team_activity(&mut self, ui: &mut Ui) -> bool {
        let Some(link) = self.team.live.as_ref() else {
            return false;
        };
        let mut refresh = false;
        let mut reload = false;
        let mut publish = false;
        let mut fetch = None;
        let mut older = false;
        let mut combine = false;
        let mut keep = true;
        let rev = self.doc.revision();
        ui.horizontal(|ui| {
            ui.heading("Совместная работа");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                reload = ui
                    .button("Получить изменения")
                    .on_hover_text("Обновить данные с сервера  ·  Ctrl+Shift+R")
                    .clicked();
                refresh = ui.button("Обновить журнал").clicked();
            });
        });
        let mut branches = false;
        ui.horizontal(|ui| {
            branches = ui
                .button("Ветки…")
                .on_hover_text("Список, создание и переключение веток проекта")
                .clicked();
            line(ui, bold(link.title(), 18.));
        });
        line(
            ui,
            subtle(format!(
                "{}   ·   {}   ·   {}",
                link.info.member.name,
                link.info.member.role.label(),
                link.client.endpoint()
            )),
        );
        if !link.info.groups.is_empty() && link.info.branch != 0 {
            ui.label(subtle(
                "В этой ветке доступно чтение. Права ваших групп действуют в главной ветке.",
            ));
        } else if !link.info.groups.is_empty() {
            let models = &link.original.models;
            let allowed = models.iter().filter(|m| link.info.can_edit(m)).count();
            let catalogs = link
                .info
                .groups
                .iter()
                .flat_map(|g| g.catalogs.iter().copied())
                .collect::<std::collections::BTreeSet<_>>()
                .len();
            let title = match link.info.member.role {
                Role::Viewer => "Мои группы  ·  Только чтение".to_owned(),
                Role::Editor if catalogs > 0 => {
                    format!("Права · моделей {allowed}, классификаторов {catalogs}")
                }
                Role::Editor => format!("Модели для правки  ·  {allowed} из {}", models.len()),
            };
            ui.menu_button(title, |ui| {
                ui.set_width(345.);
                let description = match link.info.member.role {
                    Role::Viewer => "Можно читать все версии проекта. Для публикации нужна роль редактора.",
                    Role::Editor if catalogs > 0 => "Читать можно весь проект. Для публикации доступны назначенные модели и обычные поля существующих записей указанных классификаторов. Состав записей, столбцы, матрицы и формулы меняет редактор без ограничений.",
                    Role::Editor => "Читать можно весь проект. Публиковать изменения можно в моделях своих групп.",
                };
                ui.label(subtle(description));
                ui.separator();
                ScrollArea::vertical().max_height(192.).show(ui, |ui| {
                    for group in &link.info.groups {
                        ui.label(bold(&group.name, 14.));
                        if group.models.is_empty() && group.catalogs.is_empty() {
                            ui.label(subtle("Нет назначений для правки"));
                        }
                        for entry in &group.models {
                            let name = models.iter()
                                .find(|m| m.root == entry.root && m.qualifier == entry.qualifier)
                                .map_or("Нет в открытой версии", |m| m.name.as_str());
                            line(ui, RichText::new(format!("Модель #{}  ·  {name}", entry.root)));
                        }
                        for &q in &group.catalogs {
                            let name = link.original.db.qualifier(q)
                                .map_or("Нет в открытой версии", |v| v.get("QUALIFIER_NAME"));
                            line(ui, RichText::new(format!("Поля #{}  ·  {name}", q)));
                        }
                    }
                });
            });
        }
        if link.behind() {
            let r = &link.info.head;
            card(ui, tone([255, 245, 222], [64, 46, 28]), |ui| {
                ui.label(
                    bold(format!("Есть версия №{}  ·  {}", r.number, r.author), 15.)
                        .color(palette().amber),
                );
                line(ui, RichText::new(&r.message));
                if link.edited(rev) {
                    ui.label("Вы редактировали прежнюю версию. Сначала сверьте изменения.");
                }
                ui.horizontal_wrapped(|ui| {
                    if link.edited(rev) && primary(ui, "Объединить…").clicked() {
                        combine = true;
                    }
                    if ui.button("Сравнить").clicked() {
                        fetch = Some((r.clone(), true));
                    }
                    if ui.button("Получить…").clicked() {
                        fetch = Some((r.clone(), false));
                    }
                    if link.edited(rev)
                        && ui
                            .button("Три копии…")
                            .on_hover_text("Исходный проект, черновик и версия сервера в одном ZIP")
                            .clicked()
                    {
                        self.team.copies = Some(copies::Form::new(&link.base, r, rev));
                        self.team.error = None;
                    }
                });
            });
        } else if !link.can_publish() {
            ui.label(
                "Вы можете читать журнал, сравнивать версии и сохранить личную копию проекта.",
            );
        } else if link.edited(rev) {
            card(ui, palette().select, |ui| {
                ui.horizontal(|ui| {
                    ui.label(bold("У вас есть правки", 15.).color(palette().accent));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        publish = primary(ui, "Проверить и опубликовать…").clicked();
                    });
                });
                ui.label(subtle("Ctrl+S сохраняет только локальную копию."));
            });
        } else {
            ui.label(bold("Вы открыли последнюю версию", 14.).color(palette().ocean));
        }
        section(ui, "Журнал версий");
        let height = (ui.ctx().screen_rect().height() - 442.).clamp(88., 290.);
        ScrollArea::vertical()
            .id_salt("remote-log")
            .auto_shrink([false, true])
            .max_height(height)
            .show(ui, |ui| {
                for r in &link.recent {
                    if revision_row(ui, r, r.number == link.base.number) {
                        fetch = Some((r.clone(), true));
                    }
                }
                if self.team.more {
                    older = ui.link("Загрузить ещё").clicked();
                }
            });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Закрыть").clicked() {
                keep = false;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.link("Отключиться").clicked() {
                    self.team.disconnect = true;
                }
                if ui.link("Сменить мой ключ…").clicked() {
                    self.team.personal = Some(personal::Form::default());
                    self.team.error = None;
                }
                if ui.link("Другой проект").clicked() {
                    self.team.reconnect = true;
                }
            });
        });
        ui.add_space(5.);
        if branches {
            self.team.list_branches(ui.ctx(), None);
        }
        if combine {
            self.team.combine(ui.ctx(), self.project().clone());
        }
        if let Some((r, compare)) = fetch {
            self.team.fetch(ui.ctx(), r, compare);
        }
        if publish {
            self.team.prepare(ui.ctx(), self.project().clone(), rev);
        }
        if refresh {
            self.team.refresh(ui.ctx());
        }
        if reload {
            self.reload_shared(ui.ctx());
        }
        if older {
            self.team.older(ui.ctx());
        }
        keep
    }

    #[cfg(feature = "screenshot")]
    pub(super) fn test_team(&mut self, view: &str) {
        self.open_team();
        if view == "join" {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let order = if view == "team-order" {
            self.edit("Создать список", |p| {
                let q = p.add_catalog("Этапы")?;
                p.add_item(q, -1, "Проверка")?;
                let b = p.add_item(q, -1, "Оплата")?;
                let c = p.add_item(q, -1, "Доставка")?;
                Ok((b, c))
            })
        } else {
            None
        };
        let p = self.project().clone();
        let repo = tamus::team::Repository::init(
            &tmp.path().join("team"),
            "Обработка заказов",
            &p.rsf().unwrap(),
        )
        .unwrap();
        let (_, key) = if view == "team-groups" {
            let catalogs = p.catalogs().first().map(|q| q.qualifier());
            let g = repo
                .set_group_scope(
                    None,
                    "Согласование заказов",
                    &[p.models[0].root],
                    catalogs.as_slice(),
                )
                .unwrap();
            repo.grant_in("Анна", Role::Editor, &[g.id]).unwrap()
        } else {
            repo.grant("Анна", Role::Editor).unwrap()
        };
        let (_, next) = repo.grant("Илья", Role::Editor).unwrap();
        let client = Client::new("https://team.example.test", key.clone()).unwrap();
        let info = repo.info(&key).unwrap();
        let mut link = Box::new(Link {
            client,
            base: info.head.clone(),
            info,
            recent: repo.history(&key, None).unwrap(),
            original: p.clone(),
            saved_at: Some(self.doc.revision()),
        });
        self.edit_page("Исправить", |d| {
            if let Some(b) = d.blocks.first_mut() {
                b.name = "Согласовать заказ".into();
                b.fill = 0xE2EFFF;
            }
        });
        if matches!(
            view,
            "team-conflict" | "team-merge" | "team-review" | "team-order" | "team-add"
        ) {
            let mut other = p.clone();
            other.models[0].author = "Илья".into();
            if view == "team-add" {
                let root = self.doc.page_id();
                self.edit("Добавить согласование", |p| {
                    p.add_block(root, Point::new(230., 132.), "Согласование", 3)
                });
                other
                    .add_block(root, Point::new(420., 332.), "Проверка", 3)
                    .unwrap();
            }
            if let Some((b, c)) = order {
                self.edit("Переставить этапы", |p| {
                    p.db.move_item(b, -1, 0)
                });
                other.db.move_item(c, -1, 1).unwrap();
            }
            if view == "team-review" {
                other.page_mut(self.doc.page_id()).unwrap().blocks[0].name =
                    "Принять и обработать заказ".into();
            }
            repo.publish(
                &next,
                1,
                "Назначен ответственный за приём заявок",
                &other.rsf().unwrap(),
            )
            .unwrap();
            link.info = repo.info(&key).unwrap();
            link.recent = repo.history(&key, None).unwrap();
            if view != "team-conflict" {
                self.team.proposal = Some(Box::new(
                    Proposal::build(
                        &p,
                        self.project(),
                        other,
                        link.info.head.clone(),
                        Choices::new(),
                    )
                    .unwrap(),
                ));
            }
        }
        if matches!(view, "team-branches" | "team-branch-create") {
            repo.create_branch(&key, 0, 1, "Самовывоз со склада")
                .unwrap();
            repo.create_branch(&next, 0, 1, "Экспресс-доставка")
                .unwrap();
            repo.create_branch(&next, 1, 1, "Выдача по доверенности")
                .unwrap();
            self.team.branches = Some(branches::Form::example(
                repo.branches(&key).unwrap(),
                view == "team-branch-create",
            ));
        }
        if view == "team-publish" {
            self.team.message = "Уточнила этап согласования заказа".into();
            self.team.outgoing = Some(Box::new(
                Outgoing::prepare(&p, self.project().clone(), self.doc.revision(), 1).unwrap(),
            ));
        }
        self.team.live = Some(link);
    }
}

#[cfg(test)]
mod tests {
    mod review {
        include!("../../tests/support/review.rs");
    }
    use super::*;
    use tamus::team::{Repository, Server};
    #[track_caller]
    fn finish(app: &mut Editor, ctx: &Context) {
        let task =
            app.team.task.take().unwrap_or_else(|| {
                panic!("ожидалась фоновая операция, ответ {:?}", app.team.error)
            });
        let answer = task
            .result
            .recv_timeout(Duration::from_secs(20))
            .expect("нет результата");
        app.apply_reply(ctx, answer);
    }
    fn editor() -> Editor {
        Editor::new(Preferences::default())
    }
    use crate::desktop::test_window::Window;

    fn settle(w: &mut Window, app: &mut Editor) {
        wait_for_reply(w, app);
        assert!(app.team.error.is_none(), "{:?}", app.team.error);
    }

    fn wait_for_reply(w: &mut Window, app: &mut Editor) {
        let start = Instant::now();
        while app.team.task.is_some() {
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "сервер не ответил"
            );
            w.redraw(app);
        }
        w.redraw(app);
    }

    fn session(
        role: Role,
        size: Vec2,
        run: impl FnOnce(&mut Editor, &mut Window, &Repository, &AccessKey),
    ) {
        session_for(&Project::demo(), role, size, run);
    }

    fn session_for(
        demo: &Project,
        role: Role,
        size: Vec2,
        run: impl FnOnce(&mut Editor, &mut Window, &Repository, &AccessKey),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let repo =
            Repository::init(&dir.path().join("repo"), "Заказ", &demo.rsf().unwrap()).unwrap();
        let handle = Server::bind(repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
        let (_, key) = repo.grant("Анна", role).unwrap();
        let path = dir.path().join("Анна.tamus-key");
        key.save(&path).unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().into()));
        app.open_team();
        app.team.address = format!("http://{}", handle.address());
        app.team.key_file = path.display().to_string();
        let mut w = Window::new(&mut app, size);
        assert!(w.shows("Открыть общий проект"));
        w.click(&mut app, "Подключиться");
        settle(&mut w, &mut app);
        assert_eq!(app.team.title().as_deref(), Some("Заказ"));
        assert!(app.team.key_file.is_empty() && app.dialog.is_none());
        assert!(!app.doc.dirty() && app.working.is_none());
        run(&mut app, &mut w, &repo, &key);
    }

    fn press(w: &mut Window, app: &mut Editor, button: &str) {
        w.click(app, button);
        settle(w, app);
    }

    #[test]
    fn team_window_joins_checks_branches_and_requires_a_message_before_publication() {
        session(Role::Editor, vec2(1100., 780.), |app, w, repo, key| {
            app.open_team();
            w.redraw(app);
            assert!(w.shows("Вы открыли последнюю версию"));
            press(w, app, "Ветки…");
            assert!(w.shows("Ветки проекта") && w.shows("Всего · 1"));
            w.click(app, "Новая ветка…");
            assert!(w.shows("Новая дочерняя ветка"));
            w.click(app, "Назад");
            w.click(app, "Назад");
            assert_eq!(repo.branches(key).unwrap().len(), 1);
            w.click(app, "Закрыть");
            app.edit_page("Исправить", |p| {
                p.blocks[0].name = "Согласовать заявку".into()
            });
            app.open_team();
            w.redraw(app);
            press(w, app, "Проверить и опубликовать…");
            assert!(w.shows("Публикация изменений") && w.shows("Согласовать заявку"));
            w.click(app, "Опубликовать");
            assert!(!app.team.writing() && app.doc.dirty());
            assert_eq!(repo.info(key).unwrap().head.number, 1);
            w.click(app, "Что изменилось и зачем");
            w.text(app, "Исправили название");
            assert_eq!(app.team.message, "Исправили название");
            w.click(app, "Назад");
            assert!(w.shows("У вас есть правки"));
            press(w, app, "Проверить и опубликовать…");
            assert!(w.shows("Исправили название"));
            press(w, app, "Опубликовать");
            assert!(app.dialog.is_none() && !app.doc.dirty() && app.team.message.is_empty());
            let head = repo.info(key).unwrap().head;
            assert_eq!(head.number, 2);
            assert_eq!(head.message, "Исправили название");
        });
    }

    #[test]
    fn team_window_resolves_one_field_without_overwriting_the_shared_version() {
        session(Role::Editor, vec2(900., 620.), |app, w, repo, key| {
            let (_, other) = repo.grant("Нина", Role::Editor).unwrap();
            let mut remote = app.project().clone();
            remote.page_mut(app.doc.page_id()).unwrap().blocks[0].name = "Уточнить заказ".into();
            remote.models[0].author = "Нина".into();
            repo.publish(&other, 1, "Проверка", &remote.rsf().unwrap())
                .unwrap();
            app.edit_page("Изменить", |p| {
                p.blocks[0].name = "Проверить товар".into()
            });
            let before = app.project().rsf().unwrap();
            app.open_team();
            w.redraw(app);
            press(w, app, "Обновить журнал");
            assert!(w.shows("Есть версия №2") && w.shows("Объединить…"));
            press(w, app, "Объединить…");
            assert!(
                w.shows("Выбрано 0 из 1")
                    && w.shows("Проверить товар")
                    && w.shows("Уточнить заказ")
            );
            w.click(app, "Проверить результат");
            assert!(app.team.task.is_none() && w.shows("Выбрано 0 из 1"));
            w.click(app, "На сервере");
            assert!(w.shows("Выбрано 1 из 1"));
            w.click(app, "У меня");
            press(w, app, "Проверить результат");
            assert!(w.shows("Что изменится у вас") && w.shows("Ваши правки относительно сервера"));
            assert_eq!(app.project().rsf().unwrap(), before);
            w.click(app, "Применить в редакторе");
            assert!(app.dialog.is_none() && app.doc.dirty());
            assert_eq!(app.doc.page().unwrap().blocks[0].name, "Проверить товар");
            assert_eq!(app.project().models[0].author, "Нина");
            assert_eq!(repo.info(key).unwrap().head.number, 2);
            app.history(false);
            assert_eq!(app.project().rsf().unwrap(), before);
            assert_eq!(app.team.live.as_ref().unwrap().base.number, 2);
        });
    }

    #[test]
    fn team_window_separates_the_order_title_and_external_table_before_publishing() {
        let mut p = Project::demo();
        let q = p.add_catalog("Этапы").unwrap();
        let a = p.add_item(q, -1, "Проверить").unwrap();
        let b = p.add_item(q, -1, "Согласовать").unwrap();
        let c = p.add_item(q, -1, "Отправить").unwrap();
        let base = review::plugin(&p, "VARCHAR", "Черновик");
        let (mut mine, mut other) = (base.clone(), base.clone());
        let root = base.models[0].root;
        mine.page_mut(root).unwrap().blocks[0].name = "Согласовать смету".into();
        other.page_mut(root).unwrap().blocks[0].name = "Проверить затраты".into();
        mine.db.move_item(b, -1, 0).unwrap();
        other.db.move_item(c, -1, 1).unwrap();
        let mine = review::plugin(&mine, "VARCHAR", "Отдел продаж");
        let size = vec2(1072., 790.);
        session_for(&base, Role::Editor, size, |app, w, repo, key| {
            let (_, editor) = repo.grant("Нина", Role::Editor).unwrap();
            let remote = other.rsf().unwrap();
            repo.publish(&editor, 1, "Проверка", &remote).unwrap();
            app.replace_document(mine, "Изменить");
            let before = app.project().rsf().unwrap();
            app.open_team();
            w.redraw(app);
            press(w, app, "Обновить журнал");
            press(w, app, "Объединить…");
            assert!(w.shows("Выбрано 0 из 2") && w.shows("Выберите порядок строк"));
            assert!(w.shows("Согласовать смету") && w.shows("Проверить затраты"));
            let plan = app.team.proposal.as_ref().unwrap();
            assert_eq!(plan.conflicts.len(), 2);
            let (first, last) = if plan.conflicts[0].order.is_some() {
                ("На сервере", "У меня")
            } else {
                ("У меня", "На сервере")
            };
            w.click_from_end(app, first, 1);
            assert!(w.shows("Выбрано 1 из 2"));
            w.click(app, "Проверить результат");
            assert!(app.team.task.is_none() && w.shows("Выбрано 1 из 2"));
            w.click(app, last);
            assert!(w.shows("Выбрано 2 из 2"));
            press(w, app, "Проверить результат");
            assert!(w.shows("Что изменится у вас") && w.shows("Ваши правки относительно сервера"));
            assert_eq!(app.project().rsf().unwrap(), before);
            w.click(app, "Применить в редакторе");
            assert!(app.dialog.is_none() && app.doc.dirty());
            let bytes = app.project().rsf().unwrap();
            let reopened = Project::from_rsf(&bytes).unwrap();
            let name = &reopened.page(root).unwrap().blocks[0].name;
            assert_eq!(name, "Согласовать смету");
            assert_eq!(reopened.db.children(q, -1), [a, c, b]);
            let review = &reopened.db.rows("review_log")[0];
            assert_eq!(review.get("STAGE"), "Отдел продаж");
            assert_eq!(repo.info(key).unwrap().head.number, 2);
            app.history(false);
            assert_eq!(app.project().rsf().unwrap(), before);
            app.history(true);
            assert_eq!(app.project().rsf().unwrap(), bytes);
            app.history(false);
            assert_eq!(app.team.live.as_ref().unwrap().base.number, 2);

            // A third revision changes the same unknown table as the draft.
            let extra = review::plugin(&other, "VARCHAR", "Юристы").rsf().unwrap();
            repo.publish(&editor, 2, "Отдел", &extra).unwrap();
            app.open_team();
            w.redraw(app);
            press(w, app, "Обновить журнал");
            w.click(app, "Объединить…");
            wait_for_reply(w, app);
            let error = app.team.error.as_deref().unwrap();
            assert!(error.contains("review_log"), "{error}");
            assert!(error.contains("Исходная") && error.contains("SHA-256"));
            assert!(error.contains("На сервере") && error.contains("У меня"));
            assert!(!error.contains("Отдел продаж") && !error.contains("Юристы"));
            assert!(app.team.proposal.is_none());
            assert_eq!(app.project().rsf().unwrap(), before);
            assert_eq!(app.team.live.as_ref().unwrap().base.number, 2);
            assert_eq!(repo.info(key).unwrap().head.number, 3);

            // Both plugin edits must be available to the program which
            // understands them. The editor must never synthesize a fourth.
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("Сверка.zip");
            let open = |app: &mut Editor, w: &mut Window| {
                w.click(app, "Три копии…");
                assert!(w.shows("Исходная версия №2") && w.shows("Версия сервера №3"));
                w.click(app, "Полный путь к новому архиву .zip");
                w.text(app, path.to_str().unwrap());
            };
            open(app, w);
            w.click(app, "Отмена");
            assert!(!path.exists());
            open(app, w);
            press(w, app, "Сохранить архив");
            assert!(w.shows("Архив сохранён"));
            let mut archive = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
            for (file, expected) in [
                ("base.rsf", &remote),
                ("local.rsf", &before),
                ("remote.rsf", &extra),
            ] {
                let mut bytes = Vec::new();
                std::io::Read::read_to_end(&mut archive.by_name(file).unwrap(), &mut bytes)
                    .unwrap();
                assert_eq!(&bytes, expected);
            }
            w.click(app, "К журналу");
            assert!(app.team.copies.is_none());
            assert_eq!(app.project().rsf().unwrap(), before);
            assert_eq!(app.team.live.as_ref().unwrap().base.number, 2);
            assert_eq!(repo.info(key).unwrap().head.number, 3);
            assert!(app.doc.dirty() && w.copied.is_empty());
        });
    }

    #[test]
    fn viewer_cannot_rename_a_stream_through_the_object_list() {
        session(Role::Viewer, vec2(1440., 900.), |app, w, _, _| {
            let arrow = &app.doc.page().unwrap().arrows[0];
            let id = arrow.id;
            let name = arrow.name.clone();
            assert!(
                !app.team
                    .allows_rename(app.project(), app.doc.page_id(), Some(arrow.stream))
            );
            w.click(app, &name);
            assert_eq!(app.doc.selected(), Some(Selection::Arrow(id)));
            w.key(app, Key::F2, egui::Modifiers::NONE);
            w.text(app, "Попытка правки");
            w.key(app, Key::Enter, egui::Modifiers::NONE);
            assert_eq!(app.doc.page().unwrap().arrow(id).unwrap().name, name);
            assert!(!app.doc.dirty() && app.doc.can_undo().is_none());
        });
    }

    #[test]
    fn team_window_allows_a_reader_to_disconnect_with_the_draft_intact() {
        session(Role::Viewer, vec2(856., 610.), |app, w, repo, key| {
            app.edit_page("Поправка", |p| p.blocks[0].name = "Черновик".into());
            let before = app.project().rsf().unwrap();
            app.open_team();
            w.redraw(app);
            assert!(w.shows("сохранить личную копию") && !w.shows("Проверить и опубликовать"));
            press(w, app, "Ветки…");
            assert!(!w.shows("Новая ветка…"));
            w.click(app, "Назад");
            w.click(app, "Другой проект");
            assert!(w.shows("Открыть общий проект"));
            w.click(app, "Отмена");
            w.click(app, "Отключиться");
            w.click(app, "Назад");
            assert!(app.team.live.is_some());
            w.click(app, "Отключиться");
            w.click(app, "Отключиться");
            assert!(app.team.live.is_none() && app.dialog.is_none() && app.doc.dirty());
            assert_eq!(app.project().rsf().unwrap(), before);
            assert_eq!(repo.info(key).unwrap().head.number, 1);
        });
    }

    #[test]
    fn catalog_only_editor_can_publish_values_and_review_restricted_edits_before_upload() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = Project::demo();
        let q = p.add_catalog("Этапы").unwrap();
        let item = p.add_item(q, -1, "Монтаж").unwrap();
        let attr = p.add_column(q, "Часы", "Long", -1).unwrap();
        let repo = Repository::init(&dir.path().join("repo"), "График", &p.rsf().unwrap()).unwrap();
        let group = repo.set_group_scope(None, "Учёт", &[], &[q]).unwrap();
        let (_, key) = repo.grant_in("Михаил", Role::Editor, &[group.id]).unwrap();
        let server = Server::bind(repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
        let path = dir.path().join("Группа.tamus-key");
        key.save(&path).unwrap();
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = editor();
        app.team.address = format!("http://{}", server.address());
        app.team.key_file = path.display().to_string();
        app.team.join(&ctx);
        finish(&mut app, &ctx);
        assert!(app.team.live.as_ref().unwrap().can_publish());
        let access = |view, q, nested| {
            app.team
                .scope_hint(view, app.doc.model(), q, nested)
                .unwrap()
                .0
        };
        assert_eq!(access(View::Catalog, q, false), "Правка полей");
        assert_eq!(access(View::Catalog, q, true), "Только локально");
        assert_eq!(access(View::Catalog, -1, false), "Только локально");
        assert_eq!(access(View::Diagram, q, false), "Только локально");
        assert_eq!(access(View::Matrix, q, false), "Только локально");
        app.doc
            .edit("План", |p| p.db.set_cell(item, attr, "7"))
            .unwrap();
        app.team
            .prepare(&ctx, app.project().clone(), app.doc.revision());
        finish(&mut app, &ctx);
        assert!(app.team.outgoing.is_some());
        assert_eq!(repo.info(&key).unwrap().head.number, 1);
        app.team.message = "Оценка".into();
        app.team.publish(&ctx, app.doc.revision());
        finish(&mut app, &ctx);
        assert!(app.team.error.is_none());
        let next = Project::from_rsf(&repo.read(&key, 2).unwrap()).unwrap();
        assert_eq!(next.db.cell(item, attr), "7");
        app.edit_page("Процесс", |d| {
            d.blocks[0].name = "Согласование".into()
        });
        app.team
            .prepare(&ctx, app.project().clone(), app.doc.revision());
        finish(&mut app, &ctx);
        assert!(app.team.outgoing.is_none() && app.team.error.is_some());
        assert!(app.doc.dirty() && app.doc.can_undo().is_some());
        assert_eq!(repo.info(&key).unwrap().head.number, 2);
    }
    #[test]
    fn desktop_publication_is_explicit_conflict_and_undo_preserve_local_changes() {
        let dir = tempfile::tempdir().unwrap();
        let demo = Project::demo();
        let root = demo.models[0].root;
        let repo =
            Repository::init(&dir.path().join("repo"), "Заказ", &demo.rsf().unwrap()).unwrap();
        let server = Server::bind(repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
        let ctx = Context::default();
        theme::install(&ctx);
        let mut both = ["Нина", "Олег"].map(|name| {
            let (_, key) = repo.grant(name, Role::Editor).unwrap();
            let path = dir.path().join(format!("{name}.tamus-key"));
            key.save(&path).unwrap();
            let mut app = editor();
            app.team.address = format!("http://{}", server.address());
            app.team.key_file = path.display().to_string();
            app.team.join(&ctx);
            finish(&mut app, &ctx);
            assert_eq!(app.team.title().as_deref(), Some("Заказ"));
            assert!(app.team.key_file.is_empty());
            assert!(app.working.is_none() && !app.doc.dirty());
            app.edit_page("Исправить", |p| p.blocks[0].name = name.into());
            app.team
                .prepare(&ctx, app.project().clone(), app.doc.revision());
            finish(&mut app, &ctx);
            assert_eq!(app.team.outgoing.as_ref().unwrap().diff.edited, 1);
            app.team.message = "Тестовая версия".into();
            app
        });
        let [first, second] = &mut both;
        first.team.publish(&ctx, first.doc.revision());
        assert!(first.team.writing());
        finish(first, &ctx);
        assert!(first.team.error.is_none());
        assert_eq!(first.team.live.as_ref().unwrap().base.number, 2);
        assert!(!first.doc.dirty());
        second.team.publish(&ctx, second.doc.revision());
        finish(second, &ctx);
        assert!(second.team.error.is_some());
        assert_eq!(
            second.team.error.as_deref(),
            Some(Problem::Conflict.to_string().as_str())
        );
        // A conflict automatically requests new metadata, never a replacement.
        finish(second, &ctx);
        let link = second.team.live.as_ref().unwrap();
        assert!(link.behind() && !link.can_publish());
        assert!(second.doc.dirty());
        assert_eq!(second.project().page(root).unwrap().blocks[0].name, "Олег");
        let current = link.info.head.clone();
        second.team.fetch(&ctx, current.clone(), true);
        finish(second, &ctx);
        assert_eq!(second.view, View::Versions);
        assert_eq!(second.project().page(root).unwrap().blocks[0].name, "Олег");
        second.team.fetch(&ctx, current, false);
        finish(second, &ctx);
        assert!(second.accept_incoming());
        assert_eq!(second.doc.page().unwrap().blocks[0].name, "Нина");
        assert!(!second.doc.dirty());
        second.history(false);
        assert_eq!(second.doc.page().unwrap().blocks[0].name, "Олег");
        assert!(second.doc.dirty());
        assert!(
            second
                .team
                .live
                .as_ref()
                .unwrap()
                .edited(second.doc.revision())
        );
        assert_eq!(second.team.live.as_ref().unwrap().base.number, 2);
    }
    #[test]
    fn an_interrupted_reply_refreshes_only_the_journal_and_never_resends_the_draft() {
        let dir = tempfile::tempdir().unwrap();
        let demo = Project::demo();
        let repo =
            Repository::init(&dir.path().join("repo"), "Заказ", &demo.rsf().unwrap()).unwrap();
        let (_, key) = repo.grant("Нина", Role::Editor).unwrap();
        let server = Server::bind(repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = editor();
        let client = Client::new(&format!("http://{}", server.address()), key.clone()).unwrap();
        app.apply_reply(&ctx, Ok(Reply::Join(Box::new(Link::load(client).unwrap()))));
        app.edit_page("Исправить", |p| {
            p.blocks[0].name = "Мой черновик".into()
        });
        app.team.message = "Оставить подпись".into();
        let local = app.project().rsf().unwrap();
        // The server committed the bytes but the response was lost.
        repo.publish(&key, 1, "Проверка", &local).unwrap();
        assert!(app.apply_reply(&ctx, Ok(Reply::Unconfirmed("Ответ не получен".into()))));
        assert!(app.team.task.is_some() && !app.team.writing());
        finish(&mut app, &ctx);
        let link = app.team.live.as_ref().unwrap();
        assert_eq!(link.base.number, 1);
        assert!(link.behind() && !link.can_publish());
        assert_eq!(link.recent.len(), 2);
        assert_eq!(repo.info(&key).unwrap().head.number, 2);
        assert_eq!(app.team.message, "Оставить подпись");
        assert_eq!(app.team.error.as_deref(), Some("Ответ не получен"));
        assert!(app.doc.dirty() && app.doc.can_undo().is_some());
        assert_eq!(app.project().rsf().unwrap(), local);
    }
    #[test]
    fn simultaneous_additions_keep_the_local_sheet_open_and_are_undoable() {
        let mut app = editor();
        app.request(Request::Demo);
        let base = app.project().clone();
        let root = base.models[0].root;
        let mut other = base.clone();
        let add = |p: &mut Project, name: &str, y: f64| {
            let b = p.add_block(root, Point::new(230., y), name, 3).unwrap();
            p.decompose(root, b, Notation::Idef0).unwrap();
            p.add_block(b, Point::new(240., 218.), name, 3).unwrap();
            b
        };
        let local = app
            .edit("Создать блок", |p| Ok(add(p, "У меня", 60.)))
            .unwrap();
        let remote = add(&mut other, "У коллеги", 340.);
        assert_eq!(local, remote);
        app.go(local, None);
        let head = Revision {
            number: 2,
            member: 1,
            bytes: 1,
            sha256: String::new(),
            time: chrono::Utc::now(),
            author: "Илья".into(),
            message: "Правки".into(),
        };
        let plan = Proposal::build(&base, app.project(), other, head, Choices::new()).unwrap();
        let fresh = plan.reassigned[&local];
        assert_ne!(fresh, remote);
        let (_, received, written) = plan.prepared.as_ref().unwrap();
        assert_eq!((received.removed, written.removed), (0, 0));
        assert!(received.added >= 2 && written.added >= 2);
        app.team.proposal = Some(Box::new(plan));
        assert_eq!(app.doc.page_id(), local);
        assert!(app.apply_merge());
        assert_eq!(app.doc.page_id(), fresh);
        assert_eq!(app.doc.page().unwrap().blocks[0].name, "У меня");
        assert_eq!(
            app.project().page(remote).unwrap().blocks[0].name,
            "У коллеги"
        );
        app.history(false);
        assert_eq!(app.doc.page_id(), local);
        assert_eq!(app.doc.page().unwrap().blocks[0].name, "У меня");
        assert!(app.project().page(fresh).is_none());
        app.history(true);
        assert_eq!(app.doc.page_id(), fresh);
    }
    #[test]
    fn background_updates_and_merge_require_an_explicit_publish() {
        let dir = tempfile::tempdir().unwrap();
        let demo = Project::demo();
        let root = demo.models[0].root;
        let repo =
            Repository::init(&dir.path().join("team"), "Команда", &demo.rsf().unwrap()).unwrap();
        let (_, mine) = repo.grant("Анна", Role::Editor).unwrap();
        let (_, other) = repo.grant("Илья", Role::Editor).unwrap();
        let server = Server::bind(repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
        let client = Client::new(&format!("http://{}", server.address()), mine).unwrap();
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = editor();
        app.team.staged = Some(Box::new(Link::load(client).unwrap()));
        app.request(Request::Shared);
        app.edit_page("Исправить", |p| {
            p.blocks[0].name = "Согласовать".into();
            p.blocks[0].fill = 0x44aa99;
        });
        let mut remote = demo.clone();
        remote.models[0].author = "Илья".into();
        remote.page_mut(root).unwrap().blocks[0].name = "Оформить".into();
        repo.publish(&other, 1, "От Ильи", &remote.rsf().unwrap())
            .unwrap();
        app.team.last_check = Some(Instant::now() - Duration::from_secs(61));
        app.check_team(&ctx);
        finish(&mut app, &ctx);
        assert!(app.team.live.as_ref().unwrap().behind());
        assert_eq!(
            app.project().page(root).unwrap().blocks[0].name,
            "Согласовать"
        );
        app.open_team();
        app.team.combine(&ctx, app.project().clone());
        finish(&mut app, &ctx);
        let proposal = app.team.proposal.as_mut().unwrap();
        assert_eq!(proposal.conflicts.len(), 1);
        proposal
            .choices
            .insert(proposal.conflicts[0].key.clone(), Pick::Remote);
        app.team.combine(&ctx, app.project().clone());
        finish(&mut app, &ctx);
        assert!(app.team.proposal.as_ref().unwrap().prepared.is_some());
        assert_eq!(
            app.project().page(root).unwrap().blocks[0].name,
            "Согласовать"
        );
        assert!(app.apply_merge());
        let block = &app.project().page(root).unwrap().blocks[0];
        assert_eq!((block.name.as_str(), block.fill), ("Оформить", 0x44aa99));
        assert_eq!(app.project().models[0].author, "Илья");
        assert!(app.doc.dirty());
        assert_eq!(repo.info(&other).unwrap().head.number, 2);
        app.history(false);
        assert_eq!(
            app.project().page(root).unwrap().blocks[0].name,
            "Согласовать"
        );
        app.history(true);
        assert_eq!(app.project().page(root).unwrap().blocks[0].name, "Оформить");
        app.team
            .prepare(&ctx, app.project().clone(), app.doc.revision());
        finish(&mut app, &ctx);
        app.team.message = "Цвет".into();
        app.team.publish(&ctx, app.doc.revision());
        finish(&mut app, &ctx);
        assert!(!app.doc.dirty());
        let head = repo.info(&other).unwrap().head;
        assert_eq!(head.number, 3);
        assert_eq!(head.author, "Анна");
        let p = Project::from_rsf(&repo.read(&other, 3).unwrap()).unwrap();
        assert_eq!(p.page(root).unwrap().blocks[0].fill, 0x44aa99);
    }
    #[test]
    fn new_connection_does_not_replace_unsaved_work_without_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(
            &dir.path().join("repo"),
            "Чтение",
            &Project::demo().rsf().unwrap(),
        )
        .unwrap();
        let (_, key) = repo.grant("Анна", Role::Viewer).unwrap();
        let server = Server::bind(repo, "127.0.0.1:0".parse().unwrap()).unwrap();
        let client = Client::new(&format!("http://{}", server.address()), key).unwrap();
        let mut app = editor();
        app.request(Request::New("Личный".into(), Notation::Idef0));
        app.team.staged = Some(Box::new(Link::load(client.clone()).unwrap()));
        app.request(Request::Shared);
        assert!(matches!(app.dialog, Some(Dialog::Confirm(Request::Shared))));
        assert_eq!(app.project().models[0].name, "Личный");
        assert!(app.team.live.is_none());
        app.dialog = None;
        app.clean_team_dialog();
        assert!(app.team.staged.is_none());
        app.team.staged = Some(Box::new(Link::load(client).unwrap()));
        app.doc.mark_saved();
        app.request(Request::Shared);
        assert!(!app.team.live.as_ref().unwrap().can_publish());
        app.request(Request::Home);
        assert!(app.team.live.is_none());
    }

    #[test]
    fn personal_key_window_replaces_only_after_review_and_preserves_a_draft() {
        session(Role::Editor, vec2(1100., 780.), |app, w, repo, key| {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("новый.tamus-key");
            app.edit_page("Черновик", |p| {
                p.blocks[0].name = "Согласование".into()
            });
            let draft = app.project().rsf().unwrap();
            app.open_team();
            w.redraw(app);
            w.click(app, "Сменить мой ключ…");
            w.click(app, "Полный путь к новому файлу");
            w.text(app, path.to_str().unwrap());
            w.click(app, "Проверить…");
            assert!(w.shows("Заменить мой ключ"));
            assert!(!path.exists() && repo.info(key).is_ok());
            w.click(app, "Назад");
            assert!(!path.exists() && repo.info(key).is_ok());
            w.click(app, "Проверить…");
            press(w, app, "Заменить мой ключ");
            assert!(repo.info(key).is_err());
            let new = AccessKey::read(&path).unwrap();
            let info = repo.info(&new).unwrap();
            assert_eq!(info.head.number, 1);
            assert_eq!(info.member.name, "Анна");
            assert!(app.team.live.as_ref().unwrap().can_publish());
            assert!(app.doc.dirty() && w.copied.is_empty());
            assert_eq!(app.project().rsf().unwrap(), draft);
        });
    }
}
