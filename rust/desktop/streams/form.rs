use super::*;
use crate::desktop::picker::OptionsMenu as _;
use egui::{Button, ComboBox, Frame, Label, Modifiers, ScrollArea, TextEdit};

const CHOICE: f32 = 48.;
const SELECTED: f32 = 64.;

fn card(ui: &mut Ui, show: impl FnOnce(&mut Ui)) {
    let pal = palette();
    Frame::new()
        .fill(pal.base)
        .stroke(Stroke::new(1_f32, pal.line))
        .corner_radius(8)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(6., 6.);
            show(ui);
        });
}
fn one(ui: &mut Ui, text: &str) {
    ui.add(Label::new(subtle(short(text))).truncate())
        .on_hover_text(text);
}
impl Draft {
    fn new_row(&mut self, ui: &mut Ui, h: f32) {
        let Some(c) = self.create.as_mut() else {
            return;
        };
        let mut add = false;
        let mut cancel = false;
        ScrollArea::vertical()
            .id_salt("new-flow-item")
            .max_height(h + 64.)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(bold("Новая запись", 15.));
                let w = ui.available_width() - 10.;
                let current = self.catalogs.iter().find(|r| r.qualifier == c.q).unwrap();
                ComboBox::from_id_salt("new-flow-group")
                    .width(w)
                    .truncate()
                    .selected_text(short(&current.name))
                    .choices(ui, crate::desktop::theme::Glyph::Tree, |ui| {
                        for g in self.catalogs.iter().filter(|g| g.children == 0) {
                            if ui
                                .selectable_value(&mut c.q, g.qualifier, short(&g.name))
                                .changed()
                            {
                                c.parent = -1;
                            }
                        }
                    });
                let root = "В корне классификатора";
                let name = self
                    .entries
                    .iter()
                    .find(|r| r.source == StreamSource::Record(c.parent))
                    .map_or_else(
                        || root.into(),
                        |r| format!("Внутри  ·  {}", short(&r.label)),
                    );
                ComboBox::from_id_salt("new-flow-parent")
                    .width(w)
                    .truncate()
                    .selected_text(name)
                    .choices(ui, crate::desktop::theme::Glyph::Tree, |ui| {
                        ui.selectable_value(&mut c.parent, -1, root);
                        for e in self.entries.iter().filter(|r| r.catalog == c.q) {
                            if let StreamSource::Record(id) = e.source {
                                let label = format!(
                                    "{}{}  ·  #{id}",
                                    "    ".repeat(e.depth.min(6)),
                                    short(&e.label)
                                );
                                ui.selectable_value(&mut c.parent, id, label);
                            }
                        }
                    });
                let response = ui.add(
                    TextEdit::singleline(&mut c.name)
                        .hint_text("Название записи")
                        .desired_width(w),
                );
                if c.focus && ui.is_visible() && !ui.is_sizing_pass() {
                    response.request_focus();
                    c.focus = false;
                }
                let enter = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.label(subtle(
                    "Запись появится в проекте, когда вы примените состав потока.",
                ));
                ui.horizontal(|ui| {
                    let ok = !c.name.trim().is_empty();
                    add = ui
                        .add_enabled_ui(ok, |ui| primary(ui, "Включить в поток"))
                        .inner
                        .clicked()
                        || ok && enter;
                    cancel = ui.button("Назад").clicked();
                });
            });
        if add {
            self.insert_new();
        }
        if cancel {
            self.create = None;
            self.focus = true;
        }
    }
    fn choose(&mut self, ui: &mut Ui, h: f32) {
        if self.create.is_some() {
            self.new_row(ui, h);
            return;
        }
        let pal = palette();
        let all = "Все классификаторы";
        ui.horizontal(|ui| {
            let shown = self
                .catalogs
                .iter()
                .find(|r| Some(r.qualifier) == self.group)
                .map_or_else(|| all.into(), |r| short(&r.name));
            let before = self.group;
            let extra = self
                .group
                .is_some_and(|q| self.fields.get(&q).is_some_and(|v| !v.is_empty()));
            ComboBox::from_id_salt("flow-group")
                .selected_text(shown)
                .width((ui.available_width() - if extra { 161. } else { 108. }).max(95.))
                .truncate()
                .choices(ui, crate::desktop::theme::Glyph::Tree, |ui| {
                    ui.selectable_value(&mut self.group, None, all);
                    for g in &self.catalogs {
                        let text = format!(
                            "{}{}  ·  {}",
                            "   ".repeat(g.depth.min(6)),
                            short(&g.name),
                            g.records
                        );
                        ui.selectable_value(&mut self.group, Some(g.qualifier), text);
                    }
                });
            if extra && let Some(fields) = before.and_then(|q| self.fields.get_mut(&q)) {
                ui.menu_button("Поля", |ui| {
                    ui.set_max_width(315.);
                    ui.label(bold("Под названием записи", 14.));
                    ui.label(subtle("Только для этого окна"));
                    ui.separator();
                    ScrollArea::vertical()
                        .id_salt("stream-columns")
                        .max_height(190.)
                        .show(ui, |ui| {
                            for f in &mut *fields {
                                ui.push_id(f.attr, |ui| ui.checkbox(&mut f.visible, &f.name));
                            }
                        });
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Первые два").clicked() {
                            for (i, col) in fields.iter_mut().enumerate() {
                                col.visible = i < 2;
                            }
                        }
                        if ui.button("Скрыть все").clicked() {
                            for col in fields {
                                col.visible = false;
                            }
                        }
                    });
                });
            }
            if before != self.group {
                self.filter();
                self.focus = true;
            }
            if ui
                .add_enabled(
                    self.catalogs.iter().any(|g| g.children == 0),
                    Button::new("+ Запись"),
                )
                .on_hover_text("Создать и добавить запись классификатора")
                .clicked()
            {
                self.begin_create();
            }
        });
        let mut enter = false;
        ui.horizontal(|ui| {
            let id = ui.make_persistent_id("flow-search");
            let active = ui.memory(|m| m.has_focus(id));
            if active {
                let key = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
                let down = key(Key::ArrowDown);
                if (down || key(Key::ArrowUp))
                    && let Some(n) = self.highlighted
                {
                    self.highlighted = Some(if down {
                        (n + 1).min(self.visible.len() - 1)
                    } else {
                        n.saturating_sub(1)
                    });
                    self.reveal = true;
                }
                enter = key(Key::Enter);
            }
            let search = ui.add(
                TextEdit::singleline(&mut self.query)
                    .id(id)
                    .hint_text("Название, значение поля или #номер")
                    .desired_width((ui.available_width() - 42.).max(60.)),
            );
            if (self.focus || ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)))
                && ui.is_visible()
                && !ui.is_sizing_pass()
            {
                search.request_focus();
                self.focus = false;
            }
            if search.changed() {
                self.filter();
            }
            if ui
                .add_enabled(!self.query.is_empty(), Button::new("×"))
                .on_hover_text("Очистить поиск")
                .clicked()
            {
                self.query.clear();
                self.filter();
                self.focus = true;
            }
        });
        let attached = self.lines.iter().map(|l| l.entry).collect::<BTreeSet<_>>();
        let mut scroll = ScrollArea::vertical()
            .id_salt("flow-choices")
            .max_height(h)
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.reveal) {
            let i = self.highlighted.unwrap_or(0);
            scroll = scroll.vertical_scroll_offset(((i as f32 + 0.5) * CHOICE - h / 2.).max(0.));
        }
        let mut toggle = if enter { self.highlighted } else { None };
        ui.spacing_mut().item_spacing.y = 0.;
        scroll.show_rows(ui, CHOICE, self.visible.len(), |ui, range| {
            if self.visible.is_empty() {
                ui.add_space(12.);
                ui.label(subtle(if self.entries.is_empty() {
                    "Добавьте классификатор в разделе «Данные»."
                } else {
                    "Совпадений нет. Измените запрос или создайте запись."
                }));
            }
            for i in range {
                let key = self.visible[i];
                let e = &self.entries[key];
                let selected = attached.contains(&key);
                let group = matches!(e.source, StreamSource::Catalog(_));
                let (r, response) = ui
                    .allocate_exact_size(vec2(ui.available_width(), CHOICE), egui::Sense::click());
                let painter = ui.painter();
                let active = self.highlighted == Some(i);
                let bg = if selected {
                    pal.mint
                } else if response.hovered() || active {
                    pal.select
                } else {
                    pal.base
                };
                painter.rect_filled(r, 3., bg);
                painter.line_segment(
                    [r.left_bottom(), r.right_bottom()],
                    Stroke::new(1_f32, pal.line),
                );
                let left = r.left() + 8. + 10. * (e.depth.min(5) as f32);
                let cy = r.center().y;
                let mark = egui::Rect::from_center_size(pos2(left + 8., cy), vec2(16., 16.));
                if selected {
                    painter.rect_filled(mark, 4., pal.ocean);
                    let check = [
                        pos2(left + 3., cy),
                        pos2(left + 7., cy + 4.),
                        pos2(left + 13., cy - 4.),
                    ];
                    painter.add(egui::Shape::line(
                        check.to_vec(),
                        Stroke::new(2_f32, pal.paper),
                    ));
                } else {
                    painter.rect_stroke(
                        mark,
                        4.,
                        Stroke::new(1_f32, pal.muted),
                        StrokeKind::Inside,
                    );
                }
                if active {
                    painter.rect_filled(
                        egui::Rect::from_min_size(r.min, vec2(3., CHOICE - 1.)),
                        0.,
                        pal.accent,
                    );
                }
                let title = if e.label.is_empty() {
                    "Без названия".into()
                } else {
                    short(&e.label)
                };
                label_at(
                    ui,
                    pos2(left + 25., cy - 9.),
                    r.right() - 6.,
                    &title,
                    14.,
                    group || selected,
                    if group { pal.accent } else { pal.ink },
                );
                let hint = self.hint(e);
                label_at(
                    ui,
                    pos2(left + 25., cy + 10.),
                    r.right() - 6.,
                    &hint,
                    12.,
                    false,
                    pal.muted,
                );
                if response
                    .on_hover_text(format!("{}\n{}", e.label, hint))
                    .clicked()
                {
                    self.highlighted = Some(i);
                    toggle = Some(i);
                }
            }
        });
        if let Some(i) = toggle {
            self.toggle(self.visible[i]);
        }
    }
}

