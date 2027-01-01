//! Choose a table path and its columns without writing XML or query syntax.
use super::*;
use crate::desktop::picker::OptionsMenu as _;
use report::{Column, QueryHints, Section, escape_name};

#[derive(Clone)]
struct Choice {
    level: usize,
    field: String,
    title: String,
}
pub(in crate::desktop) struct TablePicker {
    id: Id,
    revision: u64,
    levels: Vec<QueryHints>,
    active: usize,
    filter: String,
    chosen: Vec<Choice>,
    column: usize,
    error: String,
}

impl TablePicker {
    fn new(doc: &Session, id: Id) -> Result<Self> {
        let db = &doc.project().db;
        let t = db.report_template(id)?;
        let base = t
            .qualifier()
            .and_then(|q| db.qualifier(q))
            .context("Выберите базовый классификатор отчёта")?;
        let root = doc
            .project()
            .report_query_hints(&escape_name(base.get("QUALIFIER_NAME")))?;
        Ok(Self {
            id,
            revision: doc.revision(),
            levels: vec![root],
            active: 0,
            filter: String::new(),
            chosen: vec![],
            column: 0,
            error: String::new(),
        })
    }
    fn last(&self) -> &QueryHints {
        self.levels
            .last()
            .expect("таблица начинается с базового классификатора")
    }
    fn follow(&mut self, p: &Project, name: &str) -> Result<()> {
        anyhow::ensure!(
            self.last().next.iter().any(|s| s.name == name),
            "Связь больше недоступна"
        );
        let path = format!("{}.{}", self.last().path, escape_name(name));
        let next = p.report_query_hints(&path)?;
        self.levels.push(next);
        self.active = self.levels.len() - 1;
        self.filter.clear();
        Ok(())
    }
    fn back(&mut self) {
        if self.levels.len() > 1 {
            self.levels.pop();
            self.active = self.levels.len() - 1;
            self.chosen.retain(|v| v.level <= self.active);
            self.column = self.column.min(self.chosen.len().saturating_sub(1));
            self.filter.clear();
        }
    }
    fn selected(&self, field: &str) -> Option<usize> {
        self.chosen
            .iter()
            .position(|v| v.level == self.active && v.field == field)
    }
    fn toggle(&mut self, field: &str) {
        if let Some(i) = self.selected(field) {
            self.chosen.remove(i);
            self.column = self.column.saturating_sub(usize::from(i <= self.column));
        } else if self.levels[self.active].fields.iter().any(|f| f == field) {
            let title = if field == "Название" {
                self.levels[self.active].target.clone()
            } else {
                field.into()
            };
            self.column = self.chosen.len();
            self.chosen.push(Choice {
                level: self.active,
                field: field.to_owned(),
                title,
            });
        }
    }
    fn section(&self) -> Result<Section> {
        anyhow::ensure!(!self.chosen.is_empty(), "Отметьте хотя бы одно поле");
        let mut cols = Vec::with_capacity(self.chosen.len());
        for v in &self.chosen {
            let placeholder = self
                .levels
                .get(v.level)
                .context("Не найден источник столбца")?
                .placeholder(&v.field)?;
            cols.push(Column::new(v.title.trim(), placeholder));
        }
        Ok(Section::table(&self.last().path, cols))
    }
    fn apply(&self, doc: &mut Session) -> Result<usize> {
        anyhow::ensure!(
            doc.revision() == self.revision,
            "Проект изменился. Откройте подбор полей заново."
        );
        let section = self.section()?;
        doc.edit("Таблица по связям", |p| {
            let mut t = p.db.report_template(self.id)?;
            let index = t.sections.len();
            t.sections.push(section);
            let name = p.db.label(self.id).to_owned();
            p.set_report(self.id, &name, &t)?;
            Ok(index)
        })
    }

