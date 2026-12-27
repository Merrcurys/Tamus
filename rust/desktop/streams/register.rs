//! Search all project streams by number, title, member or visible status.
//! Hidden rows cannot stay selected when filters change.
use super::*;
use egui::{Label, ScrollArea, TextEdit};
use tamus::catalog::StreamRecord;

pub(in crate::desktop) struct Register {
    revision: u64,
    rows: Vec<StreamRecord>,
    keys: Vec<String>,
    visible: Vec<usize>,
    selected: BTreeSet<Id>,
    active: Option<usize>,
    automatic: bool,
    query: String,
    free: bool,
    confirm: bool,
    error: String,
}

impl Register {
    fn new(doc: &Session) -> Result<Self> {
        let rows = doc.project().stream_register()?;
        let keys = rows
            .iter()
            .map(|r| {
                let mut s = format!("#{} {}", r.id, r.name);
                for (id, name, status) in &r.members {
                    s.push_str(&format!(" #{id} {name} {status}"));
                }
                fold(&s)
            })
            .collect();
        let automatic = rows.iter().all(|r| r.automatic);
        let mut f = Self {
            revision: doc.revision(),
            rows,
            keys,
            visible: vec![],
            selected: BTreeSet::new(),
            active: None,
            automatic,
            query: String::new(),
            free: false,
            confirm: false,
            error: String::new(),
        };
        f.filter();
        Ok(f)
    }
    fn filter(&mut self) {
        let search = fold(&self.query);
        let words = search.split_whitespace().collect::<Vec<_>>();
        self.visible = self
            .rows
            .iter()
            .enumerate()
            .filter(|(i, r)| {
                (self.automatic || !r.automatic)
                    && (!self.free || r.protected.is_none())
                    && words.iter().all(|w| self.keys[*i].contains(w))
            })
            .map(|(i, _)| i)
            .collect();
        self.active = self
            .active
            .filter(|i| self.visible.contains(i))
            .or_else(|| self.visible.first().copied());
        self.selected.clear();
        self.confirm = false;
        self.error.clear();
    }
    fn select(&mut self, free_only: bool) {
        self.selected = self
            .visible
            .iter()
            .map(|&i| &self.rows[i])
            .filter(|r| !free_only || r.protected.is_none())
            .map(|r| r.id)
            .collect();
    }
    fn removable(&self) -> bool {
        !self.selected.is_empty()
            && self
                .rows
                .iter()
                .all(|r| !self.selected.contains(&r.id) || r.protected.is_none())
    }
    fn remove(&mut self, doc: &mut Session) -> Result<usize> {
        ensure!(
            self.confirm && self.removable(),
            "Выберите только свободные потоки"
        );
        ensure!(
            doc.revision() == self.revision,
            "Проект изменился. Откройте список заново."
        );
        let count = doc
            .edit_counted("Удаление свободных потоков", |p| {
                p.remove_unused_streams(&self.selected)
            })?;
        self.revision = doc.revision();
        let mut k = 0;
        self.keys.retain(|_| {
            let keep = !self.selected.contains(&self.rows[k].id);
            k += 1;
            keep
        });
        self.rows.retain(|r| !self.selected.contains(&r.id));
        self.active = None;
        self.filter();
        Ok(count)
    }

    fn list(&mut self, ui: &mut Ui, height: f32) {
        if self.visible.is_empty() {
            ui.label("Подходящих потоков нет");
            ui.add_space((height - 34.).max(0.));
            return;
        }
        ScrollArea::vertical()
            .id_salt("stream-index")
            .auto_shrink([false, false])
            .max_height(height)
            .show_rows(ui, 27., self.visible.len(), |ui, range| {
                for i in range {
                    let k = self.visible[i];
                    let row = &self.rows[k];
                    let mut checked = self.selected.contains(&row.id);
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut checked, "").changed() {
                            if checked {
                                self.selected.insert(row.id);
                            } else {
                                self.selected.remove(&row.id);
                            }
                            self.active = Some(k);
                        }
                        let title = if row.name.trim().is_empty() {
                            "Без названия"
                        } else {
                            &row.name
                        };
                        let name = format!("#{}  ·  {}", row.id, short(title));
                        let hint = format!(
                            "{}\nОбъектов  {} · В составе  {}\n{}",
                            name,
                            row.uses.len(),
                            row.members.len(),
                            row.protected.unwrap_or("Можно удалить")
                        );
                        let mut button =
                            egui::Button::selectable(self.active == Some(k), name).truncate();
                        if row.protected.is_none() {
                            button = button.stroke(Stroke::new(1_f32, palette().accent));
                        }
                        if ui
                            .add_sized([ui.available_width(), 26.], button)
                            .on_hover_text(hint)
                            .clicked()
                        {
                            self.active = Some(k);
                        }
                    });
                }
            });
    }
    fn details(&self, ui: &mut Ui, height: f32) -> Option<(Id, Selection)> {
        let mut go = None;
        ScrollArea::vertical()
            .id_salt(("stream-show", self.active))
            .auto_shrink([false, false])
            .max_height(height)
            .show(ui, |ui| {
                let Some(i) = self.active else {
                    ui.label(subtle("Выберите поток слева"));
                    return;
                };
                let row = &self.rows[i];
                let kind = if row.automatic {
                    "По составу"
                } else {
                    "Имя задано вручную"
                };
                ui.label(subtle(format!("#{}  ·  {kind}", row.id)));
                ui.label(bold(short(&row.name), 15.));
                ui.label(subtle(row.protected.unwrap_or("Свободный поток")));
                ui.separator();
                ui.label(bold(format!("На диаграммах · {}", row.uses.len()), 14.));
                for u in &row.uses {
                    if ui
                        .link(short(&u.label))
                        .on_hover_text("Показать на листе")
                        .clicked()
                    {
                        go = Some((
                            u.page,
                            if u.role {
                                Selection::Block(u.object)
                            } else {
                                Selection::Arrow(u.object)
                            },
                        ));
                    }
                }
                ui.label(bold(format!("Состав · {}", row.members.len()), 14.));
                for (id, name, status) in &row.members {
                    let item = if status.is_empty() {
                        format!("{name}  ·  #{id}")
                    } else {
                        format!("{name}  ·  {status}  ·  #{id}")
                    };
                    ui.label(short(&item));
                }
            });
        go
    }
}

