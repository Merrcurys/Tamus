//! Pick the record to keep, inspect duplicates, and decide conflicting cells
//! before making one edit. Selecting or filtering candidates is local only.
use super::*;
use std::collections::BTreeSet;
use tamus::catalog::ItemMerge;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Line {
    Heading {
        field: usize,
        decision: usize,
    },
    Choice {
        field: usize,
        decision: usize,
        value: usize,
    },
    Transfers,
    Transfer(usize),
}

#[derive(Default)]
struct Values {
    query: String,
    large: bool,
    transfers: usize,
    rows: Vec<Line>,
    summary: String,
}
impl Values {
    fn new(plan: &ItemMerge) -> Self {
        let mut values = Self {
            summary: plan
                .usage
                .counts()
                .into_iter()
                .filter(|&(_, n)| n > 0)
                .map(|(name, n)| format!("{name} · {n}"))
                .collect::<Vec<_>>()
                .join("     "),
            transfers: plan.fields().iter().filter(|f| !f.needs_decision()).count(),
            ..Default::default()
        };
        values.filter(plan);
        values.large = values.rows.len() > 12;
        values
    }
    // Preserve positions in the complete plan even while a search hides
    // earlier fields or choices. Only the visible rows get a text layout.
    fn filter(&mut self, plan: &ItemMerge) {
        self.rows.clear();
        let needle = normalized(&self.query);
        let number = exact_id(&needle);
        let matches = |s: &str| needle.is_empty() || normalized(s).contains(&needle);
        let mut automatic = vec![];
        let mut decision = 0;
        for (field, entry) in plan.fields().iter().enumerate() {
            let all = number.is_none() && matches(&entry.title);
            let mut first = true;
            for (value, v) in entry.options.iter().enumerate() {
                if let Some(id) = number {
                    if v.item != id && !v.source.split_whitespace().any(|s| exact_id(s) == Some(id))
                    {
                        continue;
                    }
                } else if !all && !matches(&v.source) && !matches(&v.text) {
                    continue;
                }
                if entry.needs_decision() {
                    if first {
                        self.rows.push(Line::Heading { field, decision });
                        first = false;
                    }
                    self.rows.push(Line::Choice {
                        field,
                        decision,
                        value,
                    });
                } else {
                    automatic.push(Line::Transfer(field));
                }
            }
            if entry.needs_decision() {
                decision += 1;
            }
        }
        if !automatic.is_empty() {
            self.rows.push(Line::Transfers);
            self.rows.extend(automatic);
        }
    }
    fn first_open(&self, choices: &[Option<usize>]) -> Option<usize> {
        self.rows.iter().position(
            |row| matches!(row,Line::Heading{decision,..} if choices[*decision].is_none()),
        )
    }
}

struct Candidate {
    id: Id,
    title: String,
    query: String,
    same: bool,
    ancestor: bool,
}
pub(in crate::desktop) struct Draft {
    revision: u64,
    keep: Id,
    name: String,
    filter: String,
    candidates: Vec<Candidate>,
    selected: BTreeSet<Id>,
    values: Values,
    plan: Option<ItemMerge>,
    decisions: Vec<Option<usize>>,
    error: String,
}

