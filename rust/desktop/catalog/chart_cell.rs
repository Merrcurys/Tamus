//! Preview a live chart for one record. Switching targets only updates
//! this draft. Table chart settings belong to the whole attribute.
use super::*;
use tamus::Database;

fn choices(db: &Database) -> Vec<(Id, String)> {
    db.charts()
        .into_iter()
        .filter(|c| !c.set)
        .map(|c| {
            (
                c.id,
                format!("{}{}  ·  #{}", "  ".repeat(c.depth.min(6)), c.name, c.id),
            )
        })
        .collect()
}

pub(super) fn column(ui: &mut Ui, db: &Database, selected: &mut Option<Id>) -> bool {
    let list = choices(db);
    if list.is_empty() {
        ui.label(subtle(
            "Сначала создайте график по строкам вложенной таблицы.",
        ));
        return false;
    }
    ui.label(subtle("График для всех записей этого поля"));
    let mut id = selected.unwrap_or(-1);
    if combo(ui, "chart-property", &mut id, &list, ui.available_width()) {
        *selected = Some(id);
    }
    ui.label(subtle("Фильтр по владельцу таблицы следует за открытой записью. Явно выбранные строки графика остаются общими."));
    list.iter().any(|entry| entry.0 == id)
}

pub(in crate::desktop) struct Draft {
    item: Id,
    attr: Id,
    original: Id,
    selected: Id,
    revision: u64,
    template: bool,
    list: Vec<(Id, String)>,
    texture: Option<(Id, Result<egui::TextureHandle, String>)>,
    error: String,
}

impl Draft {
    pub(super) fn new(doc: &Session, item: Id, attr: Id) -> Self {
        let db = &doc.project().db;
        let original = db.cell_chart_id(item, attr).unwrap_or(-1);
        let template = db.kind(attr) == "TableChart";
        let mut list = Vec::new();
        if !template {
            list.push((-1, "Без ссылки".into()));
            list.extend(choices(db));
        }
        Self {
            item,
            attr,
            original,
            selected: original,
            revision: doc.revision(),
            template,
            list,
            texture: None,
            error: String::new(),
        }
    }

    fn image(&mut self, ui: &mut Ui, db: &Database, width: f32) {
        if self.selected < 0 {
            ui.label(subtle(if self.template {
                "Выберите график в параметрах атрибута."
            } else if self.list.len() == 1 {
                "В проекте ещё нет графиков. Добавьте график в разделе «Графики»."
            } else {
                "Выберите график для этой записи."
            }));
            return;
        }
        if self
            .texture
            .as_ref()
            .is_none_or(|(id, _)| *id != self.selected)
        {
            let svg = if self.template {
                db.cell_chart_svg(self.item, self.attr)
            } else {
                db.chart_svg(self.selected)
            };
            let texture = svg
                .and_then(|svg| {
                    let limit = ui.input(|i| i.max_texture_side.min(2048) as u32);
                    let pix = render::pixmap_bounded(&svg, 1.5, limit)?;
                    let pixels = egui::ColorImage::from_rgba_premultiplied(
                        [pix.width() as usize, pix.height() as usize],
                        pix.data(),
                    );
                    Ok(ui
                        .ctx()
                        .load_texture("chart-cell", pixels, egui::TextureOptions::LINEAR))
                })
                .map_err(|e| format!("{e:#}"));
            self.texture = Some((self.selected, texture));
        }
        match &self.texture.as_ref().unwrap().1 {
            Ok(tex) => {
                let size = tex.size_vec2();
                let h = (ui.ctx().screen_rect().height() - 270.).clamp(124., 498.);
                let scale = (width / size.x).min(h / size.y);
                ui.vertical_centered(|ui| {
                    ui.image((tex.id(), size * scale));
                });
            }
            Err(error) => {
                ui.colored_label(palette().amber, error);
            }
        }
    }

    fn apply(&self, doc: &mut Session) -> Result<()> {
        ensure!(
            self.revision == doc.revision(),
            "Проект изменился. Откройте поле ещё раз."
        );
        ensure!(
            !self.template,
            "График таблицы меняется в параметрах атрибута"
        );
        if self.selected == self.original {
            return Ok(());
        }
        let value = if self.selected >= 0 {
            format!("#{}", self.selected)
        } else {
            String::new()
        };
        doc.edit("Ссылка на график", |p| {
            p.set_user_cell(self.item, self.attr, &value)
        })
    }

