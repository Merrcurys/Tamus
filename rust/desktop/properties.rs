use super::*;
use crate::desktop::picker::OptionsMenu as _;
mod dfds;
use egui::{CollapsingHeader, ComboBox, DragValue, TextEdit};

mod swatches;
pub(super) use swatches::color;

pub(super) fn font(ui: &mut Ui, font: &mut model::Font, ink: &mut u32) {
    section(ui, "Текст");
    ComboBox::from_id_salt("family")
        .width(ui.available_width())
        .truncate()
        .selected_text(&font.name)
        .choices(ui, crate::desktop::theme::Glyph::Note, |ui| {
            for name in [
                "Tahoma",
                "Liberation Sans",
                "Liberation Serif",
                "Liberation Mono",
                "Arial",
                "Times New Roman",
                "Courier New",
            ] {
                ui.selectable_value(&mut font.name, name.into(), name);
            }
        });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        ui.add(
            DragValue::new(&mut font.size)
                .range(4..=240)
                .clamp_existing_to_range(false)
                .suffix(" пт"),
        );
        if ui
            .add(egui::Button::new(bold("Ж", 14.)).selected(font.style & 1 != 0))
            .on_hover_text("Полужирный")
            .clicked()
        {
            font.style ^= 1;
        }
        if ui
            .add(egui::Button::new(RichText::new("К").italics()).selected(font.style & 2 != 0))
            .on_hover_text("Курсив")
            .clicked()
        {
            font.style ^= 2;
        }
    });
    color(ui, "Цвет текста", ink);
}
fn arrow_stroke(ui: &mut Ui, a: &mut tamus::Arrow) {
    use tamus::line::Kind;
    section(ui, "Линия");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.;
        let w = (ui.available_width() - 10.) / 3.;
        for kind in [Kind::Basic, Kind::Way, Kind::Arrowed] {
            let (r, response) = ui.allocate_exact_size(vec2(w, 31.), egui::Sense::click());
            let active = a.stroke.kind == kind;
            let col = if active {
                palette().accent
            } else {
                palette().ink
            };
            let bg = if active {
                palette().select
            } else if response.hovered() {
                palette().base
            } else {
                palette().paper
            };
            let p = ui.painter();
            p.rect(
                r,
                6.,
                bg,
                Stroke::new(
                    1_f32,
                    if active {
                        palette().accent
                    } else {
                        palette().line
                    },
                ),
                StrokeKind::Inside,
            );
            let start = r.left_center() + vec2(8., 0.);
            let end = r.right_center() - vec2(8., 0.);
            if !kind.repeated() {
                p.line_segment([start, end - vec2(4., 0.)], Stroke::new(1.7_f32, col));
                p.add(egui::Shape::convex_polygon(
                    vec![end, end - vec2(8., 4.), end - vec2(8., -4.)],
                    col,
                    Stroke::NONE,
                ));
            } else {
                let step = (end.x - start.x) / 4.;
                for i in 0..4 {
                    let a = start + vec2(i as f32 * step, 0.);
                    let tip = a + vec2(step - 1., 0.);
                    if kind == Kind::Way {
                        let mid = a + vec2(step * 0.44, 0.);
                        for side in [-4_f32, 4.] {
                            let dy = vec2(0., side);
                            p.add(egui::Shape::convex_polygon(
                                vec![a + dy, mid + dy, tip, mid],
                                col,
                                Stroke::NONE,
                            ));
                        }
                    } else {
                        p.add(egui::Shape::convex_polygon(
                            vec![a + vec2(0., -4.), tip, a + vec2(0., 4.)],
                            col,
                            Stroke::NONE,
                        ));
                    }
                }
            }
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, kind.title())
            });
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(kind.title())
                .clicked()
            {
                a.stroke.kind = kind;
            }
        }
    });
    if a.stroke.kind.repeated() {
        ComboBox::from_id_salt("repeat-size")
            .width(ui.available_width())
            .selected_text(format!(
                "{}  ·  {}",
                a.stroke.kind.title(),
                ["6 пт", "3 пт", "2 пт"][a.stroke.variant.clamp(0, 2) as usize]
            ))
            .choices(ui, crate::desktop::theme::Glyph::Report, |ui| {
                for (size, title) in [
                    (0, "Крупные   ·  6 пт"),
                    (1, "Средние  ·  3 пт"),
                    (2, "Мелкие   ·  2 пт"),
                ] {
                    ui.selectable_value(&mut a.stroke.variant, size, title);
                }
            });
    } else if matches!(a.stroke.kind, Kind::Other(_)) {
        ui.label(subtle(format!(
            "Внешний стиль  ·  {}",
            a.stroke.kind.title()
        )));
    } else {
        ui.horizontal(|ui| {
            ui.add(
                DragValue::new(&mut a.width)
                    .range(0.1..=50.)
                    .speed(0.1)
                    .suffix(" пт"),
            );
            let options = [
                ("", "Сплошная"),
                ("8,5", "Штриховая"),
                ("2,3", "Точки"),
                ("10,4,2,4", "Штрихпунктир"),
            ];
            ComboBox::from_id_salt("dash")
                .width(ui.available_width())
                .selected_text(
                    options
                        .iter()
                        .find(|opt| opt.0 == a.dash)
                        .map_or("Другая", |o| o.1),
                )
                .choices(ui, crate::desktop::theme::Glyph::Arrow, |ui| {
                    for (value, title) in options {
                        ui.selectable_value(&mut a.dash, value.into(), title);
                    }
                });
        });
        CollapsingHeader::new("Концы и стыки")
            .id_salt(("stroke", a.id))
            .show(ui, |ui| {
                for (label, field, options) in [
                    (
                        "Концы",
                        &mut a.stroke.cap,
                        ["Плоские", "Круглые", "Квадратные"],
                    ),
                    (
                        "Стыки",
                        &mut a.stroke.join,
                        ["Углом", "Скруглённые", "Со скосом"],
                    ),
                ] {
                    ui.label(subtle(label));
                    ComboBox::from_id_salt(label)
                        .width(ui.available_width())
                        .selected_text(options[(*field).clamp(0, 2) as usize])
                        .choices(ui, crate::desktop::theme::Glyph::Rows, |ui| {
                            for (i, title) in options.into_iter().enumerate() {
                                ui.selectable_value(field, i as i32, title);
                            }
                        });
                }
                if !a.dash.is_empty() {
                    ui.label(subtle("Сдвиг штрихов"));
                    ui.add(
                        DragValue::new(&mut a.stroke.phase)
                            .range(0.0..=10000.)
                            .speed(0.1)
                            .suffix(" пт"),
                    );
                }
            });
    }
}
fn coordinates(ui: &mut Ui, r: &mut Rect, area: Rect) {
    section(ui, "Положение и размер");
    let before = *r;
    egui::Grid::new("bounds")
        .num_columns(4)
        .spacing([8., 5.])
        .show(ui, |ui| {
            for (x, y, x_label, y_label, lo) in [
                (&mut r.x, &mut r.y, "X", "Y", 0.),
                (&mut r.w, &mut r.h, "Ш", "В", 8.),
            ] {
                ui.label(subtle(x_label));
                ui.add(
                    DragValue::new(x)
                        .range(lo..=area.w)
                        .speed(0.5)
                        .max_decimals(2),
                );
                ui.label(subtle(y_label));
                ui.add(
                    DragValue::new(y)
                        .range(lo..=area.h)
                        .speed(0.5)
                        .max_decimals(2),
                );
                ui.end_row();
            }
        });
    if *r != before {
        *r = r.inside(area);
    }
}
fn inspector_action(ui: &mut Ui, icon: Glyph, label: &str) -> egui::Response {
    let button = egui::Button::new((picker::mark(), label))
        .frame(false)
        .min_size(vec2(ui.available_width(), 28.));
    picker::icon_button(ui, button, icon, false)
}

