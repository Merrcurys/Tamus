//! Draft a complete ordered list before writing it in the same undo step
//! as its attribute. The selection shown in cells uses this order too.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use tamus::{Database, catalog::VariantOption};

#[derive(Default)]
pub(in crate::desktop) struct Draft {
    list: Vec<VariantOption>,
    original: Vec<VariantOption>,
    discard: bool,
    keys: Vec<usize>,
    uses: BTreeMap<Id, usize>,
    serial: usize,
    focus: Option<usize>,
    pub(super) error: String,
}
enum Change {
    Add(usize),
    Move(usize, usize),
    Delete(usize),
    Paste(usize, String),
}
impl Draft {
    pub(super) fn read(db: &Database, a: Id) -> Option<Box<Self>> {
        if db.kind(a) != "Variant" {
            return None;
        }
        let list = db.variant_options(a);
        let serial = list.len();
        Some(Box::new(Self {
            original: list.clone(),
            list,
            keys: (0..serial).collect(),
            uses: db.variant_usage(a),
            serial,
            ..Default::default()
        }))
    }
    pub(super) fn guard(&mut self) -> bool {
        self.discard = self.list != self.original;
        self.discard
    }
    pub(super) fn confirm(&mut self, ui: &mut Ui) -> Option<bool> {
        if !self.discard {
            return None;
        }
        ui.heading("Закрыть список без сохранения?");
        ui.label("Изменения вариантов и параметров атрибута будут потеряны.");
        let mut keep = true;
        ui.horizontal(|ui| {
            if primary(ui, "Продолжить правку").clicked() {
                self.discard = false;
            }
            if ui.button("Закрыть без сохранения").clicked() {
                keep = false;
            }
        });
        Some(keep)
    }
    pub(super) fn options(&self) -> &[VariantOption] {
        &self.list
    }
    fn used(&self, i: usize) -> usize {
        self.list[i]
            .id
            .and_then(|id| self.uses.get(&id).copied())
            .unwrap_or_default()
    }
    fn change(&mut self, change: Change) {
        self.error.clear();
        let pos = match change {
            Change::Add(pos) => {
                self.list.insert(pos, VariantOption::new(""));
                self.keys.insert(pos, self.serial);
                self.serial += 1;
                pos
            }
            Change::Move(from, to) => {
                self.list.swap(from, to);
                self.keys.swap(from, to);
                to
            }
            Change::Delete(i) => {
                if self.used(i) > 0 {
                    return;
                }
                self.list.remove(i);
                self.keys.remove(i);
                i.min(self.list.len().saturating_sub(1))
            }
            Change::Paste(i, text) => {
                let mut lines = text
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .peekable();
                if lines.peek().is_none() {
                    return;
                }
                // Use a blank new line if available. Pasting over an existing
                // option must not rename every record using it.
                if self.list[i].id.is_none() && self.list[i].value.is_empty() {
                    self.list[i].value = lines.next().unwrap().into();
                }
                let more = lines.map(VariantOption::new).collect::<Vec<_>>();
                let n = more.len();
                self.list.splice(i + 1..i + 1, more);
                self.keys.splice(i + 1..i + 1, self.serial..self.serial + n);
                self.serial += n;
                i + n
            }
        };
        self.focus = (pos < self.list.len()).then_some(pos);
    }
    fn validation(&self) -> Option<String> {
        let mut names = BTreeSet::new();
        for (i, v) in self.list.iter().enumerate() {
            if v.value.trim().is_empty() {
                return Some(format!("Введите название пункта {} или удалите его", i + 1));
            }
            if !names.insert(&v.value) {
                return Some(format!("Пункт {} повторяет одно из названий", i + 1));
            }
        }
        None
    }
    pub(super) fn show(&mut self, ui: &mut Ui) -> (bool, bool) {
        let n = self.list.len();
        let mut action = None;
        let submit = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(bold(format!("Варианты  ·  {n}"), 15.));
            if ui.button("+  Пункт").clicked() {
                action = Some(Change::Add(n));
            }
            ui.label(subtle("Enter добавит строку"));
        });
        if n > 0 {
            let height = (ui.available_height() - 132.).clamp(72., 258.);
            let mut scroll = ScrollArea::vertical()
                .id_salt("variants")
                .max_height(height)
                .auto_shrink([false, true]);
            let focus = self.focus.take();
            if let Some(i) = focus {
                scroll =
                    scroll.vertical_scroll_offset(((i as f32 + 0.5) * 34. - height / 2.).max(0.));
            }
            ui.scope(|ui|{
                ui.spacing_mut().item_spacing=vec2(4.,4.);
                scroll.show_rows(ui,30.,n,|ui,range|{
                    for i in range{
                        let key=self.keys[i];
                        let used=self.used(i);
                        ui.push_id(key,|ui|{
                            ui.horizontal(|ui|{
                                let id=ui.id().with("value");
                                if ui.memory(|m|m.has_focus(id)){
                                    if let Some(text)=ui.input_mut(|input|{
                                        let k=input.events.iter().position(|event|matches!(event,egui::Event::Paste(s) if s.lines().count()>1))?;
                                        if let egui::Event::Paste(text)=input.events.remove(k){Some(text)}else{None}
                                    }){ action=Some(Change::Paste(i,text)); }
                                    if ui.input_mut(|input|input.consume_key(egui::Modifiers::NONE,Key::Enter)){
                                        action=Some(Change::Add(i+1));
                                    }
                                }
                                let w=(ui.available_width()-199.).max(105.);
                                ui.add_sized([33.,27.],egui::Label::new(subtle((i+1).to_string())).truncate());
                                let edit=ui.add_sized([w,27.],TextEdit::singleline(&mut self.list[i].value).id(id).hint_text("Новый вариант"));
                                if focus==Some(i){edit.request_focus();}
                                if edit.changed(){self.error.clear();}
                                ui.add_sized([49.,27.],egui::Label::new(subtle(used.to_string())).truncate())
                                    .on_hover_text(format!("Число записей с этим значением во всех классификаторах — {used}"));
                                let button=|s|egui::Button::new(s).min_size(vec2(29.,26.));
                                if ui.add_enabled(i>0,button("↑")).on_hover_text("Выше").clicked(){action=Some(Change::Move(i,i-1));}
                                if ui.add_enabled(i+1<n,button("↓")).on_hover_text("Ниже").clicked(){action=Some(Change::Move(i,i+1));}
                                if ui.add_enabled(used==0,button("×")).on_hover_text("Удалить пункт")
                                    .on_disabled_hover_text("Сначала замените этот вариант во всех записях").clicked(){action=Some(Change::Delete(i));}
                            });
                        });
                    }
                });
            });
        }
        if let Some(change) = action {
            self.change(change);
        }
        let issue = self.validation();
        let can_apply = issue.is_none();
        if let Some(msg) = issue
            .as_deref()
            .or_else(|| (!self.error.is_empty()).then_some(self.error.as_str()))
        {
            ui.add(egui::Label::new(RichText::new(msg).color(palette().danger)).truncate())
                .on_hover_text(msg);
        } else {
            let tip = if n == 0 {
                "Можно начать с пустого списка. Новые значения из ячеек добавляются автоматически."
            } else {
                "Число справа показывает, сколько записей изменится при переименовании. Можно вставить столбец из Excel."
            };
            ui.label(subtle(tip));
        }
        (can_apply, submit)
    }
}

