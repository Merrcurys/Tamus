//! A comparison of the active snapshot. Never open a save dialog or
//! put project strings on the clipboard while preparing the report.
use super::*;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use tamus::compatibility::{Portable, Trial};

enum State {
    Reading(Receiver<Result<Trial>>),
    Ready(Trial),
    Error(String),
}

pub(super) struct Form {
    revision: u64,
    state: State,
    copied: bool,
}

impl Editor {
    pub(super) fn trial_dialog(&mut self, ctx: &Context) {
        // Closing the modal drops its receiver. Allow the worker to finish,
        // but never keep several large RSF snapshots in flight per editor.
        if let Some(worker) = &self.copy_worker
            && !worker.is_finished()
        {
            self.notify("Дождитесь завершения предыдущей проверки");
            return;
        }
        let project = self.project().clone();
        let revision = self.doc.revision();
        let (send, receive) = mpsc::channel();
        let repaint = ctx.clone();
        let job = std::thread::Builder::new()
            .name("check-copy".into())
            .spawn(move || {
                let _ = send.send(project.check_copy());
                repaint.request_repaint();
            });
        let state = match job {
            Ok(worker) => {
                self.copy_worker = Some(worker);
                State::Reading(receive)
            }
            Err(_) => State::Error("Не удалось запустить проверку".into()),
        };
        let form = Form {
            revision,
            state,
            copied: false,
        };
        self.dialog = Some(Dialog::CheckCopy(Box::new(form)));
    }
}

impl Form {
    fn poll(&mut self, ctx: &Context) {
        let State::Reading(job) = &self.state else {
            return;
        };
        self.state = match job.try_recv() {
            Ok(Ok(result)) => State::Ready(result),
            Ok(Err(error)) => State::Error(error.to_string()),
            Err(TryRecvError::Disconnected) => State::Error("Проверка прервалась".into()),
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
        };
        ctx.request_discard("Готова сводка пробного сохранения");
    }

    pub(super) fn show(&mut self, ui: &mut Ui, current: u64) -> bool {
        self.poll(ui.ctx());
        let size = ui.ctx().screen_rect().size();
        ui.set_width((size.x - 92.).clamp(280., 490.));
        ui.heading("Пробное сохранение");
        ui.label(subtle("Текущая версия в памяти. Файл не создаётся."));
        let fresh = current == self.revision;
        if !fresh {
            let notice = "Проект изменился. Повторите проверку.";
            ui.colored_label(palette().amber, notice);
        }
        let mut summary = None;
        let height = (size.y - 218.).clamp(76., 416.);
        let view = egui::ScrollArea::vertical().max_height(height);
        view.show(ui, |ui| match &self.state {
            State::Reading(_) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Читаем пробную копию и сверяем данные…");
                });
            }
            State::Error(error) => {
                ui.colored_label(palette().danger, error);
            }
            State::Ready(trial) => {
                let text = trial.summary();
                ui.separator();
                ui.label(&text);
                ui.separator();
                if !trial.intact() {
                    let warning = "Сохраните оригинал. Проверьте отличия.";
                    ui.colored_label(palette().danger, warning);
                } else if trial.portable != Portable::Verified
                    || trial.unknown_types > 0
                    || trial.unused_doc_way
                {
                    ui.label("Проверьте отчёт в меню «Экспорт → Копия для Java Ramus».");
                } else {
                    ui.label("Перед переходом откройте отдельную копию и в Java Ramus.");
                }
                ui.label(subtle("В сводке нет имён объектов и путей."));
                summary = Some(text);
            }
        });
        ui.separator();
        let mut keep = true;
        ui.horizontal_wrapped(|ui| {
            if fresh
                && let Some(text) = summary
                && ui.button("Копировать сводку").clicked()
            {
                ui.ctx().copy_text(text);
                self.copied = true;
            }
            if self.copied && fresh {
                ui.label(subtle("Скопировано"));
            }
            if primary(ui, "Закрыть").clicked() {
                keep = false;
            }
        });
        keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::test_window::Window;

    #[test]
    fn trial_dialog_copies_only_the_checked_revision_without_saving_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().into()));
        app.request(Request::Demo);
        app.file = Some(dir.path().join("Договор.rsf"));
        app.edit_page("Черновик", |p| {
            p.blocks[0].name = "Номер счёта".into();
        });
        let saved = app.project().rsf().unwrap();
        let expected = app.project().check_copy().unwrap().summary();
        let mut w = Window::new(&mut app, vec2(1400., 960.));
        w.submenu(
            &mut app,
            "Файл",
            "Версии и сравнение",
            "Пробное сохранение…",
        );
        let start = Instant::now();
        while !w.shows("Копировать сводку") {
            assert!(start.elapsed() < Duration::from_secs(30));
            w.redraw(&mut app);
        }
        w.redraw(&mut app);
        assert!(w.copied.is_empty());
        w.click(&mut app, "Копировать сводку");
        assert_eq!(w.copied, [expected]);
        assert!(!w.copied[0].contains("Договор"));
        assert!(!w.copied[0].contains("Номер счёта"));
        assert_eq!(app.project().rsf().unwrap(), saved);
        app.edit_page("Изменить подпись", |p| {
            p.blocks[0].name.push('!');
        });
        w.redraw(&mut app);
        assert!(w.shows("Проект изменился"));
        assert!(!w.shows("Копировать сводку"));
        w.click(&mut app, "Закрыть");
        assert!(app.dialog.is_none() && app.doc.dirty());
        assert!(!app.file.as_ref().unwrap().exists());
    }

    #[test]
    fn another_document_with_revision_zero_cannot_receive_the_previous_result() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().into()));
        app.request(Request::Demo);
        app.trial_dialog(&Context::default());
        let revision = app.doc.revision();
        assert!(matches!(app.dialog, Some(Dialog::CheckCopy(_))));
        app.request(Request::Home);
        app.copy_worker.take().unwrap().join().unwrap();
        assert_eq!(app.doc.revision(), revision);
        assert!(app.dialog.is_none());
        assert!(app.project().models.is_empty());
    }

    #[test]
    fn closing_a_check_does_not_allow_a_second_snapshot_to_race_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().into()));
        let (send, receive) = mpsc::channel::<()>();
        let worker = std::thread::spawn(move || {
            let _ = receive.recv();
        });
        app.copy_worker = Some(worker);
        app.trial_dialog(&Context::default());
        let blocked = app.dialog.is_none();
        drop(send);
        app.copy_worker.take().unwrap().join().unwrap();
        assert!(blocked);
        let (notice, _) = app.status.as_ref().unwrap();
        assert!(notice.contains("предыдущей проверки"));
    }
}
