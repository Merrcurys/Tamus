//! Read-only browser preview. A worker only renders a snapshot. Binding
//! the socket requires a still-open dialog. Explicit startup opt-in never
//! opens the user's browser or attaches to subsequent project switches.
use super::*;
use std::sync::mpsc::{self, TryRecvError};
use tamus::web::preview::{Preview, Snapshot};

pub(super) struct Active {
    server: Preview,
    revision: u64,
}

struct Job {
    revision: u64,
    result: mpsc::Receiver<Result<Snapshot>>,
    open: bool,
}

#[derive(Default)]
pub(super) struct Form {
    job: Option<Job>,
    status: String,
    error: String,
}

impl Form {
    fn start(&mut self, doc: &Session, open: bool) {
        self.status.clear();
        self.error.clear();
        if self.job.is_some() {
            return;
        }
        let (send, result) = mpsc::channel();
        let project = doc.project().clone();
        match std::thread::Builder::new()
            .name("preview-snapshot".into())
            .spawn(move || {
                let _ = send.send(Snapshot::capture(&project));
            }) {
            Ok(_) => {
                self.job = Some(Job {
                    revision: doc.revision(),
                    result,
                    open,
                })
            }
            Err(e) => self.error = format!("Не удалось начать подготовку проекта: {e}"),
        }
    }

    fn poll(&mut self, app: &mut Editor, ctx: &Context) {
        let Some(job) = &self.job else { return };
        let snapshot = match job.result.try_recv() {
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(80));
                return;
            }
            Err(TryRecvError::Disconnected) => {
                Err(anyhow::anyhow!("Подготовка проекта прервалась"))
            }
            Ok(value) => value,
        };
        let job = self.job.take().unwrap();
        // Re-anchor the resized dialog on the same frame when possible.
        // Consume the finished job first, so a second pass cannot launch twice.
        ctx.request_discard("Локальная копия готова, размер окна изменился");
        let updating = app.preview.is_some();
        let result = snapshot.and_then(|snapshot| app.apply_preview(snapshot, job.revision));
        match result {
            Err(e) => self.error = format!("{e:#}"),
            Ok(link) => {
                if job.open {
                    ctx.open_url(egui::OpenUrl::new_tab(link.to_owned()));
                }
                self.status = if updating {
                    "Копия обновлена. Перезагрузите страницу в браузере."
                } else {
                    "Сервер запущен. При необходимости скопируйте ссылку в браузер."
                }
                .into();
            }
        }
    }
}

impl Editor {
    pub(super) fn stop_preview(&mut self) {
        self.preview = None;
        // A newly opened project also starts at revision zero. Discard
        // pending captures even if switching to another unmodified project.
        if matches!(self.dialog, Some(Dialog::Preview(_))) {
            self.dialog = None;
        }
    }

    pub(super) fn start_preview_if_requested(&mut self) {
        if self.prefs.options.preview_at_start
            && self.dialog.is_none()
            && self.working.as_ref().is_some_and(|w| !w.is_directory())
        {
            let mut form = Form::default();
            form.start(&self.doc, false);
            self.dialog = Some(Dialog::Preview(form));
        }
    }

    pub(super) fn open_preview(&mut self) {
        self.dialog = Some(Dialog::Preview(Form::default()));
    }

