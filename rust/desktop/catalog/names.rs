//! Preview name changes on the classifier, not on the currently filtered
//! subset. References keep their IDs and explicitly selected captions.
use super::*;
use egui::Label;
use tamus::catalog::NamePlan;

pub(in crate::desktop) struct Draft {
    q: Id,
    revision: u64,
    title: String,
    choices: Vec<(Id, String)>,
    field: Id,
    plan: Result<NamePlan, String>,
    fill: bool,
    missing_only: bool,
    missing_indices: Vec<usize>,
    error: String,
}

impl Draft {
    fn new(doc: &Session, q: Id) -> Result<Self> {
        let p = doc.project();
        let db = &p.db;
        let owner = db.qualifier(q).context("Не найден классификатор")?;
        let title = owner.get("QUALIFIER_NAME").to_string();
        let mut field = owner.id("ATTRIBUTE_FOR_NAME");
        let choices = db
            .name_fields(q)
            .into_iter()
            .map(|r| {
                let label = r.get("ATTRIBUTE_NAME");
                let id = r.attr();
                let mark = if id == field {
                    "   ·   сейчас"
                } else {
                    ""
                };
                (id, format!("{label}   #{id}{mark}"))
            })
            .collect::<Vec<_>>();
        ensure!(!choices.is_empty(), "Сначала добавьте текстовое поле");
        if !choices.iter().any(|r| r.0 == field) {
            field = choices[0].0;
        }
        let mut d = Self {
            q,
            revision: doc.revision(),
            title,
            choices,
            field,
            plan: Err(String::new()),
            fill: false,
            missing_only: false,
            missing_indices: Vec::new(),
            error: String::new(),
        };
        d.update(p);
        Ok(d)
    }
    fn update(&mut self, p: &Project) {
        self.plan = p
            .plan_catalog_name(self.q, self.field)
            .map_err(|e| format!("{e:#}"));
        self.fill = false;
        self.error.clear();
        self.missing_only = false;
        self.missing_indices.clear();
        if let Ok(plan) = &self.plan {
            self.missing_indices.extend(
                plan.rows
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.empty)
                    .map(|(i, _)| i),
            );
        }
    }
    fn enabled(&self) -> bool {
        self.plan.as_ref().is_ok_and(|plan| {
            if plan.previous == self.field {
                return plan.repairs > 0;
            }
            plan.missing == 0 || self.fill
        })
    }
    fn apply(&self, doc: &mut Session) -> Result<()> {
        ensure!(
            self.revision == doc.revision(),
            "Проект изменился. Откройте настройки заново."
        );
        ensure!(
            self.enabled(),
            "Выберите другое поле или проверьте пустые названия."
        );
        let label = if self.plan.as_ref().is_ok_and(|p| p.previous == self.field) {
            "Восстановление связей названия"
        } else {
            "Изменение поля названия"
        };
        doc.edit(label, |p| {
            p.set_catalog_name_field(self.q, self.field, self.fill)
        })
    }
    fn table(&self, ui: &mut Ui, plan: &NamePlan, height: f32) {
        let p = palette();
        let w = ui.available_width();
        let mid = (w + 50.) * 0.5;
        let (r, _) = ui.allocate_exact_size(vec2(w, 24.), egui::Sense::hover());
        for (x, name) in [(7., "№"), (70., "Сейчас"), (mid + 5., "После применения")]
        {
            label_at(
                ui,
                r.left_center() + vec2(x, 0.),
                r.right() - 6.,
                name,
                13.,
                true,
                p.muted,
            );
        }
        let count = if self.missing_only {
            self.missing_indices.len()
        } else {
            plan.rows.len()
        };
        if count == 0 {
            ui.label(subtle("В классификаторе пока нет записей."));
            return;
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            ScrollArea::vertical()
                .id_salt(("label-preview", self.q, self.field, self.missing_only))
                .max_height(height)
                .auto_shrink([false, false])
                .show_rows(ui, 32., count, |ui, range| {
                    for i in range {
                        let n = if self.missing_only {
                            self.missing_indices[i]
                        } else {
                            i
                        };
                        let row = &plan.rows[n];
                        let missing = row.empty && plan.previous != self.field;
                        let changed = !row.empty && row.after != row.before;
                        let after = if missing && !self.fill {
                            "Пусто"
                        } else if row.empty {
                            &row.before
                        } else {
                            &row.after
                        };
                        let (r, response) = ui.allocate_exact_size(
                            vec2(ui.available_width() - 2., 32.),
                            egui::Sense::hover(),
                        );
                        let fill = if response.hovered() {
                            p.select
                        } else if i % 2 == 0 {
                            p.base
                        } else {
                            p.paper
                        };
                        ui.painter().rect_filled(r, 3., fill);
                        label_at(
                            ui,
                            r.left_center() + vec2(7., 0.),
                            r.left() + 66.,
                            &format!("#{}", row.id),
                            12.,
                            false,
                            p.muted,
                        );
                        label_at(
                            ui,
                            r.left_center() + vec2(70., 0.),
                            r.left() + mid - 8.,
                            &row.before,
                            14.,
                            false,
                            p.ink,
                        );
                        let color = if missing && !self.fill {
                            p.danger
                        } else if missing {
                            p.amber
                        } else if changed {
                            p.accent
                        } else {
                            p.ink
                        };
                        label_at(
                            ui,
                            r.left_center() + vec2(mid + 5., 0.),
                            r.right() - 6.,
                            after,
                            14.,
                            changed || missing,
                            color,
                        );
                        response
                            .on_hover_text(format!("#{}   ·   {}\n{}", row.id, row.before, after));
                    }
                });
        });
    }
}
impl Editor {
    pub(in crate::desktop) fn open_catalog_names(&mut self, q: Id) {
        let form = Draft::new(&self.doc, q);
        if let Some(form) = self.result(form) {
            self.dialog = Some(Dialog::Names(Box::new(form)));
        }
    }
    pub(in crate::desktop) fn catalog_names_dialog(&mut self, ui: &mut Ui, d: &mut Draft) -> bool {
        let size = ui.ctx().screen_rect().size();
        let w = (size.x - 110.).clamp(440., 765.);
        ui.set_width(w);
        ui.spacing_mut().item_spacing = vec2(7., 7.);
        ui.horizontal(|ui| {
            ui.heading("Названия записей");
            ui.add(Label::new(subtle(&d.title)).truncate())
                .on_hover_text(&d.title);
        });
        ui.horizontal(|ui| {
            ui.label("Поле названия");
            if combo(
                ui,
                "attr-for-name",
                &mut d.field,
                &d.choices,
                ui.available_width().min(438.),
            ) {
                d.update(self.project());
            }
        });
        let mut extra = 0.;
        let mut fixing = false;
        if let Ok(plan) = &d.plan {
            fixing = plan.previous == d.field && plan.repairs != 0;
            let missing = plan.previous != d.field && plan.missing > 0;
            if plan.repairs > 0 {
                extra += 26.;
                let text = format!(
                    "Восстановим связи полей с окном свойств Ramus   ·   {}",
                    plan.repairs
                );
                ui.add(Label::new(RichText::new(&text).color(palette().ocean)).truncate())
                    .on_hover_text(text);
            }
            ui.horizontal_wrapped(|ui|{
                ui.label(subtle(format!("Записей {}   ·   Пустых {}   ·   Повторов {}",plan.rows.len(),plan.missing,plan.repeated)))
                    .on_hover_text("Повторы посчитаны с учётом прежних названий в пустых строках. Номера записей сохранятся.");
                if missing {ui.checkbox(&mut d.missing_only,"Только пустые");}
            });
            ui.separator();
            if missing {
                extra += 36.;
            }
            if !d.error.is_empty() {
                extra += 26.;
            }
            d.table(ui, plan, (size.y - 245. - extra).clamp(72., 400.));
            if missing {
                ui.checkbox(&mut d.fill, "Заполнить пустые ячейки из прежних названий");
            }
            if d.choices.len() == 1 {
                ui.label(subtle(
                    "Чтобы выбрать другое название, добавьте текстовое поле.",
                ));
            } else {
                ui.add(
                    Label::new(subtle(
                        "Прежнее поле останется в таблице. Обновятся подписи записей и потоков.",
                    ))
                    .truncate(),
                );
            }
        } else if let Err(why) = &d.plan {
            ui.label(RichText::new(why).color(palette().danger));
        }
        if !d.error.is_empty() {
            ui.add(Label::new(RichText::new(&d.error).color(palette().danger)).truncate())
                .on_hover_text(&d.error);
        }
        ui.separator();
        let mut keep = true;
        ui.horizontal(|ui| {
            let enabled = d.enabled();
            let label = if fixing {
                "Восстановить связи"
            } else {
                "Применить"
            };
            if ui
                .add_enabled_ui(enabled, |ui| primary(ui, label).clicked())
                .inner
                || enabled
                    && !egui::Popup::is_any_open(ui.ctx())
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter))
            {
                match d.apply(&mut self.doc) {
                    Ok(()) => {
                        self.catalog.reveal_item = true;
                        self.notify(if fixing {
                            "Связи восстановлены"
                        } else {
                            "Названия обновлены"
                        });
                        keep = false;
                    }
                    Err(e) => d.error = format!("{e:#}"),
                }
            }
            if ui.button("Закрыть").clicked() {
                keep = false;
            }
        });
        keep
    }
    #[cfg(feature = "screenshot")]
    pub(in crate::desktop) fn test_names(&mut self) {
        self.switch(View::Catalog);
        self.sync_catalog();
        self.open_catalog_names(self.catalog.q);
        if let Some(Dialog::Names(d)) = &mut self.dialog
            && let Some((id, _)) = d.choices.get(1)
        {
            d.field = *id;
            d.update(self.doc.project());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> (Editor, Id, Id, Id) {
        let mut p = Project::demo();
        let q = p.add_catalog("Реестр").unwrap();
        let a = p.add_item(q, -1, "Договор").unwrap();
        let b = p.add_item(q, -1, "Счёт").unwrap();
        let field = p.add_column(q, "Артикул", "Text", -1).unwrap();
        p.db.set_cell(a, field, "Д-101").unwrap();
        let mut e = Editor::new(Preferences::default());
        e.doc = Session::new(p, true);
        e.switch(View::Catalog);
        e.select_data_source(q);
        e.catalog.filter = "Договор".into();
        (e, field, a, b)
    }
    fn open(e: &mut Editor) -> Box<Draft> {
        e.open_catalog_names(e.catalog.q);
        match e.dialog.take() {
            Some(Dialog::Names(d)) => d,
            _ => panic!(),
        }
    }
    #[test]
    fn preview_includes_filtered_out_records_and_only_fills_them_on_explicit_request() {
        let (mut e, field, a, b) = sample();
        let before = e.project().rsf().unwrap();
        let mut d = open(&mut e);
        assert!(!d.enabled());
        d.field = field;
        d.update(e.project());
        assert_eq!(d.missing_indices, [1]);
        assert_eq!(d.plan.as_ref().unwrap().rows[1].id, b);
        d.missing_only = true;
        assert!(d.apply(&mut e.doc).is_err());
        assert_eq!(before, e.project().rsf().unwrap());
        d.fill = true;
        assert!(d.enabled());
        d.apply(&mut e.doc).unwrap();
        assert_eq!(e.project().db.label(a), "Д-101");
        assert_eq!(e.project().db.cell(b, field), "Счёт");
        let applied = e.project().rsf().unwrap();
        assert!(e.doc.undo());
        assert_eq!(e.project().rsf().unwrap(), before);
        assert!(e.doc.redo());
        assert_eq!(e.project().rsf().unwrap(), applied);
    }
    #[test]
    fn previous_fill_permission_does_not_follow_another_column_or_project_revision() {
        let (mut e, field, _, b) = sample();
        let mut d = open(&mut e);
        d.field = field;
        d.update(e.project());
        d.fill = true;
        d.missing_only = true;
        d.field = d.choices[0].0;
        d.update(e.project());
        assert!(!d.fill && !d.missing_only);
        d.field = field;
        d.update(e.project());
        d.fill = true;
        e.doc
            .edit("Присвоить артикул", |p| {
                p.db.set_cell(b, field, "С-12")
            })
            .unwrap();
        assert!(d.apply(&mut e.doc).is_err());
        assert_eq!(e.project().db.cell(b, field), "С-12");
    }
}