fn caption(ui: &mut Ui, name: &mut String, label: &str, focus: &mut bool, rows: usize) {
    ui.label(subtle(label));
    let field = if rows == 1 {
        TextEdit::singleline(name)
    } else {
        TextEdit::multiline(name).desired_rows(rows)
    };
    let output = field
        .margin(egui::Margin::symmetric(7, 5))
        .desired_width(f32::INFINITY)
        .show(ui);
    focus_caption(ui, name, focus, output);
}

/// A name wraps naturally, but accepting a preselected default with Enter
/// must not replace the entire value with a newline.
fn object_name(ui: &mut Ui, name: &mut String, label: &str, focus: &mut bool) {
    ui.label(subtle(label));
    let output = TextEdit::multiline(name)
        .margin(egui::Margin::symmetric(7, 5))
        .desired_rows(1)
        .desired_width(f32::INFINITY)
        .return_key(egui::KeyboardShortcut::new(
            egui::Modifiers::SHIFT,
            Key::Enter,
        ))
        .show(ui);
    output
        .response
        .clone()
        .on_hover_text("Enter завершает ввод, Shift+Enter добавляет строку");
    if output.response.has_focus()
        && ui.input(|i| {
            i.events.iter().any(|e| matches!(e,
        egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. } if !modifiers.shift
    ))
        })
    {
        output.response.surrender_focus();
    }
    focus_caption(ui, name, focus, output);
}

