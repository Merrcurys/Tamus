use super::*;
use egui::{Button, Label, Sense};

fn line(ui: &mut Ui, text: impl Into<String>, color: Color) {
    let text = text.into();
    ui.add(Label::new(RichText::new(text.clone()).size(13.).color(color)).truncate())
        .on_hover_text(text);
}
fn header(ui: &mut Ui, text: &str) {
    ui.add(Label::new(bold(text, 15.)).truncate())
        .on_hover_text(text);
}
fn check(ui: &mut Ui, center: Pos2, selected: Option<usize>) {
    let r = egui::Rect::from_center_size(center, vec2(23., 23.));
    let p = palette();
    if let Some(i) = selected {
        ui.painter().rect_filled(r, 5., p.accent);
        ui.painter().text(
            center,
            egui::Align2::CENTER_CENTER,
            i.to_string(),
            bold_font(12.),
            p.paper,
        );
    } else {
        ui.painter()
            .rect_stroke(r, 5., Stroke::new(1.2_f32, p.muted), StrokeKind::Inside);
    }
}
impl Draft {
    fn fields_ui(&mut self, ui: &mut Ui, height: f32, db: &Database) -> Action {
        let w = ui.available_width();
        let mut action = Action::Idle;
        ui.horizontal(|ui| {
            ComboBox::from_id_salt("library-fields")
                .width(134.)
                .selected_text(self.filter.title())
                .choices(ui, crate::desktop::theme::Glyph::Inspect, |ui| {
                    for mode in Filter::LIST {
                        ui.selectable_value(&mut self.filter, mode, mode.title());
                    }
                });
            let order = if self.alpha {
                "А → Я"
            } else {
                "По номеру"
            };
            if ui
                .button(order)
                .on_hover_text("Сменить порядок полей в списке")
                .clicked()
            {
                self.sort(!self.alpha);
            }
            if !self.selected.is_empty() && ui.button("Сбросить").clicked() {
                self.clear();
            }
        });
        let search=ui.add_sized(
            [w, 26.],
            TextEdit::singleline(&mut self.search).hint_text("Название, тип или #номер"),
        ).on_hover_text(if cfg!(target_os="macos") {"⌘+F для поиска. Стрелки выбирают поле, F2 открывает параметры, ⌘+L отмечает поле."}else{"Ctrl+F для поиска. Стрелки выбирают поле, F2 открывает параметры, Ctrl+Пробел отмечает поле."});
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::F)) {
            search.request_focus();
        }
        let needle = self.search.trim().to_lowercase();
        let ids = self
            .ids
            .iter()
            .copied()
            .filter(|&id| self.matches(id, &needle))
            .collect::<Vec<_>>();
        let mut toggle = None;
        let mut focus = None;
        let mut details = false;
        if !ids.contains(&self.focus) {
            self.focus = ids.first().copied().unwrap_or(-1);
            self.error.clear();
        }
        if !ids.is_empty()
            && !egui::Popup::is_any_open(ui.ctx())
            && (search.has_focus() || !ui.ctx().wants_keyboard_input())
        {
            let arrow = ui.input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, Key::ArrowDown) {
                    1
                } else if i.consume_key(egui::Modifiers::NONE, Key::ArrowUp) {
                    -1
                } else {
                    0
                }
            });
            if arrow != 0 {
                let current = ids
                    .iter()
                    .position(|&id| id == self.focus)
                    .unwrap_or_default();
                let next = current.saturating_add_signed(arrow).min(ids.len() - 1);
                self.focus = ids[next];
                self.reveal = true;
                self.notice.clear();
                self.error.clear();
            }
            if self.selected.is_empty()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::F2))
            {
                action = Action::Edit;
            }
            let mark = if cfg!(target_os = "macos") {
                Key::L
            } else {
                Key::Space
            };
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, mark)) {
                toggle = Some(self.focus);
            }
        }
        let mut scroll = ScrollArea::vertical()
            .id_salt("library-list")
            .auto_shrink([false, false])
            .max_height(height);
        let row = 43.;
        if self.reveal {
            if let Some(n) = ids.iter().position(|&id| id == self.focus) {
                scroll = scroll.vertical_scroll_offset(
                    ((row + ui.spacing().item_spacing.y) * n as f32 - height * 0.35).max(0.),
                );
            }
            self.reveal = false;
        }
        if ids.is_empty() {
            ui.label(subtle(if self.fields.is_empty() {
                "В проекте ещё нет полей"
            } else {
                "Нет подходящих полей"
            }));
        } else {
            let selected = self
                .selected
                .iter()
                .enumerate()
                .map(|(i, &a)| (a, i + 1))
                .collect::<BTreeMap<_, _>>();
            scroll.show_rows(ui, row, ids.len(), |ui, range| {
                for n in range {
                    let a = ids[n];
                    let field = &self.fields[&a];
                    let marked = selected.get(&a).copied();
                    let (r, response) = ui
                        .allocate_exact_size(vec2(ui.available_width() - 3., row), Sense::click());
                    let active = a == self.focus;
                    let p = palette();
                    let fill = if active || marked.is_some() {
                        p.select
                    } else if response.hovered() {
                        p.board
                    } else {
                        p.base
                    };
                    ui.painter().rect_filled(r, 5., fill);
                    let left = r.left() + 42.;
                    if field.shared {
                        check(ui, r.left_center() + vec2(20., 0.), marked);
                    }
                    label_at(
                        ui,
                        pos2(left, r.top() + 12.),
                        r.right() - 63.,
                        &field.name,
                        14.,
                        active,
                        if active { p.accent } else { p.ink },
                    );
                    label_at(
                        ui,
                        pos2(left, r.bottom() - 11.),
                        r.right() - 7.,
                        &field.kind,
                        12.,
                        false,
                        p.muted,
                    );
                    label_at(
                        ui,
                        pos2(r.right() - 59., r.top() + 12.),
                        r.right() - 4.,
                        &format!("#{a}"),
                        12.,
                        false,
                        p.muted,
                    );
                    if response.clicked() || response.double_clicked() {
                        if field.shared
                            && response.interact_pointer_pos().is_some_and(|p| p.x < left)
                        {
                            toggle = Some(a);
                        } else if response.double_clicked() && self.selected.is_empty() {
                            focus = Some(a);
                            action = Action::Edit;
                        } else {
                            focus = Some(a);
                            details = true;
                        }
                    }
                    let help = if field.shared {
                        "Квадрат слева добавляет поле в выборку"
                    } else {
                        "Составное поле"
                    };
                    response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(format!(
                            "{} · #{}   ·   {}\nТаблиц {}   ·   Записей {}\n{}",
                            field.name,
                            a,
                            field.kind,
                            field.usage.columns.len(),
                            field.usage.records(),
                            help
                        ));
                }
            });
        }
        if let Some(a) = toggle {
            self.toggle(db, a);
        }
        if let Some(a) = focus {
            self.focus = a;
            self.notice.clear();
            self.error.clear();
            if details && !self.selected.is_empty() && self.fields[&a].shared {
                self.toggle(db, a);
            }
        }
        action
    }

    fn details(&self, ui: &mut Ui, height: f32) -> Action {
        let mut action = Action::Idle;
        let Some(f) = self.fields.get(&self.focus) else {
            ui.label(subtle("Выберите поле слева"));
            return action;
        };
        let p = palette();
        header(ui, &f.name);
        line(
            ui,
            format!(
                "{}   ·   #{}   ·   Записей {}",
                f.kind,
                self.focus,
                f.usage.records()
            ),
            p.muted,
        );
        ui.horizontal(|ui| {
            if ui.button("Параметры…").clicked() {
                action = Action::Edit;
            }
            if f.shared && ui.button("Добавить в таблицы…").clicked() {
                action = Action::Apply;
            }
        });
        ui.separator();
        line(
            ui,
            format!("Где используется   ·   {}", f.usage.columns.len()),
            p.accent,
        );
        ScrollArea::vertical()
            .id_salt(("library-linked", self.focus))
            .max_height((height - 51.).max(71.))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if f.usage.unbound != 0 {
                    ui.label(
                        RichText::new(format!("Есть данные вне таблиц · {}", f.usage.unbound))
                            .color(p.amber),
                    );
                }
                if f.usage.columns.is_empty() && f.usage.unbound == 0 {
                    ui.label(subtle("Поле свободно. Его можно добавить в классификатор."));
                    if f.shared
                        && ui
                            .button(RichText::new("Удалить из проекта…").color(p.danger))
                            .clicked()
                    {
                        action = Action::Delete;
                    }
                }
                for (&q, &count) in &f.usage.columns {
                    let name = self
                        .names
                        .get(&q)
                        .cloned()
                        .unwrap_or_else(|| format!("Таблица #{q}"));
                    let can_open = self.tables.iter().any(|o| o.id == q && o.open);
                    let current = self.current == q;
                    ui.horizontal(|ui| {
                        let width = (ui.available_width() - 119.).max(120.);
                        ui.vertical(|ui| {
                            ui.set_width(width);
                            let text = if current {
                                bold(&name, 14.).color(p.accent)
                            } else {
                                RichText::new(&name)
                            };
                            let button = ui
                                .add(Label::new(text).truncate().sense(if can_open {
                                    Sense::click()
                                } else {
                                    Sense::hover()
                                }))
                                .on_hover_text(if can_open {
                                    format!("Открыть «{name}»")
                                } else {
                                    name.clone()
                                });
                            if can_open
                                && button
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                            {
                                action = Action::Open(q);
                            }
                            line(ui, format!("Записей {count}   ·   #{q}"), p.muted);
                        });
                        if f.shared && count == 0 && ui.button("Отсоединить…").clicked()
                        {
                            action = Action::Detach(q);
                        }
                    });
                    ui.separator();
                }
            });
        action
    }

    fn destinations(&mut self, ui: &mut Ui, height: f32, db: &Database) {
        header(ui, "Куда добавить");
        ui.add_sized(
            [ui.available_width(), 26.],
            TextEdit::singleline(&mut self.target_search).hint_text("Найти таблицу"),
        );
        let needle = self.target_search.trim().to_lowercase();
        let mut changed = false;
        let mut empty = true;
        let mut use_count = BTreeMap::new();
        for a in &self.selected {
            for q in self.fields[a].usage.columns.keys() {
                *use_count.entry(*q).or_insert(0usize) += 1;
            }
        }
        ScrollArea::vertical()
            .id_salt("library-destinations")
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for g in self.tables.iter().filter(|t| t.search.contains(&needle)) {
                    empty = false;
                    let have = use_count.get(&g.id).copied().unwrap_or(0);
                    let missing = self.selected.len().saturating_sub(have);
                    let mut selected = self.targets.contains(&g.id);
                    let current = g.id == self.current;
                    let p = palette();
                    ui.horizontal(|ui| {
                        let enabled = selected || missing > 0;
                        let (r, resp) = ui.allocate_exact_size(
                            vec2(ui.available_width() - 4., 42.),
                            if enabled {
                                Sense::click()
                            } else {
                                Sense::hover()
                            },
                        );
                        let fill = if selected {
                            p.select
                        } else if resp.hovered() {
                            p.board
                        } else {
                            p.base
                        };
                        ui.painter().rect_filled(r, 5., fill);
                        let center = r.left_center() + vec2(19., 0.);
                        if enabled {
                            let rect = egui::Rect::from_center_size(center, vec2(19., 19.));
                            if selected {
                                ui.painter().rect_filled(rect, 4., p.accent);
                                let stroke = Stroke::new(1.8_f32, p.paper);
                                ui.painter().line_segment(
                                    [center + vec2(-5., 0.), center + vec2(-1., 4.)],
                                    stroke,
                                );
                                ui.painter().line_segment(
                                    [center + vec2(-1., 4.), center + vec2(6., -4.)],
                                    stroke,
                                );
                            } else {
                                ui.painter().rect_stroke(
                                    rect,
                                    4.,
                                    Stroke::new(1.2_f32, p.muted),
                                    StrokeKind::Inside,
                                );
                            }
                        }
                        let caption = if missing == 0 {
                            "Уже есть".to_owned()
                        } else {
                            format!("Новых столбцов {missing}")
                        };
                        let kind = if current { "Текущая  ·  " } else { "" };
                        let start = r.left() + 38.;
                        label_at(
                            ui,
                            pos2(start, r.top() + 12.),
                            r.right() - 7.,
                            &g.name,
                            14.,
                            current,
                            if !enabled {
                                p.muted
                            } else if selected {
                                p.accent
                            } else {
                                p.ink
                            },
                        );
                        label_at(
                            ui,
                            pos2(start, r.bottom() - 11.),
                            r.right() - 7.,
                            &format!("{kind}{caption}  ·  #{}", g.id),
                            12.,
                            false,
                            p.muted,
                        );
                        if enabled && resp.clicked() {
                            selected = !selected;
                            if selected {
                                self.targets.insert(g.id);
                            } else {
                                self.targets.remove(&g.id);
                            }
                            changed = true;
                        }
                        let resp = if enabled {
                            resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                        } else {
                            resp
                        };
                        resp.on_hover_text(&g.name);
                    });
                }
                if empty {
                    ui.label(subtle(if self.tables.is_empty() {
                        "Сначала создайте классификатор"
                    } else {
                        "Нет подходящих таблиц"
                    }));
                }
            });
        if changed {
            self.preview(db);
        }
    }
}