impl Draft {
    fn selected(&mut self, ui: &mut Ui, h: f32) {
        let pal = palette();
        ui.horizontal(|ui| {
            ui.label(bold(format!("В потоке   {}", self.lines.len()), 15.));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(!self.lines.is_empty(), Button::new("Очистить"))
                    .on_hover_text("Убрать все связи. Записи в классификаторах сохранятся.")
                    .clicked()
                {
                    self.lines.clear();
                }
                if ui
                    .add_enabled(self.lines.len() > 1, Button::new("По номеру"))
                    .on_hover_text(
                        "Упорядочить записи по номеру, записи без номера поместить в конец",
                    )
                    .clicked()
                {
                    self.order();
                }
            });
        });
        let mut remove = None;
        let mut swap = None;
        let n = self.lines.len();
        let mut scroll = ScrollArea::vertical()
            .id_salt("flow-selected")
            .max_height(h + 30.)
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.bottom) {
            scroll = scroll.vertical_scroll_offset(((n as f32) * SELECTED - h - 30.).max(0.));
        }
        ui.spacing_mut().item_spacing.y = 0.;
        scroll.show_rows(ui,SELECTED,n,|ui,range|{
            if n==0{
                ui.add_space(12.);
                ui.label(subtle("Отметьте записи слева. Для каждой можно указать статус, например «Согласовано»."));
            }
            for i in range{
                let line=&mut self.lines[i];
                let e=&self.entries[line.entry];
                let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),SELECTED),egui::Sense::hover());
                let bg=if matches!(e.source,StreamSource::New{..}){pal.mint}else{pal.paper};
                ui.painter().rect_filled(r.shrink2(vec2(0.,2.)),6.,bg);
                let mut row=ui.new_child(egui::UiBuilder::new().id_salt(("flow-line",line.entry)).max_rect(r.shrink2(vec2(7.,6.))));
                let title=if e.label.is_empty(){"Без названия".into()}else{short(&e.label)};
                let mut first=row.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(row.max_rect().min,vec2(row.max_rect().width(),22.))).layout(egui::Layout::right_to_left(egui::Align::Center)));
                first.spacing_mut().item_spacing.x=3.;
                if first.small_button(RichText::new("×").color(pal.danger)).on_hover_text("Отсоединить от стрелки").clicked(){remove=Some(i);}
                if first.add_enabled(i+1<n,Button::new("↓").small()).on_hover_text("Ниже").clicked(){swap=Some((i,i+1));}
                if first.add_enabled(i>0,Button::new("↑").small()).on_hover_text("Выше").clicked(){swap=Some((i,i-1));}
                let name=if matches!(e.source,StreamSource::Catalog(_)){bold(&title,14.).color(pal.accent)}else{bold(&title,14.)};
                first.with_layout(egui::Layout::left_to_right(egui::Align::Center),|ui|{
                    ui.add(Label::new(name).truncate()).on_hover_text(format!("{}\n{}",e.label,e.hint));
                });
                let tag=match e.number{Some(id)=>format!("#{id}"),None=>"Новая".to_string()};
                let mut second=row.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(row.max_rect().min+vec2(0.,25.),vec2(row.max_rect().width(),25.))).layout(egui::Layout::left_to_right(egui::Align::Center)));
                second.add(TextEdit::singleline(&mut line.status).id_salt(("flow-status",line.entry)).desired_width((second.available_width()-94.).max(60.)).hint_text("Статус"));
                second.add(Label::new(subtle(&tag)).truncate()).on_hover_text(format!("{tag}   ·   {}",e.hint));
            }
        });
        if let Some(i) = remove {
            self.lines.remove(i);
        }
        if let Some((a, b)) = swap {
            self.lines.swap(a, b);
        }
    }

    fn caption(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui|{
            ui.add_enabled(self.common.as_deref().is_some_and(|s|!s.trim().is_empty()),
                egui::Checkbox::new(&mut self.auto,"Название по составу"))
                .on_hover_text("Собирать общую подпись из названий и статусов. Если выключить, сохранится текущее название.");
            let label=if matches!(self.target, Target::Role(_)) { if self.local {"Своё название роли сохранится"} else {"Название роли по потоку"} } else if self.local{"Локальная подпись этого сегмента сохранится"}else if self.auto_before && !self.auto{"Сохраняется прежнее название"}else{"Общая подпись всех сегментов"};
            one(ui,label);
        });
        let full = self.preview();
        let caption = if full.trim().is_empty() {
            "Без названия".to_string()
        } else {
            short(&full)
        };
        ui.add(Label::new(bold(caption, 15.).color(palette().accent)).truncate())
            .on_hover_text(full);
    }
}
impl Editor {
    pub(in crate::desktop) fn stream_dialog(&mut self, ui: &mut Ui, d: &mut Draft) -> bool {
        let size = ui.ctx().screen_rect().size();
        let width = (size.x - 72.).clamp(570., 942.);
        let h = (size.y - 306.).clamp(95., 408.);
        ui.set_width(width);
        ui.spacing_mut().item_spacing = vec2(10., 8.);
        let mut keep = true;
        ui.horizontal(|ui| {
            ui.heading(if matches!(d.target, Target::Role(_)) {
                "Состав роли"
            } else {
                "Состав потока"
            });
            one(ui, &d.location);
        });
        if d.discard {
            ui.label("Закрыть без сохранения состава потока?");
            ui.horizontal(|ui| {
                if primary(ui, "Продолжить правку").clicked() {
                    d.discard = false;
                }
                if ui.button("Закрыть без сохранения").clicked() {
                    keep = false;
                }
            });
            return keep;
        }
        let enter = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        let creating = d.create.is_some();
        ui.columns(2, |cols| {
            card(&mut cols[0], |ui| d.choose(ui, h));
            card(&mut cols[1], |ui| d.selected(ui, h));
        });
        d.caption(ui);
        if !d.error.is_empty() {
            ui.add(Label::new(RichText::new(&d.error).color(palette().danger)).truncate())
                .on_hover_text(&d.error);
        }
        ui.separator();
        ui.horizontal(|ui| {
            let ok = !creating && d.create.is_none();
            if enter && creating {
                d.insert_new();
            }
            if ui
                .add_enabled_ui(ok, |ui| primary(ui, "Применить"))
                .inner
                .on_hover_text("Ctrl+Enter  /  ⌘+Enter")
                .clicked()
                || ok && enter
            {
                match d.apply(&mut self.doc) {
                    Ok(()) => keep = false,
                    Err(e) => d.error = format!("{e:#}"),
                }
            }
            if ui.button("Отмена").clicked() {
                keep = d.guard();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        d.changed() && d.create.is_none(),
                        Button::new("Вернуть исходное"),
                    )
                    .clicked()
                {
                    d.lines.clone_from(&d.original);
                    d.auto = d.auto_before;
                    d.error.clear();
                }
            });
        });
        keep
    }
}
