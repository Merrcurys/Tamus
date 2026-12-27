//! Read an offline H2 snapshot into an isolated copy. Publishing always
//! uses the already reviewed bytes. Only opening it switches documents.
use super::*;
use std::sync::{
    Arc,
    mpsc::{self, TryRecvError},
};
use tamus::h2::{self, Snapshot};

mod rights;

#[derive(Default)]
pub(super) struct Form {
    sql: String,
    files: String,
    offset: String,
    destination: String,
    job: Option<mpsc::Receiver<Result<Snapshot>>>,
    ready: Option<Arc<Snapshot>>,
    rights: Option<rights::Review>,
    share: bool,
    title: String,
    folder: String,
    publish: Option<mpsc::Receiver<Result<PathBuf>>>,
    saved: Option<PathBuf>,
    error: String,
}

fn path_edit(ui: &mut Ui, title: &str, text: &mut String, ext: &str, error: &mut String) {
    ui.label(title);
    ui.horizontal(|ui| {
        let native = files::native_available();
        let width = (ui.available_width() - if native { 104. } else { 0. }).max(130.);
        ui.add(
            egui::TextEdit::singleline(text)
                .desired_width(width)
                .hint_text(format!("Путь к файлу .{ext}")),
        );
        if native && ui.button("Обзор…").clicked() {
            let mut dialog = rfd::FileDialog::new()
                .set_title(title)
                .add_filter(ext.to_ascii_uppercase(), &[ext]);
            let current = Path::new(text);
            if let Some(dir) = current.parent().filter(|d| d.is_dir()) {
                dialog = dialog.set_directory(dir);
            }
            let chosen = if ext == "rsf" {
                if let Some(name) = current.file_name().and_then(|n| n.to_str()) {
                    dialog = dialog.set_file_name(name);
                }
                dialog.save_file()
            } else {
                dialog.pick_file()
            };
            if let Some(mut path) = chosen {
                if ext == "rsf" && path.extension().is_none() {
                    path.set_extension(ext);
                }
                if let Some(path) = path.to_str() {
                    *text = path.to_owned();
                    error.clear();
                } else {
                    *error = "Выберите путь, который можно показать без замены символов".into();
                }
            }
        }
    });
}

impl Form {
    fn check(&mut self, ctx: &Context) -> Result<()> {
        ensure!(
            self.job.is_none() && self.ready.is_none() && self.saved.is_none(),
            "Проверка уже выполнена"
        );
        let sql = PathBuf::from(self.sql.trim());
        let files = (!self.files.trim().is_empty()).then(|| PathBuf::from(self.files.trim()));
        let offset = self.offset.trim().to_owned();
        ensure!(
            !sql.as_os_str().is_empty() && !offset.is_empty(),
            "Укажите путь и часовой пояс"
        );
        ensure!(
            !sql.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("db")),
            "Нужна текстовая выгрузка. Прямое открытие файла базы недоступно."
        );
        let (send, recv) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("h2".into())
            .spawn(move || {
                let _ = send.send(h2::load(&sql, files.as_deref(), &offset));
                ctx.request_repaint();
            })?;
        self.error.clear();
        self.job = Some(recv);
        Ok(())
    }

    fn poll(&mut self, ctx: &Context) {
        if let Some(publish) = &self.publish {
            match publish.try_recv() {
                Ok(Ok(path)) => {
                    self.saved = Some(path);
                    self.ready = None;
                }
                Ok(Err(e)) => self.error = format!("{e:#}"),
                Err(TryRecvError::Disconnected) => {
                    self.error = "Не удалось подтвердить запись. Проверьте папку назначения.".into()
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(200));
                    return;
                }
            }
            self.publish = None;
            return;
        }
        let Some(job) = &self.job else { return };
        let result = match job.try_recv() {
            Ok(v) => v,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("Проверка прервалась")),
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(200));
                return;
            }
        };
        self.job = None;
        match result {
            Ok(snapshot) => {
                let sql = Path::new(self.sql.trim());
                self.destination = sql.with_extension("rsf").to_string_lossy().into();
                self.folder = sql.with_extension("tamus-server").to_string_lossy().into();
                self.title = sql.file_stem().unwrap_or_default().to_string_lossy().into();
                self.share = false;
                self.ready = Some(Arc::new(snapshot));
            }
            Err(e) => self.error = format!("{e:#}"),
        }
    }
    pub(super) fn writing(&self) -> bool {
        self.publish.is_some()
    }
    fn save(&mut self, ctx: &Context) -> Result<()> {
        ensure!(!self.writing(), "Дождитесь сохранения");
        let snapshot = self
            .ready
            .as_ref()
            .context("Сначала проверьте выгрузку")?
            .clone();
        let path = PathBuf::from(if self.share {
            self.folder.trim()
        } else {
            self.destination.trim()
        });
        let title = self.share.then(|| self.title.trim().to_owned());
        ensure!(!path.as_os_str().is_empty(), "Укажите новый путь");
        ensure!(
            title.as_ref().is_none_or(|name| !name.is_empty()),
            "Введите название общего проекта"
        );
        let (send, recv) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("h2-save".into())
            .spawn(move || {
                let result = if let Some(title) = title {
                    snapshot.create_team(&path, &title).map(|_| ())
                } else {
                    snapshot.save(&path)
                };
                let _ = send.send(result.map(|_| path));
                ctx.request_repaint();
            })?;
        self.error.clear();
        self.publish = Some(recv);
        Ok(())
    }
    fn team_form(&mut self, ui: &mut Ui) {
        ui.label("Название общего проекта");
        ui.add(egui::TextEdit::singleline(&mut self.title).desired_width(f32::INFINITY));
        ui.label("Новая папка проекта");
        ui.horizontal(|ui| {
            let native = files::native_available();
            let width = (ui.available_width() - if native { 104. } else { 0. }).max(130.);
            ui.add(egui::TextEdit::singleline(&mut self.folder).desired_width(width));
            if native
                && ui
                    .button("Куда…")
                    .on_hover_text("Выберите, где создать новую папку")
                    .clicked()
                && let Some(parent) = rfd::FileDialog::new()
                    .set_title("Где создать папку общего проекта")
                    .pick_folder()
            {
                let folder = parent.join("Tamus");
                if let Some(text) = folder.to_str() {
                    self.folder = text.into();
                } else {
                    self.error = "Нужен путь без замены символов".into();
                }
            }
        });
        ui.label(subtle("Личные настройки и пароли не переносятся. Сервер не запустится. Владелец проверяет группы и выдаёт новые ключи отдельно."));
    }
    fn back(&mut self) {
        self.ready = None;
        self.rights = None;
        self.error.clear();
        self.destination.clear();
    }
}