impl Draft {
    fn show(&mut self, ui: &mut Ui, db: &Database) -> Action {
        let w = (ui.ctx().screen_rect().width() - 76.).clamp(512., 925.);
        let height = (ui.ctx().screen_rect().height() - 270.).clamp(122., 440.);
        let narrow = w < 665.;
        ui.set_width(w);
        ui.spacing_mut().item_spacing = vec2(8., 7.);
        let mut action = Action::Idle;
        ui.horizontal(|ui| {
            ui.heading("Набор атрибутов");
            ui.label(subtle(format!("Всего {}", self.fields.len())));
            if self.selected.is_empty() {
                if ui.button("+ Создать поле…").clicked() {
                    action = Action::Create;
                }
            } else {
                line(
                    ui,
                    format!(
                        "Выбрано полей {}   ·   Таблиц {}",
                        self.selected.len(),
                        self.targets.len()
                    ),
                    palette().accent,
                );
            }
        });
        if self.selected.is_empty() {
            line(
                ui,
                if narrow {
                    "Выберите поле или отметьте несколько слева."
                } else {
                    "Выберите поле для просмотра. Чтобы добавить несколько полей в таблицы, отметьте квадраты слева."
                },
                palette().muted,
            );
        } else {
            let names = self
                .selected
                .iter()
                .map(|a| self.fields[a].name.as_str())
                .collect::<Vec<_>>()
                .join("   →   ");
            line(ui, format!("Порядок   ·   {names}"), palette().muted);
        }
        ui.separator();
        ui.columns(2, |panes| {
            panes[0].set_min_height(height + 70.);
            let clicked = self.fields_ui(&mut panes[0], height, db);
            if clicked != Action::Idle {
                action = clicked;
            }
            if self.selected.is_empty() {
                match self.details(&mut panes[1], height) {
                    Action::Apply => self.toggle(db, self.focus),
                    Action::Idle => {}
                    next => action = next,
                }
            } else {
                self.destinations(&mut panes[1], height, db);
            }
        });
        ui.separator();
        let p = palette();
        let sharing = !self.selected.is_empty();
        let can_apply = self.preview.as_ref().is_ok_and(|&n| n > 0);
        if !self.error.is_empty() {
            line(ui, &self.error, p.danger);
        } else if let Err(message) = &self.preview {
            line(ui, message, p.danger);
        } else if !self.notice.is_empty() {
            line(ui, &self.notice, p.ocean);
        } else if sharing {
            let summary = if self.targets.is_empty() {
                "Выберите таблицы справа.".to_owned()
            } else if !can_apply {
                "Выбранные поля уже есть во всех этих таблицах.".to_owned()
            } else {
                format!(
                    "Будет добавлено столбцов {}. Значения записей останутся на месте.",
                    self.preview.as_ref().unwrap()
                )
            };
            line(ui, summary, p.muted);
        } else {
            line(
                ui,
                "Изменение названия или типа отображения поля касается всех его таблиц.",
                p.muted,
            );
        }
        ui.horizontal(|ui| {
            if sharing
                && (ui
                    .add_enabled_ui(can_apply, |ui| primary(ui, "Добавить поля").clicked())
                    .inner
                    || can_apply
                        && !egui::Popup::is_any_open(ui.ctx())
                        && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter)))
            {
                action = Action::Apply;
            }
            if sharing && ui.button("К списку").clicked() {
                self.clear();
            }
            if ui.button("Закрыть").clicked() {
                action = Action::Close;
            }
            if sharing {
                ui.label(subtle(if cfg!(target_os = "macos") {
                    "⌘ Enter"
                } else {
                    "Ctrl + Enter"
                }));
            }
        });
        action
    }

    fn confirmation(&mut self, ui: &mut Ui, doc: &mut Session) {
        let Some(action) = self.confirm else { return };
        let name = &self.fields[&self.focus].name;
        ui.set_width(440.);
        let verb = if let Action::Detach(q) = action {
            let title = self.names.get(&q).map(String::as_str).unwrap_or("таблицы");
            ui.heading("Отсоединить пустое поле?");
            ui.label(format!("Поле «{name}» исчезнет из «{title}». Оно останется в наборе атрибутов и в других таблицах."));
            "Отсоединить"
        } else {
            ui.heading("Удалить свободное поле?");
            ui.label(format!(
                "Поле «{name}» не подключено к таблицам. Его настройки будут удалены из проекта."
            ));
            "Удалить"
        };
        ui.label(subtle("Действие можно отменить."));
        ui.horizontal(|ui| {
            if ui.button("Отмена").clicked() {
                self.confirm = None;
            }
            if ui
                .add(Button::new(RichText::new(verb).color(palette().danger)))
                .clicked()
                && let Err(e) = self.remove(doc)
            {
                self.confirm = None;
                self.error = format!("{e:#}");
            }
        });
    }
}
impl Editor {
    pub(in crate::desktop) fn open_attribute_library(&mut self) {
        let q = self
            .catalog
            .nested
            .map(|(_, a)| self.project().db.table_group(a))
            .unwrap_or(self.catalog.q);
        self.dialog = Some(Dialog::Attributes(Box::new(Draft::new(&self.doc, q))));
    }
    pub(in crate::desktop) fn library_dialog(&mut self, ui: &mut Ui, d: &mut Draft) -> bool {
        if let Some(mut form) = d.form.take() {
            let create = matches!(*form, Form::Column { .. });
            if !d.error.is_empty() {
                ui.set_width(445.);
                ui.label(RichText::new(&d.error).color(palette().danger));
            }
            if self.data_form(ui, &mut form) {
                d.form = Some(form);
            } else if matches!(self.dialog, Some(Dialog::Error(_)))
                && let Some(Dialog::Error(error)) = self.dialog.take()
            {
                d.error = error;
                d.form = Some(form);
            } else if self.dialog.is_some() {
                return false;
            } else if d.revision != self.doc.revision() {
                let focus = if create {
                    self.project()
                        .db
                        .rows("attributes")
                        .iter()
                        .filter(|r| {
                            !r.flag("ATTRIBUTE_SYSTEM")
                                && r.live()
                                && !d.fields.contains_key(&r.attr())
                        })
                        .map(|r| r.attr())
                        .max()
                        .unwrap_or(-1)
                } else {
                    d.focus
                };
                d.reload(&self.doc, focus);
                d.notice = if create {
                    "Поле создано. Выберите «Добавить в таблицы…»."
                } else {
                    "Изменения применены"
                }
                .to_owned();
            } else {
                d.error.clear();
            }
            return true;
        }
        if d.confirm.is_some() {
            d.confirmation(ui, &mut self.doc);
            return true;
        }
        let action = d.show(ui, &self.project().db);
        if action == Action::Idle {
            return true;
        }
        d.error.clear();
        d.notice.clear();
        let result = match action {
            Action::Create => {
                self.new_column(-1, 0);
                if let Some(Dialog::Data(form)) = self.dialog.take() {
                    d.form = Some(Box::new(form));
                }
                Ok(())
            }
            Action::Edit => {
                d.settings(&self.project().db);
                Ok(())
            }
            Action::Detach(_) | Action::Delete => d.request(&self.doc, action),
            Action::Apply => d.apply(&mut self.doc),
            Action::Close => return false,
            Action::Open(q) => {
                self.switch(View::Catalog);
                self.select_data_source(q);
                return false;
            }
            Action::Idle => Ok(()),
        };
        if let Err(err) = result {
            d.error = format!("{err:#}");
        }
        true
    }
    #[cfg(feature = "screenshot")]
    pub(in crate::desktop) fn test_attribute_library(&mut self, view: &str) {
        self.switch(View::Catalog);
        self.sync_catalog();
        self.open_attribute_library();
        if view == "attribute-sharing"
            && let Some(Dialog::Attributes(d)) = &mut self.dialog
        {
            let ids = d
                .ids
                .iter()
                .copied()
                .filter(|a| {
                    d.fields[a].shared && !d.fields[a].usage.columns.contains_key(&d.current)
                })
                .take(2)
                .collect::<Vec<_>>();
            for a in ids {
                d.toggle(&self.doc.project().db, a);
            }
            d.targets.insert(d.current);
            d.preview(&self.doc.project().db);
        }
    }
}