    fn header(&mut self, ui: &mut Ui, project: &Project) {
        let mut follow = None;
        ui.horizontal(|ui| {
            ui.heading("Таблица по связям");
            ui.add(egui::Label::new(subtle(project.db.label(self.id))).truncate());
        });
        ui.horizontal(|ui| {
            let back = ui.add_enabled(self.levels.len() > 1, egui::Button::new("Назад"));
            let count = self
                .chosen
                .iter()
                .filter(|v| v.level + 1 == self.levels.len())
                .count();
            if back
                .on_hover_text(format!("Убрать последний переход и его столбцы · {count}"))
                .clicked()
            {
                self.back();
            }
            ui.add_enabled_ui(!self.last().next.is_empty(), |ui| {
                ui.menu_button("+ Связь", |ui| {
                    ui.set_min_width(220.);
                    ui.set_max_width(415.);
                    ScrollArea::vertical()
                        .max_height(225.)
                        .id_salt("table-next")
                        .show(ui, |ui| {
                            for step in &self.last().next {
                                let extra = if step.extended { " · Tamus" } else { "" };
                                if ui
                                    .button(format!("{} → {}{extra}", step.name, step.target))
                                    .clicked()
                                {
                                    follow = Some(step.name.clone());
                                    ui.close();
                                }
                            }
                        });
                });
            });
            let path = self
                .last()
                .steps
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>()
                .join(" → ");
            ui.add(egui::Label::new(&path).truncate())
                .on_hover_text(&self.last().path);
        });
        if let Some(name) = follow {
            self.error = self
                .follow(project, &name)
                .err()
                .map(|e| format!("{e:#}"))
                .unwrap_or_default();
        }
        if self.last().extended() {
            ui.colored_label(palette().amber,"В запросе есть связь, доступная только в Tamus. Для Java Ramus используйте матрицу.");
        } else if self.last().uses_owners() {
            ui.label(subtle("Для Java Ramus проверьте ручные назначения в «Модель → Разделы проекта → Ответственные по механизмам»."));
        } else {
            ui.label(subtle("Добавьте связь, чтобы выбрать поля из другого списка. Можно брать поля на каждом шаге."));
        }
        ui.separator();
    }
    fn fields(&mut self, ui: &mut Ui, height: f32) {
        let mut level = self.active;
        ui.horizontal(|ui| {
            ui.label(bold("Поля", 14.));
            ComboBox::from_id_salt("picker-level")
                .width((ui.available_width() - 12.).max(105.))
                .truncate()
                .selected_text(format!(
                    "{} · {}",
                    self.active + 1,
                    self.levels[self.active].target
                ))
                .choices(ui, crate::desktop::theme::Glyph::Rows, |ui| {
                    for (n, item) in self.levels.iter().enumerate() {
                        ui.selectable_value(&mut level, n, format!("{} · {}", n + 1, item.target));
                    }
                });
        });
        if self.active != level {
            self.active = level;
            self.filter.clear();
        }
        ui.add(
            TextEdit::singleline(&mut self.filter)
                .desired_width(f32::INFINITY)
                .hint_text("Найти поле"),
        );
        let query = self.filter.trim().to_lowercase();
        let fields = self.levels[self.active]
            .fields
            .iter()
            .filter(|f| query.is_empty() || f.to_lowercase().contains(&query))
            .collect::<Vec<_>>();
        let mut toggle = None;
        ScrollArea::vertical()
            .id_salt(("fields", self.active))
            .auto_shrink([false, false])
            .max_height(height)
            .show_rows(ui, 25., fields.len(), |ui, range| {
                for n in range {
                    let field = fields[n];
                    let mut selected = self.selected(field).is_some();
                    ui.horizontal(|ui| {
                        let clicked = ui.checkbox(&mut selected, "").clicked();
                        let name = ui.add(
                            egui::Label::new(field.as_str())
                                .truncate()
                                .sense(egui::Sense::click()),
                        );
                        if clicked
                            || name
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                        {
                            toggle = Some(field.clone());
                        }
                    });
                }
            });
        if let Some(f) = toggle {
            self.toggle(&f);
        }
    }
    fn columns(&mut self, ui: &mut Ui, height: f32) {
        ui.horizontal(|ui| {
            ui.label(bold(format!("Столбцы · {}", self.chosen.len()), 14.));
            if ui
                .add_enabled(self.column > 0, egui::Button::new("Выше"))
                .clicked()
            {
                self.chosen.swap(self.column, self.column - 1);
                self.column -= 1;
            }
            if ui
                .add_enabled(
                    self.column + 1 < self.chosen.len(),
                    egui::Button::new("Ниже"),
                )
                .clicked()
            {
                self.chosen.swap(self.column, self.column + 1);
                self.column += 1;
            }
            if ui
                .add_enabled(!self.chosen.is_empty(), egui::Button::new("Убрать"))
                .clicked()
            {
                self.chosen.remove(self.column);
                self.column = self.column.min(self.chosen.len().saturating_sub(1));
            }
        });
        if self.chosen.is_empty() {
            ui.label(subtle("Отметьте поля слева. Здесь можно будет задать порядок и изменить заголовок каждого столбца."));
            return;
        }
        ui.add(
            TextEdit::singleline(&mut self.chosen[self.column].title)
                .id_salt(("picker-title", self.column))
                .desired_width(f32::INFINITY)
                .hint_text("Заголовок столбца"),
        );
        ScrollArea::vertical()
            .id_salt("table-fields")
            .auto_shrink([false, false])
            .max_height(height)
            .show_rows(ui, 25., self.chosen.len(), |ui, range| {
                for n in range {
                    let c = &self.chosen[n];
                    let label =
                        format!("{}  {}  ·  {}", n + 1, self.levels[c.level].target, c.field);
                    if ui
                        .add(egui::Button::selectable(n == self.column, &label).truncate())
                        .on_hover_text(&c.title)
                        .clicked()
                    {
                        self.column = n;
                    }
                }
            });
    }
}
impl Editor {
    pub(super) fn pick_report_table(&mut self) {
        if let Some(picker) = self.result(TablePicker::new(&self.doc, self.report.id)) {
            self.dialog = Some(Dialog::ReportTable(Box::new(picker)));
        }
    }
    pub(in crate::desktop) fn report_table_dialog(
        &mut self,
        ui: &mut Ui,
        picker: &mut TablePicker,
    ) -> bool {
        let size = ui.ctx().screen_rect().size();
        ui.set_width((size.x - 85.).clamp(530., 920.));
        picker.header(ui, self.project());
        ui.columns(2, |cols| {
            let height = (size.y - 355.).clamp(95., 428.);
            picker.fields(&mut cols[0], height);
            picker.columns(&mut cols[1], height);
        });
        ui.separator();
        if !picker.error.is_empty() {
            ui.colored_label(palette().danger, &picker.error);
        }
        let mut keep = true;
        ui.horizontal_wrapped(|ui| {
            let enabled = !picker.chosen.is_empty();
            if ui
                .add_enabled_ui(enabled, |ui| primary(ui, "Добавить таблицу").clicked())
                .inner
                || (enabled
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter)))
            {
                match picker.apply(&mut self.doc) {
                    Ok(section) => {
                        self.report.section = section;
                        self.report.column = 0;
                        self.report.clear();
                        self.notify("Таблица добавлена");
                        keep = false;
                    }
                    Err(e) => picker.error = format!("{e:#}"),
                }
            }
            if ui.button("Отмена").clicked() {
                keep = false;
            }
            ui.label(subtle(guide::shortcut("Ctrl+Enter")));
        });
        keep
    }
}

