use super::*;
use article::Kind;
use egui::{Button, ScrollArea, TextEdit};

const STEP: usize = 80;

fn address_bar(ui: &mut Ui, address: &mut String, focus: bool) -> bool {
    let mut field = TextEdit::singleline(address)
        .id_salt("reader-address")
        .char_limit(8192)
        .desired_width((ui.available_width() - 100.).max(156.))
        .hint_text("Адрес страницы    https://…")
        .show(ui);
    if focus {
        use egui::text::{CCursor, CCursorRange};
        field.response.request_focus();
        field.state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(0),
            CCursor::new(address.chars().count()),
        )));
        field.state.store(ui.ctx(), field.response.id);
    }
    field.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

impl Form {
    fn navigation(&mut self, ui: &mut Ui, p: &Project) -> Result<()> {
        let pressed = |key| ui.input(|i| i.modifiers.alt && i.key_pressed(key));
        let back = pressed(Key::ArrowLeft)
            || ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1));
        let next = pressed(Key::ArrowRight)
            || ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra2));
        let home = pressed(Key::Home);
        let busy = self.pending.is_some();
        let mut go = false;
        let mut start = false;
        let mut refresh = false;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.trail.can_back(), Button::new("←"))
                .on_hover_text(guide::shortcut("Назад    Alt+←"))
                .clicked()
                || back
            {
                self.back();
            }
            if ui
                .add_enabled(self.trail.can_forward(), Button::new("→"))
                .on_hover_text(guide::shortcut("Вперёд    Alt+→"))
                .clicked()
                || next
            {
                self.forward();
            }
            start = ui
                .button("Проект")
                .on_hover_text(guide::shortcut("На главную    Alt+Home"))
                .clicked()
                || home;
            let focus = std::mem::take(&mut self.focus_address)
                || ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::L));
            go = address_bar(ui, &mut self.address, focus);
            if busy {
                if ui.button("Стоп").clicked() {
                    self.selected();
                }
            } else {
                go |= primary(ui, "Перейти").clicked();
            }
        });
        if start {
            return self.home(p);
        }
        if go {
            let location = Location::parse(&self.address)?;
            return self.go_to_url(p, location, false);
        }
        let mut changed = false;
        let mut refresh_target = None;
        if let Some(v) = self.trail.current_mut() {
            ui.horizontal(|ui| {
                let width = ui.available_width();
                let input = ui.add(
                    TextEdit::singleline(&mut v.filter)
                        .desired_width((width * 0.32).min(274.))
                        .char_limit(180)
                        .hint_text(guide::shortcut("Найти на странице    Ctrl+F")),
                );
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::F)) {
                    input.request_focus();
                }
                changed = input.changed();
                if !v.filter.is_empty() && ui.small_button("Сброс").clicked() {
                    v.filter.clear();
                    changed = true;
                }
                let description = match &v.location {
                    Location::Local(_) => "В проекте".into(),
                    Location::Web(url) => {
                        refresh = ui.add_enabled(!busy, Button::new("Обновить")).clicked();
                        url.origin()
                    }
                };
                ui.add(egui::Label::new(bold(&description, 13.).color(palette().ocean)).truncate())
                    .on_hover_text(&description);
                if !v.document.title.is_empty() {
                    ui.add(egui::Label::new(subtle(&v.document.title)).truncate());
                }
            });
            if refresh {
                refresh_target = Some(v.location.clone());
            }
        }
        if let Some(location) = refresh_target {
            return self.go_to_url(p, location, true);
        }
        if changed {
            self.filter(true);
        }
        Ok(())
    }

    fn notice(&mut self, ui: &mut Ui, p: &Project) -> Result<()> {
        if let Some((address, redirect)) = &self.prompt {
            ui.label(bold(
                if *redirect {
                    "Сайт предлагает перенаправление"
                } else {
                    "Перейти по внешней ссылке?"
                },
                15.,
            ));
            ui.label(egui::RichText::new(address.origin()).color(palette().accent));
            ui.add(egui::Label::new(address.as_str()).truncate())
                .on_hover_text(address.as_str());
            let mut accept = false;
            let mut cancel = false;
            ui.horizontal(|ui| {
                accept = primary(ui, "Загрузить страницу").clicked();
                cancel = ui.button("Отмена").clicked();
            });
            if accept {
                let (url, _) = self.prompt.take().unwrap();
                self.go_to_url(p, Location::Web(url), false)?;
            } else if cancel {
                self.selected();
            }
        }
        if self.pending.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Загрузка страницы…");
            });
            ui.ctx().request_repaint_after(Duration::from_millis(55));
        }
        Ok(())
    }

    fn body(&mut self, ui: &mut Ui, height: f32) -> Option<String> {
        let v = self.trail.current_mut()?;
        let count = self.matches.len();
        let last = (v.first + STEP).min(count);
        let mut clicked = None;
        let mut scroll = ScrollArea::vertical()
            .id_salt("reader-page")
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.restore) {
            scroll = scroll.vertical_scroll_offset(v.offset);
        }
        let output = scroll.show(ui, |ui| {
            ui.set_min_height(height - 4.);
            if count == 0 {
                ui.label(subtle("На странице нет строк с таким текстом"));
            }
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            for &id in self.matches[v.first.min(last)..last].iter() {
                let row = &v.document.rows[id];
                if row.kind == Kind::Picture {
                    if let Some(pic) = &v.document.picture
                        && let Some(target) = pic.show(ui, &mut self.image, height)
                    {
                        clicked = Some(target);
                    }
                    continue;
                }
                if matches!(row.kind, Kind::Heading | Kind::Title) {
                    ui.add_space(4.);
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4., 2.);
                    for run in &row.runs {
                        let text = run.text.as_str();
                        if let Some(link) = &run.href {
                            if ui.link(text.trim()).on_hover_text(link.as_ref()).clicked() {
                                clicked = Some(link.to_string());
                            }
                        } else {
                            let text = match row.kind {
                                Kind::Heading => bold(text, 16.),
                                Kind::Title => bold(text, 21.),
                                Kind::Muted => subtle(text),
                                Kind::Code => RichText::new(text).monospace(),
                                _ => RichText::new(text),
                            };
                            ui.add(egui::Label::new(text).wrap().selectable(true));
                        }
                    }
                });
            }
        });
        v.offset = output.state.offset.y;
        ui.horizontal_wrapped(|ui| {
            if v.first > 0 || count > STEP {
                if ui.add_enabled(v.first > 0, Button::new("Выше")).clicked() {
                    v.first = v.first.saturating_sub(STEP);
                    v.offset = 0.;
                    self.restore = true;
                }
                ui.label(subtle(format!("{}–{} из {count}", v.first + 1, last)));
                if ui.add_enabled(last < count, Button::new("Ниже")).clicked() {
                    v.first = last;
                    v.offset = 0.;
                    self.restore = true;
                }
            } else if !v.filter.is_empty() {
                ui.label(subtle(format!("Найдено строк {count}")));
            }
            if let Location::Local(id) = &v.location
                && id != "index"
                && ui.button("Указатель").clicked()
            {
                clicked = Some("#index".into());
            }
        });
        clicked
    }

    pub(in crate::desktop) fn show(&mut self, ui: &mut Ui, project: &Project) -> bool {
        self.poll(ui.ctx());
        let screen = ui.ctx().screen_rect();
        let w = (screen.width() - 76.).clamp(546., 1008.);
        ui.set_width(w);
        let mut close = false;
        ui.horizontal(|ui| {
            ui.heading("Просмотр страниц");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.button("Закрыть").clicked();
                ui.label(subtle("Только чтение   ·   Без скриптов и файлов cookie"));
            });
        });
        if let Err(e) = self
            .navigation(ui, project)
            .and_then(|_| self.notice(ui, project))
        {
            self.error = format!("{e:#}");
        }
        if !self.error.is_empty() {
            ui.horizontal(|ui| {
                if ui.small_button("Скрыть").clicked() {
                    self.error.clear();
                }
                ui.add(
                    egui::Label::new(RichText::new(&self.error).color(palette().danger)).truncate(),
                )
                .on_hover_text(&self.error);
            });
        }
        ui.separator();
        let extra = if self.prompt.is_some() {
            138.
        } else if !self.error.is_empty() || self.pending.is_some() {
            44.
        } else {
            0.
        };
        let height = (screen.height() - 230. - extra).clamp(125., 680.);
        if let Some(href) = self.body(ui, height)
            && let Err(e) = self.follow_link(project, &href)
        {
            self.error = format!("{e:#}");
        }
        if self.pending.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(55));
        }
        !close
    }
}