pub(super) fn exact_id(s: &str) -> Option<Id> {
    s.strip_prefix(['#', '№'])?
        .trim()
        .parse::<Id>()
        .ok()
        .filter(|n| *n >= 0)
}
fn normalized(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
impl Draft {
    fn new(p: &Project, revision: u64, keep: Id) -> Result<Self> {
        let db = &p.db;
        let q = db
            .element(keep)
            .context("Сначала выберите элемент")?
            .qualifier();
        let name = db.label(keep);
        let key = normalized(name);
        let mut parents = BTreeSet::new();
        let mut parent = db.parent(keep);
        while parent >= 0 && parents.insert(parent) {
            parent = db.parent(parent);
        }
        let mut candidates = vec![];
        for (id, _) in db.item_tree(q) {
            if id == keep {
                continue;
            }
            let label = db.label(id);
            let current = db.parent(id);
            let caption = if current < 0 {
                String::new()
            } else {
                format!("  /  {}", db.label(current))
            };
            let title = format!("{label}  ·  #{id}{caption}");
            candidates.push(Candidate {
                id,
                same: normalized(label) == key,
                ancestor: parents.contains(&id),
                query: normalized(&title),
                title,
            });
        }
        candidates.sort_by_key(|c| !c.same);
        Ok(Self {
            revision,
            keep,
            name: format!("{name}  ·  #{keep}"),
            filter: String::new(),
            candidates,
            selected: Default::default(),
            values: Values::default(),
            plan: None,
            decisions: Vec::new(),
            error: String::new(),
        })
    }
    fn compare(&mut self, p: &Project) {
        let selected = self.selected.iter().copied().collect::<Vec<_>>();
        match p.plan_item_merge(self.keep, &selected) {
            Err(e) => self.error = format!("{e:#}"),
            Ok(plan) => {
                self.decisions = vec![None; plan.conflicts().count()];
                self.values = Values::new(&plan);
                self.plan = Some(plan);
                self.error.clear();
            }
        }
    }
    fn pick(&mut self, ui: &mut Ui, height: f32) {
        let same = self
            .candidates
            .iter()
            .filter(|c| c.same && !c.ancestor)
            .count();
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 300.).max(138.);
            ui.add(
                TextEdit::singleline(&mut self.filter)
                    .desired_width(width)
                    .hint_text("Найти по названию, номеру или родителю"),
            );
            if ui
                .add_enabled(
                    same > 0,
                    egui::Button::new(format!("Отметить совпадения · {same}")),
                )
                .clicked()
            {
                self.filter.clear();
                self.selected.extend(
                    self.candidates
                        .iter()
                        .filter(|c| c.same && !c.ancestor)
                        .map(|c| c.id),
                );
                self.error.clear();
            }
            if ui
                .add_enabled(!self.selected.is_empty(), egui::Button::new("Снять все"))
                .clicked()
            {
                self.selected.clear();
                self.error.clear();
            }
        });
        let needle = normalized(&self.filter);
        let number = exact_id(&needle);
        let large = self.candidates.len() > 12;
        let show = self
            .candidates
            .iter()
            .filter(|r| number.map_or_else(|| r.query.contains(&needle), |n| r.id == n))
            .collect::<Vec<_>>();
        if show.is_empty() {
            if large {
                ui.set_min_height(ui.min_size().y + height + ui.spacing().item_spacing.y);
            }
            ui.label(subtle(if self.candidates.is_empty() {
                "В этом классификаторе пока одна запись."
            } else {
                "Не найдено. Измените поиск."
            }));
            return;
        }
        ScrollArea::vertical()
            .id_salt(("combine-items", self.keep))
            .auto_shrink([false, !large])
            .max_height(height)
            .show_rows(ui, 25., show.len(), |ui, range| {
                for n in range {
                    let row = show[n];
                    ui.push_id(row.id, |ui| {
                        ui.horizontal(|ui| {
                            let mut checked = self.selected.contains(&row.id);
                            let tick = ui.add_enabled(
                                !row.ancestor,
                                egui::Checkbox::without_text(&mut checked),
                            );
                            let status = if row.ancestor {
                                "Родитель"
                            } else if row.same {
                                "То же имя"
                            } else {
                                ""
                            };
                            let width = (ui.available_width() - 121.).max(10.);
                            let label = ui
                                .add_enabled_ui(!row.ancestor, |ui| {
                                    ui.add_sized(
                                        vec2(width, 25.),
                                        egui::Button::selectable(checked, &row.title).truncate(),
                                    )
                                    .on_hover_text(&row.title)
                                })
                                .inner;
                            if label.clicked() {
                                checked = !checked;
                            }
                            if (tick.changed() || label.clicked()) && !row.ancestor {
                                if checked {
                                    self.selected.insert(row.id);
                                } else {
                                    self.selected.remove(&row.id);
                                }
                                self.error.clear();
                            }
                            if row.ancestor {
                                ui.label(subtle(status)).on_hover_text(
                                    "Сначала перенесите основную запись из этой ветки.",
                                );
                            } else if row.same {
                                ui.label(subtle(status).color(palette().accent));
                            }
                        });
                    });
                }
            });
    }
    fn preview(&mut self, ui: &mut Ui, height: f32) {
        let Some(plan) = &self.plan else {
            return;
        };
        let values = &mut self.values;
        let decided = self.decisions.iter().flatten().count();
        let total = self.decisions.len();
        ui.label(subtle(format!(
            "Всего записей · {}     Перенесутся автоматически · {}     Выбрано · {decided} из {total}",
            plan.sources().len()+1,values.transfers
        )));
        let top = ui.cursor().min.y;
        if !values.summary.is_empty() {
            ui.label(subtle(&values.summary));
        }
        let mut scroll = ScrollArea::vertical().id_salt(("combine-fields", self.keep));
        let mut offset = None;
        if values.large {
            ui.horizontal(|ui| {
                let mut changed = ui
                    .add(
                        TextEdit::singleline(&mut values.query)
                            .desired_width((ui.available_width() - 248.).max(122.))
                            .hint_text("Найти поле, значение или номер"),
                    )
                    .changed();
                if ui
                    .add_enabled(!values.query.is_empty(), egui::Button::new("Сбросить"))
                    .clicked()
                {
                    values.query.clear();
                    changed = true;
                }
                if changed {
                    values.filter(plan);
                    offset = Some(0);
                }
                if ui
                    .add_enabled(decided < total, egui::Button::new("К нерешённому"))
                    .clicked()
                {
                    values.query.clear();
                    values.filter(plan);
                    offset = values.first_open(&self.decisions);
                }
            });
        } else if total > 0 {
            ui.label("Выберите, какие значения останутся в основной записи.");
        }
        let available = (height - (ui.cursor().min.y - top) - 29.).max(64.);
        if values.rows.is_empty() {
            if !values.query.is_empty() {
                ui.allocate_ui(vec2(ui.available_width(), available), |ui| {
                    ui.set_min_height(available);
                    ui.label(subtle("Нет совпадений. Измените поиск."));
                });
            }
        } else {
            ui.scope(|ui| {
                const H: f32 = 28.;
                ui.spacing_mut().item_spacing.y = 2.;
                if let Some(i) = offset {
                    scroll =
                        scroll.vertical_scroll_offset(i as f32 * (H + ui.spacing().item_spacing.y));
                }
                scroll
                    .auto_shrink([false, !values.large])
                    .max_height(available)
                    .show_rows(ui, H, values.rows.len(), |ui, range| {
                        for i in range {
                            let row = values.rows[i];
                            let clickable = matches!(row, Line::Choice { .. });
                            let sense = if clickable {
                                egui::Sense::click()
                            } else {
                                egui::Sense::hover()
                            };
                            let (r, response) =
                                ui.allocate_exact_size(vec2(ui.available_width(), H), sense);
                            let colors = palette();
                            let start = r.left_center() + vec2(8., 0.);
                            let end = r.right() - 6.;
                            match row {
                                Line::Heading { .. } | Line::Transfers => {
                                    let (title, state) =
                                        if let Line::Heading { field, decision } = row {
                                            (
                                                plan.fields()[field].title.as_str(),
                                                if self.decisions[decision].is_some() {
                                                    "Выбрано"
                                                } else {
                                                    "Нужен выбор"
                                                },
                                            )
                                        } else {
                                            ("Перенесутся автоматически", "")
                                        };
                                    ui.painter().rect_filled(r, 5., colors.base);
                                    label_at(ui, start, end - 116., title, 14., true, colors.ink);
                                    ui.painter().text(
                                        pos2(end, r.center().y),
                                        egui::Align2::RIGHT_CENTER,
                                        state,
                                        egui::FontId::proportional(13.),
                                        colors.muted,
                                    );
                                    response.on_hover_text(title);
                                }
                                Line::Choice {
                                    field,
                                    decision,
                                    value,
                                } => {
                                    let v = &plan.fields()[field].options[value];
                                    let selected = self.decisions[decision] == Some(value);
                                    response.widget_info(|| {
                                        egui::WidgetInfo::selected(
                                            egui::WidgetType::RadioButton,
                                            true,
                                            selected,
                                            format!("{} · {}", v.source, v.text),
                                        )
                                    });
                                    if response.clicked() {
                                        self.decisions[decision] = Some(value);
                                        self.error.clear();
                                    }
                                    if response.hovered() || selected || response.has_focus() {
                                        ui.painter().rect_filled(
                                            r,
                                            5.,
                                            if selected || response.has_focus() {
                                                colors.select
                                            } else {
                                                colors.base
                                            },
                                        );
                                    }
                                    let dot = start + vec2(9., 0.);
                                    ui.painter().circle_stroke(
                                        dot,
                                        7.,
                                        egui::Stroke::new(
                                            1.3_f32,
                                            if selected {
                                                colors.accent
                                            } else {
                                                colors.muted
                                            },
                                        ),
                                    );
                                    if selected {
                                        ui.painter().circle_filled(dot, 4., colors.accent);
                                    }
                                    let mid = r.left() + 0.40 * r.width();
                                    label_at(
                                        ui,
                                        start + vec2(28., 0.),
                                        mid - 10.,
                                        &v.source,
                                        13.,
                                        false,
                                        colors.muted,
                                    );
                                    label_at(
                                        ui,
                                        pos2(mid, start.y),
                                        end,
                                        &v.text,
                                        14.,
                                        selected,
                                        colors.ink,
                                    );
                                    response
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_ui(|ui| {
                                            ui.label(&v.source);
                                            ui.label(&v.text);
                                        });
                                }
                                Line::Transfer(field) => {
                                    let f = &plan.fields()[field];
                                    let v = &f.options[0];
                                    let title = format!("{}  ·  {}", f.title, v.text);
                                    label_at(ui, start, end, &title, 14., false, colors.ink);
                                    response.on_hover_ui(|ui| {
                                        ui.label(&v.source);
                                        ui.label(title);
                                    });
                                }
                            }
                        }
                    });
            });
        }
        ui.add(egui::Label::new(subtle("Отмеченные записи исчезнут. Их связи перейдут к основной. Отменить можно одним действием.")).wrap());
    }
}
impl Editor {
    pub(super) fn start_combine(&mut self, keep: Id) {
        if let Some(f) = self.result(Draft::new(self.project(), self.doc.revision(), keep)) {
            self.dialog = Some(Dialog::CombineItems(Box::new(f)));
        }
    }
    fn finish_combine(&mut self, f: &mut Draft) -> bool {
        if f.revision != self.doc.revision() {
            f.error = "Проект изменился. Откройте сравнение заново.".into();
            return false;
        }
        let Some(plan) = f.plan.as_ref() else {
            return false;
        };
        let Some(selected) = f.decisions.iter().copied().collect::<Option<Vec<_>>>() else {
            return false;
        };
        match self.doc.edit("Объединение записей", |p| {
            plan.apply(p, &selected)
        }) {
            Err(e) => {
                f.error = format!("{e:#}");
                false
            }
            Ok(()) => {
                self.catalog.filter.clear();
                self.catalog.review = Default::default();
                self.catalog.item = f.keep;
                self.catalog.reveal_item = true;
                self.notify(format!("Объединено записей · {}", plan.sources().len() + 1));
                true
            }
        }
    }
    pub(in crate::desktop) fn combine_dialog(&mut self, ui: &mut Ui, f: &mut Draft) -> bool {
        let screen = ui.ctx().screen_rect();
        let width = (screen.width() - 96.).clamp(470., 699.);
        let h = (screen.height() - if f.error.is_empty() { 236. } else { 312. }).clamp(110., 395.);
        ui.set_width(width);
        let preview = f.plan.is_some();
        ui.heading(if preview {
            "Проверка объединения"
        } else {
            "Объединение записей"
        });
        ui.horizontal(|ui| {
            ui.label(subtle("Основная запись"));
            ui.add(egui::Label::new(bold(&f.name, 15.)).truncate())
                .on_hover_text(&f.name);
        });
        if preview {
            f.preview(ui, h);
        } else {
            ui.label("Отметьте записи, которые нужно присоединить к основной.");
            f.pick(ui, h);
        }
        if !f.error.is_empty() {
            ScrollArea::vertical()
                .id_salt("combine-message")
                .max_height(58.)
                .show(ui, |ui| {
                    ui.colored_label(palette().danger, &f.error);
                });
        }
        ui.separator();
        let mut keep = true;
        ui.horizontal(|ui| {
            if preview {
                let ready = f.decisions.iter().all(Option::is_some);
                if ui
                    .add_enabled_ui(ready, |ui| primary(ui, "Объединить"))
                    .inner
                    .clicked()
                {
                    keep = !self.finish_combine(f);
                }
                if ui.button("Назад").clicked() {
                    f.plan = None;
                    f.error.clear();
                }
            } else {
                let count = f.selected.len();
                if ui
                    .add_enabled_ui(count > 0, |ui| primary(ui, &format!("Сравнить · {count}")))
                    .inner
                    .clicked()
                {
                    f.compare(self.project());
                }
            }
            if ui.button("Отмена").clicked() {
                keep = false;
            }
        });
        keep
    }
}

