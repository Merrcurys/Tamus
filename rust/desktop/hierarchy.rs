//! Context menus for hierarchy and cross-sheet connections.
use super::*;
use tamus::hierarchy::{BlockStyle, Interface, Interfaces, Port};

mod pairing;

pub(super) enum Action {
    Pair(Box<pairing::Form>),
    Insert(Id),
    Wrap {
        sheet: Id,
        revision: u64,
        warnings: Vec<String>,
    },
    Remove(Id),
    Through {
        port: Port,
        sheet: Id,
        block: Id,
        side: Side,
    },
}
enum LinkAction {
    Open(Port),
    Review(Port),
    Create(Port),
    Link(Port, Port),
    Detach(Port),
    Tunnel(Port, Id),
    Through(Port),
}

impl Editor {
    pub(super) fn separate_lines(&mut self) {
        let Some(mut page) = self.doc.page().cloned() else {
            return;
        };
        if !page.can_separate_routes() {
            self.notify("Лист слишком большой для автоматического разведения линий");
            return;
        }
        let count = page.separate_routes();
        if count == 0 {
            self.notify("Безопасных изменений маршрутов не найдено");
            return;
        }
        self.edit_page("Развести линии стрелок", |d| *d = page);
        self.notify(format!(
            "Изменено маршрутов — {count}. Точки подключения сохранены"
        ));
    }

    pub(super) fn center_connections(&mut self, block: Option<Id>) {
        let Some(mut page) = self.doc.page().cloned() else {
            return;
        };
        let count = if let Some(id) = block {
            let Some(changes) = self.result(page.center_ports(id)) else {
                return;
            };
            changes
        } else {
            page.center_all_ports()
        };
        // Repeating the command on an aligned sheet should not dirty a
        // saved file or consume the previous undo step.
        if count == 0 {
            self.notify("Точки подключения уже выровнены");
            return;
        }
        self.edit_page("Центрирование стрелок", |d| *d = page);
        self.notify(format!(
            "Перемещено точек подключения — {count}  ·  Отмена Ctrl+Z"
        ));
    }
    pub(super) fn block_actions(&mut self, ui: &mut Ui, id: Id) {
        let Some(d) = self.doc.page() else { return };
        let Some(block) = d.block(id) else { return };
        let process = block.process();
        let role = block.dfds_role();
        let owner = block.owner;
        let sheet = d.id;
        let child = self.project().page(id);
        let has_child = child.is_some_and(Page::has_content);
        let pass = child.is_some_and(|p| p.blocks.len() == 1);
        let attached = d
            .arrows
            .iter()
            .any(|e| e.ends().iter().any(|p| p.block() == Some(id)));
        if ui
            .add_enabled(attached, egui::Button::new("Центрировать стрелки"))
            .on_hover_text("Равномерно расставить точки на каждой стороне")
            .clicked()
        {
            self.center_connections(Some(id));
            ui.close();
        }
        if role {
            self.role_appearance(ui, id);
            if ui.button("Состав роли…").clicked() {
                self.open_role_stream(id);
                ui.close();
            }
            if ui
                .add_enabled(owner >= 0, egui::Button::new("Отвязать роль от процесса"))
                .on_hover_text("Список исполнителей, подпись и стрелки сохранятся")
                .on_disabled_hover_text(
                    "Процесс не назначен. Выбрать процесс можно в свойствах роли.",
                )
                .clicked()
            {
                let result = self.doc.edit_counted("Отвязка роли", |p| {
                    p.set_role_process(sheet, id, None)
                });
                if self.result(result).is_some() {
                    self.notify("Роль отвязана от процесса");
                }
                ui.close();
            }
        }
        if !process {
            return;
        }
        if ui.button("Открыть во внутренней вкладке").clicked() {
            if let Some(notation) = self.project().page(sheet).map(|p| p.notation) {
                self.descend_as(id, notation, tabs::Destination::Inner);
            }
            ui.close();
        }
        if has_child {
            if ui.button("Открыть в новой вкладке").clicked() {
                self.show_sheet(id, true);
                ui.close();
            }
            let missing = self
                .doc
                .model()
                .map_or(0, |m| Interfaces::new(m).missing(sheet, id).len());
            if ui
                .add_enabled(
                    missing > 0,
                    egui::Button::new(format!("Согласовать стрелки  ·  {missing}")),
                )
                .on_hover_text(
                    "Соединить совпадающие потоки и создать недостающие отрезки на обоих листах",
                )
                .clicked()
            {
                if let Some(n) = self.edit("Граничные стрелки", |p| {
                    p.sync_interfaces(sheet, id)
                }) {
                    self.notify(format!("Восстановлено связей между листами · {n}"));
                }
                ui.close();
            }
            ui.menu_button("Применить стиль к потомкам", |ui| {
                for (title, style) in [
                    ("Всё оформление", BlockStyle::ALL),
                    ("Только шрифт", BlockStyle::FONT),
                    ("Только заливка", BlockStyle::BACKGROUND),
                    ("Только цвет текста", BlockStyle::FOREGROUND),
                ] {
                    if ui.button(title).on_hover_text("Только процессы во всей ветке. Роли, хранилища и внешние сущности сохранят своё оформление").clicked() {
                        let result = self.doc.edit_counted("Оформление ветки", |p| {
                            p.apply_process_style(sheet, id, style)
                        });
                        if let Some(n) = self.result(result) {
                            if n == 0 {
                                self.notify("Оформление потомков уже совпадает");
                            } else {
                                self.notify(format!("Изменено процессов · {n}"));
                            }
                        }
                        ui.close();
                    }
                }
            });
        }
        if ui.button("Копировать в файл…").clicked() {
            self.copy_dialog(id);
            ui.close();
        }
        if ui
            .add_enabled(!has_child, egui::Button::new("Вставить из файла…"))
            .on_disabled_hover_text("Выберите процесс с пустой декомпозицией")
            .clicked()
        {
            self.pick_task(ui, FileTask::Import(Some(id)));
            ui.close();
        }
        if ui.button("Добавить уровень…").clicked() {
            self.dialog = Some(Dialog::Levels(Action::Insert(id)));
            ui.close();
        }
        if ui
            .add_enabled(pass, egui::Button::new("Удалить уровень…"))
            .on_disabled_hover_text("Нужен промежуточный лист с одним процессом")
            .clicked()
        {
            self.dialog = Some(Dialog::Levels(Action::Remove(id)));
            ui.close();
        }
    }