fn focus_caption(
    ui: &Ui,
    name: &str,
    focus: &mut bool,
    mut output: egui::text_edit::TextEditOutput,
) {
    if *focus {
        use egui::text::{CCursor, CCursorRange};
        output.response.request_focus();
        output.response.scroll_to_me(Some(egui::Align::Center));
        output.state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(0),
            CCursor::new(name.chars().count()),
        )));
        output.state.store(ui.ctx(), output.response.id);
        *focus = false;
    }
}

fn replace_block(page: &mut Page, mut b: tamus::Block, from: usize, to: usize) {
    // Let place() see the old bounds, even if the same edit reordered blocks.
    let id = b.id;
    let rect = b.rect;
    b.rect = page.blocks.remove(from).rect;
    page.blocks.insert(to, b);
    page.place(id, rect);
}

fn property_group(ui: &Ui) -> Option<u64> {
    ui.memory(|m| m.focused())
        .map(|id| id.value())
        .or_else(|| ui.ctx().input(|i| i.pointer.primary_down().then_some(4)))
}

impl Editor {
    fn relation(&self, ui: &mut Ui, label: &str, target: &mut Id) {
        ui.label(subtle(label));
        let db = &self.project().db;
        let name = if *target < 0 {
            "Не задано"
        } else {
            db.label(*target)
        };
        ComboBox::from_id_salt(label)
            .width(ui.available_width())
            .selected_text(name)
            .truncate()
            .choices(ui, crate::desktop::theme::Glyph::Rows, |ui| {
                ui.selectable_value(target, -1, "Не задано");
                for q in self.project().catalogs() {
                    let group = q.qualifier();
                    ui.label(bold(q.get("QUALIFIER_NAME"), 13.).color(palette().muted));
                    for (id, depth) in db.item_tree(group) {
                        ui.selectable_value(
                            target,
                            id,
                            format!("{}{}", "  ".repeat(depth.min(6)), db.label(id)),
                        );
                    }
                }
            });
    }
    fn role_properties(&mut self, ui: &mut Ui, b: &mut tamus::Block) {
        let Some(d) = self.doc.page() else { return };
        ui.label(subtle("Связанный процесс"));
        let selected = match d.block(b.owner).filter(|v| v.process()) {
            Some(p) => format!("{} · #{}", p.name, p.id),
            None if b.owner >= 0 => format!("Не найден · #{}", b.owner),
            _ => "Не назначен".to_owned(),
        };
        egui::ComboBox::from_id_salt(("role-process", b.id))
            .width(ui.available_width())
            .selected_text(selected)
            .truncate()
            .choices(ui, crate::desktop::theme::Glyph::Arrow, |ui| {
                ui.selectable_value(&mut b.owner, -1, "Не назначен");
                if d.notation == Notation::Dfds {
                    for entry in d.blocks.iter().filter(|v| v.process() && v.id != b.id) {
                        ui.selectable_value(
                            &mut b.owner,
                            entry.id,
                            format!("{} · #{}", entry.name, entry.id),
                        );
                    }
                }
            });
        let db = &self.project().db;
        let valid = b.link < 0
            || db
                .element(b.link)
                .is_some_and(|r| r.live() && r.qualifier() == db.system("F_STREAMS"));
        if !valid {
            ui.label(
                RichText::new(format!("Ссылка #{} ведёт не к потоку", b.link))
                    .color(palette().danger),
            );
            if ui.button("Убрать ссылку").clicked() {
                b.link = -1;
            }
        } else {
            let n = if b.link >= 0 {
                db.stream_items(b.link).len()
            } else {
                0
            };
            if ui
                .button(format!("Состав роли…  ·  {n}"))
                .on_hover_text("Выбрать исполнителей из классификаторов")
                .clicked()
            {
                self.open_role_stream(b.id);
            }
            if b.link >= 0
                && ui
                    .link("Отсоединить поток роли")
                    .on_hover_text("Сама роль, процесс, поток и его записи останутся в проекте")
                    .clicked()
            {
                b.link = -1;
            }
        }
    }

