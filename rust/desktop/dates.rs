//! Edits go into a private draft. Empty sheet dates follow Ramus inheritance.
use super::*;
use chrono::Local;
use egui::TextEdit;
use tamus::dates::{calendar, day, display, with_day};

const LABELS: [&str; 4] = [
    "Создание модели",
    "Ревизия модели",
    "Создание листа",
    "Ревизия листа",
];

pub(super) fn hit(page: &Page, at: Point) -> Option<usize> {
    let x = at.x * 800. / page.area().w;
    let y = at.y + model::TOP;
    if !(298. ..400.).contains(&x) || !(0. ..model::TOP / 2.).contains(&y) {
        return None;
    }
    Some(if y < model::TOP / 4. { 2 } else { 3 })
}

pub(super) struct Form {
    page: Id,
    code: String,
    original: [String; 4],
    inherited: [Option<String>; 2],
    fields: [String; 4],
    focus: Option<usize>,
    discard: bool,
}
impl Form {
    fn new(model: &tamus::Model, page: &Page, focus: Option<usize>) -> Self {
        let original = [
            model.created.clone(),
            model.updated.clone(),
            page.created.clone(),
            page.revised.clone(),
        ];
        let nodes = model.tree();
        let (code, inherited) = tamus::dates::inherited(model, &nodes)
            .find(|(n, _)| n.id == page.id)
            .map(|(n, d)| {
                (
                    n.code.clone(),
                    [d.created.map(str::to_owned), d.revised.map(str::to_owned)],
                )
            })
            .unwrap_or_default();
        Self {
            page: page.id,
            code,
            inherited,
            fields: original.each_ref().map(|s| display(s)),
            original,
            focus,
            discard: false,
        }
    }
    fn value(&self, i: usize) -> Result<String> {
        let v = self.fields[i].trim();
        if v == display(&self.original[i]).trim() {
            return Ok(self.original[i].clone());
        }
        if i >= 2 && v.is_empty() {
            return Ok(String::new());
        }
        let d =
            day(v).with_context(|| format!("{}. Введите дату в формате ДД.ММ.ГГГГ.", LABELS[i]))?;
        Ok(with_day(&self.original[i], d))
    }
    fn values(&self) -> Result<[String; 4]> {
        Ok([
            self.value(0)?,
            self.value(1)?,
            self.value(2)?,
            self.value(3)?,
        ])
    }
    pub(super) fn guard(&mut self) -> bool {
        self.discard = !self.values().is_ok_and(|v| v == self.original);
        self.discard
    }
    fn apply(&self, doc: &mut Session) -> Result<()> {
        ensure!(doc.page_id() == self.page, "Открыт другой лист");
        let v = self.values()?;
        if v == self.original {
            return Ok(());
        }
        let [created, updated, sheet, revision] = v;
        doc.edit("Даты модели и листа", |p| {
            let model = p.model_mut(self.page).context("Модель не найдена")?;
            model.created = created;
            model.updated = updated;
            let d = model.pages.get_mut(&self.page).context("Лист не найден")?;
            d.created = sheet;
            d.revised = revision;
            Ok(())
        })
    }
    fn row(&mut self, ui: &mut Ui, i: usize) {
        let hint = if i >= 2 {
            self.inherited[i - 2]
                .as_deref()
                .map(display)
                .unwrap_or_else(|| self.fields[i - 2].clone())
        } else {
            String::new()
        };
        let hint = if hint.is_empty() {
            "ДД.ММ.ГГГГ".to_owned()
        } else {
            hint
        };
        let valid = self.value(i).is_ok();
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                ui.set_height(30.);
                ui.add_sized([144., 24.], egui::Label::new(LABELS[i]));
                let mut field = TextEdit::singleline(&mut self.fields[i])
                    .desired_width(116.)
                    .hint_text(hint)
                    .id_salt("date");
                if !valid {
                    field = field.text_color(palette().danger);
                }
                let date = ui.add(field).on_hover_text("ДД.ММ.ГГГГ или ГГГГ-ММ-ДД");
                if self.focus == Some(i) {
                    date.request_focus();
                    self.focus = None;
                }
                calendar::button(ui, &date, &mut self.fields[i]);
                if ui.button("Сегодня").clicked() {
                    self.fields[i] = Local::now().format("%d.%m.%Y").to_string();
                }
                if i >= 2
                    && ui
                        .add_enabled(
                            !self.fields[i].trim().is_empty(),
                            egui::Button::new("Наследовать"),
                        )
                        .on_hover_text("Убрать дату листа и использовать унаследованное значение")
                        .clicked()
                {
                    self.fields[i].clear();
                }
            });
        });
    }
}
impl Editor {
    pub(super) fn open_dates(&mut self, focus: Option<usize>) {
        if let (Some(model), Some(d)) = (self.doc.model(), self.doc.page()) {
            self.canvas.stop();
            self.dialog = Some(Dialog::Dates(Box::new(Form::new(model, d, focus))));
        }
    }
    pub(super) fn date_dialog(&mut self, ui: &mut Ui, f: &mut Form) -> bool {
        ui.set_width(541.);
        ui.horizontal(|ui| {
            ui.heading("Даты модели и листа");
            ui.label(bold(&f.code, 15.).color(palette().accent));
        });
        let mut keep = true;
        if f.discard {
            ui.label("Закрыть без сохранения изменений?");
            ui.horizontal(|ui| {
                if primary(ui, "Продолжить правку").clicked() {
                    f.discard = false;
                }
                if ui.button("Закрыть без сохранения").clicked() {
                    keep = false;
                }
            });
            return keep;
        }
        let apply = ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, Key::Enter));
        ui.label(subtle("Даты модели используются по умолчанию."));
        f.row(ui, 0);
        f.row(ui, 1);
        ui.separator();
        ui.label(subtle("Серым показаны даты, унаследованные от проекта."));
        f.row(ui, 2);
        f.row(ui, 3);
        ui.separator();
        let values = f.values();
        if let Err(e) = &values {
            ui.colored_label(palette().danger, e.to_string());
        } else if let Ok(v) = &values {
            let effective = |i: usize| {
                if v[i].is_empty() {
                    f.inherited[i - 2].as_deref().unwrap_or(&v[i - 2])
                } else {
                    v[i].as_str()
                }
            };
            let created = effective(2);
            let revised = effective(3);
            if let (Some(a), Some(b)) = (calendar(created), calendar(revised))
                && a > b
            {
                ui.colored_label(palette().danger, "Дата ревизии листа раньше даты создания.");
            } else {
                let stamp = |s: &str| {
                    if s.is_empty() {
                        "—".to_owned()
                    } else {
                        display(s)
                    }
                };
                ui.add(
                    egui::Label::new(subtle(format!(
                        "В рамке листа     Дата   {}       Рев.   {}",
                        stamp(created),
                        stamp(revised)
                    )))
                    .truncate(),
                );
            }
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled_ui(values.is_ok(), |ui| primary(ui, "Применить"))
                .inner
                .clicked()
                || values.is_ok() && apply
            {
                let result = f.apply(&mut self.doc);
                keep = self.result(result).is_none();
            }
            if ui.button("Отмена").clicked() {
                keep = false;
            }
        });
        keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn form(doc: &Session) -> Form {
        Form::new(doc.model().unwrap(), doc.page().unwrap(), Some(2))
    }
    #[test]
    fn overrides_follow_model_after_clear_and_edit_in_one_undo() {
        let mut p = Project::demo();
        let m = &mut p.models[0];
        let root = m.root;
        m.created = "2009-09-01T04:14:20.001Z".into();
        m.updated = "03.09.09 17:23".into();
        let page = m.pages.get_mut(&root).unwrap();
        page.created = "9/3/09 5:23 PM".into();
        page.revised.clear();
        let mut doc = Session::new(p, true);
        let mut f = form(&doc);
        assert_eq!(f.fields, ["01.09.2009", "03.09.2009", "03.09.2009", ""]);
        f.fields[2] = "2009-09-03".into();
        assert!(!f.guard());
        f.apply(&mut doc).unwrap();
        assert!(!doc.dirty() && !doc.undo());
        f.fields[0] = "31.02.2020".into();
        assert!(f.apply(&mut doc).is_err() && f.guard() && !doc.dirty());
        f.fields = [
            "29.02.2020".into(),
            "2021-02-28".into(),
            String::new(),
            "14.04.2021".into(),
        ];
        assert!(f.guard());
        f.apply(&mut doc).unwrap();
        assert!(doc.dirty());
        assert_eq!(doc.model().unwrap().created, "2020-02-29T04:14:20.001Z");
        assert_eq!(doc.model().unwrap().updated, "2021-02-28T17:23:00.000Z");
        assert_eq!(doc.page().unwrap().created, "");
        assert_eq!(doc.page().unwrap().revised, "2021-04-14T00:00:00.000Z");
        let p2 = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
        assert_eq!(p2.page(root).unwrap().created, "");
        assert_eq!(p2.page(root).unwrap().revised, doc.page().unwrap().revised);
        let svg = render::svg(&p2.models[0], root).unwrap();
        assert!(svg.contains("29.02.2020") && svg.contains("14.04.2021"));
        assert!(doc.undo() && !doc.dirty() && !doc.undo());
        assert_eq!(doc.page().unwrap().created, "9/3/09 5:23 PM");
        assert!(doc.redo() && doc.dirty());
    }
    #[test]
    fn untouched_unrecognized_stamps_do_not_block_other_fields() {
        let mut p = Project::demo();
        let page = p.models[0].root;
        p.page_mut(page).unwrap().created = "начало осени".into();
        let mut doc = Session::new(p, true);
        let mut f = form(&doc);
        f.fields[3] = "10.11.2026".to_owned();
        assert_eq!(f.fields[2], "начало осени");
        f.apply(&mut doc).unwrap();
        assert_eq!(doc.page().unwrap().created, "начало осени");
        assert_eq!(doc.page().unwrap().revised, "2026-11-10T00:00:00.000Z");
        f.fields[0].clear();
        assert!(f.value(0).is_err());
    }
    #[test]
    fn short_command_enter_while_editing_a_date_applies_exactly_once() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        app.open_dates(Some(2));
        let Some(Dialog::Dates(form)) = &mut app.dialog else {
            panic!()
        };
        form.fields[2] = "29.02.2024".into();
        for pressed in [false, false, true] {
            let mut raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(820., 560.))),
                focused: true,
                ..Default::default()
            };
            if pressed {
                raw.events.push(egui::Event::Key {
                    key: Key::Enter,
                    physical_key: Some(Key::Enter),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                });
            }
            let _ = ctx.run(raw, |ctx| app.frame(ctx));
        }
        assert!(app.dialog.is_none());
        assert_eq!(app.doc.page().unwrap().created, "2024-02-29T00:00:00.000Z");
        assert!(app.doc.undo() && !app.doc.undo());
    }
    #[test]
    fn date_targets_scale_with_paper_width_and_exclude_notes() {
        let mut page = Page::new(1, Notation::Idef0);
        for size in ["A4", "A4x3", "A3", "A3x2"] {
            page.size = size.into();
            let at =
                |x: f64, y: f64| hit(&page, Point::new(x * page.area().w / 800., y - model::TOP));
            assert_eq!(at(301., 5.), Some(2));
            assert_eq!(at(385., 27.), Some(3));
            assert_eq!(at(385., 40.), None);
            assert_eq!(at(401., 13.), None);
            assert_eq!(at(290., 10.), None);
        }
    }
}