    fn wrap_warnings(&self) -> Result<Vec<String>> {
        let parent = self.doc.page_id();
        let m = self.doc.model().context("Нет модели")?;
        let key = |i: &tamus::validate::Issue| (i.object, i.rule, i.end);
        let mut existing = m
            .page_issues(parent)
            .iter()
            .map(key)
            .collect::<std::collections::BTreeSet<_>>();
        let mut preview = self.project().clone();
        let child = preview.wrap_sheet(parent)?;
        let m = preview.model(parent).context("Нет модели")?;
        let mut messages = vec![];
        // Old objects are now on the lower sheet, so match their findings
        // there first. Each earlier finding is consumed at most once.
        for (page, label) in [(child, "На дочернем листе"), (parent, "На текущем листе")]
        {
            for issue in m.page_issues(page) {
                if !existing.remove(&key(&issue)) {
                    messages.push(format!("{label} · {}", issue.message));
                }
            }
        }
        Ok(messages)
    }

    pub(super) fn open_wrap(&mut self) {
        if self.doc.page().is_some_and(Page::has_content) {
            let Some(warnings) = self.result(self.wrap_warnings()) else {
                return;
            };
            self.canvas.stop();
            self.dialog = Some(Dialog::Levels(Action::Wrap {
                sheet: self.doc.page_id(),
                revision: self.doc.revision(),
                warnings,
            }));
        }
    }

