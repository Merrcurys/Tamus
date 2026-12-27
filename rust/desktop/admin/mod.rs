//! Server-owner tools. The repository location is always supplied by the
//! operator, never by the open RSF or network. A participant key does not
//! convey any administrative privilege.
use super::*;
use egui::{ScrollArea, TextEdit};
use std::sync::{
    Arc,
    mpsc::{self, Receiver, TryRecvError},
};
use tamus::team::{AccessEdit, AccessScope, Administration, Group, Member, Repository, Role};

mod form;
use form::Draft;

struct ViewData {
    repository: Repository,
    snapshot: Arc<Administration>,
}
struct Worker {
    receiver: Receiver<Result<ViewData>>,
    writes: bool,
    issued: bool,
}
impl ViewData {
    fn fetch(repository: Repository) -> Result<Self> {
        let snapshot = Arc::new(repository.administration()?);
        Ok(Self {
            repository,
            snapshot,
        })
    }
}
#[derive(Default)]
pub(super) struct Desk {
    folder: String,
    data: Option<Arc<ViewData>>,
    worker: Option<Worker>,
    groups: bool,
    filter: String,
    retired: bool,
    draft: Option<Draft>,
    question: Option<Question>,
    message: String,
    error: String,
}

enum Question {
    Discard,
    Apply {
        title: String,
        description: String,
        edit: AccessEdit,
    },
}