#[cfg(feature = "screenshot")]
impl Editor {
    pub(in crate::desktop) fn test_combine(&mut self, step: &str) {
        self.switch(View::Catalog);
        let q = self.catalog.q;
        let id = self.project().db.item_tree(q)[0].0;
        self.catalog.item = id;
        self.start_combine(id);
        if let Some(Dialog::CombineItems(f)) = &mut self.dialog {
            f.selected.extend(
                f.candidates
                    .iter()
                    .filter(|r| r.same && !r.ancestor)
                    .map(|r| r.id),
            );
            if step == "combine-preview" {
                f.compare(self.doc.project());
                assert!(f.plan.is_some(), "{}", f.error);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tamus::editing::Session;
    fn setup() -> (Editor, Draft, Id, Id, Id) {
        let mut p = Project::demo();
        let q = p.add_catalog("Роли").unwrap();
        let parent = p.add_item(q, -1, "Планирование").unwrap();
        let keep = p.add_item(q, parent, "Планирование").unwrap();
        let old = p.add_item(q, -1, "Планирование").unwrap();
        let extra = p.add_item(q, old, "Начальник").unwrap();
        let key = p.add_column(q, "Телефон", "Text", -1).unwrap();
        p.db.set_cell(keep, key, "127").unwrap();
        p.db.set_cell(old, key, "203").unwrap();
        let mut editor = Editor::new(Preferences::default());
        editor.doc = Session::new(p, true);
        editor.switch(View::Catalog);
        editor.select_data_source(q);
        editor.start_combine(keep);
        let Some(Dialog::CombineItems(f)) = editor.dialog.take() else {
            panic!("Не открылось сравнение")
        };
        (editor, *f, old, extra, key)
    }
    #[test]
    fn only_a_complete_choice_commits_and_a_single_undo_restores_the_original_rows() {
        let (mut editor, mut f, old, extra, key) = setup();
        assert_eq!(f.candidates.iter().filter(|c| c.same).count(), 2);
        assert!(f.candidates.iter().any(|c| c.same && c.ancestor));
        assert!(f.selected.is_empty());
        f.selected.insert(old);
        f.compare(editor.project());
        let before = editor.project().rsf().unwrap();
        assert_eq!(f.decisions, vec![None]);
        assert!(!editor.finish_combine(&mut f));
        assert!(!editor.doc.dirty() && editor.doc.can_undo().is_none());
        f.decisions[0] = Some(1);
        assert!(editor.finish_combine(&mut f));
        assert_eq!(editor.catalog.item, f.keep);
        assert!(editor.catalog.reveal_item);
        let db = &editor.project().db;
        assert!(db.element(old).is_none());
        assert_eq!(db.parent(extra), f.keep);
        assert_eq!(db.cell(f.keep, key), "203");
        let done = editor.project().rsf().unwrap();
        assert!(editor.doc.undo() && !editor.doc.undo());
        assert_eq!(editor.project().rsf().unwrap(), before);
        assert!(editor.doc.redo());
        assert_eq!(editor.project().rsf().unwrap(), done);
    }
    #[test]
    fn filtering_preserves_global_field_and_choice_indices() {
        let mut p = Project::empty();
        let q = p.add_catalog("Регионы").unwrap();
        let phone = p.add_column(q, "Телефон", "Text", -1).unwrap();
        let city = p.add_column(q, "Город", "Text", -1).unwrap();
        let mut ids = Vec::new();
        for n in 0..15 {
            let item = p.add_item(q, -1, "Участок").unwrap();
            p.db.set_cell(item, phone, &format!("912-{n:04}")).unwrap();
            p.db.set_cell(item, city, &format!("Район {n}")).unwrap();
            ids.push(item);
        }
        let plan = p.plan_item_merge(ids[0], &ids[1..]).unwrap();
        let mut values = Values::new(&plan);
        assert!(values.large);
        assert_eq!(values.first_open(&[None, None]), Some(0));
        values.query = "  РАЙОн  13".into();
        values.filter(&plan);
        assert_eq!(
            values.rows,
            [
                Line::Heading {
                    field: 1,
                    decision: 1
                },
                Line::Choice {
                    field: 1,
                    decision: 1,
                    value: 13
                },
            ]
        );
        values.query = format!("#{}", ids[1]);
        values.filter(&plan);
        assert_eq!(values.rows.len(), 4);
        assert!(matches!(values.rows[1], Line::Choice { value: 1, .. }));
        assert!(matches!(values.rows[3], Line::Choice { value: 1, .. }));
        assert_eq!(exact_id("№ 13"), Some(13));
        assert_eq!(exact_id("#12 текст"), None);
        values.query.clear();
        values.filter(&plan);
        assert_eq!(values.first_open(&[Some(6), None]), Some(16));
        assert_eq!(values.first_open(&[Some(6), Some(13)]), None);
        plan.apply(&mut p, &[6, 13]).unwrap();
        assert_eq!(p.db.cell(ids[0], city), "Район 13");
        assert_eq!(p.db.cell(ids[0], phone), "912-0006");
    }
    #[test]
    fn a_changed_document_invalidates_even_a_fully_resolved_dialog() {
        let (mut editor, mut f, old, _, key) = setup();
        f.selected.insert(old);
        f.compare(editor.project());
        f.decisions[0] = Some(1);
        editor
            .doc
            .edit("Телефон", |p| p.db.set_cell(f.keep, key, "902"))
            .unwrap();
        assert!(!editor.finish_combine(&mut f));
        assert!(!f.error.is_empty());
        assert_eq!(editor.project().db.cell(f.keep, key), "902");
        assert!(editor.project().db.element(old).is_some());
        assert_eq!(editor.doc.can_undo(), Some("Телефон"));
    }
}