    fn block_props(&mut self, ui: &mut Ui, id: Id) {
        let Some(d) = self.doc.page() else { return };
        let Some(old) = d.block(id).cloned() else {
            return;
        };
        let mut b = old.clone();
        let process = b.process();
        let has_child = self.project().page(id).is_some_and(Page::has_content);
        let sheet = d.id;
        let pos = d.blocks.iter().position(|v| v.id == id).unwrap();
        let mut rank = pos + 1;
        let notation = d.notation;
        ui.heading(if process {
            "Блок"
        } else {
            model::TYPES
                .iter()
                .find(|t| t.0 == b.kind)
                .map_or("Объект", |t| t.1)
        });
        object_name(ui, &mut b.name, "Название", &mut self.focus_name);
        let dfds = if notation == Notation::Dfds && process {
            self.dfds_options(ui, Some(&mut b))
        } else {
            if !b.long_name.is_empty() {
                caption(ui, &mut b.long_name, "Описание DFDS", &mut false, 3);
            }
            None
        };
        ui.label(subtle("Тип блока"));
        ComboBox::from_id_salt("kind")
            .width(ui.available_width())
            .selected_text(
                model::TYPES
                    .iter()
                    .find(|t| t.0 == b.kind)
                    .map_or("Другой", |t| t.1),
            )
            .choices(ui, crate::desktop::theme::Glyph::Inspect, |ui| {
                for (n, title) in model::TYPES {
                    if n < 1001
                        || n == old.kind
                        || !has_child && notation.objects().iter().any(|(id, _)| *id == n)
                    {
                        let conflicts = (n == 1003) != old.dfds_role()
                            && (old.owner >= 0 || old.link >= 0)
                            || n >= 1001
                                && old.process()
                                && d.blocks.iter().any(|r| r.dfds_role() && r.owner == id);
                        ui.add_enabled_ui(!conflicts, |ui| {
                            ui.selectable_value(&mut b.kind, n, title)
                        })
                        .inner
                        .on_disabled_hover_text("Сначала проверьте связи с ролями и исполнителями");
                    }
                }
            });
        if d.blocks.len() > 1 {
            ui.horizontal(|ui| {
                ui.label("Порядок");
                ui.add(DragValue::new(&mut rank).range(1..=d.blocks.len()));
            });
        }
        coordinates(ui, &mut b.rect, d.area());
        font(ui, &mut b.font, &mut b.ink);
        color(ui, "Заливка", &mut b.fill);
        ui.separator();
        if b.dfds_role() {
            self.role_properties(ui, &mut b);
        } else if !self.project().catalogs().is_empty() {
            self.relation(ui, "Ответственный", &mut b.owner);
            let review_owners = self.owners.preview(ui, &self.doc, &b);
            self.relation(ui, "Связанный элемент", &mut b.link);
            if review_owners {
                self.open_owners();
            }
        }
        if b != old || rank != pos + 1 {
            let result =
                self.doc
                    .edit_group("Свойства блока", property_group(ui), |p| {
                        let d = p.page_mut(sheet).context("Нет листа")?;
                        replace_block(d, b, pos, rank - 1);
                        Ok(())
                    });
            self.result(result);
        }
        if let Some(change) = dfds {
            self.change_dfds(change);
        }
        ui.add_space(5.);
        if inspector_action(ui, Glyph::Report, "Карточка блока…")
            .on_hover_text("Открыть все атрибуты блока · F3")
            .clicked()
        {
            self.open_block_card(sheet, id);
        }
        if inspector_action(ui, Glyph::Rows, "Атрибуты блока…")
            .on_hover_text("Открыть таблицу блоков этой модели")
            .clicked()
        {
            self.open_model_table(sheet, id);
        }
        ui.menu_button("Действия с блоком", |ui| {
            self.block_actions(ui, id)
        });
        if process {
            ui.add_space(5.);
            if has_child {
                if primary(ui, "Открыть декомпозицию").clicked() {
                    self.go(id, None);
                }
            } else {
                if primary(ui, "Создать декомпозицию…").clicked() {
                    let notation = self.doc.page().map_or(Notation::Idef0, |p| p.notation);
                    self.descend(id, notation);
                }
            }
        }
    }
    fn arrow_props(&mut self, ui: &mut Ui, id: Id) {
        let Some(d) = self.doc.page() else { return };
        let Some(old) = d.arrow(id).cloned() else {
            return;
        };
        let mut a = old.clone();
        let sheet = d.id;
        let count = self
            .project()
            .models
            .iter()
            .flat_map(|m| m.pages.values())
            .flat_map(|p| &p.arrows)
            .filter(|e| e.stream == a.stream && e.stream >= 0)
            .count();
        ui.heading("Стрелка");
        object_name(
            ui,
            &mut a.name,
            if a.alternative {
                "Локальная подпись"
            } else {
                "Название потока"
            },
            &mut self.focus_name,
        );
        if count > 1 {
            ui.label(subtle(format!("Сегментов потока в проекте  ·  {count}")));
            ui.checkbox(&mut a.alternative, "Отдельное название");
        }
        if ui
            .button(RichText::new("Проследить поток   F6").color(palette().accent))
            .clicked()
        {
            self.trace_arrow(id);
            return;
        }
        if a.stream >= 0 && ui.button("Состав потока…").clicked() {
            self.open_stream(id);
            return;
        }
        section(ui, "Подпись");
        let mut visible = !a.hidden;
        if ui.checkbox(&mut visible, "Показывать название").changed() {
            a.hidden = !visible;
        }
        ui.checkbox(&mut a.transparent, "Прозрачный фон");
        let automatic = self
            .canvas
            .geometry(&self.doc)
            .and_then(|paths| paths.iter().find(|p| p.id == id))
            .filter(|g| !a.leader && g.leader.is_some());
        let mut visible = a.leader || automatic.is_some();
        let mut at = automatic.and_then(|g| g.leader).unwrap_or(a.leader_at);
        if ui.checkbox(&mut visible, "Выноска").changed() {
            a.pin_caption();
            a.leader = visible;
            if let Some(g) = automatic {
                a.label = Some(g.label);
            }
            if a.leader && at == 0. {
                at = 0.5;
            }
            a.leader_at = at;
        }
        if visible
            && ui
                .add(
                    egui::Slider::new(&mut at, 0. ..=1.)
                        .show_value(false)
                        .text("Позиция"),
                )
                .changed()
        {
            a.pin_caption();
            a.leader = true;
            a.leader_at = at;
        }
        if (a.label.is_some() || a.leader) && ui.button("Автопозиция подписи").clicked()
        {
            a.reset_caption();
        }
        arrow_stroke(ui, &mut a);
        font(ui, &mut a.font, &mut a.color);
        ui.separator();
        let mut automatic_path = false;
        ui.horizontal_wrapped(|ui| {
            if ui.button("Автомаршрут").clicked() {
                automatic_path = true;
            }
            if ui.button("Развернуть").clicked() {
                a.reversed();
            }
        });
        if a != old {
            let result =
                self.doc
                    .edit_group("Свойства стрелки", property_group(ui), |p| {
                        if !a.alternative && old.alternative {
                            if let Some(other) = p
                                .models
                                .iter()
                                .flat_map(|m| m.pages.values())
                                .flat_map(|d| &d.arrows)
                                .find(|e| e.stream == a.stream && e.id != id && !e.alternative)
                            {
                                a.name.clone_from(&other.name);
                                a.derived = other.derived;
                            } else {
                                a.name = p.db.label(a.stream).into();
                            }
                        } else if a.name != old.name && !a.alternative && a.stream >= 0 {
                            a.derived = false;
                            p.rename_stream(a.stream, &a.name);
                        }
                        if a.alternative {
                            a.derived = false;
                        }
                        if a.name != old.name || a.font != old.font {
                            a.invalidate_caption();
                        }
                        *p.page_mut(sheet)
                            .unwrap()
                            .arrows
                            .iter_mut()
                            .find(|e| e.id == id)
                            .unwrap() = a;
                        Ok(())
                    });
            self.result(result);
        }
        if automatic_path {
            self.automatic_path(id);
        }
        section(ui, "Связи с листами");
        self.port_actions(ui, id);
    }
    fn note_props(&mut self, ui: &mut Ui, i: usize) {
        let Some(d) = self.doc.page() else { return };
        let Some(old) = d.notes.get(i) else { return };
        let mut note = old.clone();
        ui.heading("Надпись");
        caption(
            ui,
            &mut note.text,
            "Текст на листе",
            &mut self.focus_name,
            4,
        );
        coordinates(ui, &mut note.rect, d.area());
        font(ui, &mut note.font, &mut note.color);
        let id = d.id;
        if note != *old {
            let r = self.doc.edit_group("Надпись", property_group(ui), |p| {
                p.page_mut(id).unwrap().notes[i] = note;
                Ok(())
            });
            self.result(r);
        }
    }

