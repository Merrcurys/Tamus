//! Paste a spreadsheet column or a list of names into the current sheet.
//! All changes stay in this dialog until the user accepts the preview.
use super::*;
use crate::desktop::picker::OptionsMenu as _;
use egui::{Align, Align2, Layout as UiLayout, ScrollArea, Sense};
use tamus::decomposition::{Layout, MAX, Order};

#[derive(Default)]
struct Table {
    rows: Vec<Vec<String>>,
    width: usize,
}

impl Table {
    fn parse(source: &str) -> Result<Self> {
        ensure!(
            source.len() <= 256 * 1024,
            "Скопируйте меньшую таблицу, до 256 КБ"
        );
        let mut table = Self::default();
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(b'\t')
            .has_headers(false)
            .flexible(true)
            .quoting(source.contains('\t'))
            .from_reader(source.as_bytes());
        for record in reader.records() {
            let row = record?
                .iter()
                .map(|s| s.trim().to_owned())
                .collect::<Vec<_>>();
            if row.iter().all(String::is_empty) {
                continue;
            }
            table.width = table.width.max(row.len());
            ensure!(table.width <= 256, "Выберите только нужные столбцы");
            table.rows.push(row);
        }
        Ok(table)
    }
    fn header(&self) -> Option<usize> {
        if self.rows.len() < 2 || self.width < 2 {
            return None;
        }
        self.rows.first()?.iter().position(|name| {
            matches!(
                name.to_lowercase().as_str(),
                "наименование"
                    | "название"
                    | "процесс"
                    | "название процесса"
                    | "наименование процесса"
                    | "операция"
                    | "работа"
                    | "process"
                    | "process name"
                    | "name"
            )
        })
    }
    fn values(&self, column: Option<usize>, skip: bool) -> Result<Vec<String>> {
        let values = self
            .rows
            .iter()
            .skip(usize::from(skip))
            .flat_map(|row| row.iter().enumerate())
            .filter(|(index, name)| column.is_none_or(|i| i == *index) && !name.is_empty())
            .map(|(_, name)| name.clone())
            .take(MAX + 1)
            .collect::<Vec<_>>();
        ensure!(!values.is_empty(), "Введите хотя бы одно название");
        ensure!(values.len() <= MAX, "Можно добавить до {MAX} блоков за раз");
        Ok(values)
    }
    fn column_title(&self, i: usize, skip: bool) -> String {
        let name = self
            .rows
            .first()
            .and_then(|r| r.get(i))
            .filter(|n| skip && !n.is_empty());
        if let Some(name) = name {
            format!("{} · {}", i + 1, name.chars().take(17).collect::<String>())
        } else {
            format!("Столбец {}", i + 1)
        }
    }
}

struct Plan {
    key: (u64, usize, Layout, Order),
    boxes: Result<Vec<Rect>>,
    routes: Vec<Vec<Point>>,
}

pub(super) struct Form {
    page: Id,
    source: String,
    table: Result<Table>,
    skip: bool,
    column: Option<usize>,
    layout: Layout,
    order: Order,
    plan: Option<Plan>,
    focus: bool,
    source_view: bool,
    hovered: Option<usize>,
    paste_until: Option<f64>,
}

impl Form {
    fn new(page: Id, source: String) -> Self {
        let table = Table::parse(&source);
        let column = table.as_ref().ok().and_then(Table::header);
        Self {
            page,
            focus: source.is_empty(),
            source_view: source.is_empty(),
            hovered: None,
            paste_until: None,
            source,
            table,
            skip: column.is_some(),
            column,
            layout: Layout::Grid,
            order: Order::default(),
            plan: None,
        }
    }