    pub(super) fn level_dialog(&mut self, ui: &mut Ui, a: &mut Action) -> bool {
        let page = self.doc.page_id();
        let mut keep = true;
        match a {
            Action::Pair(form) => return self.pair_dialog(ui, form),
            Action::Wrap {
                sheet,
                revision,
                warnings,
            } => {
                let Some(d) = self
                    .doc
                    .page()
                    .filter(|d| d.id == *sheet && self.doc.revision() == *revision)
                else {
                    return false;
                };
                ui.set_width((ui.ctx().screen_rect().width() - 90.).clamp(295., 475.));
                ui.heading("Добавить уровень для всего листа?");
                ui.label("На этом листе появится один процесс. Его декомпозиция будет содержать весь прежний рисунок, включая вложенные процессы.");
                let counts = format!(
                    "Блоков · {}      Стрелок · {}      Заметок · {}",
                    d.blocks.len(),
                    d.arrows.len(),
                    d.notes.len()
                );
                ui.label(bold(&counts, 14.));
                if !warnings.is_empty() {
                    ui.colored_label(
                        palette().amber,
                        format!("Новые замечания после переноса · {}", warnings.len()),
                    );
                    egui::ScrollArea::vertical()
                        .id_salt("wrap-warnings")
                        .max_height(90.)
                        .show(ui, |ui| {
                            for message in warnings.iter() {
                                ui.label(message);
                            }
                        });
                }
                ui.label(subtle("Изменятся коды в дереве. Название, даты и читатели останутся на этом листе. Действие можно отменить."));
                ui.horizontal(|ui| {
                    if ui.button("Отмена").clicked() {
                        keep = false;
                    }
                    if primary(ui, "Добавить уровень").clicked() {
                        if let Some(id) = self
                            .edit("Добавление уровня для листа", |p| {
                                p.wrap_sheet(page)
                            })
                        {
                            self.go(page, Some(Selection::Block(id)));
                            self.canvas.fit();
                        }
                        keep = false;
                    }
                });
            }
            Action::Insert(id) | Action::Remove(id) => {
                let id = *id;
                let insert = matches!(a, Action::Insert(_));
                let name = self
                    .doc
                    .page()
                    .and_then(|d| d.block(id))
                    .map_or("", |b| b.name.as_str());
                ui.heading(if insert {
                    "Добавить уровень?"
                } else {
                    "Удалить уровень?"
                });
                if insert {
                    ui.label(format!("Под «{name}» появится лист с одним блоком. Текущая декомпозиция переместится на уровень ниже."));
                } else {
                    ui.label(format!("У «{name}» останется декомпозиция единственного дочернего блока. Промежуточный лист, его параметры и сам дочерний блок будут удалены."));
                }
                ui.label(subtle("Изменение можно отменить."));
                ui.horizontal(|ui| {
                    if primary(
                        ui,
                        if insert {
                            "Добавить"
                        } else {
                            "Удалить уровень"
                        },
                    )
                    .clicked()
                    {
                        if insert {
                            if let Some(inner) = self
                                .edit("Добавление уровня", |p| {
                                    p.insert_level(page, id)
                                })
                            {
                                self.go(id, Some(Selection::Block(inner)));
                            }
                        } else if self
                            .edit("Удаление уровня", |p| {
                                p.remove_level(page, id)
                            })
                            .is_some()
                        {
                            self.go(page, Some(Selection::Block(id)));
                        }
                        keep = false;
                    }
                    if ui.button("Отмена").clicked() {
                        keep = false
                    }
                });
            }
            Action::Through {
                port,
                sheet,
                block,
                side,
            } => {
                let Some(m) = self.doc.model() else {
                    return false;
                };
                let from = &m.pages[&port.page];
                let sheets = m
                    .tree()
                    .into_iter()
                    .filter(|n| {
                        n.id != port.page
                            && n.id != m.root
                            && n.parent != port.page
                            && from.block(n.id).is_none()
                            && m.pages.get(&n.id).is_some_and(|d| {
                                d.block(port.page).is_none() && !d.blocks.is_empty()
                            })
                    })
                    .map(|n| (n.id, format!("{}  ·  {}", n.code, n.name)))
                    .collect::<Vec<_>>();
                ui.heading("Сквозная стрелка");
                if sheets.is_empty() {
                    ui.label(
                        "Создайте второй лист с блоками вне пары родительской и дочерней диаграмм.",
                    );
                    return !ui.button("Закрыть").clicked();
                }
                if !sheets.iter().any(|(id, _)| id == sheet) {
                    *sheet = sheets[0].0;
                }
                ui.label(if port.end == 1 {
                    "Лист назначения"
                } else {
                    "Лист источника"
                });
                if catalog::combo(ui, "through-page", sheet, &sheets, 406.) {
                    *block = -1;
                }
                let target = &m.pages[sheet];
                let names = target
                    .blocks
                    .iter()
                    .map(|b| (b.id, b.name.clone()))
                    .collect::<Vec<_>>();
                if !names.iter().any(|(id, _)| id == block) {
                    *block = names[0].0;
                }
                ui.label("Блок");
                catalog::combo(ui, "through-block", block, &names, 406.);
                if target.notation == Notation::Idef0 && (*side == Side::Right) != (port.end == 0) {
                    *side = if port.end == 0 {
                        Side::Right
                    } else {
                        Side::Left
                    };
                }
                ui.label("Точка подключения");
                ui.horizontal_wrapped(|ui| {
                    for s in Side::ALL {
                        if target.notation != Notation::Idef0
                            || (s == Side::Right) == (port.end == 0)
                        {
                            ui.selectable_value(
                                side,
                                s,
                                if target.notation == Notation::Idef0 {
                                    s.role()
                                } else {
                                    ["справа", "снизу", "слева", "сверху"][s as usize]
                                },
                            );
                        }
                    }
                });
                ui.label(subtle("На полях обоих листов появятся коды для перехода."));
                ui.horizontal(|ui| {
                    if primary(ui, "Соединить").clicked() {
                        if let Some(dest) = self.edit("Сквозная стрелка", |p| {
                            p.through_arrow(*port, *sheet, *block, *side)
                        }) {
                            self.go(dest.page, Some(Selection::Arrow(dest.arrow)));
                        }
                        keep = false
                    }
                    if ui.button("Отмена").clicked() {
                        keep = false
                    }
                });
            }
        }
        keep
    }
    pub(super) fn port_actions(&mut self, ui: &mut Ui, id: Id) {
        let Some(m) = self.doc.model() else { return };
        let page = self.doc.page_id();
        let Some(a) = m.pages.get(&page).and_then(|d| d.arrow(id)) else {
            return;
        };
        let index = Interfaces::new(m);
        let mut action = None;
        let mut count = 0;
        let reveal = self.checks.reveal_port.take();
        for (i, end) in a.ends().into_iter().enumerate() {
            let p = Port::new(page, id, i);
            let state = index.state(p);
            let remote = page != m.root
                && matches!(end, End::Free(_) | End::Border(..))
                && (matches!(end, End::Free(_))
                    || m.pages[&page].notation != Notation::Idef0
                    || end.source() == Some(i == 0));
            if state == Interface::Local && !remote {
                continue;
            }
            count += 1;
            if reveal == Some((id, i)) {
                ui.scroll_to_cursor(Some(egui::Align::Center));
            }
            let position = if i == 0 { "Начало" } else { "Конец" };
            ui.push_id(i, |ui| {
                if let Some(other) = state.paired() {
                    let node = m.tree().into_iter().find(|n| n.id == other.page);
                    let code = node.map_or_else(|| format!("#{}", other.page), |n| n.code);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .link(format!("{position}  →  {code}"))
                            .on_hover_text("Выделить продолжение на другом листе")
                            .clicked()
                        {
                            action = Some(LinkAction::Open(other));
                        }
                        ui.menu_button("Связь", |ui| {
                            if ui
                                .button("Разъединить листы")
                                .on_hover_text("Оба отрезка сохранятся с локальными туннелями")
                                .clicked()
                            {
                                action = Some(LinkAction::Detach(p));
                                ui.close();
                            }
                        });
                    });
                    return;
                }
                let status = match state {
                    Interface::Hidden => "туннель",
                    Interface::Inherited => "в отчётах",
                    Interface::Missing => "нет связи",
                    _ => "свободно",
                };
                ui.menu_button(format!("{position}  ·  {status}"), |ui| {
                    if state == Interface::Missing
                        && ui.button("Сопоставить на двух листах…").clicked()
                    {
                        action = Some(LinkAction::Review(p));
                        ui.close();
                    }
                    if state != Interface::Local {
                        if ui
                            .button(if end.block().is_some() {
                                "Продолжить на дочернем листе"
                            } else {
                                "Продолжить на родительском листе"
                            })
                            .clicked()
                        {
                            action = Some(LinkAction::Create(p));
                            ui.close();
                        }
                        let candidates = index.candidates(p);
                        if !candidates.is_empty() {
                            ui.menu_button("Связать с существующей…", |ui| {
                                for q in candidates {
                                    if let Some(other) = m.pages[&q.page].arrow(q.arrow)
                                        && ui
                                            .button(format!("{}  ·  #{}", other.name, q.arrow))
                                            .clicked()
                                    {
                                        action = Some(LinkAction::Link(p, q));
                                        ui.close();
                                    }
                                }
                            });
                        }
                        ui.separator();
                        for (v, title) in [
                            (0, "Оставить несогласованной"),
                            (3, "Локальный туннель"),
                            (1, "Туннель с учётом в отчётах"),
                        ] {
                            if v == 1 && (i == 0 || end.block().is_none()) {
                                continue;
                            }
                            if ui.selectable_label(a.tunnel[i] == v, title).clicked() {
                                if a.tunnel[i] != v {
                                    action = Some(LinkAction::Tunnel(p, v));
                                }
                                ui.close();
                            }
                        }
                    }
                    if remote && ui.button("Сквозная стрелка…").clicked() {
                        action = Some(LinkAction::Through(p));
                        ui.close();
                    }
                });
            });
        }
        if count == 0 {
            ui.label(subtle("Нет переходов между листами."));
        }
        let mut dest = None;
        if let Some(cmd) = action {
            match cmd {
                LinkAction::Open(q) => dest = Some(q),
                LinkAction::Review(p) => self.open_pair(p),
                LinkAction::Create(p) => {
                    dest = self.edit("Продолжение стрелки", |d| {
                        d.continue_arrow(p)
                    })
                }
                LinkAction::Link(p, q) => {
                    if self.edit("Связь листов", |d| d.link_ports(p, q)).is_some() {
                        dest = Some(q)
                    }
                }
                LinkAction::Detach(p) => {
                    self.edit("Разделение стрелки", |d| d.unlink_ports(p));
                }
                LinkAction::Tunnel(p, v) => {
                    self.edit_page("Туннель", |d| {
                        if let Some(a) = d.arrows.iter_mut().find(|a| a.id == p.arrow) {
                            a.tunnel[p.end] = v;
                        }
                    });
                }
                LinkAction::Through(port) => {
                    self.dialog = Some(Dialog::Levels(Action::Through {
                        port,
                        sheet: -1,
                        block: -1,
                        side: if port.end == 0 {
                            Side::Right
                        } else {
                            Side::Left
                        },
                    }));
                }
            }
        }
        if let Some(q) = dest {
            self.go(q.page, Some(Selection::Arrow(q.arrow)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wrapping_preview_warns_about_a_single_block_on_the_new_sheet_without_editing() {
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let before = app.doc.page().unwrap().clone();
        app.open_wrap();
        let Some(Dialog::Levels(Action::Wrap { warnings, .. })) = &app.dialog else {
            panic!("Нет предупреждения о новом уровне");
        };
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("3 до 6"));
        assert_eq!(app.doc.page(), Some(&before));
        assert!(!app.doc.dirty() && !app.doc.undo());
    }
    #[test]
    fn separate_parallel_flows_is_one_undo_step_and_noop_is_clean() {
        let mut p = Project::new("Согласование", Notation::Dfd);
        let id = p.models[0].root;
        let a = p
            .add_block(id, Point::new(120., 120.), "Запрос", 3)
            .unwrap();
        let b = p.add_block(id, Point::new(600., 292.), "Ответ", 3).unwrap();
        for t in [0.2, 0.5, 0.8] {
            p.connect(
                id,
                End::Block(a, Side::Right, t),
                End::Block(b, Side::Left, t),
                "Поток",
            )
            .unwrap();
        }
        let d = p.page_mut(id).unwrap();
        for a in &mut d.arrows {
            a.reroute();
        }
        let before = d.clone();
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(p, true);
        app.separate_lines();
        let after = app.doc.page().unwrap().clone();
        assert_ne!(before, after);
        let version = app.doc.revision();
        app.separate_lines();
        assert_eq!(version, app.doc.revision());
        assert!(app.doc.undo());
        assert_eq!(app.doc.page(), Some(&before));
        assert!(app.doc.redo());
        assert_eq!(app.doc.page(), Some(&after));
    }
}
