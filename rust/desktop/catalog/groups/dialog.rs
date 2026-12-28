use super::*;
pub(in crate::desktop) struct Draft {
    revision: u64,
    q: Id,
    action: Command,
    name: String,
    original: String,
    query: String,
    options: Vec<CatalogEntry>,
    destination: Id,
    focused: bool,
    error: String,
}
impl Draft {
    pub(super) fn new(
        revision: u64,
        entries: Arc<Vec<CatalogEntry>>,
        q: Id,
        action: Command,
    ) -> Option<Self> {
        let at = entries.iter().position(|r| r.qualifier == q)?;
        let row = &entries[at];
        let end = branch_end(&entries, at);
        let options = entries
            .iter()
            .enumerate()
            .filter(|(i, e)| !(at..end).contains(i) && e.records == 0)
            .map(|(_, e)| e.clone())
            .collect();
        Some(Self {
            revision,
            q,
            action,
            name: String::new(),
            original: row.name.clone(),
            query: String::new(),
            options,
            destination: row.parent,
            focused: false,
            error: String::new(),
        })
    }
    fn title(&self) -> &'static str {
        match self.action {
            Command::NewGroup(_) => "Новая группа",
            Command::Child(_) => "Вложенный классификатор",
            _ => "Перемещение в группу",
        }
    }
    fn apply(&self, p: &mut Project) -> Result<Id> {
        match self.action {
            Command::NewGroup(q) => {
                p.group_catalog(q, self.name.trim())?;
                Ok(q)
            }
            Command::Child(q) => {
                let child = p.add_catalog(self.name.trim())?;
                p.move_catalog(child, Inside(q))?;
                Ok(child)
            }
            Command::Parent(q) => {
                let place = if self.destination < 0 {
                    Root
                } else {
                    Inside(self.destination)
                };
                p.move_catalog(q, place)?;
                Ok(q)
            }
            _ => anyhow::bail!("Выберите действие"),
        }
    }
    fn form(&mut self, ui: &mut Ui) -> (bool, bool) {
        let moving = matches!(self.action, Command::Parent(_));
        ui.set_width((ui.ctx().screen_rect().width() - 86.).clamp(340., 500.));
        ui.heading(self.title());
        let title = if matches!(self.action, Command::Child(_)) {
            "Родитель"
        } else {
            "Классификатор"
        };
        ui.add(egui::Label::new(subtle(format!("{title} · {}", self.original))).truncate());
        let focus = if moving {
            ui.label("Куда переместить");
            let input = ui.add(
                TextEdit::singleline(&mut self.query)
                    .desired_width(f32::INFINITY)
                    .hint_text("Найти группу"),
            );
            if ui
                .selectable_value(&mut self.destination, -1, "В конец верхнего уровня")
                .changed()
            {
                self.error.clear()
            }
            let query = self.query.trim().to_lowercase();
            let shown = self
                .options
                .iter()
                .filter(|e| e.name.to_lowercase().contains(&query))
                .collect::<Vec<_>>();
            if shown.is_empty() {
                ui.label(subtle(if self.options.is_empty() {
                    "Других групп пока нет. Создайте группу или выберите пустой классификатор."
                } else {
                    "Группы не найдены"
                }));
            }
            let mut list = ScrollArea::vertical()
                .id_salt("catalog-destination")
                .auto_shrink([false, true])
                .max_height((ui.ctx().screen_rect().height() - 347.).clamp(68., 260.));
            if input.changed() {
                list = list.vertical_scroll_offset(0.);
            }
            list.show_rows(ui, 27., shown.len(), |ui, range| {
                for n in range {
                    let e = shown[n];
                    ui.horizontal(|ui| {
                        ui.add_space(e.depth.min(8) as f32 * 12.);
                        let label = if e.children > 0 {
                            e.name.clone()
                        } else {
                            format!("{}  ·  пустой", e.name)
                        };
                        if ui
                            .add_sized(
                                vec2(ui.available_width() - 12., 27.),
                                egui::Button::selectable(self.destination == e.qualifier, &label)
                                    .truncate(),
                            )
                            .on_hover_text(&e.name)
                            .clicked()
                        {
                            self.destination = e.qualifier;
                            self.error.clear();
                        }
                    });
                }
            });
            let label = self
                .options
                .iter()
                .find(|r| r.qualifier == self.destination)
                .map_or("Верхний уровень", |r| r.name.as_str());
            ui.add(egui::Label::new(subtle(format!("Выбрано · {label}"))).truncate());
            input
        } else {
            ui.label("Название");
            let input = ui.add(TextEdit::singleline(&mut self.name).desired_width(f32::INFINITY));
            if input.changed() {
                self.error.clear()
            }
            input
        };
        if !self.focused {
            focus.request_focus();
            self.focused = true;
        }
        if !self.error.is_empty() {
            ui.colored_label(palette().danger, &self.error);
        }
        let ready = if moving {
            self.destination < 0 || self.options.iter().any(|e| e.qualifier == self.destination)
        } else {
            !self.name.trim().is_empty()
        };
        let mut submit = false;
        let mut cancel = false;
        ui.separator();
        ui.horizontal(|ui| {
            let action = if moving {
                "Переместить"
            } else {
                "Создать"
            };
            let click = ui
                .add_enabled_ui(ready, |ui| primary(ui, action))
                .inner
                .clicked();
            let enter = ui.input(|i| i.key_pressed(Key::Enter) && (!moving || i.modifiers.command));
            submit = ready && (click || enter);
            cancel = ui.button("Отмена").clicked();
        });
        (submit, cancel)
    }
}
impl Editor {
    fn finish_group(&mut self, f: &mut Draft) -> bool {
        if f.revision != self.doc.revision()
            || !self
                .project()
                .catalogs()
                .iter()
                .any(|r| r.qualifier() == f.q)
        {
            f.error = "Проект изменился. Откройте окно заново.".into();
            return false;
        }
        match self.doc.edit(f.title(), |p| f.apply(p)) {
            Ok(q) => {
                self.tree_filter.clear();
                self.select_data_source(q);
                self.catalog_entries();
                self.notify("Дерево классификаторов обновлено");
                true
            }
            Err(e) => {
                f.error = format!("{e:#}");
                false
            }
        }
    }
    pub(in crate::desktop) fn catalog_group_dialog(&mut self, ui: &mut Ui, f: &mut Draft) -> bool {
        let (submit, cancel) = f.form(ui);
        if submit {
            return !self.finish_group(f);
        }
        !cancel
    }
    #[cfg(feature = "screenshot")]
    pub(in crate::desktop) fn test_groups(&mut self, step: &str) {
        self.switch(View::Catalog);
        let entries = self.catalog_entries();
        let Some(e) = entries.iter().find(|r| r.children > 0) else {
            return;
        };
        self.select_data_source(e.qualifier);
        if step == "group-move"
            && let Some(child) = entries.iter().find(|r| r.children == 0)
        {
            self.folder_action(Command::Parent(child.qualifier));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_group_and_child_cancel_cleanly_on_an_invalid_name_or_revision_change() {
        let mut p = Project::demo();
        let a = p.add_catalog("Регионы").unwrap();
        let b = p.add_catalog("Склады").unwrap();
        let mut e = Editor::new(Preferences::default());
        e.doc = Session::new(p, true);
        e.switch(View::Catalog);
        let before = e.project().rsf().unwrap();
        e.folder_action(Command::NewGroup(a));
        let Some(Dialog::CatalogGroup(mut f)) = e.dialog.take() else {
            panic!()
        };
        f.name = "Склады".into();
        assert!(!e.finish_group(&mut f));
        assert_eq!(e.project().rsf().unwrap(), before);
        f.name = "Справочники".into();
        assert!(e.finish_group(&mut f));
        let g = e.catalog_entries()[0].qualifier;
        assert_eq!(e.catalog_entries()[1].parent, g);
        let grouped = e.project().rsf().unwrap();
        assert!(!e.finish_group(&mut f));
        assert_eq!(e.project().rsf().unwrap(), grouped);
        e.folder_action(Command::Child(g));
        let Some(Dialog::CatalogGroup(mut child)) = e.dialog.take() else {
            panic!()
        };
        child.name = "Поставщики".into();
        assert!(e.finish_group(&mut child));
        let new_id = e.catalog.q;
        assert_eq!(e.catalog_entries()[2].qualifier, new_id);
        e.folder_action(Command::Parent(g));
        let Some(Dialog::CatalogGroup(parent)) = e.dialog.take() else {
            panic!()
        };
        assert_eq!(
            parent
                .options
                .iter()
                .map(|e| e.qualifier)
                .collect::<Vec<_>>(),
            [b]
        );
        e.history(false);
        assert_eq!(e.project().rsf().unwrap(), grouped);
        e.history(false);
        assert_eq!(e.project().rsf().unwrap(), before);
    }
}
