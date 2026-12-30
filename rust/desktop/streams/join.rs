//! Explicitly choose a surviving route. Rows are keyed by identity, not display text.
use super::*;
use crate::desktop::picker::OptionsMenu as _;
use egui::{ComboBox, Label, ScrollArea, TextEdit};
use tamus::catalog::{ArrowJoin, stream_status};

pub(in crate::desktop) struct Join {
    sheet: Id,
    revision: u64,
    arrows: Vec<(Id, String)>,
    keep: Id,
    plan: Result<ArrowJoin>,
    auto: bool,
    name: String,
    choices: BTreeMap<Id, String>,
    error: String,
}

impl Join {
    fn new(doc: &Session) -> Result<Self> {
        let page = doc.page().context("Нет листа")?;
        let arrows = doc
            .selection()
            .iter()
            .map(|s| {
                let Selection::Arrow(id) = *s else {
                    anyhow::bail!("Выделите только стрелки.")
                };
                let a = page.arrow(id).context("Стрелка больше не существует")?;
                Ok((id, a.name.split_whitespace().collect::<Vec<_>>().join(" ")))
            })
            .collect::<Result<Vec<_>>>()?;
        ensure!(arrows.len() >= 2, "Выделите несколько стрелок с Shift.");
        let ids = arrows.iter().map(|a| a.0).collect::<Vec<_>>();
        let plan = doc.project().preview_join(page.id, &ids);
        let mut f = Self {
            sheet: page.id,
            revision: doc.revision(),
            keep: arrows[0].0,
            arrows,
            plan,
            auto: false,
            name: String::new(),
            choices: BTreeMap::new(),
            error: String::new(),
        };
        f.update_title(doc, true);
        Ok(f)
    }

    fn composition(&mut self, ui: &mut Ui, width: f32) -> bool {
        let plan = match &self.plan {
            Err(e) => {
                ui.colored_label(palette().danger, e.to_string());
                return false;
            }
            Ok(plan) => plan,
        };
        if plan.separate {
            let text = "Для этой стрелки появится отдельный поток. Общие данные других объектов сохранятся.";
            ui.label(subtle(text));
        }
        if !plan.members.is_empty() {
            ui.checkbox(&mut self.auto, "Название по составу потока");
        }
        if !self.auto {
            let title = TextEdit::multiline(&mut self.name)
                .desired_width(f32::INFINITY)
                .desired_rows(2)
                .hint_text("Название потока");
            ui.add(title);
        }
        let mut valid = self.auto || !self.name.trim().is_empty();
        if !plan.members.is_empty() {
            ui.label(subtle(format!(
                "Записей после объединения · {}",
                plan.members.len()
            )));
        }
        for row in &plan.members {
            ui.horizontal(|ui| {
                let name = format!("#{}  {}", row.id, row.name);
                let label = Label::new(&name).truncate().halign(egui::Align::Min);
                ui.add_sized([width * 0.49, 23.], label)
                    .on_hover_text(&name);
                match row.statuses.as_slice() {
                    [] => {}
                    [one] => {
                        let text = stream_status(one);
                        ui.add(Label::new(text).truncate()).on_hover_text(text);
                    }
                    choices => {
                        let choice = self
                            .choices
                            .get(&row.id)
                            .map_or("Выберите статус", |s| stream_status(s));
                        let picker = ComboBox::from_id_salt(("join-status", row.id))
                            .width(width * 0.4)
                            .truncate()
                            .selected_text(choice);
                        picker.choices(ui, crate::desktop::theme::Glyph::Check, |ui| {
                            for raw in choices {
                                let selected = self.choices.get(&row.id) == Some(raw);
                                if ui.selectable_label(selected, stream_status(raw)).clicked() {
                                    self.choices.insert(row.id, raw.clone());
                                }
                            }
                        });
                        valid &= self.choices.contains_key(&row.id);
                    }
                }
            });
        }
        valid
    }

    fn ids(&self) -> Vec<Id> {
        std::iter::once(self.keep)
            .chain(
                self.arrows
                    .iter()
                    .map(|a| a.0)
                    .filter(|id| *id != self.keep),
            )
            .collect()
    }
    fn refresh(&mut self, doc: &Session) {
        let suggested =
            self.name.is_empty() || self.plan.as_ref().is_ok_and(|p| p.title == self.name);
        self.plan = doc.project().preview_join(self.sheet, &self.ids());
        self.update_title(doc, suggested);
    }

    fn update_title(&mut self, doc: &Session, suggested: bool) {
        self.error.clear();
        if let Ok(plan) = &self.plan {
            if suggested {
                self.auto = !plan.members.is_empty()
                    && (plan.title.trim().is_empty()
                        || doc
                            .page()
                            .and_then(|d| d.arrow(self.keep))
                            .is_some_and(|a| a.derived));
                self.name.clone_from(&plan.title);
            }
            self.choices.retain(|id, raw| {
                plan.members
                    .iter()
                    .any(|r| r.id == *id && r.statuses.contains(raw))
            });
        }
    }