    fn input(&mut self, ui: &mut Ui, w: f32, h: f32) {
        ui.set_width(w);
        self.hovered = None;
        let requested = self
            .paste_until
            .is_some_and(|at| ui.input(|i| i.time <= at));
        if (requested || !self.source_view)
            && let Some(text) = ui.input_mut(|input| {
                let index = input
                    .events
                    .iter()
                    .position(|event| matches!(event, egui::Event::Paste(_)))?;
                if let egui::Event::Paste(value) = input.events.remove(index) {
                    Some(value)
                } else {
                    None
                }
            })
        {
            *self = Self {
                layout: self.layout,
                order: self.order,
                ..Self::new(self.page, text)
            };
        }
        let values = self
            .table
            .as_ref()
            .ok()
            .and_then(|table| table.values(self.column, self.skip).ok());
        ui.horizontal(|ui| {
            if ui.selectable_label(!self.source_view, "Список").clicked() {
                self.source_view = false;
            }
            if ui.selectable_label(self.source_view, "Текст").clicked() {
                self.source_view = true;
                self.focus = true;
            }
            if ui
                .button("Вставить")
                .on_hover_text("Заменить содержимое текстом из буфера обмена")
                .clicked()
            {
                self.paste_until = Some(ui.input(|i| i.time + 1.5));
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
        });
        let height = h - 115.;
        let mut changed = false;
        ScrollArea::vertical()
            .id_salt(("batch-names", self.source_view))
            .auto_shrink([false, false])
            .max_height(height)
            .show(ui, |ui| {
                if !self.source_view {
                    if let Some(names) = &values {
                        ui.spacing_mut().item_spacing.y = 4.;
                        for (i, name) in names.iter().enumerate() {
                            let (area, r) = ui.allocate_exact_size(
                                vec2(ui.available_width() - 5., 27.),
                                Sense::hover(),
                            );
                            let active = r.hovered();
                            if active {
                                self.hovered = Some(i);
                            }
                            let pen = ui.painter();
                            pen.rect_filled(
                                area,
                                4.,
                                if active {
                                    palette().select
                                } else {
                                    palette().base
                                },
                            );
                            pen.text(
                                pos2(area.left() + 16., area.center().y),
                                Align2::CENTER_CENTER,
                                (i + 1).to_string(),
                                bold_font(13.),
                                palette().accent,
                            );
                            label_at(
                                ui,
                                pos2(area.left() + 35., area.center().y),
                                area.right() - 5.,
                                &name.replace(['\n', '\r', '\t'], " "),
                                13.,
                                false,
                                palette().ink,
                            );
                            r.on_hover_text(name);
                        }
                    } else {
                        ui.label(subtle("Выберите столбец или исправьте исходный текст."));
                    }
                    return;
                }
                let response = ui.add(
                    egui::TextEdit::multiline(&mut self.source)
                        .desired_width(w - 22.)
                        .desired_rows(5)
                        .min_size(vec2(w - 22., height - 10.))
                        .hint_text("По одному процессу на строку\nили вставьте таблицу из Excel"),
                );
                if self.focus {
                    response.request_focus();
                    self.focus = false;
                }
                changed = response.changed();
            });
        if changed {
            let empty = self
                .table
                .as_ref()
                .is_ok_and(|t| t.rows.is_empty() || t.width < 2);
            self.table = Table::parse(&self.source);
            if let Ok(table) = &self.table
                && (empty || self.column.is_some_and(|i| i >= table.width))
            {
                self.column = table.header();
                self.skip = self.column.is_some();
            }
        }
        if let Ok(table) = &self.table {
            if table.width > 1 {
                egui::ComboBox::from_id_salt("batch-column")
                    .width(w - 10.)
                    .selected_text(
                        self.column.map_or_else(
                            || "Все ячейки".into(),
                            |i| table.column_title(i, self.skip),
                        ),
                    )
                    .choices(ui, crate::desktop::theme::Glyph::Inspect, |ui| {
                        ui.selectable_value(&mut self.column, None, "Все ячейки");
                        for i in 0..table.width {
                            ui.selectable_value(
                                &mut self.column,
                                Some(i),
                                table.column_title(i, self.skip),
                            );
                        }
                    });
            }
            ui.checkbox(&mut self.skip, "Пропустить заголовок");
        }
    }

    fn preview(&mut self, ui: &mut Ui, page: &Page, rev: u64, h: f32) -> Result<Vec<String>> {
        let names = self
            .table
            .as_ref()
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .values(self.column, self.skip)?;
        let key = (rev, names.len(), self.layout, self.order);
        if self.plan.as_ref().is_none_or(|plan| plan.key != key) {
            let boxes = page.plan_processes(names.len(), self.layout, self.order);
            let routes = boxes
                .as_ref()
                .map(|rects| page.routes_with_processes(rects))
                .unwrap_or_default();
            self.plan = Some(Plan { key, boxes, routes });
        }
        let boxes = self
            .plan
            .as_ref()
            .unwrap()
            .boxes
            .as_ref()
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        let area = page.area();
        let scale = ((r.width() - 20.) / area.w as f32).min((r.height() - 20.) / area.h as f32);
        let size = vec2(area.w as f32, area.h as f32) * scale;
        let sheet = egui::Rect::from_center_size(r.center(), size);
        let pos = |p: Point| sheet.min + vec2(p.x as f32, p.y as f32) * scale;
        let rect = |b: Rect| egui::Rect::from_min_max(pos(b.min()), pos(b.max()));
        let p = ui.painter_at(r);
        p.rect_filled(r, 7., palette().board);
        p.rect_filled(sheet, 1., palette().paper);
        for route in &self.plan.as_ref().unwrap().routes {
            let points = route.iter().map(|&q| pos(q)).collect::<Vec<_>>();
            let line = palette().muted.gamma_multiply(0.8);
            for pair in points.windows(2) {
                p.line_segment([pair[0], pair[1]], Stroke::new(1_f32, line));
            }
            if let [.., from, to] = points.as_slice() {
                let delta = *to - *from;
                let tip = delta.normalized() * delta.length().min(5.);
                let wing = vec2(-tip.y, tip.x) * 0.46;
                p.add(egui::Shape::convex_polygon(
                    vec![*to, *to - tip + wing, *to - tip - wing],
                    line,
                    Stroke::NONE,
                ));
            }
        }
        for b in &page.blocks {
            p.rect(
                rect(b.rect),
                1.,
                palette().base,
                Stroke::new(1_f32, palette().muted),
                StrokeKind::Inside,
            );
        }
        for n in &page.notes {
            p.rect_filled(rect(n.rect), 1., palette().base);
        }
        for (i, &bounds) in boxes.iter().enumerate() {
            let b = rect(bounds);
            let resp = ui.interact(b, ui.id().with(("process-slot", i)), Sense::hover());
            let over = resp.hovered() || self.hovered == Some(i);
            resp.on_hover_text(&names[i]);
            p.rect(
                b,
                2.,
                if over {
                    palette().accent
                } else {
                    palette().select
                },
                Stroke::new(1.2_f32, palette().accent),
                StrokeKind::Inside,
            );
            let label = if b.width() > 78. && names[i].chars().count() as f32 * 7. + 8. < b.width()
            {
                names[i].clone()
            } else {
                (i + 1).to_string()
            };
            p.with_clip_rect(b).text(
                b.center(),
                Align2::CENTER_CENTER,
                label,
                bold_font(12.),
                if over {
                    palette().paper
                } else {
                    palette().accent
                },
            );
        }
        Ok(names)
    }
}

impl Editor {
    pub(super) fn open_processes(&mut self, source: String) {
        if source.len() > 256 * 1024 {
            self.dialog=Some(Dialog::Error("В буфере большой текст. Выберите до 20 названий или один столбец размером до 256 КБ.".into()));
            return;
        }
        if self.doc.page().is_none() {
            return;
        }
        self.switch(View::Diagram);
        self.dialog = Some(Dialog::Processes(Box::new(Form::new(
            self.doc.page_id(),
            source,
        ))));
    }

