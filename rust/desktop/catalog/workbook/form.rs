use super::*;

fn pick() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Импорт таблиц")
        .add_filter(
            "Таблица",
            &["xlsx", "xls", "xlsb", "ods", "csv", "tsv", "txt"],
        )
        .pick_file()
}
fn warning(ui: &mut Ui, msg: &str) {
    ui.add(egui::Label::new(RichText::new(msg).color(palette().danger)).truncate())
        .on_hover_text(msg);
}

fn kind_title(kind: &str) -> &'static str {
    KINDS
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or("Текст", |(_, t)| *t)
}

impl Selection {
    fn choose(&mut self, ui: &mut Ui, height: f32) -> bool {
        let mut reload = false;
        ui.spacing_mut().item_spacing.y = 4.;
        ui.horizontal(|ui| {
            if ui.button("Все видимые").clicked() {
                for c in &mut self.choices {
                    c.checked = !c.sheet.hidden;
                }
                reload = true;
            }
            if ui.button("Снять выбор").clicked() {
                for c in &mut self.choices {
                    c.checked = false;
                }
                reload = true;
            }
        });
        ScrollArea::vertical()
            .id_salt("wb-choices")
            .max_height(height - 36.)
            .auto_shrink([false, false])
            .show_rows(ui, 28., self.choices.len(), |ui, range| {
                for at in range {
                    let c = &mut self.choices[at];
                    let text = if c.sheet.hidden {
                        format!("{} · скрытый", c.sheet.title)
                    } else {
                        c.sheet.title.clone()
                    };
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut c.checked, "").changed() {
                            if c.checked {
                                self.current = at;
                            }
                            reload = true;
                        }
                        let selected = self.current == at && c.checked;
                        let label = egui::Button::selectable(
                            selected,
                            RichText::new(&text).color(if selected {
                                palette().accent
                            } else {
                                palette().ink
                            }),
                        )
                        .truncate();
                        if ui
                            .add_sized([ui.available_width() - 5., 27.], label)
                            .on_hover_text(&text)
                            .clicked()
                        {
                            self.current = at;
                            if !c.checked {
                                c.checked = true;
                                reload = true;
                            }
                        }
                    });
                }
            });
        reload
    }

    fn columns(&mut self, ui: &mut Ui, height: f32) -> bool {
        let choice = &mut self.choices[self.current];
        let id = choice.sheet.index;
        let mut changed = false;
        ui.spacing_mut().item_spacing.y = 5.;
        let Some(grid) = self.grids.get(&id) else {
            ui.label(subtle(if self.error.is_empty() {
                "Выберите лист слева для просмотра полей."
            } else {
                "Исправьте ошибку в копии файла или исключите этот лист из выбора."
            }));
            return false;
        };
        let samples = &self.samples[&id];
        ui.horizontal(|ui| {
            ui.label(subtle("Классификатор"));
            changed |= ui
                .add(
                    TextEdit::singleline(&mut choice.name)
                        .desired_width(f32::INFINITY)
                        .hint_text("Введите название"),
                )
                .changed();
        });
        let name = usize::from(grid.headers.first().is_some_and(|h| h == "Уровень (Ramus)"));
        let width = (ui.available_width() - 23.).max(250.);
        let col = (width * 0.33).clamp(98., 190.);
        let kind_width = 146.;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            for (s, w) in [
                ("Поле", col),
                ("Тип", kind_width),
                ("Пример", width - col - kind_width),
            ] {
                cell(ui, s, w, 0, false, true);
            }
        });
        ScrollArea::vertical()
            .id_salt(("wb-types", id))
            .auto_shrink([false, false])
            .max_height((height - 74.).max(55.))
            .show_rows(ui, 30., grid.headers.len(), |ui, range| {
                for at in range {
                    let title = &grid.headers[at];
                    let example = grid.rows.get(samples[at]).map_or("", |r| r[at].as_str());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        cell(ui, title, col, 0, false, false);
                        ui.allocate_ui_with_layout(
                            vec2(kind_width, 30.),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_width(kind_width);
                                if at <= name {
                                    cell(
                                        ui,
                                        if at == name {
                                            "Название"
                                        } else {
                                            "Уровень"
                                        },
                                        kind_width,
                                        0,
                                        false,
                                        false,
                                    );
                                } else {
                                    let mut kind =
                                        choice.types.get(&at).unwrap_or(&grid.kinds[at]).clone();
                                    ui.add_space(3.);
                                    ComboBox::from_id_salt(("column", id, at))
                                        .width(kind_width - 7.)
                                        .truncate()
                                        .selected_text(kind_title(&kind))
                                        .choices(ui, crate::desktop::theme::Glyph::Inspect, |ui| {
                                            for k in [
                                                "Text", "Long", "Double", "Boolean", "Date",
                                                "Currency",
                                            ] {
                                                ui.selectable_value(
                                                    &mut kind,
                                                    k.to_owned(),
                                                    kind_title(k),
                                                );
                                            }
                                        });
                                    let old = choice.types.get(&at).unwrap_or(&grid.kinds[at]);
                                    if *old != kind {
                                        choice.types.insert(at, kind);
                                        changed = true;
                                    }
                                }
                            },
                        );
                        cell(ui, example, width - col - kind_width, 0, false, false);
                    });
                }
            });
        changed
    }
}