pub(super) fn cell(ui: &mut Ui, db: &Database, a: Id, text: &mut String) -> bool {
    let options = db.variant_options(a);
    let known = options.iter().any(|e| e.value == *text);
    let mut submit = false;
    input(ui, "Значение", text).request_focus();
    if !text.is_empty() && !known {
        ui.label(subtle("Это значение добавится в конец списка"));
    } else {
        ui.label(subtle("Выберите пункт или введите новое значение"));
    }
    ScrollArea::vertical()
        .max_height(190.)
        .show_rows(ui, 26., options.len(), |ui, range| {
            for i in range {
                let v = &options[i].value;
                let response = ui.add_sized(
                    [ui.available_width() - 7., 26.],
                    egui::Button::selectable(text == v, v).truncate(),
                );
                if response.clicked() {
                    text.clone_from(v);
                }
                submit |= response.double_clicked();
            }
        });
    if ui.button("Очистить значение").clicked() {
        text.clear();
    }
    submit
}

#[cfg(test)]
mod tests {
    use super::*;
    fn form(app: &mut Editor) -> Form {
        app.new_column(
            app.catalog.q,
            KINDS.iter().position(|k| k.0 == "Variant").unwrap(),
        );
        let Some(Dialog::Data(mut form)) = app.dialog.take() else {
            panic!()
        };
        if let Form::Column { name, .. } = &mut form {
            *name = "Статус".into();
        }
        let d = form.variants().unwrap();
        d.change(Change::Add(0));
        d.change(Change::Paste(0, "Новый\r\n\r\nВ работе\nЗавершён\n".into()));
        form
    }
    fn demo() -> Editor {
        let mut p = Project::demo();
        let q = p.add_catalog("Заказы").unwrap();
        let item = p.add_item(q, -1, "Монтаж").unwrap();
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(p, true);
        app.switch(View::Catalog);
        app.select_data_source(q);
        app.catalog.item = item;
        app
    }
    #[test]
    fn closing_a_changed_draft_requires_confirmation_until_the_values_are_restored() {
        let mut app = demo();
        let mut f = form(&mut app);
        assert!(f.guard());
        let d = f.variants().unwrap();
        assert!(d.discard);
        d.list.clear();
        assert!(!f.guard());
        assert!(!app.doc.dirty());
    }
    #[test]
    fn new_attribute_pastes_rows_and_can_be_undone_in_one_step() {
        let mut app = demo();
        let original = app.project().rsf().unwrap();
        let mut form = form(&mut app);
        let draft = form.variants().unwrap();
        assert_eq!(
            draft.options(),
            ["Новый", "В работе", "Завершён"].map(VariantOption::new)
        );
        draft.change(Change::Move(0, 1));
        draft.change(Change::Delete(2));
        let list = draft.options().to_vec();
        assert_eq!(app.project().rsf().unwrap(), original);
        app.apply_data(&form);
        let db = &app.project().db;
        let a = db.columns(app.catalog.q)[1].attr();
        assert_eq!(
            db.variant_options(a)
                .iter()
                .map(|v| &v.value)
                .collect::<Vec<_>>(),
            list.iter().map(|v| &v.value).collect::<Vec<_>>()
        );
        assert!(app.doc.undo());
        assert_eq!(app.project().rsf().unwrap(), original);
    }
    #[test]
    fn a_pasted_column_cannot_overwrite_a_used_option_and_invalid_rows_cannot_be_submitted() {
        let mut app = demo();
        let new = form(&mut app);
        app.apply_data(&new);
        let q = app.catalog.q;
        let id = app.catalog.item;
        let a = app.project().db.columns(q)[1].attr();
        app.apply_data(&Form::Cell {
            id,
            a,
            text: "Новый".into(),
        });
        let mut edit = Form::Attribute {
            attr: a,
            q,
            rank: 2,
            name: "Статус".into(),
            caption: None,
            chart: None,
            variants: Draft::read(&app.project().db, a),
            currency: None,
        };
        let d = edit.variants().unwrap();
        assert_eq!(d.used(0), 1);
        d.change(Change::Delete(0));
        assert_eq!(d.list.len(), 3);
        d.change(Change::Paste(0, "Отменён\nНа проверке".into()));
        assert_eq!(d.list[0].value, "Новый");
        assert_eq!(d.list[1].value, "Отменён");
        assert_eq!(d.list.len(), 5);
        d.change(Change::Add(0));
        assert!(d.validation().is_some());
        d.list[0].value = "Новый".into();
        assert!(d.validation().is_some());
        d.change(Change::Delete(0));
        d.list[0].value = "Создан".into();
        assert!(d.validation().is_none());
        app.apply_data(&edit);
        assert_eq!(app.project().db.cell(id, a), "Создан");
        assert!(app.doc.undo());
        assert_eq!(app.project().db.cell(id, a), "Новый");
        assert_eq!(app.project().db.variant_options(a).len(), 3);
    }
}
