//! Pick by element ID, even when several records have the same title
//! or their displayed value is empty. The whole selection is staged.
use super::*;
use tamus::Database;
const ROW: f32 = 47.;

pub(super) fn column(ui: &mut Ui, db: &Database, q: Id, caption: &mut Option<Id>) {
    let fields = db.columns(q);
    let Some(default) = db.qualifier(q).map(|r| r.id("ATTRIBUTE_FOR_NAME")) else {
        return;
    };
    if fields.is_empty() {
        return;
    }
    let labels = fields
        .iter()
        .map(|f| {
            let id = f.attr();
            let name = f.get("ATTRIBUTE_NAME");
            let text = if id == default {
                format!("{name}  ·  имя элемента")
            } else {
                name.to_owned()
            };
            (id, text)
        })
        .collect::<Vec<_>>();
    ui.label(subtle("Показывать в ячейке"));
    let mut selected = caption.filter(|a| *a >= 0).unwrap_or(default);
    if combo(
        ui,
        "ref-caption",
        &mut selected,
        &labels,
        ui.available_width(),
    ) {
        *caption = Some(selected);
    }
    ui.label(subtle(
        "Меняется подпись во всех таблицах с этим атрибутом. Связи сохраняются.",
    ));
}

struct Choice {
    id: Id,
    name: String,
    value: String,
    search: String,
    depth: usize,
}
pub(in crate::desktop) struct Selector {
    item: Id,
    attr: Id,
    rev: u64,
    original: Option<Id>,
    selected: Option<Id>,
    title: String,
    source: String,
    column: String,
    entries: Vec<Choice>,
    query: String,
    shown: Vec<usize>,
    highlight: Option<usize>,
    focus: bool,
    reveal: bool,
    error: String,
}
fn short(s: &str) -> String {
    let s = s.lines().next().unwrap_or("").trim();
    if s.len() > 850 {
        format!("{}…", &s[..s.floor_char_boundary(850)])
    } else {
        s.to_owned()
    }
}
impl Selector {
    pub(super) fn new(doc: &Session, item: Id, attr: Id) -> Result<Self> {
        let db = &doc.project().db;
        let (q, display) = db
            .reference_setting(attr)
            .context("У ссылки нет связанного классификатора")?;
        let source = db
            .qualifier(q)
            .context("Связанный классификатор не найден")?;
        let column = db
            .attribute(display)
            .map_or("Название", |a| a.get("ATTRIBUTE_NAME"))
            .to_owned();
        let name = db
            .attribute(attr)
            .context("Поле ссылки не найдено")?
            .get("ATTRIBUTE_NAME");
        let original = db.reference_id(item, attr);
        let mut entries = Vec::new();
        for (id, depth) in db.item_tree(q) {
            let label = db.label(id);
            let value = db.reference_caption(attr, id);
            let search = format!("{label}\n{value}\n#{id}").to_lowercase();
            entries.push(Choice {
                id,
                name: short(label),
                value: short(&value),
                search,
                depth,
            });
        }
        let mut picker = Self {
            item,
            attr,
            rev: doc.revision(),
            original,
            selected: original,
            title: format!("{}   /   {}", short(name), short(db.label(item))),
            source: short(source.get("QUALIFIER_NAME")),
            column: short(&column),
            entries,
            query: String::new(),
            shown: Vec::new(),
            highlight: None,
            focus: true,
            reveal: true,
            error: String::new(),
        };
        picker.filter();
        Ok(picker)
    }
    fn filter(&mut self) {
        let s = self.query.trim().to_lowercase();
        let id = s.strip_prefix('#').and_then(|v| v.parse::<Id>().ok());
        self.shown.clear();
        self.shown.extend(
            self.entries
                .iter()
                .enumerate()
                .filter(|(_, r)| id.map_or_else(|| r.search.contains(&s), |id| r.id == id))
                .map(|(i, _)| i),
        );
        self.highlight = self
            .shown
            .iter()
            .position(|&i| Some(self.entries[i].id) == self.selected)
            .or_else(|| (!self.shown.is_empty() && !s.is_empty()).then_some(0));
        if let Some(i) = self.highlight {
            self.choose(i);
        }
        self.reveal = true;
    }
    fn move_by(&mut self, down: bool) {
        if self.shown.is_empty() {
            return;
        }
        self.highlight = Some(match (self.highlight, down) {
            (None, true) => 0,
            (None, false) => self.shown.len() - 1,
            (Some(i), true) => (i + 1).min(self.shown.len() - 1),
            (Some(i), false) => i.saturating_sub(1),
        });
        if let Some(i) = self.highlight {
            self.choose(i);
        }
        self.reveal = true;
    }
    fn clear(&mut self) {
        self.selected = None;
        self.query.clear();
        self.error.clear();
        self.filter();
    }
    fn ready(&self) -> bool {
        self.highlight.is_some()
            || (self.query.trim().is_empty() && self.selected.is_none() && self.original.is_some())
    }
    fn choose(&mut self, position: usize) {
        if let Some(&i) = self.shown.get(position) {
            self.selected = Some(self.entries[i].id);
            self.highlight = Some(position);
            self.error.clear();
        }
    }
    fn apply(&self, doc: &mut Session) -> Result<()> {
        ensure!(self.ready(), "Выберите запись из списка или уберите связь");
        if self.selected == self.original {
            return Ok(());
        }
        ensure!(
            doc.revision() == self.rev,
            "Проект изменился. Откройте ссылку заново."
        );
        let value = if let Some(id) = self.selected {
            ensure!(
                self.entries.iter().any(|e| e.id == id),
                "Выбранная запись не найдена"
            );
            format!("#{id}")
        } else {
            String::new()
        };
        doc.edit("Выбор связанной записи", |p| {
            p.set_user_cell(self.item, self.attr, &value)
        })
    }
    pub(in crate::desktop) fn dialog(&mut self, ui: &mut Ui, doc: &mut Session) -> bool {
        let size = ui.ctx().screen_rect().size();
        let width = (size.x - 90.).clamp(410., 708.);
        ui.set_width(width);
        let height = (size.y - 270.)
            .clamp(112., 400.)
            .min(ROW * self.entries.len().max(3) as f32);
        ui.horizontal(|ui| {
            ui.heading("Ссылка");
            ui.add(egui::Label::new(subtle(&self.title)).truncate())
                .on_hover_text(&self.title);
        });
        let subtitle = format!("{}   /   {}", self.source, self.column);
        ui.add(egui::Label::new(bold(&subtitle, 14.)).truncate())
            .on_hover_text(subtitle);
        let key = |key| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        let down = key(Key::ArrowDown);
        let up = key(Key::ArrowUp);
        let enter = key(Key::Enter)
            || ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
        let mut submit = enter;
        ui.horizontal(|ui| {
            let search = ui.add(
                TextEdit::singleline(&mut self.query)
                    .desired_width(width - 130.)
                    .hint_text("Найти по названию, значению или #номеру"),
            );
            if self.focus && ui.is_visible() && !ui.is_sizing_pass() {
                search.request_focus();
                self.focus = false;
            }
            if search.changed() {
                self.filter();
            }
            ui.label(subtle(format!(
                "{} из {}",
                self.shown.len(),
                self.entries.len()
            )));
        });
        if up || down {
            self.move_by(down);
        }
        let no_match = self.shown.is_empty();
        let mut scroll = ScrollArea::vertical()
            .id_salt(("reference", self.item, self.attr))
            .max_height(height)
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.reveal) {
            let n = self.highlight.unwrap_or(0);
            scroll = scroll.vertical_scroll_offset(((n as f32 + 0.5) * ROW - 0.5 * height).max(0.));
        }
        let pal = palette();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            scroll.show_rows(ui, ROW, self.shown.len(), |ui, range| {
                if no_match {
                    ui.label(subtle(if self.entries.is_empty() {
                        "В этом классификаторе пока нет записей"
                    } else {
                        "Нет подходящих записей"
                    }));
                }
                for i in range {
                    let e = &self.entries[self.shown[i]];
                    let (r, hit) = ui
                        .allocate_exact_size(vec2(ui.available_width(), ROW), egui::Sense::click());
                    let active = self.highlight == Some(i);
                    let selected = self.selected == Some(e.id);
                    let bg = if active {
                        pal.select
                    } else if hit.hovered() {
                        pal.board
                    } else {
                        pal.base
                    };
                    ui.painter().rect_filled(r, 0., bg);
                    ui.painter().line_segment(
                        [r.left_bottom(), r.right_bottom()],
                        Stroke::new(1.0_f32, pal.line),
                    );
                    let left = r.left() + 12. + 12. * e.depth.min(6) as f32;
                    let right = r.right() - 88.;
                    let long = e.value != e.name;
                    let title = if e.value.is_empty() {
                        "Нет значения"
                    } else {
                        &e.value
                    };
                    label_at(
                        ui,
                        pos2(left, r.center().y - if long { 9. } else { 0. }),
                        right,
                        title,
                        14.,
                        true,
                        if e.value.is_empty() {
                            pal.muted
                        } else {
                            pal.ink
                        },
                    );
                    if long {
                        label_at(
                            ui,
                            pos2(left, r.center().y + 10.),
                            right,
                            &e.name,
                            12.,
                            false,
                            pal.muted,
                        );
                    }
                    label_at(
                        ui,
                        pos2(right + 4., r.center().y),
                        r.right() - 6.,
                        &format!("#{}", e.id),
                        12.,
                        false,
                        pal.muted,
                    );
                    if selected {
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(r.min, vec2(3., ROW - 1.)),
                            0.,
                            pal.accent,
                        );
                    }
                    let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if hit.clicked() || hit.double_clicked() {
                        self.choose(i);
                        submit |= hit.double_clicked();
                    }
                }
            });
        });
        if !self.error.is_empty() {
            ui.add(egui::Label::new(RichText::new(&self.error).color(pal.danger)).truncate())
                .on_hover_text(&self.error);
        } else if no_match && !self.query.trim().is_empty() {
            ui.label(subtle("Уточните запрос или очистите строку поиска"));
        } else {
            let text = match self.selected {
                Some(id) => self.entries.iter().find(|e| e.id == id).map_or_else(
                    || format!("Не найдена запись #{id}"),
                    |e| format!("Выбрано   {}   #{id}", e.name),
                ),
                None if self.original.is_some() => {
                    "Связь будет удалена после применения".to_owned()
                }
                None => "Нет связи".to_owned(),
            };
            ui.add(egui::Label::new(subtle(&text)).truncate())
                .on_hover_text(text);
        }
        ui.separator();
        let mut keep = true;
        ui.horizontal(|ui| {
            let ready = self.ready();
            let clicked = ui
                .add_enabled_ui(ready, |ui| primary(ui, "Применить").clicked())
                .inner;
            if ready && (clicked || submit) {
                match self.apply(doc) {
                    Ok(()) => keep = false,
                    Err(e) => self.error = format!("{e:#}"),
                }
            }
            if ui.button("Отмена").clicked() {
                keep = false;
            }
            if ui
                .add_enabled(self.selected.is_some(), egui::Button::new("Убрать связь"))
                .clicked()
            {
                self.clear();
            }
        });
        keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Example {
        app: Editor,
        sales: Id,
        team: Id,
        job: Id,
        link: Id,
        order: Id,
        people: [Id; 2],
    }
    fn demo() -> Example {
        let mut p = Project::demo();
        let sales = p.add_catalog("Отгрузки").unwrap();
        let team = p.add_catalog("Команда").unwrap();
        let job = p.add_column(team, "Должность", "Text", -1).unwrap();
        let link = p
            .add_column(sales, "Диспетчер", "OtherElement", team)
            .unwrap();
        let order = p.add_item(sales, -1, "Заказ").unwrap();
        let people =
            ["Мария Бурова", "Наталья Сомова"].map(|name| p.add_item(team, -1, name).unwrap());
        for id in people {
            p.db.set_cell(id, job, "Старший диспетчер").unwrap();
        }
        p.db.set_reference_caption(link, job).unwrap();
        p.db.set_cell(order, link, &format!("#{}", people[0]))
            .unwrap();
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(p, true);
        app.switch(View::Catalog);
        app.select_data_source(sales);
        app.catalog.item = order;
        Example {
            app,
            sales,
            team,
            job,
            link,
            order,
            people,
        }
    }
    #[test]
    fn search_for_a_duplicate_by_caption_name_or_number_and_cancel_or_undo() {
        let Example {
            mut app,
            link,
            order,
            people,
            ..
        } = demo();
        let before = app.project().rsf().unwrap();
        app.edit_cell(order, link);
        let Some(Dialog::Reference(mut form)) = app.dialog.take() else {
            panic!()
        };
        form.query = "СТАРШИЙ".into();
        form.filter();
        assert_eq!(form.shown.len(), 2);
        form.move_by(true);
        assert_eq!(form.selected, Some(people[1]));
        form.move_by(false);
        assert_eq!(form.selected, Some(people[0]));
        for term in ["СоМова".into(), format!("#{}", people[1])] {
            form.query = term;
            form.filter();
            assert_eq!(form.shown.len(), 1);
            assert_eq!(form.selected, Some(people[1]));
        }
        assert!(!app.doc.dirty());
        form.apply(&mut app.doc).unwrap();
        assert_eq!(app.project().db.reference_id(order, link), Some(people[1]));
        assert_eq!(
            app.project().db.display_cell(order, link),
            "Старший диспетчер"
        );
        assert!(app.doc.undo());
        assert_eq!(app.project().rsf().unwrap(), before);
        assert!(app.doc.redo());
        assert_eq!(app.project().db.reference_id(order, link), Some(people[1]));
    }
    #[test]
    fn no_result_keeps_the_old_value_clear_is_explicit_and_stale_drafts_are_rejected() {
        let Example {
            mut app,
            link,
            order,
            people,
            ..
        } = demo();
        let mut form = Selector::new(&app.doc, order, link).unwrap();
        form.query = "#9999999".into();
        form.filter();
        assert!(form.shown.is_empty() && !form.ready());
        assert!(form.apply(&mut app.doc).is_err());
        assert!(!app.doc.dirty());
        assert_eq!(app.project().db.reference_id(order, link), Some(people[0]));
        form.clear();
        assert!(form.ready());
        form.apply(&mut app.doc).unwrap();
        assert_eq!(app.project().db.reference_id(order, link), None);
        form.choose(1);
        assert!(form.apply(&mut app.doc).is_err());
        let next = Selector::new(&app.doc, order, link).unwrap();
        assert!(!next.ready());
    }
    #[test]
    fn change_the_display_field_without_renaming_or_reordering_and_set_it_on_creation() {
        let Example {
            mut app,
            sales,
            team,
            job,
            link,
            order,
            people,
        } = demo();
        let title = app
            .project()
            .db
            .qualifier(team)
            .unwrap()
            .id("ATTRIBUTE_FOR_NAME");
        let before = app.project().clone();
        let field = |a| Form::Attribute {
            name: "Диспетчер".into(),
            rank: 2,
            q: sales,
            attr: link,
            caption: Some(a),
            chart: None,
            variants: None,
            currency: None,
        };
        app.apply_data(&field(job));
        assert!(!app.doc.dirty());
        app.apply_data(&field(title));
        let diff = before.compare(app.project()).unwrap();
        assert_eq!(diff.changes.len(), 1);
        assert_eq!(diff.changes[0].fields.len(), 1);
        assert_eq!(app.project().db.display_cell(order, link), "Мария Бурова");
        assert_eq!(app.project().db.reference_id(order, link), Some(people[0]));
        assert!(app.doc.undo());
        assert_eq!(
            app.project().db.display_cell(order, link),
            "Старший диспетчер"
        );
        let kind = KINDS.iter().position(|k| k.0 == "OtherElement").unwrap();
        app.apply_data(&Form::Column {
            q: sales,
            name: "Ответственный".into(),
            kind,
            target: team,
            caption: Some(job),
            chart: None,
            variants: None,
            currency: None,
            existing: -1,
            table: None,
        });
        let a = app.project().db.columns(sales)[2].attr();
        assert_eq!(app.project().db.reference_setting(a), Some((team, job)));
        assert!(app.doc.undo() && !app.doc.dirty());
    }
}