    pub(in crate::desktop) fn dialog(&mut self, ui: &mut Ui, doc: &mut Session) -> bool {
        let db = &doc.project().db;
        let width = (ui.ctx().screen_rect().width() - 90.).clamp(320., 758.);
        ui.set_width(width);
        let Some(col) = db.attribute(self.attr) else {
            return false;
        };
        ui.heading(col.get("ATTRIBUTE_NAME"));
        ui.add(egui::Label::new(subtle(db.label(self.item))).truncate());
        if self.revision != doc.revision() {
            ui.colored_label(palette().amber, "Проект изменился. Откройте поле ещё раз.");
            return !ui.button("Закрыть").clicked();
        }
        if self.template {
            ui.add(egui::Label::new(db.cell(self.item, self.attr)).truncate());
        } else if combo(ui, "chart-link", &mut self.selected, &self.list, width) {
            self.error.clear();
        }
        ui.add_space(6.);
        self.image(ui, db, width);
        if !self.error.is_empty() {
            ui.colored_label(palette().danger, &self.error);
        }
        ui.separator();
        let mut keep = true;
        ui.horizontal_wrapped(|ui| {
            if !self.template {
                let ready = self.selected != self.original;
                let submit = ui
                    .add_enabled_ui(ready, |ui| primary(ui, "Применить").clicked())
                    .inner
                    || (ready
                        && !egui::Popup::is_any_open(ui.ctx())
                        && ui.input(|i| i.key_pressed(Key::Enter)));
                if submit {
                    match self.apply(doc) {
                        Ok(()) => keep = false,
                        Err(err) => self.error = format!("{err:#}"),
                    }
                }
            }
            let changed = !self.template && self.selected != self.original;
            if ui
                .button(if changed {
                    "Отмена"
                } else {
                    "Закрыть"
                })
                .clicked()
            {
                keep = false
            }
            if !self.template && self.selected >= 0 && ui.button("Убрать ссылку").clicked()
            {
                self.selected = -1;
                self.error.clear();
            }
        });
        keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tamus::chart::{self, Chart, Kind, Source};
    fn init() -> (Editor, Id, Id, Id, Id) {
        let mut p = Project::empty();
        let q = p.add_catalog("Продажи").unwrap();
        let val = p.add_column(q, "Остаток", "Long", -1).unwrap();
        let item = p.add_item(q, -1, "Чай").unwrap();
        p.db.set_cell(item, val, "3").unwrap();
        let key = p.db.qualifier(q).unwrap().id("ATTRIBUTE_FOR_NAME");
        let chart = Chart::new(Kind::Bar, Source::new(&p.db, q).unwrap(), key, vec![val]);
        let id = p.add_chart("По заявкам", &chart).unwrap();
        p.add_chart_set("Отчёт", &chart::layout(&[id])).unwrap();
        let link = p.add_column(q, "Разбор", "Link", -1).unwrap();
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(p, true);
        app.switch(View::Catalog);
        app.select_data_source(q);
        app.catalog.item = item;
        (app, q, item, id, link)
    }

    fn draw(app: &mut Editor) {
        let ctx = Context::default();
        theme::install(&ctx);
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(820., 560.))),
                focused: true,
                ..Default::default()
            },
            |ctx| app.frame(ctx),
        );
        assert!(!output.shapes.is_empty());
    }

    #[test]
    fn record_preview_cancels_without_edits_and_rejects_an_outdated_choice() {
        let (mut app, _, item, chart, link) = init();
        let saved = app.project().rsf().unwrap();
        app.edit_cell(item, link);
        let Some(Dialog::ChartCell(draft)) = &mut app.dialog else {
            panic!()
        };
        assert_eq!(draft.list.len(), 2);
        draft.selected = chart;
        draw(&mut app);
        let Some(Dialog::ChartCell(draft)) = app.dialog.take() else {
            panic!()
        };
        assert!(draft.texture.as_ref().unwrap().1.is_ok());
        assert_eq!(app.project().rsf().unwrap(), saved);
        assert!(!app.doc.dirty());
        draft.apply(&mut app.doc).unwrap();
        assert_eq!(app.project().db.cell_chart_id(item, link), Some(chart));
        assert!(draft.apply(&mut app.doc).is_err());
        assert!(app.doc.undo());
        assert_eq!(app.project().rsf().unwrap(), saved);
        assert!(app.doc.redo());
        let mut draft = Draft::new(&app.doc, item, link);
        draft.selected = -1;
        draft.apply(&mut app.doc).unwrap();
        assert_eq!(app.project().db.cell_chart_id(item, link), None);
    }

    #[test]
    fn table_preview_is_read_only_and_the_chart_is_selected_in_the_column() {
        let (mut app, q, item, chart, _) = init();
        app.new_column(q, KINDS.iter().position(|k| k.0 == "TableChart").unwrap());
        let Some(Dialog::Data(mut form)) = app.dialog.take() else {
            panic!()
        };
        let Form::Column {
            chart: selected,
            name,
            ..
        } = &mut form
        else {
            panic!()
        };
        *selected = Some(chart);
        *name = "Показатели".to_owned();
        app.apply_data(&form);
        let attr = app
            .project()
            .db
            .columns(q)
            .into_iter()
            .find(|r| r.get("ATTRIBUTE_NAME") == "Показатели")
            .unwrap()
            .attr();
        let before = app.doc.revision();
        app.edit_cell(item, attr);
        draw(&mut app);
        let Some(Dialog::ChartCell(draft)) = app.dialog.take() else {
            panic!()
        };
        assert!(draft.template && draft.list.is_empty());
        assert!(draft.texture.as_ref().unwrap().1.is_ok());
        assert!(draft.apply(&mut app.doc).is_err());
        assert_eq!(app.doc.revision(), before);
        assert!(app.doc.undo());
        assert_eq!(app.project().db.table_chart_id(attr), None);
    }
}
