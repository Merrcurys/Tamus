//! The selected line is independent of the current connection. Only opening
//! a verified copy may replace a document, through the usual save prompt.
use super::*;
use tamus::team::Branch;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    List,
    Child,
    Open,
    Comment,
}

pub(super) struct Form {
    rows: Vec<Branch>,
    selected: u64,
    mode: Mode,
    filter: String,
    draft: String,
}

fn name(id: u64) -> String {
    if id == 0 {
        "Главная".into()
    } else {
        format!("Ветка №{id}")
    }
}

impl Form {
    fn new(rows: Vec<Branch>, selected: u64) -> Self {
        Self {
            rows,
            selected,
            mode: Mode::List,
            filter: String::new(),
            draft: String::new(),
        }
    }

    #[cfg(feature = "screenshot")]
    pub(super) fn example(rows: Vec<Branch>, edit: bool) -> Self {
        let mut f = Self::new(rows, 1);
        if edit {
            f.mode = Mode::Child;
            f.draft = "Пилот в пункте выдачи".into();
        }
        f
    }

    fn selected(&self) -> Option<&Branch> {
        self.rows
            .get(self.selected as usize)
            .filter(|b| b.id == self.selected)
    }

    // Parents precede children, so a single forward pass gives the depth
    // and an iterative walk avoids stack growth on long branch histories.
    fn filtered(&self) -> Vec<(usize, usize)> {
        let find = self.filter.trim().to_lowercase();
        let mut children = vec![vec![]; self.rows.len()];
        for (i, b) in self.rows.iter().enumerate().skip(1) {
            if let Some(parent) = b.parent.filter(|p| *p < b.id) {
                children[parent as usize].push(i);
            }
        }
        let mut visible = vec![];
        let mut todo = vec![(0, 0)];
        while let Some((i, depth)) = todo.pop() {
            let Some(b) = self.rows.get(i) else { continue };
            if find.is_empty()
                || b.id.to_string() == find
                || b.label().to_lowercase().contains(&find)
                || b.author.to_lowercase().contains(&find)
            {
                visible.push((i, depth));
            }
            todo.extend(children[i].iter().rev().map(|&j| (j, depth + 1)));
        }
        visible
    }

