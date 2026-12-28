//! Self-service key replacement runs through the current connection.
//! Never ask for a secret as text and never store a key path in preferences.
use super::*;

#[derive(Default)]
pub(super) struct Form {
    output: String,
    review: bool,
}
impl Desk {
    fn replace_personal_key(&mut self, ctx: &Context, output: PathBuf) {
        let Some(link) = &self.live else { return };
        let client = link.client.clone();
        self.start(ctx, "Меняю личный ключ", true, move || {
            Ok(Reply::ChangedKey(Box::new(client.replace_key(&output)?)))
        });
    }
}
impl Editor {
    #[cfg(feature = "screenshot")]
    pub(in crate::desktop) fn test_key_form(&mut self) {
        self.team.personal = Some(Form::default())
    }
    pub(super) fn changed_key(&mut self, ctx: &Context, (client, info): (Client, Info)) -> bool {
        let Some(link) = self.team.live.as_mut() else {
            return false;
        };
        if link.info.project != info.project
            || link.info.branch != info.branch
            || link.info.member.id != info.member.id
            || link.client.endpoint() != client.endpoint()
        {
            self.team.error = Some(
                "Подключение изменилось. Сохраните файл нового ключа для исходного проекта.".into(),
            );
            return true;
        }
        let refresh = link.info.head != info.head;
        link.client = client;
        link.info = info;
        self.team.personal = None;
        self.team.offline = false;
        self.team.error = None;
        self.team.last_check = Some(Instant::now());
        self.notify("Новый ключ подтверждён. Прежний ключ больше не действует.");
        if refresh {
            self.team.refresh(ctx);
            return true;
        }
        false
    }

    pub(super) fn personal_form(&mut self, ui: &mut Ui) -> bool {
        let Some(link) = &self.team.live else {
            return false;
        };
        let Some(mut form) = self.team.personal.take() else {
            return true;
        };
        ui.heading("Смена личного ключа");
        line(ui, bold(&link.info.title, 17.));
        line(
            ui,
            subtle(format!(
                "{}  ·  {}",
                link.info.member.name,
                link.client.endpoint()
            )),
        );
        let mut back = false;
        let mut write = false;
        if form.review {
            ui.label("Прежний ключ перестанет действовать на всех устройствах. Роль, группы, открытый проект и ваши правки сохранятся.");
            ui.label(bold("Новый файл", 14.));
            ui.label(&form.output);
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui.button("Назад").clicked() {
                    form.review = false;
                }
                if primary(ui, "Заменить мой ключ").clicked() {
                    write = true;
                    form.review = false;
                }
            });
        } else {
            ui.label("Укажите новый файл .tamus-key в личной папке. Существующий файл не заменяется. Для смены ключа сервер должен поддерживать эту команду.");
            ui.horizontal(|ui| {
                let native = files::native_available();
                ui.add(
                    TextEdit::singleline(&mut form.output)
                        .desired_width(ui.available_width() - if native { 90. } else { 1. })
                        .hint_text("Полный путь к новому файлу"),
                );
                if native
                    && ui.button("Обзор…").clicked()
                    && let Some(mut p) = rfd::FileDialog::new()
                        .set_title("Новый личный ключ")
                        .add_filter("Ключ участника", &["tamus-key"])
                        .set_file_name("new.tamus-key")
                        .save_file()
                {
                    if p.extension().is_none() {
                        p.set_extension("tamus-key");
                    }
                    form.output = p.display().to_string();
                }
            });
            ui.label(subtle("После подтверждения на других устройствах понадобится новый файл. Храните его отдельно от общего проекта."));
            let path = Path::new(form.output.trim());
            let ok = path.is_absolute() && path.extension().is_some_and(|s| s == "tamus-key");
            if !ok && !form.output.trim().is_empty() {
                ui.colored_label(palette().danger, "Нужен полный путь к файлу .tamus-key");
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(ok, |ui| {
                    if primary(ui, "Проверить…").clicked() {
                        form.output = form.output.trim().into();
                        form.review = true;
                        self.team.error = None;
                    }
                });
                back = ui.button("Отмена").clicked();
            });
        }
        if write {
            self.team
                .replace_personal_key(ui.ctx(), PathBuf::from(&form.output));
        }
        if back {
            self.team.error = None;
        } else {
            self.team.personal = Some(form);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tamus::team::{Repository, Server};
    #[test]
    fn changing_my_key_reconnects_without_losing_local_changes_or_authority() {
        let folder = tempfile::tempdir().unwrap();
        let data = Project::demo().rsf().unwrap();
        let repo = Repository::init(&folder.path().join("team"), "Команда", &data).unwrap();
        let (_, key) = repo.grant("Анна", Role::Editor).unwrap();
        let handle = Server::bind(repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
        let old = Client::new(&format!("http://{}", handle.address()), key).unwrap();
        let mut e = Editor::new(Preferences::default());
        let ctx = Context::default();
        theme::install(&ctx);
        let link = Link::load(old.clone()).unwrap();
        assert!(!e.apply_reply(&ctx, Ok(Reply::Join(Box::new(link)))));
        e.edit_page("Черновик", |p| {
            p.blocks[0].name = "Согласование".into()
        });
        let before = e.doc.revision();
        let data = e.project().rsf().unwrap();
        let out = folder.path().join("new.tamus-key");
        e.open_team();
        e.team.personal = Some(Form {
            output: out.display().to_string(),
            review: false,
        });
        e.team.replace_personal_key(&ctx, out.clone());
        assert!(e.team.writing());
        let reply = e
            .team
            .task
            .take()
            .unwrap()
            .result
            .recv_timeout(Duration::from_secs(30))
            .unwrap();
        assert!(!e.apply_reply(&ctx, reply));
        assert!(old.info().is_err() && e.team.personal.is_none());
        let live = e.team.live.as_ref().unwrap();
        assert_eq!(
            live.client.info().unwrap(),
            repo.info(&AccessKey::read(&out).unwrap()).unwrap()
        );
        assert!(live.can_publish() && live.edited(before));
        assert_eq!(e.doc.revision(), before);
        assert!(e.doc.dirty() && e.doc.can_undo().is_some());
        assert_eq!(data, e.project().rsf().unwrap());
        assert_eq!(repo.verify().unwrap().versions, 1);
    }
}