impl Draft {
    pub(super) fn form(&mut self, ui: &mut Ui, project: &Project) -> Action {
        let size = ui.ctx().screen_rect().size();
        let width = if self.selection.is_some() {
            (size.x - 78.).clamp(600., 920.)
        } else {
            (size.x - 78.).clamp(420., 560.)
        };
        let mut action = Action::None;
        ui.set_width(width);
        ui.heading(if self.matrix.is_some() {
            "Матрица из файла"
        } else {
            "Импорт таблиц"
        });
        if self.busy.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(&self.message);
            });
            ui.label(subtle("Проект изменится только после завершения импорта."));
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            if ui.button("Отмена").clicked() {
                return Action::Close;
            }
            return action;
        }
        let Some(s) = self.selection.as_mut() else {
            ui.label(subtle("CSV и TSV в UTF-8, книги Excel и OpenDocument"));
            let edit = ui.add(
                TextEdit::singleline(&mut self.path)
                    .desired_width(f32::INFINITY)
                    .hint_text("Путь к файлу"),
            );
            if !self.focused {
                edit.request_focus();
                self.focused = true;
            }
            if edit.changed() {
                self.error.clear();
            }
            ui.label(if self.matrix.is_some(){"В первой строке и первом столбце укажите названия или номера существующих записей. Выберите один лист и проверьте связи перед вставкой."}else{"Первая строка содержит заголовки, первый столбец задаёт названия записей. Перед импортом можно выбрать листы и изменить типы полей."});
            if !self.error.is_empty() {
                warning(ui, &self.error);
            }
            ui.horizontal(|ui| {
                if primary(ui, "Выбрать файл…").clicked()
                    && let Some(path) = pick()
                {
                    action = Action::Open(path);
                }
                let enabled = !self.path.trim().is_empty();
                if ui
                    .add_enabled(enabled, egui::Button::new("Открыть"))
                    .clicked()
                    || (enabled && ui.input(|i| i.key_pressed(Key::Enter)))
                {
                    action = Action::Open(PathBuf::from(self.path.trim().trim_matches('"')));
                }
                if ui.button("Отмена").clicked() {
                    action = Action::Close;
                }
            });
            return action;
        };
        ui.horizontal(|ui| {
            if ui.button("Другой файл…").clicked()
                && let Some(path) = pick()
            {
                action = Action::Open(path);
            }
            let filename = Path::new(&self.path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            ui.add(egui::Label::new(subtle(filename)).truncate())
                .on_hover_text(&self.path);
        });
        if let Some(a) = self.matrix {
            if !matches!(action, Action::None) {
                return action;
            }
            let db = &project.db;
            let name = db.attribute(a).map_or("—", |r| r.get("ATTRIBUTE_NAME"));
            ui.add(egui::Label::new(bold(format!("Матрица · {name}  #{a}"), 14.)).truncate());
            if !self.error.is_empty() {
                warning(ui, &self.error);
            }
            return s.choose_matrix_sheet(ui, size.y);
        }
        let count = s.choices.iter().filter(|c| c.checked).count();
        let rows: usize = s.grids.values().map(|g| g.rows.len()).sum();
        let show_list = s.choices.len() > 1 || s.choices[0].sheet.hidden;
        if count > 1 {
            ui.horizontal(|ui| {
                ui.label(subtle("Новая группа"));
                if ui
                    .add(
                        TextEdit::singleline(&mut s.group)
                            .hint_text("Введите название группы")
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    self.error.clear();
                }
            });
        }
        ui.separator();
        let list_height = 42. + s.choices.len() as f32 * 32.;
        let fields = s
            .grids
            .values()
            .map(|g| g.headers.len())
            .max()
            .unwrap_or_default();
        let fields_height = 80. + fields as f32 * 35.;
        let height = (size.y - 295.)
            .clamp(163., 380.)
            .min(list_height.max(fields_height).max(168.));
        let left = (width * 0.32).clamp(216., 276.);
        let mut reload = false;
        ui.horizontal_top(|ui| {
            ui.set_height(height);
            if show_list {
                ui.allocate_ui_with_layout(
                    vec2(left, height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(left);
                        reload = s.choose(ui, height);
                    },
                );
                ui.separator();
            }
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    if s.columns(ui, height) {
                        self.error.clear();
                    }
                },
            );
        });
        if reload {
            return Action::Reload;
        }
        ui.separator();
        let valid = s.check(project);
        if !self.error.is_empty() {
            warning(ui, &self.error);
        } else if let Err(e) = &valid {
            warning(ui, &e.to_string());
        } else {
            ui.label(subtle(format!("Выбрано листов · {count} из {}     Записей · {rows}     Импорт можно отменить одним действием.",s.choices.len())));
        }
        ui.horizontal(|ui| {
            let submit = ui
                .add_enabled_ui(valid.is_ok(), |ui| primary(ui, "Импортировать"))
                .inner;
            if valid.is_ok()
                && (submit.clicked()
                    || ui.input(|i| i.key_pressed(Key::Enter) && i.modifiers.command))
            {
                action = Action::Import;
            }
            if ui.button("Отмена").clicked() {
                action = Action::Close;
            }
        });
        action
    }
}