    fn listing(&mut self, ui: &mut Ui, current: u64, allow: bool) -> bool {
        ui.add(
            TextEdit::singleline(&mut self.filter)
                .desired_width(f32::INFINITY)
                .hint_text("Номер, комментарий или автор"),
        );
        let visible = self.filtered();
        if visible.is_empty() {
            ui.label(subtle("Таких веток нет. Уточните запрос."));
            return false;
        }
        if !visible
            .iter()
            .any(|&(i, _)| self.rows[i].id == self.selected)
        {
            self.selected = self.rows[visible[0].0].id;
        }
        let row_height = ui.spacing().interact_size.y.max(29.);
        let h = (ui.ctx().screen_rect().height() - 355.).clamp(92., 275.);
        ScrollArea::vertical()
            .id_salt("branches")
            .max_height(h)
            .auto_shrink([false, true])
            .show_rows(ui, row_height, visible.len(), |ui, range| {
                for index in range {
                    let (i, depth) = visible[index];
                    let b = &self.rows[i];
                    let mut title = b.label();
                    if current == b.id {
                        title = format!("Открыта  ·  {title}");
                    }
                    ui.horizontal(|ui| {
                        ui.add_space(depth.min(6) as f32 * 15.);
                        let w = ui.available_width();
                        let row = ui.add_sized(
                            [w - 78., row_height],
                            egui::Button::new(&title)
                                .selected(b.id == self.selected)
                                .truncate(),
                        );
                        if row.clicked() {
                            self.selected = b.id;
                        }
                        row.on_hover_text(&title);
                        ui.label(subtle(format!("вер. {}", b.head)));
                    });
                }
            });
        let Some(b) = self.selected().cloned() else {
            return false;
        };
        ui.separator();
        line(ui, bold(b.label(), 15.));
        let created = b
            .created
            .with_timezone(&chrono::Local)
            .format("%d.%m.%Y %H:%M");
        line(
            ui,
            subtle(format!(
                "{}  ·  {}  ·  версия №{}",
                b.author, created, b.head
            )),
        );
        if let Some(parent) = b.parent {
            ui.horizontal_wrapped(|ui| {
                ui.label(subtle("Основа"));
                if ui
                    .link(format!("{}  ·  версия №{}", name(parent), b.origin))
                    .clicked()
                {
                    self.filter.clear();
                    self.selected = parent;
                }
            });
        }
        if !allow {
            ui.label(subtle(
                "Создавать ветки и менять комментарии могут редакторы всего проекта.",
            ));
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Назад").clicked() {
                return true;
            }
            if current != b.id && primary(ui, "Открыть…").clicked() {
                self.mode = Mode::Open;
            }
            if allow {
                if ui.button("Новая ветка…").clicked() {
                    self.mode = Mode::Child;
                    self.draft.clear()
                }
                if ui.button("Комментарий…").clicked() {
                    self.mode = Mode::Comment;
                    self.draft = b.reason.clone()
                }
            }
            false
        })
        .inner
    }

    fn confirm(&mut self, ui: &mut Ui, edited: bool) -> Option<(Mode, Branch, String)> {
        let b = self.selected()?.clone();
        let caption = match self.mode {
            Mode::Open => "Открыть ветку",
            Mode::Child => "Создать и открыть",
            Mode::Comment => "Сохранить комментарий",
            Mode::List => return None,
        };
        let prompt = match self.mode {
            Mode::Child => {
                "Новая ветка начнётся с этой опубликованной версии. У неё будет отдельный журнал."
            }
            Mode::Comment => {
                "Комментарий виден всем участникам. Содержимое и номера версий сохранятся."
            }
            _ => {
                "Откроется последняя опубликованная версия. Другие участники останутся в выбранных ими ветках."
            }
        };
        line(
            ui,
            bold(format!("{}  ·  версия №{}", name(b.id), b.head), 16.),
        );
        ui.label(&b.reason);
        ui.label(prompt);
        if self.mode != Mode::Comment && edited {
            ui.label(RichText::new("У вас есть неопубликованные правки. Они не попадут в открываемую ветку. Чтобы сначала опубликовать их, вернитесь к журналу.").color(palette().amber));
        }
        let mut valid = true;
        if self.mode != Mode::Open {
            ui.label(bold("Комментарий", 14.));
            ui.add(
                TextEdit::singleline(&mut self.draft)
                    .desired_width(f32::INFINITY)
                    .hint_text("Например, вариант для нового филиала"),
            );
            let trimmed = self.draft.trim();
            let count = trimmed.chars().count();
            valid = (1..=320).contains(&count)
                && !trimmed.chars().any(char::is_control)
                && (self.mode != Mode::Comment || trimmed != b.reason);
            ui.label(subtle(format!("Одна строка  ·  {count} из 320")));
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button("Назад").clicked() {
                self.mode = Mode::List;
                return None;
            }
            ui.add_enabled_ui(valid, |ui| {
                primary(ui, caption)
                    .clicked()
                    .then(|| (self.mode, b, self.draft.trim().to_owned()))
            })
            .inner
        })
        .inner
    }
}

impl Desk {
    pub(super) fn list_branches(&mut self, ctx: &Context, selection: Option<u64>) {
        let Some(link) = &self.live else { return };
        let client = link.client.clone();
        let selected = selection.unwrap_or(client.branch_id());
        self.start(
            ctx,
            "Получаю список веток",
            false,
            move || {
                let rows = client.branches()?;
                ensure!(rows.iter().any(|b| b.id == selected), Problem::NotFound);
                Ok(Reply::Branches(Form::new(rows, selected)))
            },
        );
    }

    fn choose(&mut self, ctx: &Context, mode: Mode, selected: Branch, draft: String) {
        let Some(link) = &self.live else { return };
        let (action, write) = match mode {
            Mode::Child => ("Создаю ветку", true),
            Mode::Open => ("Получаю ветку", false),
            Mode::Comment => ("Обновляю комментарий", true),
            Mode::List => return,
        };
        let client = link.client.clone();
        self.start(ctx, action, write, move || {
            let active = client.activate_branch(selected.id)?;
            if mode == Mode::Comment {
                return Ok(Reply::Comment(
                    active.edit_branch_comment(selected.generation, &draft)?,
                ));
            }
            let link = if mode == Mode::Child {
                let b = active.create_branch(selected.head, &draft)?;
                active
                    .activate_branch(b.id)
                    .and_then(Link::load)
                    .with_context(|| {
                        format!(
                            "Ветка №{} уже создана. Обновите список и откройте её повторно.",
                            b.id
                        )
                    })?
            } else {
                let link = Link::load(active)?;
                ensure!(link.base.number == selected.head, Problem::Conflict);
                link
            };
            Ok(Reply::Join(Box::new(link)))
        });
    }
}
impl Editor {
    pub(super) fn branch_annotated(&mut self, b: Branch) {
        if let Some(form) = self.team.branches.as_mut()
            && let Some(row) = form.rows.get_mut(b.id as usize)
        {
            *row = b;
            form.mode = Mode::List;
            form.filter.clear();
            form.draft.clear();
            self.notify("Комментарий ветки обновлён");
        }
    }