    pub(super) fn process_dialog(&mut self, ui: &mut Ui, f: &mut Form) -> bool {
        if self.doc.page_id() != f.page {
            return false;
        }
        let Some(page) = self.doc.page() else {
            return false;
        };
        let shortcut =
            ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, Key::Enter));
        let w = (ui.ctx().screen_rect().width() - 77.).clamp(602., 864.);
        let h = (ui.ctx().screen_rect().height() - 248.).clamp(216., 338.);
        ui.set_width(w);
        ui.horizontal(|ui| {
            ui.heading("Процессы из списка");
            ui.add(egui::Label::new(subtle("Добавление на текущий лист")).truncate());
        });
        ui.horizontal(|ui| {
            ui.label("Расположение");
            for mode in [Layout::Grid, Layout::Stairs] {
                ui.selectable_value(&mut f.layout, mode, mode.title());
            }
            if f.layout == Layout::Grid
                || f.table
                    .as_ref()
                    .ok()
                    .and_then(|t| t.values(f.column, f.skip).ok())
                    .is_some_and(|v| v.len() > 6)
            {
                ui.add_space(10.);
                egui::ComboBox::from_id_salt("batch-order")
                    .width(134.)
                    .selected_text(f.order.title())
                    .choices(ui, crate::desktop::theme::Glyph::Grid, |ui| {
                        for mode in [Order::Columns, Order::Rows] {
                            ui.selectable_value(&mut f.order, mode, mode.title());
                        }
                    });
            }
        });
        ui.separator();
        let left = (w * 0.4).max(266.);
        let values = ui
            .horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(left, h), UiLayout::top_down(Align::Min), |ui| {
                    f.input(ui, left, h)
                });
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), h),
                    UiLayout::top_down(Align::Min),
                    |ui| match f.preview(ui, page, self.doc.revision(), h) {
                        Ok(names) => Some(names),
                        Err(e) => {
                            ui.vertical_centered(|ui| {
                                ui.add_space((h - 56.) / 2.);
                                ui.label(RichText::new(e.to_string()).color(
                                    if f.source.is_empty() {
                                        palette().muted
                                    } else {
                                        palette().amber
                                    },
                                ));
                            });
                            None
                        }
                    },
                )
                .inner
            })
            .inner;
        ui.separator();
        let mut add = false;
        let mut cancel = false;
        ui.horizontal(|ui| {
            if let Some(names) = &values {
                ui.label(bold(format!("Добавится · {}", names.len()), 14.).color(palette().accent));
                let total = page.blocks.len() + names.len();
                if page.notation == Notation::Idef0
                    && self.doc.model().is_some_and(|m| m.root == page.id)
                    && total > 1
                {
                    ui.label(
                        RichText::new("Для A-0 нужен один блок")
                            .size(12.5)
                            .color(palette().amber),
                    );
                } else if page.notation == Notation::Idef0 && total > 6 {
                    ui.label(
                        RichText::new(format!("Всего {total} · Обычно 3–6"))
                            .size(12.5)
                            .color(palette().amber),
                    );
                } else {
                    ui.label(subtle(format!("Всего на листе · {total}")));
                }
            } else {
                ui.label(subtle(format!("До {MAX} процессов за раз")));
            }
            ui.with_layout(UiLayout::right_to_left(Align::Center), |ui| {
                add = ui
                    .add_enabled_ui(values.is_some(), |ui| primary(ui, "Добавить"))
                    .inner
                    .clicked();
                cancel = ui.button("Отмена").clicked();
            });
        });
        if cancel {
            return false;
        }

        if (add || shortcut)
            && let Some(names) = values
        {
            let r = self.doc.edit("Процессы из списка", |p| {
                let ids = p.insert_processes(f.page, &names, f.layout, f.order)?;
                self.prefs.options.new_blocks(p, f.page, &ids);
                Ok(ids)
            });
            if let Some(ids) = self.result(r) {
                self.doc
                    .select_many(ids.into_iter().map(Selection::Block).collect());
                self.canvas.select_tool(Tool::Select);
                self.canvas.fit();
                self.notify(format!("Добавлено блоков · {}", names.len()));
            }
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn choose_a_named_column_handle_multiline_cells_and_switch_back_to_all_cells() {
        let f=Form::new(1,"№\tНазвание процесса\tОтветственный\r\n1\tПринять заказ\tОтдел\r\n2\t\"Оформить\nакт\"\tФилиал\r\n3\t\t\r\n".into());
        assert_eq!(f.column, Some(1));
        assert!(f.skip);
        let table = f.table.unwrap();
        assert_eq!(
            table.values(f.column, true).unwrap(),
            ["Принять заказ", "Оформить\nакт"]
        );
        assert_eq!(table.values(Some(0), true).unwrap(), ["1", "2", "3"]);
        assert_eq!(table.values(None, true).unwrap().len(), 7);
    }

    #[test]
    fn preserve_plain_quotes_and_refuse_to_truncate_large_inputs_silently() {
        let t = Table::parse("  \"Готово\"  \n\nОплата\r\n  ").unwrap();
        assert_eq!(t.values(None, false).unwrap(), ["\"Готово\"", "Оплата"]);
        assert!(Table::parse("").unwrap().values(None, false).is_err());
        assert!(
            Table::parse(&"Принять\n".repeat(MAX + 1))
                .unwrap()
                .values(None, false)
                .is_err()
        );
        assert!(Table::parse(&"а".repeat(262145)).is_err());
    }
}