impl Selection {
    fn choose_matrix_sheet(&mut self, ui: &mut Ui, height: f32) -> Action {
        let old = self.current;
        let label = |s: &Worksheet| {
            format!(
                "{} · {}{}",
                s.index + 1,
                s.title,
                if s.hidden { " (скрыт)" } else { "" }
            )
        };
        ui.horizontal(|ui| {
            ui.label("Лист");
            ComboBox::from_id_salt("matrix-sheet")
                .width(ui.available_width() - 12.)
                .truncate()
                .selected_text(label(&self.choices[self.current].sheet))
                .choices(ui, crate::desktop::theme::Glyph::Grid, |ui| {
                    for (n, choice) in self.choices.iter().enumerate() {
                        ui.selectable_value(&mut self.current, n, label(&choice.sheet));
                    }
                });
        });
        if old != self.current {
            return Action::Reload;
        }
        let grid = self.grids.get(&self.choices[self.current].sheet.index);
        if !self.error.is_empty() {
            warning(ui, &self.error);
        }
        if let Some(grid) = grid {
            ui.label(subtle(format!("Строк данных · {}     Столбцов · {}     Первый столбец и строка содержат заголовки.",grid.rows.len(),grid.headers.len()-1)));
            ui.separator();
            let n = grid.headers.len().min(7);
            let width = (ui.available_width() / n as f32 - 9.).clamp(90., 220.);
            ScrollArea::both()
                .id_salt("matrix-sheet-preview")
                .max_height((height - 320.).clamp(85., 270.))
                .show(ui, |ui| {
                    for (i, row) in std::iter::once(&grid.headers)
                        .chain(grid.rows.iter().take(6))
                        .enumerate()
                    {
                        ui.horizontal(|ui| {
                            for (j, text) in row.iter().take(n).enumerate() {
                                let s = if i == 0 || j == 0 {
                                    bold(text, 14.)
                                } else {
                                    RichText::new(text)
                                };
                                ui.add_sized([width, 20.], egui::Label::new(s).truncate())
                                    .on_hover_text(text);
                            }
                        });
                    }
                });
            if grid.headers.len() > n || grid.rows.len() > 6 {
                ui.label(subtle(
                    "Показано начало листа. При проверке учитываются все данные.",
                ));
            }
        }
        ui.separator();
        let mut action = Action::None;
        let allow = grid.is_some() && self.error.is_empty();
        ui.horizontal(|ui| {
            if ui
                .add_enabled_ui(allow, |ui| primary(ui, "Проверить связи").clicked())
                .inner
                || (allow && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter)))
            {
                action = Action::Import;
            }
            if ui.button("Отмена").clicked() {
                action = Action::Close;
            }
        });
        action
    }
}