#[derive(Default)]
pub(super) struct HintCache {
    entry: Option<(u64, String, std::result::Result<QueryHints, String>)>,
}
impl HintCache {
    pub(super) fn resolve(
        &mut self,
        doc: &Session,
        raw: &str,
    ) -> std::result::Result<&QueryHints, &str> {
        if self
            .entry
            .as_ref()
            .is_none_or(|(rev, old, _)| *rev != doc.revision() || old != raw)
        {
            self.entry = Some((
                doc.revision(),
                raw.to_owned(),
                doc.project()
                    .report_query_hints(raw)
                    .map_err(|e| format!("{e:#}")),
            ));
        }
        self.entry
            .as_ref()
            .unwrap()
            .2
            .as_ref()
            .map_err(String::as_str)
    }
}

#[cfg(feature = "screenshot")]
impl Editor {
    pub(in crate::desktop) fn test_table_picker(&mut self) {
        self.switch(View::Reports);
        let id = self.project().db.reports().first().unwrap().id;
        self.report.select(id, Tab::Form);
        let mut picker = TablePicker::new(&self.doc, id).unwrap();
        picker.toggle("Название");
        if let Some(step) = picker.last().next.first().cloned() {
            picker.follow(self.project(), &step.name).unwrap();
            picker.toggle("Название");
            if let Some(name) = picker.last().fields.get(4).cloned() {
                picker.toggle(&name);
            }
        }
        self.dialog = Some(Dialog::ReportTable(Box::new(picker)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> (Editor, Id) {
        let mut p = Project::demo();
        let a = p.add_catalog("Этапы").unwrap();
        let b = p.add_catalog("Участники").unwrap();
        let x = p.add_item(a, -1, "Расчёт").unwrap();
        let y = p.add_item(b, -1, "Инженер").unwrap();
        let rate = p.add_column(b, "Ставка", "Long", -1).unwrap();
        p.db.set_cell(y, rate, "370").unwrap();
        let link = p.add_column(a, "Выполняют", "ElementList", b).unwrap();
        p.db.link(link, x, y, Some("R")).unwrap();
        let template = p.standard_report(a).unwrap();
        let id = p.add_report(-1, "Команда", &template).unwrap();
        let mut editor = Editor::new(Preferences::default());
        editor.doc = Session::new(p, true);
        editor.switch(View::Reports);
        editor.report.select(id, Tab::Form);
        (editor, id)
    }

    #[test]
    fn new_linked_table_preserves_earlier_sections_and_round_trips_in_one_undo() {
        let (mut ed, id) = sample();
        let before = ed.project().rsf().unwrap();
        let template = ed.project().db.report_template(id).unwrap();
        let mut picker = TablePicker::new(&ed.doc, id).unwrap();
        picker.toggle("Название");
        picker.follow(ed.project(), "Выполняют").unwrap();
        picker.toggle("Название");
        picker.toggle("Ставка");
        picker.chosen[2].title = "Рублей в час".to_string();
        picker.chosen.swap(1, 2);
        assert_eq!(ed.project().rsf().unwrap(), before);
        let section = picker.apply(&mut ed.doc).unwrap();
        assert_eq!(section, template.sections.len());
        let next = ed.project().rsf().unwrap();
        let copy = Project::from_rsf(&next).unwrap();
        let doc = copy.generate_report(id, &[]).unwrap();
        let report::Block::Table(table) = doc.blocks.last().unwrap() else {
            panic!()
        };
        assert_eq!(table.rows, [["Расчёт", "370", "Инженер"]]);
        assert!(doc.html().contains("Рублей в час"));
        let after = copy.db.report_template(id).unwrap();
        assert_eq!(after.sections[..section], template.sections);
        assert!(picker.apply(&mut ed.doc).is_err());
        ed.history(false);
        assert_eq!(ed.project().rsf().unwrap(), before);
        ed.history(true);
        assert_eq!(ed.project().rsf().unwrap(), next);
    }

    #[test]
    fn back_only_discards_columns_from_the_removed_step_and_cancel_is_safe() {
        let (mut ed, id) = sample();
        let mut picker = TablePicker::new(&ed.doc, id).unwrap();
        assert!(picker.apply(&mut ed.doc).is_err());
        picker.toggle("Название");
        picker.follow(ed.project(), "Выполняют").unwrap();
        picker.toggle("Ставка");
        picker.active = 0;
        picker.toggle("Код");
        picker.back();
        assert_eq!(picker.chosen.len(), 2);
        assert!(picker.column < picker.chosen.len());
        assert_eq!(picker.last().target, "Этапы");
        assert!(picker.follow(ed.project(), "Нет связи").is_err());
        assert!(!ed.doc.dirty());
        assert!(ed.doc.can_undo().is_none());
    }
    #[test]
    fn chooser_fits_a_small_dark_and_light_window() {
        for dark in [false, true] {
            let (mut ed, id) = sample();
            let ctx = Context::default();
            theme::install(&ctx);
            ed.prefs.dark = dark;
            let mut picker = TablePicker::new(&ed.doc, id).unwrap();
            picker.follow(ed.project(), "Выполняют").unwrap();
            picker.toggle("Ставка");
            for _ in 0..3 {
                let _ =
                    ctx.run(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                vec2(820., 560.),
                            )),
                            ..Default::default()
                        },
                        |ctx| {
                            let modal = crate::desktop::theme::dialog_surface(ctx, "pick".into())
                                .show(ctx, |ui| {
                                    ui.spacing_mut().item_spacing.y = 9.;
                                    ed.report_table_dialog(ui, &mut picker)
                                });
                            assert!(modal.inner);
                            assert!(
                                modal.response.rect.height() < 560.,
                                "{:?}",
                                modal.response.rect
                            );
                            assert!(
                                modal.response.rect.width() < 820.,
                                "{:?}",
                                modal.response.rect
                            );
                        },
                    );
            }
        }
    }
}