    pub(super) fn branch_form(&mut self, ui: &mut Ui) -> bool {
        let Some(link) = &self.team.live else {
            return false;
        };
        let Some(mut f) = self.team.branches.take() else {
            return true;
        };
        let mut refresh = false;
        ui.horizontal_wrapped(|ui| {
            ui.heading(match f.mode {
                Mode::List => "Ветки проекта",
                Mode::Child => "Новая дочерняя ветка",
                Mode::Open => "Сменить ветку?",
                Mode::Comment => "Комментарий ветки",
            });
            if f.mode == Mode::List {
                ui.label(subtle(format!("Всего · {}", f.rows.len())));
                refresh = ui.button("Обновить").clicked();
            }
        });
        if f.mode == Mode::List {
            let allow = link.info.member.active
                && link.info.member.role == Role::Editor
                && link.info.groups.is_empty();
            if f.listing(ui, link.info.branch, allow) {
                self.team.error = None;
                return true;
            }
            if refresh {
                self.team.list_branches(ui.ctx(), Some(f.selected))
            }
        } else {
            // The Back button in confirm returns to the list.
            match f.confirm(ui, link.edited(self.doc.revision()) || self.doc.dirty()) {
                Some((mode, b, draft)) => self.team.choose(ui.ctx(), mode, b, draft),
                None if f.mode == Mode::List => self.team.error = None,
                None => {}
            }
        }
        self.team.branches = Some(f);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tamus::team::{Repository, Server};

    fn setup(test: impl FnOnce(&mut Editor, &Context, &Repository, &AccessKey)) {
        let dir = tempfile::tempdir().unwrap();
        let data = Project::demo().rsf().unwrap();
        let repo = Repository::init_compact(&dir.path().join("repo"), "План", &data).unwrap();
        let (_, key) = repo.grant("Анна", Role::Editor).unwrap();
        let handle = Server::bind(repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
        let client = Client::new(&format!("http://{}", handle.address()), key.clone()).unwrap();
        let mut app = Editor::new(Preferences::default());
        let ctx = Context::default();
        theme::install(&ctx);
        let link = Link::load(client).unwrap();
        assert!(!app.apply_reply(&ctx, Ok(Reply::Join(Box::new(link)))));
        app.open_team();
        test(&mut app, &ctx, &repo, &key);
    }

    fn complete(app: &mut Editor, ctx: &Context) -> bool {
        let reply = app
            .team
            .task
            .take()
            .unwrap()
            .result
            .recv_timeout(Duration::from_secs(30))
            .unwrap();
        app.apply_reply(ctx, reply)
    }

    #[test]
    fn child_uses_the_selected_server_version_and_switches_only_this_window() {
        setup(|app, ctx, repo, key| {
            let alt = repo.create_branch(key, 0, 1, "Предложение").unwrap();
            let mut session = Session::new(Project::demo(), true);
            session
                .edit("Автор", |p| {
                    p.models[0].author = "Иван Петров".into();
                    Ok(())
                })
                .unwrap();
            let variant = session.project().rsf().unwrap();
            repo.publish_branch(key, alt.id, 1, "Другая схема", &variant)
                .unwrap();
            let old = app.team.live.as_ref().unwrap().client.clone();
            app.team.list_branches(ctx, Some(alt.id));
            assert!(complete(app, ctx));
            let b = app
                .team
                .branches
                .as_ref()
                .unwrap()
                .selected()
                .unwrap()
                .clone();
            assert_eq!(b.head, 2);
            app.team
                .choose(ctx, Mode::Child, b, "Второй вариант".into());
            assert!(app.team.writing());
            assert!(!complete(app, ctx));
            assert_eq!(app.team.title().as_deref(), Some("План · ветка №2"));
            let active = app.team.live.as_ref().unwrap();
            assert_eq!(active.client.branch_id(), 2);
            assert_eq!(active.base.number, 1);
            assert!(!app.doc.dirty() && !active.edited(app.doc.revision()));
            assert_eq!(app.project().models[0].author, "Иван Петров");
            assert_eq!(repo.read_branch(key, 2, 1).unwrap(), variant);
            assert_eq!(old.info().unwrap().branch, 0);
            let rows = old.branches().unwrap();
            assert_eq!((rows[2].parent, rows[2].origin), (Some(1), 2));
            assert_eq!(repo.verify().unwrap().objects, 2);
        })
    }

    #[test]
    fn switch_previews_an_unchanged_head_and_uses_the_shared_save_prompt() {
        setup(|app, ctx, repo, key| {
            let b = repo.create_branch(key, 0, 1, "Вариант").unwrap();
            let mut session = Session::new(Project::demo(), true);
            session
                .edit("Автор", |p| {
                    p.models[0].author = "Екатерина".into();
                    Ok(())
                })
                .unwrap();
            repo.publish_branch(key, 1, 1, "Ещё вариант", &session.project().rsf().unwrap())
                .unwrap();
            app.edit_page("Черновик", |d| {
                d.blocks[0].name = "Согласовать договор".into()
            });
            let before = app.project().rsf().unwrap();
            app.team.list_branches(ctx, Some(1));
            assert!(complete(app, ctx));
            app.team.choose(ctx, Mode::Open, b, String::new());
            assert!(complete(app, ctx));
            assert!(app.team.error.is_some() && app.team.staged.is_none());
            let b = app
                .team
                .branches
                .as_ref()
                .unwrap()
                .selected()
                .unwrap()
                .clone();
            assert_eq!(b.head, 2);
            app.team.choose(ctx, Mode::Open, b, String::new());
            assert!(!app.team.writing());
            assert!(!complete(app, ctx));
            assert!(matches!(app.dialog, Some(Dialog::Confirm(Request::Shared))));
            assert_eq!(app.team.staged.as_ref().unwrap().info.branch, 1);
            assert_eq!(app.team.live.as_ref().unwrap().info.branch, 0);
            assert_eq!(before, app.project().rsf().unwrap());
            app.dialog = None;
            app.clean_team_dialog();
            assert!(app.team.staged.is_none());
            assert!(app.doc.dirty() && app.doc.can_undo().is_some());
            assert_eq!(before, app.project().rsf().unwrap());
        })
    }

    #[test]
    fn comment_updates_the_selected_row_without_leaving_the_active_draft() {
        setup(|app, ctx, repo, key| {
            let other = repo.create_branch(key, 0, 1, "Предложение").unwrap();
            repo.create_branch(key, 0, 1, "Самовывоз").unwrap();
            repo.create_branch(key, 1, 1, "Третий способ").unwrap();
            app.edit_page("Черновик", |d| {
                d.blocks[0].name = "Принять заказ".into()
            });
            let before = app.project().rsf().unwrap();
            app.team.list_branches(ctx, Some(1));
            assert!(complete(app, ctx));
            let list = app.team.branches.as_mut().unwrap();
            assert_eq!(list.filtered(), [(0, 0), (1, 1), (3, 2), (2, 1)]);
            list.filter = "предложение".into();
            assert_eq!(list.filtered(), [(1, 1)]);
            list.mode = Mode::Comment;
            app.team
                .choose(ctx, Mode::Comment, other.clone(), "Курьером".into());
            assert!(app.team.writing());
            assert!(complete(app, ctx));
            let list = app.team.branches.as_ref().unwrap();
            assert!(list.mode == Mode::List && list.filter.is_empty());
            assert_eq!(list.selected().unwrap().reason, "Курьером");
            app.team
                .choose(ctx, Mode::Comment, other, "Устаревший текст".into());
            assert!(complete(app, ctx));
            assert!(app.team.error.is_some());
            assert_eq!(repo.branches(key).unwrap()[1].reason, "Курьером");
            assert_eq!(app.team.live.as_ref().unwrap().info.branch, 0);
            assert!(app.doc.dirty());
            assert_eq!(before, app.project().rsf().unwrap());
            assert_eq!(repo.verify().unwrap().versions, 1);
        })
    }
}