    fn apply(&self, doc: &mut Session) -> Result<()> {
        ensure!(
            doc.revision() == self.revision && doc.page_id() == self.sheet,
            "Лист изменился. Откройте объединение заново."
        );
        let title = (!self.auto).then_some(self.name.as_str());
        let id = doc.edit("Объединение стрелок", |p| {
            p.join_arrows(self.sheet, &self.ids(), title, &self.choices)
        })?;
        doc.select(Some(Selection::Arrow(id)));
        Ok(())
    }
}

impl Editor {
    pub(in crate::desktop) fn can_join(&self) -> bool {
        self.view == View::Diagram
            && self.doc.selection().len() > 1
            && self
                .doc
                .selection()
                .iter()
                .all(|s| matches!(s, Selection::Arrow(_)))
    }

    pub(in crate::desktop) fn open_join(&mut self) {
        if let Some(f) = self.result(Join::new(&self.doc)) {
            self.canvas.stop();
            self.dialog = Some(Dialog::JoinArrows(Box::new(f)));
        }
    }

    pub(in crate::desktop) fn join_dialog(&mut self, ui: &mut Ui, f: &mut Join) -> bool {
        let screen = ui.ctx().screen_rect().size();
        let width = (screen.x - 90.).clamp(345., 660.);
        ui.set_width(width);
        ui.heading("Объединить стрелки");
        ui.label("Выберите, какую стрелку оставить. Её маршрут и оформление сохранятся.");
        let before = f.keep;
        ScrollArea::vertical()
            .id_salt("join-route")
            .max_height((screen.y * 0.19).clamp(64., 155.))
            .show(ui, |ui| {
                for (id, title) in &f.arrows {
                    ui.horizontal(|ui| {
                        if ui.radio(f.keep == *id, format!("#{id}")).clicked() {
                            f.keep = *id;
                        }
                        let text = if title.is_empty() {
                            "Без названия"
                        } else {
                            title.as_str()
                        };
                        if ui
                            .add(Label::new(text).truncate().sense(egui::Sense::click()))
                            .on_hover_text(text)
                            .clicked()
                        {
                            f.keep = *id;
                        }
                    });
                }
            });
        if before != f.keep {
            f.refresh(&self.doc);
        }
        ui.separator();
        let enabled = ScrollArea::vertical()
            .id_salt("join-composition")
            .max_height((screen.y * 0.46).clamp(112., 362.))
            .show(ui, |ui| f.composition(ui, width))
            .inner;
        if !f.error.is_empty() {
            ui.colored_label(palette().danger, &f.error);
        }
        ui.separator();
        ui.label(subtle(format!(
            "Исчезнут линии · {}. Исходные потоки останутся в списке проекта.",
            f.arrows.len() - 1
        )));
        let mut keep = true;
        ui.horizontal(|ui| {
            if ui.button("Отмена").clicked() {
                keep = false;
            }
            if ui
                .add_enabled(enabled, egui::Button::new("Объединить"))
                .clicked()
            {
                match f.apply(&mut self.doc) {
                    Ok(()) => {
                        self.notify(format!(
                            "Оставлена стрелка #{} · объединено {}",
                            f.keep,
                            f.arrows.len()
                        ));
                        keep = false;
                    }
                    Err(e) => f.error = e.to_string(),
                }
            }
        });
        keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chosen_route_survives_and_undo_restores_the_original_selection_and_saved_state() {
        let mut p = Project::new("Операции", Notation::Dfd);
        let d = p.models[0].root;
        let ids = [("Заказ", 230.), ("Ответ", 330.)].map(|(name, y)| {
            p.connect(
                d,
                End::Free(Point::new(120., y)),
                End::Free(Point::new(480., y)),
                name,
            )
            .unwrap()
        });
        let mut doc = Session::new(p, true);
        let initial = ids.map(Selection::Arrow);
        doc.select_many(initial.to_vec());
        let mut f = Join::new(&doc).unwrap();
        assert_eq!(f.keep, ids[0]);
        f.keep = ids[1];
        f.refresh(&doc);
        assert_eq!(f.name, "Ответ;\nЗаказ");
        f.apply(&mut doc).unwrap();
        assert_eq!(doc.selection(), &initial[1..]);
        assert!(doc.dirty() && doc.page().unwrap().arrows.len() == 1);
        assert!(f.apply(&mut doc).is_err());
        assert!(doc.undo());
        assert_eq!(doc.selection(), &initial);
        assert!(!doc.dirty() && doc.page().unwrap().arrows.len() == 2);
        assert!(doc.redo());
        assert_eq!(doc.selection(), &initial[1..]);
    }
}