impl Desk {
    fn clear(&mut self) {
        self.draft = None;
        self.question = None;
        self.error.clear();
        self.message.clear();
    }
    pub(super) fn guard(&mut self) -> bool {
        if let Some(worker) = &self.worker {
            return worker.writes;
        }
        if self.question.is_some() {
            self.question = None;
            return true;
        }
        if let Some(draft) = &self.draft {
            if draft.dirty() {
                self.question = Some(Question::Discard)
            } else {
                self.clear()
            }
            return true;
        }
        false
    }
    fn begin(&mut self, ctx: &Context, edit: Option<AccessEdit>) {
        if self.worker.is_some() {
            return;
        }
        let writes = edit.is_some();
        let issued = matches!(
            edit,
            Some(AccessEdit::Add { .. } | AccessEdit::Reissue { .. })
        );
        let folder = PathBuf::from(self.folder.trim());
        let data = self.data.clone();
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        self.message.clear();
        self.error.clear();
        let run = move || -> Result<ViewData> {
            if let Some(edit) = edit {
                let base = data.context("Сначала откройте каталог сервера")?;
                base.repository.manage_access(&base.snapshot, edit)?;
                ViewData::fetch(base.repository.clone()).context("Доступ изменён. Не удалось повторно прочитать список. Обновите его до следующего изменения.")
            } else {
                ensure!(
                    folder.is_absolute(),
                    "Укажите полный путь к каталогу сервера"
                );
                ViewData::fetch(
                    Repository::open(&folder).context("Не удалось открыть серверный каталог")?,
                )
            }
        };
        match std::thread::Builder::new()
            .name("access".to_owned())
            .spawn(move || {
                let _ = sender.send(run());
                ctx.request_repaint();
            }) {
            Ok(_) => {
                self.worker = Some(Worker {
                    receiver,
                    writes,
                    issued,
                })
            }
            Err(e) => self.error = format!("Не удалось начать операцию. {e}"),
        }
    }
    fn poll(&mut self) {
        let Some(worker) = &self.worker else { return };
        let result = match worker.receiver.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!(
                "Проверка прервана. Обновите список для сверки."
            )),
            Err(TryRecvError::Empty) => return,
        };
        let (writes, issued) = (worker.writes, worker.issued);
        self.worker = None;
        match result {
            Err(e) => self.error = format!("{e:#}"),
            Ok(data) => {
                if self.data.is_none()
                    && !data.snapshot.members.is_empty()
                    && data.snapshot.members.iter().all(|m| !m.active)
                {
                    self.retired = true;
                }
                self.data = Some(Arc::new(data));
                self.clear();
                if writes {
                    self.filter.clear();
                    self.message = if issued {
                        "Ключ сохранён. Передайте файл лично участнику по защищённому каналу."
                            .into()
                    } else {
                        "Доступ обновлён.".into()
                    };
                }
            }
        }
    }
    fn pick(&mut self, ui: &mut Ui) -> bool {
        ui.heading("Участники и группы");
        ui.label("Только на компьютере сервера. Выберите папку общего проекта с файлом team.json. Для изменения прав нужен доступ к записи в папку.");
        ui.label(subtle(
            "Путь не запоминается. Личный ключ для этой операции не нужен.",
        ));
        ui.horizontal(|ui| {
            let native = files::native_available();
            let field = TextEdit::singleline(&mut self.folder)
                .desired_width(ui.available_width() - if native { 90. } else { 1. })
                .hint_text("Полный путь к папке сервера");
            ui.add(field);
            if native
                && ui.button("Обзор…").clicked()
                && let Some(p) = rfd::FileDialog::new()
                    .set_title("Каталог сервера Tamus")
                    .pick_folder()
            {
                self.folder = p.display().to_string();
                self.error.clear();
            }
        });
        ui.separator();
        let mut keep = true;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!self.folder.trim().is_empty(), |ui| {
                if primary(ui, "Открыть список").clicked() {
                    self.begin(ui.ctx(), None)
                }
            });
            if ui.button("Отмена").clicked() {
                keep = false
            }
        });
        keep
    }
    fn start(&mut self, draft: Draft) {
        self.clear();
        self.draft = Some(draft);
    }
    fn listing(&mut self, ui: &mut Ui, data: &ViewData) -> bool {
        let snap = &data.snapshot;
        ui.horizontal(|ui| {
            let active = snap.members.iter().filter(|m| m.active).count();
            if ui
                .selectable_label(!self.groups, format!("Участники  ·  {active}"))
                .clicked()
            {
                self.groups = false;
                self.filter.clear();
            }
            if ui
                .selectable_label(self.groups, format!("Группы  ·  {}", snap.groups.len()))
                .clicked()
            {
                self.groups = true;
                self.filter.clear();
            }
            ui.separator();
            if primary(
                ui,
                if self.groups {
                    "+ Группа"
                } else {
                    "+ Участник"
                },
            )
            .clicked()
            {
                self.start(if self.groups {
                    Draft::group(None)
                } else {
                    Draft::member(None)
                });
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.filter)
                    .desired_width(246.)
                    .hint_text("Название или номер"),
            );
            if !self.groups {
                ui.checkbox(&mut self.retired, "Показывать без доступа");
            }
        });
        ui.separator();
        let filter = self.filter.trim().to_lowercase();
        let matches =
            |id: u64, name: &str| name.to_lowercase().contains(&filter) || id.to_string() == filter;
        let height = (ui.ctx().screen_rect().height() - 332.).clamp(110., 382.);
        if self.groups {
            let rows = snap
                .groups
                .iter()
                .filter(|g| matches(g.id, &g.name))
                .collect::<Vec<_>>();
            if rows.is_empty() {
                ui.label(subtle(if filter.is_empty() {
                    "Групп пока нет. Создайте группу, чтобы ограничить область правки."
                } else {
                    "Группы не найдены."
                }));
            }
            ScrollArea::vertical()
                .id_salt("groups")
                .max_height(height)
                .auto_shrink([false, true])
                .show_rows(ui, 32., rows.len(), |ui, range| {
                    for i in range {
                        let g = rows[i];
                        let count = snap
                            .members
                            .iter()
                            .filter(|m| m.active && m.groups.contains(&g.id))
                            .count();
                        ui.horizontal(|ui| {
                            let title = format!("{}  ·  {}", g.id, g.name);
                            ui.add_sized(
                                [ui.available_width() - 317., 28.],
                                egui::Label::new(bold(&title, 14.)).truncate(),
                            )
                            .on_hover_text(title);
                            ui.add_sized(
                                [174., 28.],
                                egui::Label::new(subtle(format!(
                                    "Моделей {}  ·  Списков {}",
                                    g.models.len(),
                                    g.catalogs.len()
                                )))
                                .truncate(),
                            )
                            .on_hover_text(format!(
                                "Моделей {}. Классификаторов {}. Участников {count}.",
                                g.models.len(),
                                g.catalogs.len()
                            ));
                            if ui.button("Настроить…").clicked() {
                                self.start(Draft::group(Some(g)))
                            }
                        });
                    }
                });
        } else {
            let rows = snap
                .members
                .iter()
                .filter(|m| (self.retired || m.active) && matches(m.id, &m.name))
                .collect::<Vec<_>>();
            if rows.is_empty() {
                ui.label(subtle(if filter.is_empty() {
                    "Активных участников нет. Создайте участника, чтобы выдать личный ключ."
                } else {
                    "Участники не найдены."
                }));
            }
            ScrollArea::vertical()
                .id_salt("members")
                .max_height(height)
                .auto_shrink([false, true])
                .show_rows(ui, 32., rows.len(), |ui, range| {
                    for i in range {
                        let m = rows[i];
                        ui.horizontal(|ui| {
                            let title = format!("{}  ·  {}", m.id, m.name);
                            ui.add_sized(
                                [ui.available_width() - 371., 28.],
                                egui::Label::new(bold(&title, 14.)).truncate(),
                            )
                            .on_hover_text(title);
                            let role = if !m.active {
                                if m.groups.is_empty() {"Без доступа".into()}else{format!("Без доступа  ·  групп {}",m.groups.len())}
                            } else if m.role == Role::Viewer {
                                "Чтение".into()
                            } else if m.groups.is_empty() {
                                "Редактор  ·  весь проект".into()
                            } else {
                                format!("Редактор  ·  групп {}", m.groups.len())
                            };
                            ui.add_sized([226., 28.], egui::Label::new(subtle(&role)).truncate())
                                .on_hover_text(role);
                            if m.active {
                                if ui.button("Настроить…").clicked(){
                                    self.start(Draft::member(Some(m)))
                                }
                            } else if ui.button("По образцу…").on_hover_text("Новый участник с новым номером. Проверьте права перед выдачей ключа.").clicked() {
                                self.start(Draft::by_example(m));
                            }
                        });
                    }
                });
        }
        ui.separator();
        let mut keep = true;
        ui.horizontal_wrapped(|ui| {
            if ui.button("Обновить").clicked() {
                self.begin(ui.ctx(), None)
            }
            if ui.button("Другая папка…").clicked() {
                self.clear();
                self.data = None;
                self.filter.clear();
                self.retired = false;
            }
            if ui.button("Закрыть").clicked() {
                keep = false
            }
        });
        keep
    }
    fn ask(&mut self, ui: &mut Ui) {
        let Some(q) = self.question.take() else {
            return;
        };
        let mut yes = false;
        let mut back = false;
        let (title, details, button) = match &q {
            Question::Discard => (
                "Выйти без сохранения?",
                "Правки формы будут потеряны. Права участников останутся прежними.",
                "Выйти без сохранения",
            ),
            Question::Apply {
                title, description, ..
            } => (title.as_str(), description.as_str(), "Подтвердить"),
        };
        ui.heading(title);
        ui.label(details);
        ui.separator();
        ui.horizontal(|ui| {
            back = ui.button("Назад").clicked();
            yes = primary(ui, button).clicked();
        });
        if yes {
            match q {
                Question::Discard => self.clear(),
                Question::Apply { edit, .. } => self.begin(ui.ctx(), Some(edit)),
            }
        } else if !back {
            self.question = Some(q)
        }
    }
    fn body(&mut self, ui: &mut Ui) -> bool {
        if let Some(worker) = &self.worker {
            let writing = worker.writes;
            ui.horizontal(|ui| {
                ui.spinner();
                ui.heading(if writing {
                    "Изменяем права…"
                } else {
                    "Проверяем список…"
                });
            });
            if writing {
                ui.label("Дождитесь подтверждения записи.");
            } else if ui.button("Отмена").clicked() {
                self.worker = None;
            }
            return true;
        }
        let Some(data) = self.data.clone() else {
            return self.pick(ui);
        };
        ui.horizontal(|ui| {
            ui.heading("Участники и группы");
            let title = format!(
                "{}  ·  версия №{}",
                data.snapshot.title, data.snapshot.revision
            );
            ui.add(egui::Label::new(subtle(&title)).truncate())
                .on_hover_text(title);
        });
        let path = data.repository.path().display().to_string();
        ui.add(egui::Label::new(subtle(&path)).truncate())
            .on_hover_text(&path);
        if self.question.is_some() {
            self.ask(ui);
            return true;
        }
        if let Some(d) = &mut self.draft {
            let mut leave = false;
            self.question = d.ui(ui, &data.snapshot, &mut leave);
            if leave {
                self.guard();
            }
            true
        } else {
            self.listing(ui, &data)
        }
    }
    pub(super) fn show(&mut self, ui: &mut Ui) -> bool {
        self.poll();
        let size = ui.ctx().screen_rect().size();
        ui.set_width((size.x - 88.).clamp(445., 735.));
        ui.style_mut().spacing.item_spacing.y = 7.;
        ScrollArea::vertical()
            .id_salt((
                "access-dialog",
                self.draft.is_some(),
                self.question.is_some(),
            ))
            .max_height((size.y - 65.).max(165.))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if !self.error.is_empty() {
                    ui.colored_label(palette().danger, &self.error);
                }
                if !self.message.is_empty() {
                    ui.colored_label(palette().ocean, &self.message);
                }
                self.body(ui)
            })
            .inner
    }
}
impl Editor {
    pub(super) fn open_migrated_team(&mut self, ctx: &Context, path: &Path) {
        let mut d = Box::new(Desk {
            folder: path.display().to_string(),
            retired: true,
            ..Default::default()
        });
        d.begin(ctx, None);
        self.dialog = Some(Dialog::Admin(d));
    }
    pub(super) fn open_admin(&mut self) {
        if !self.team.writing() {
            self.dialog = Some(Dialog::Admin(Box::default()))
        }
    }
}