impl Editor {
    pub(in crate::desktop) fn open_register(&mut self) {
        let result = Register::new(&self.doc);
        if let Some(f) = self.result(result) {
            self.canvas.stop();
            self.dialog = Some(Dialog::StreamRegister(Box::new(f)));
        }
    }

    pub(in crate::desktop) fn register_dialog(&mut self, ui: &mut Ui, f: &mut Register) -> bool {
        let size = ui.ctx().screen_rect().size();
        ui.set_width((size.x - 88.).clamp(530., 930.));
        let height = (size.y - 285.).clamp(120., 470.);
        ui.horizontal(|ui| {
            ui.heading("Потоки проекта");
            ui.label(subtle(format!(
                "Показано  {} из {}",
                f.visible.len(),
                f.rows.len()
            )));
        });
        if f.confirm {
            ui.label(format!("Удалить свободные потоки · {}?", f.selected.len()));
            ui.label("Из проекта исчезнут названия и состав выбранных потоков. Записи классификаторов сохранятся.");
            ui.horizontal(|ui| {
                if ui.button("Назад").clicked() {
                    f.confirm = false;
                }
                if ui
                    .button(RichText::new("Удалить").color(palette().danger))
                    .clicked()
                {
                    match f.remove(&mut self.doc) {
                        Ok(count) => self.notify(format!("Удалено потоков · {count}")),
                        Err(e) => {
                            f.confirm = false;
                            f.error = e.to_string();
                        }
                    }
                }
            });
            return true;
        }
        let mut update = ui
            .add(
                TextEdit::singleline(&mut f.query)
                    .desired_width(f32::INFINITY)
                    .hint_text("Номер, название, запись классификатора или статус"),
            )
            .changed();
        ui.horizontal_wrapped(|ui| {
            update |= ui
                .checkbox(&mut f.automatic, "Включая имена по составу")
                .changed();
            update |= ui.checkbox(&mut f.free, "Только свободные").changed();
        });
        if update {
            f.filter();
        }
        ui.separator();
        let mut go = None;
        ui.columns(2, |cols| {
            f.list(&mut cols[0], height);
            go = f.details(&mut cols[1], height);
        });
        if let Some((page, selection)) = go {
            self.go(page, Some(selection));
            return false;
        }
        ui.separator();
        if !f.error.is_empty() {
            ui.add(Label::new(RichText::new(&f.error).color(palette().danger)).truncate())
                .on_hover_text(&f.error);
        }
        let mut keep = true;
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Выделить все")
                .on_hover_text("Только отображаемые строки")
                .clicked()
            {
                f.select(false);
            }
            if ui
                .button("Выделить свободные")
                .on_hover_text("Только потоки, которые можно удалить")
                .clicked()
            {
                f.select(true);
            }
            if ui.button("Снять").clicked() {
                f.selected.clear();
            }
            if ui
                .add_enabled(
                    f.removable(),
                    egui::Button::new(format!("Удалить…  ·  {}", f.selected.len())),
                )
                .on_disabled_hover_text(
                    "Выберите только свободные потоки. Связанные объекты защищены.",
                )
                .clicked()
            {
                f.confirm = true;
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
    fn filtered_selection_rechecks_users_and_one_undo_restores_the_register() {
        let mut p = Project::demo();
        let root = p.models[0].root;
        let q = p.add_catalog("Партнёры").unwrap();
        let item = p.add_item(q, -1, "Документ №42").unwrap();
        let id = p
            .connect(
                root,
                End::Free(Point::new(220., 200.)),
                End::Free(Point::new(410., 200.)),
                "Счёт-фактура",
            )
            .unwrap();
        let stream = p.page(root).unwrap().arrow(id).unwrap().stream;
        p.set_stream_items(stream, &[(item, "13|Передано".into())], false)
            .unwrap();
        p.materialize().unwrap();
        p.page_mut(root).unwrap().arrows.retain(|a| a.id != id);
        let mut doc = Session::new(p, true);
        let mut f = Register::new(&doc).unwrap();
        f.select(false);
        assert!(f.selected.contains(&stream) && f.selected.len() > 1);
        assert!(!f.removable());
        f.query = "Счет 42 передано".into();
        f.filter();
        assert_eq!(f.visible.len(), 1);
        assert!(f.selected.is_empty());
        f.select(true);
        assert_eq!(f.selected, BTreeSet::from([stream]));
        assert!(f.removable());
        assert!(f.remove(&mut doc).is_err());
        f.confirm = true;
        assert_eq!(f.remove(&mut doc).unwrap(), 1);
        assert!(f.visible.is_empty());
        assert!(doc.project().db.element(item).is_some());
        assert!(doc.undo());
        assert!(!doc.dirty());
        assert!(
            Register::new(&doc)
                .unwrap()
                .rows
                .iter()
                .any(|r| r.id == stream)
        );
    }
}