impl Editor {
    pub(super) fn open_h2(&mut self) {
        self.dialog = Some(Dialog::H2(Box::default()));
    }
    pub(super) fn h2_dialog(&mut self, ui: &mut Ui, f: &mut Form) -> bool {
        f.poll(ui.ctx());
        let screen = ui.ctx().screen_rect().size();
        ui.set_width((screen.x - 90.).clamp(300., 565.));
        if let Some(review) = &mut f.rights
            && let Some(plan) = f.ready.as_ref().and_then(|s| s.access_plan())
        {
            if review.show(ui, plan) {
                f.rights = None;
            }
            return true;
        }
        ui.heading("Перенос проекта из H2");
        ui.label(subtle("Ramus 2.0.2   ·   Текущий проект не изменится"));
        let mut keep = true;
        egui::ScrollArea::vertical()
            .id_salt(("h2-source", f.ready.is_some(), f.saved.is_some()))
            .max_height((screen.y-198.).clamp(110.,465.))
            .show(ui,|ui|{
                ui.set_min_width(ui.available_width());
                if let Some(path)=&f.saved {
                    ui.colored_label(palette().ocean,if f.share{"Общий проект создан. Участники пока без доступа."}else{"Новый проект сохранён"});
                    ui.label(path.display().to_string());
                } else if f.writing() {
                    ui.horizontal(|ui|{
                        ui.spinner();
                        ui.label("Записываем проверенную копию…");
                    });
                } else if let Some(snapshot)=&f.ready{
                    let review=&snapshot.review;
                    ui.colored_label(palette().ocean,"Таблицы и вложения проверены");
                    ui.label(review.summary());
                    ui.separator();
                    if let Some(plan) = snapshot.access_plan() {
                        ui.horizontal_wrapped(|ui|{
                            ui.selectable_value(&mut f.share,false,"Локальная копия RSF");
                            ui.selectable_value(&mut f.share,true,"Общий проект с группами");
                            if ui.button("Сверить права…")
                                .on_hover_text("Показать имена пользователей, группы и пропущенные назначения")
                                .clicked()
                            {
                                f.rights = Some(rights::Review::new(plan));
                            }
                        });
                    }
                    if f.share{
                        f.team_form(ui);
                    } else {
                        path_edit(ui,"Новый файл проекта",&mut f.destination,"rsf",&mut f.error);
                        ui.label(subtle("Проверьте число объектов и часовой пояс. Для локальной копии нужен новый файл. Группы и пароли в RSF не записываются."));
                    }
                } else if f.job.is_some(){
                    ui.horizontal(|ui|{ui.spinner();ui.label("Проверяем состав проекта, вложения и чтение новой копии…");});
                } else {
                    path_edit(ui,"Текстовая выгрузка H2 1.3 в UTF-8",&mut f.sql,"sql",&mut f.error);
                    path_edit(ui,"Архив файлов, если их нет в самой базе",&mut f.files,"zip",&mut f.error);
                    ui.label("Часовой пояс выгрузки");
                    ui.horizontal_wrapped(|ui|{
                        ui.add(egui::TextEdit::singleline(&mut f.offset).desired_width(112.).hint_text("±ЧЧ:ММ"));
                        for label in ["UTC","+03:00"]{
                            if ui.selectable_label(f.offset==label,label).clicked(){f.offset=label.into();}
                        }
                    });
                    ui.separator();
                    ui.label("Нужна выгрузка SCRIPT только с основной веткой. Tamus не выполняет запросы из файла и не подключается к серверу.");
                    ui.label(subtle("Храните выгрузку в защищённом месте. В ней могут быть личные данные и пароли пользователей Ramus."));
                }
                if !f.error.is_empty(){ui.colored_label(palette().danger,&f.error);}
            });
        ui.separator();
        if f.writing() {
            ui.label(subtle("Дождитесь окончания записи."));
            return true;
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(path) = &f.saved {
                if f.share {
                    if ui
                        .add_enabled_ui(!self.team.writing(), |ui| {
                            primary(ui, "Участники и группы…")
                        })
                        .inner
                        .clicked()
                    {
                        self.open_migrated_team(ui.ctx(), path);
                        keep = false;
                    }
                } else if primary(ui, "Открыть копию").clicked() {
                    self.request(Request::Open(path.clone()));
                    keep = false;
                }
            } else if f.ready.is_some() {
                if primary(
                    ui,
                    if f.share {
                        "Создать общий проект"
                    } else {
                        "Сохранить копию"
                    },
                )
                .clicked()
                    && let Err(e) = f.save(ui.ctx())
                {
                    f.error = format!("{e:#}");
                }
                if ui.button("Назад").clicked() {
                    f.back();
                }
            } else if f.job.is_none() {
                let valid = !f.sql.trim().is_empty() && !f.offset.trim().is_empty();
                if ui
                    .add_enabled_ui(valid, |ui| primary(ui, "Проверить выгрузку"))
                    .inner
                    .clicked()
                    && let Err(e) = f.check(ui.ctx())
                {
                    f.error = format!("{e:#}");
                }
            }
            if ui.button("Закрыть").clicked() {
                keep = false;
            }
        });
        keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn publishing_a_shared_folder_defers_window_close_even_with_no_document() {
        let (sender, receiver) = mpsc::channel();
        let mut editor = Editor::new(Preferences::default());
        let form = Form {
            share: true,
            publish: Some(receiver),
            ..Default::default()
        };
        editor.dialog = Some(Dialog::H2(Box::new(form)));
        assert!(editor.defer_close());
        let path = PathBuf::from("Папка сервера");
        sender.send(Ok(path.clone())).unwrap();
        assert!(editor.defer_close());
        let Some(Dialog::H2(f)) = &mut editor.dialog else {
            panic!()
        };
        f.poll(&Context::default());
        assert_eq!(f.saved.as_ref(), Some(&path));
        assert!(!editor.defer_close());
    }
    #[test]
    fn h2_form_needs_a_text_snapshot_and_user_selected_timezone() {
        let ctx = Context::default();
        let mut f = Form::default();
        assert!(f.check(&ctx).is_err());
        f.sql = "example.h2.db".into();
        assert!(f.check(&ctx).is_err());
        f.offset = "UTC".into();
        assert!(f.check(&ctx).is_err());
        assert!(f.job.is_none());
        assert!(f.save(&ctx).is_err());
    }
    #[test]
    fn failed_h2_check_never_replaces_or_saves_the_current_document() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("База.sql");
        std::fs::write(&path, "CREATE TABLE X(A INT);").unwrap();
        let mut editor = Editor::new(Preferences::from_dir(dir.path().into()));
        editor.request(Request::Demo);
        let before = editor.project().rsf().unwrap();
        let dirty = editor.doc.dirty();
        editor.open_h2();
        let Some(Dialog::H2(mut f)) = editor.dialog.take() else {
            panic!()
        };
        let ctx = Context::default();
        f.sql = path.display().to_string();
        f.offset = "UTC".into();
        f.check(&ctx).unwrap();
        assert!(f.check(&ctx).is_err());
        let start = Instant::now();
        while f.job.is_some() {
            assert!(start.elapsed() < Duration::from_secs(30));
            f.poll(&ctx);
            std::thread::yield_now();
        }
        assert!(!f.error.is_empty());
        assert!(f.ready.is_none() && f.saved.is_none());
        assert!(f.save(&ctx).is_err());
        assert!(!path.with_extension("rsf").exists());
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            "CREATE TABLE X(A INT);"
        );
        assert_eq!(editor.project().rsf().unwrap(), before);
        assert_eq!(editor.doc.dirty(), dirty);
    }
}
