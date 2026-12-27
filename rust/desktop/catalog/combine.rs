//! Pick the record to keep, inspect duplicates, and decide conflicting cells
//! before making one edit. Selecting or filtering candidates is local only.
use super::*;
use std::collections::BTreeSet;
use tamus::catalog::ItemMerge;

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
    plan: Option<ItemMerge>,
    decisions: Vec<Option<usize>>,
    error: String,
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
        let show = self
            .candidates
            .iter()
            .filter(|r| r.query.contains(&needle))
            .collect::<Vec<_>>();
        if show.is_empty() {
            ui.label(subtle(if self.candidates.is_empty() {
                "В этом классификаторе пока одна запись."
            } else {
                "Не найдено. Измените поиск."
            }));
            return;
        }
        ScrollArea::vertical()
            .id_salt("combine-items")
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
        let moved = plan.fields().iter().filter(|f| !f.needs_decision()).count();
        let summary = plan
            .usage
            .counts()
            .into_iter()
            .filter(|&(_, n)| n > 0)
            .map(|(name, n)| format!("{name} · {n}"))
            .collect::<Vec<_>>()
            .join("     ");
        let decided = self.decisions.iter().flatten().count();
        ui.label(subtle(format!(
            "Объединяется записей · {}     Без споров · {moved}     Выбрано · {decided} из {}",
            plan.sources().len() + 1,
            self.decisions.len()
        )));
        ScrollArea::vertical().id_salt("combine-fields").max_height(height).show(ui,|ui|{
            if !summary.is_empty(){ui.label(subtle(summary));}
            if !self.decisions.is_empty(){
                ui.label("Выберите, какие значения останутся в основной записи.");
            }
            for (i,field) in plan.conflicts().enumerate(){
                ui.group(|ui|{
                    ui.set_min_width((ui.available_width()-2.).max(30.));
                    ui.label(bold(&field.title,14.));
                    for (n,v) in field.options.iter().enumerate(){
                        ui.horizontal(|ui|{
                            let w=ui.available_width();
                            let option=ui.radio_value(&mut self.decisions[i],Some(n),"");
                            let source=ui.add_sized(vec2(w*0.35,22.),egui::Label::new(subtle(&v.source)).truncate().sense(egui::Sense::click())).on_hover_text(&v.source);
                            let value=ui.add(egui::Label::new(&v.text).truncate().sense(egui::Sense::click())).on_hover_text(&v.text);
                            if option.clicked() || source.clicked() || value.clicked(){
                                self.decisions[i]=Some(n);
                                self.error.clear();
                            }
                        });
                    }
                });
            }
            if moved>0{
                ui.label(bold("Перенесутся автоматически",14.));
                for field in plan.fields().iter().filter(|f|!f.needs_decision()){
                    let v=&field.options[0];
                    let title=format!("{}  ·  {}",field.title,v.text);
                    ui.add(egui::Label::new(&title).truncate()).on_hover_text(format!("{title}\n{}",v.source));
                }
            }
            ui.separator();
            ui.label(subtle("Связи перейдут к основной записи. Остальные отмеченные записи исчезнут. Отменить объединение можно одним действием."));
        });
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