    pub(super) fn preview_label(&self) -> Option<&'static str> {
        self.preview.as_ref().map(|state| {
            if state.revision == self.doc.revision() {
                "Браузер"
            } else {
                "Браузер · обновить"
            }
        })
    }

    fn apply_preview(&mut self, snapshot: Snapshot, revision: u64) -> Result<&str> {
        ensure!(
            revision == self.doc.revision(),
            "Проект изменился. Подготовьте копию заново"
        );
        let state = match &mut self.preview {
            Some(active) => {
                active.server.replace(snapshot)?;
                active.revision = revision;
                active
            }
            slot @ None => slot.insert(Active {
                server: Preview::on_port(snapshot, self.prefs.options.port)?,
                revision,
            }),
        };
        Ok(state.server.url())
    }

    pub(super) fn preview_dialog(&mut self, ui: &mut Ui, form: &mut Form) -> bool {
        form.poll(self, ui.ctx());
        ui.set_width((ui.ctx().screen_rect().width() - 64.).clamp(340., 522.));
        ui.heading("Локальный просмотр в браузере");
        ui.label("Только на этом компьютере · Только чтение");
        ui.separator();
        let mut close = false;
        if let Some(active) = &self.preview {
            let stale = self.doc.revision() != active.revision;
            if stale {
                ui.colored_label(
                    palette().accent,
                    "В редакторе есть изменения. Браузер показывает предыдущую копию.",
                );
            } else {
                ui.label(bold("Сервер работает на 127.0.0.1", 15.).color(palette().ocean));
            }
            ui.horizontal_wrapped(|ui| {
                if primary(ui, "Открыть в браузере").clicked() {
                    ui.ctx()
                        .open_url(egui::OpenUrl::new_tab(active.server.url().to_owned()));
                }
                if ui.button("Скопировать ссылку").clicked() {
                    ui.ctx().copy_text(active.server.url().to_owned());
                    form.status = "Ссылка скопирована. Она работает, пока сервер запущен.".into();
                }
                if ui
                    .add_enabled(
                        stale && form.job.is_none(),
                        egui::Button::new("Обновить копию"),
                    )
                    .clicked()
                {
                    form.start(&self.doc, false);
                    ui.ctx().request_repaint();
                }
            });
            ui.label("Ссылка доступна всем, у кого она есть на этом компьютере. После остановки уже загруженная страница останется в браузере.");
        } else {
            if self.prefs.options.port != 0 {
                ui.label(subtle(format!(
                    "Порт {} · Изменить можно в настройках Tamus",
                    self.prefs.options.port
                )));
            }
            ui.label("Tamus запустит временный сервер на 127.0.0.1. По отдельной ссылке на этом компьютере можно будет посмотреть диаграммы, таблицы и отчёты, включая несохранённые изменения.");
            ui.label("Вложенные файлы останутся в проекте. В браузере будут видны их имена. Не передавайте ссылку другим пользователям компьютера.");
        }
        ui.label(subtle("Сервер остановится при закрытии или смене проекта. Страницу в браузере закройте отдельно."));
        if !form.error.is_empty() {
            ui.colored_label(palette().danger, &form.error);
        } else if !form.status.is_empty() {
            ui.label(subtle(&form.status));
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if form.job.is_some() {
                ui.spinner();
                ui.label("Подготовка копии…");
                if ui.button("Отмена").clicked() {
                    form.job = None;
                }
                ui.ctx().request_repaint_after(Duration::from_millis(80));
                return;
            }
            if self.preview.is_some() {
                if ui.button("Остановить сервер").clicked() {
                    self.stop_preview();
                    self.notify("Локальный сервер остановлен");
                    close = true;
                }
                if ui
                    .button("Скрыть")
                    .on_hover_text("Сервер продолжит работать")
                    .clicked()
                {
                    close = true;
                }
            } else {
                if primary(ui, "Запустить и открыть").clicked() {
                    form.start(&self.doc, true);
                    ui.ctx().request_repaint();
                }
                if ui.button("Только запустить").clicked() {
                    form.start(&self.doc, false);
                    ui.ctx().request_repaint();
                }
                if ui.button("Отмена").clicked() {
                    close = true;
                }
            }
        });
        !close
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpStream;

    #[test]
    fn opening_dismissing_and_cancelling_a_preview_never_start_a_server() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().into()));
        app.request(Request::Demo);
        app.open_preview();
        let Some(Dialog::Preview(mut form)) = app.dialog.take() else {
            panic!()
        };
        let (send, receive) = mpsc::channel();
        form.job = Some(Job {
            revision: 0,
            open: true,
            result: receive,
        });
        drop(form);
        assert!(send.send(Snapshot::capture(app.project())).is_err());
        assert!(app.preview.is_none());
        assert!(!app.doc.dirty());
        app.open_preview();
        app.request(Request::Demo);
        assert!(app.dialog.is_none());
        assert!(app.preview.is_none());
    }

    #[test]
    fn active_preview_tracks_revision_and_stops_on_switch_but_survives_a_failed_open() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().into()));
        app.request(Request::Demo);
        let before = app.doc.revision();
        let snapshot = Snapshot::capture(app.project()).unwrap();
        let original = app.apply_preview(snapshot, before).unwrap().to_owned();
        assert_eq!(app.preview_label(), Some("Браузер"));
        assert!(!app.doc.dirty());
        app.request(Request::Open(dir.path().join("отсутствует.rsf")));
        assert!(matches!(app.dialog.take(), Some(Dialog::Error(_))));
        assert_eq!(app.preview.as_ref().unwrap().server.url(), original);
        app.doc
            .edit("Название", |p| {
                p.models[0].name = "Новая модель".into();
                Ok(())
            })
            .unwrap();
        assert_eq!(app.preview_label(), Some("Браузер · обновить"));
        let snapshot = Snapshot::capture(app.project()).unwrap();
        assert!(app.apply_preview(snapshot, before).is_err());
        let snapshot = Snapshot::capture(app.project()).unwrap();
        let updated = app.apply_preview(snapshot, app.doc.revision()).unwrap();
        assert_eq!(updated, original);
        assert!(app.doc.dirty());
        assert!(app.doc.undo());
        assert_eq!(app.preview_label(), Some("Браузер · обновить"));
        let addr = url::Url::parse(&original)
            .unwrap()
            .socket_addrs(|| None)
            .unwrap()[0];
        assert!(!app.doc.dirty());
        app.request(Request::Demo);
        assert!(app.preview.is_none());
        assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_err());
        let snapshot = Snapshot::capture(app.project()).unwrap();
        app.apply_preview(snapshot, app.doc.revision()).unwrap();
        app.request(Request::Home);
        assert!(app.preview.is_none());
        assert_eq!(app.view, View::Home);
    }
}