    fn page_props(&mut self, ui: &mut Ui) {
        let Some(d) = self.doc.page() else { return };
        let m = self.doc.model().unwrap();
        let id = d.id;
        let root = m.root;
        let name = m.name.clone();
        let mut project = m.project.clone();
        let mut author = m.author.clone();
        let mut used = m.used_at.clone();
        let mut desc = m.description.clone();
        let mut prefix = m.letter.clone();
        let mut size = d.size.clone();
        let mut panels = d.panels();
        let mut status = d.status;
        let mut custom = d.other_status.clone();
        let mut page_author = d.author.clone();
        let mut notation = d.notation;
        ui.label(bold("Свойства модели", 17.));
        let rename = picker::icon_button(
            ui,
            egui::Button::new((picker::mark(), bold(&name, 14.)))
                .frame(false)
                .truncate()
                .min_size(vec2(ui.available_width(), 28.)),
            Glyph::Tree,
            false,
        )
        .on_hover_text(format!("{name} · Переименовать · F2"))
        .clicked();
        caption(ui, &mut project, "Проект", &mut false, 1);
        caption(ui, &mut author, "Автор", &mut false, 1);
        CollapsingHeader::new("Описание и нумерация").show(ui, |ui| {
            caption(ui, &mut used, "Используется в", &mut false, 1);
            caption(ui, &mut desc, "Описание", &mut false, 4);
            ui.horizontal(|ui| {
                ui.label("Префикс");
                ui.add(
                    TextEdit::singleline(&mut prefix)
                        .char_limit(4)
                        .desired_width(65.),
                );
            });
        });
        ui.separator();
        ui.label(bold("Лист", 15.));
        ui.label(subtle("Нотация"));
        ComboBox::from_id_salt("notation")
            .width(ui.available_width())
            .selected_text(notation.title())
            .choices(ui, crate::desktop::theme::Glyph::Tree, |ui| {
                for n in [Notation::Idef0, Notation::Dfd, Notation::Dfds] {
                    if n != Notation::Idef0 || d.blocks.iter().all(|b| b.process()) {
                        ui.selectable_value(&mut notation, n, n.title());
                    }
                }
            });
        ui.horizontal(|ui| {
            let half = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
            for title in ["Формат", "По ширине"] {
                ui.allocate_ui_with_layout(
                    vec2(half, 18.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(half);
                        ui.label(subtle(title));
                    },
                );
            }
        });
        ui.horizontal(|ui| {
            let half = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
            let old = d.size.split_once('x').map_or(d.size.as_str(), |(s, _)| s);
            let mut base = old;
            ComboBox::from_id_salt("size")
                .width(half)
                .selected_text(base)
                .truncate()
                .choices(ui, crate::desktop::theme::Glyph::Report, |ui| {
                    for n in ["A4", "A3"] {
                        ui.selectable_value(&mut base, n, n);
                    }
                })
                .response
                .on_hover_text("Формат листа");
            ComboBox::from_id_salt("panels")
                .width(half)
                .height(350.)
                .selected_text(format!("× {panels}"))
                .choices(ui, crate::desktop::theme::Glyph::Grid, |ui| {
                    for n in 1..=10 {
                        ui.selectable_value(&mut panels, n, format!("× {n}"));
                    }
                })
                .response
                .on_hover_text("Количество листов по горизонтали");
            if base != old || panels != d.panels() {
                size = if panels == 1 {
                    base.to_owned()
                } else {
                    format!("{base}x{panels}")
                };
            }
        });
        color(ui, "Цвет листа", &mut self.prefs.options.paper[0]);
        ui.separator();
        ui.label(subtle("Статус"));
        ComboBox::from_id_salt("status")
            .width(ui.available_width())
            .selected_text(model::STATUSES[status.clamp(0, 4) as usize])
            .choices(ui, crate::desktop::theme::Glyph::Check, |ui| {
                for (n, label) in model::STATUSES.iter().enumerate() {
                    ui.selectable_value(&mut status, n as i32, *label);
                }
            });
        if status == 4 {
            caption(ui, &mut custom, "Свой статус", &mut false, 1);
        }
        caption(ui, &mut page_author, "Автор листа", &mut false, 1);
        ui.separator();
        let edit_dates = inspector_action(ui, Glyph::Note, "Даты модели и листа…")
            .on_hover_text("Изменить даты создания и ревизии в рамке")
            .clicked();
        let mut edit_readers = None;
        let source = m.reader_source(d);
        let scope = if source.id == m.root {
            "проекта"
        } else {
            "листа"
        };
        ui.horizontal(|ui| {
            if picker::icon_button(
                ui,
                egui::Button::new((
                    picker::mark(),
                    format!("Читатели {scope}  ·  {}", source.readers.len()),
                ))
                .frame(false)
                .min_size(vec2(
                    ui.available_width() - ui.spacing().item_spacing.x - 32.,
                    28.,
                ))
                .truncate(),
                Glyph::Links,
                false,
            )
            .on_hover_text("Открыть все записи и даты чтения")
            .clicked()
            {
                edit_readers = Some(readers::Cell::List);
            }
            if ui.button("+").on_hover_text("Добавить читателя").clicked() {
                edit_readers = Some(readers::Cell::Add);
            }
        });
        let changed = project != m.project
            || author != m.author
            || used != m.used_at
            || desc != m.description
            || prefix != m.letter
            || size != d.size
            || status != d.status
            || custom != d.other_status
            || page_author != d.author
            || notation != d.notation;
        if changed {
            let resized = size != d.size;
            let mut fitted = false;
            let r = self
                .doc
                .edit_group("Свойства модели", property_group(ui), |p| {
                    let m = p.model_mut(root).unwrap();
                    m.author = author;
                    m.project = project;
                    m.used_at = used;
                    m.letter = prefix;
                    m.description = desc;
                    let d = m.pages.get_mut(&id).unwrap();
                    d.status = status;
                    d.other_status = custom;
                    d.author = page_author;
                    d.notation = notation;
                    if d.size != size {
                        fitted = d.resize_paper(&size);
                    }
                    Ok(())
                });
            if resized && r.is_ok() {
                self.canvas.fit();
                if fitted {
                    self.notify("Схема уменьшена, чтобы поместиться на листе. Ctrl+Z для отмены");
                }
            }
            self.result(r);
        }
        ui.separator();
        if notation == Notation::Dfds
            && let Some(change) = self.dfds_options(ui, None)
        {
            self.change_dfds(change);
        }
        if edit_dates {
            self.open_dates(None);
        }
        if let Some(cell) = edit_readers {
            self.open_readers(cell);
        }
        if rename {
            self.dialog = Some(Dialog::Organize(organize::Form::Rename { key: root, name }));
        }
        if inspector_action(ui, Glyph::Rows, "Таблица блоков").clicked() {
            self.open_model_table(root, -1);
        }
        if inspector_action(ui, Glyph::Check, "Проверить модель").clicked() {
            self.switch(View::Issues);
        }
        if self.doc.page().is_some_and(|p| !p.has_content()) {
            ui.add_space(6.);
            let key = self.prefs.tool_keys()[2].0.name();
            ui.label(subtle(format!("Начните с блока. Выберите прямоугольник на панели инструментов или нажмите {key} и щёлкните на листе.")));
        }
    }
    pub(super) fn properties(&mut self, ui: &mut Ui) {
        compact_corners(ui);
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 6.;
        let selected = self.doc.selected();
        ui.push_id((self.doc.page_id(), format!("{selected:?}")), |ui| {
            if self.doc.selection().len() > 1 {
                ui.heading(format!("Выбрано  ·  {}", self.doc.selection().len()));
                section(ui, "Выравнивание блоков");
                ui.horizontal_wrapped(|ui| {
                    for (axis, name) in [
                        (Alignment::Left, "Слева"),
                        (Alignment::CenterX, "По вертикали"),
                        (Alignment::Right, "Справа"),
                        (Alignment::Top, "Сверху"),
                        (Alignment::CenterY, "По горизонтали"),
                        (Alignment::Bottom, "Снизу"),
                        (Alignment::DistributeX, "Распределить по X"),
                        (Alignment::DistributeY, "По Y"),
                        (Alignment::Size, "Одинаковый размер"),
                    ] {
                        if ui.button(name).clicked() {
                            let r = self.doc.align(axis);
                            self.result(r);
                        }
                    }
                });
            } else {
                match selected {
                    Some(Selection::Block(id)) => self.block_props(ui, id),
                    Some(Selection::Arrow(id)) => self.arrow_props(ui, id),
                    Some(Selection::Note(i)) => self.note_props(ui, i),
                    None => self.page_props(ui),
                }
            }
            if selected.is_some() {
                ui.add_space(7.);
                ui.separator();
                ui.horizontal(|ui| {
                    if tool(ui, Glyph::Copy, "Дублировать  ·  Ctrl+D", false).clicked()
                    {
                        self.duplicate();
                    }
                    if tool(ui, Glyph::Remove, "Удалить  ·  Del", false).clicked() {
                        self.delete();
                    }
                    if ui.button("Снять выделение").clicked() {
                        self.doc.select(None);
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_coordinates_update_materialized_routes_and_reorder_once() {
        let project = Project::demo();
        let mut p = Project::from_rsf(&project.rsf().unwrap()).unwrap();
        let child = p.page(p.models[0].root).unwrap().blocks[0].id;
        let d = p.page_mut(child).unwrap();
        let mut b = d.blocks[0].clone();
        let id = b.id;
        let old = d.clone();
        let mut expected = old.clone();
        b.rect.w += 18.;
        b.rect.y += 28.;
        b.ink = 0xff9900;
        expected.place(id, b.rect);
        assert!(
            old.arrows
                .iter()
                .any(|a| a.ends().iter().any(|e| e.block() == Some(id)) && !a.points.is_empty())
        );
        replace_block(d, b, 0, 1);
        assert_eq!(d.blocks[1].id, id);
        assert_eq!(d.blocks[1].ink, 0xff9900);
        assert_eq!(d.block(id).unwrap().rect, expected.block(id).unwrap().rect);
        assert_ne!(d.arrows, old.arrows);
        assert_eq!(d.arrows, expected.arrows);
        for a in &d.arrows {
            let route = d.route(a);
            assert_eq!(route.first(), Some(&d.pos(a.a)));
            assert_eq!(route.last(), Some(&d.pos(a.b)));
        }
    }
}
