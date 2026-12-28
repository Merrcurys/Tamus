//! The suggestions are metadata. Editing the vocabulary never rewrites links.
use super::*;
use egui::{Label, Modifiers};
use std::collections::{BTreeMap, BTreeSet};

pub(in crate::desktop) struct Draft {
    revision: u64,
    attribute: Id,
    name: String,
    text: String,
    original: (String, String),
    counts: BTreeMap<String, usize>,
    error: String,
    discard: bool,
}
fn parse(s: &str) -> Vec<String> {
    s.lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
fn allowed(value: &str) -> bool {
    !value.is_empty() && !value.chars().any(char::is_control)
}
impl Draft {
    fn new(doc: &Session, attribute: Id) -> Option<Self> {
        let db = &doc.project().db;
        let name = db
            .matrix_info()
            .into_iter()
            .find(|m| m.attribute == attribute)?
            .name;
        let text = db.matrix_labels(attribute).join("\n");
        let mut counts = BTreeMap::new();
        for row in db
            .rows("element_lists")
            .iter()
            .filter(|r| r.live() && r.attr() == attribute)
        {
            let tag = row.get("CONNECTION_TYPE");
            if !tag.is_empty() {
                *counts.entry(tag.to_owned()).or_default() += 1;
            }
        }
        Some(Self {
            revision: doc.revision(),
            attribute,
            original: (name.clone(), text.clone()),
            name,
            text,
            counts,
            error: String::new(),
            discard: false,
        })
    }
    fn extend(&mut self, values: impl IntoIterator<Item = String>) {
        let mut seen = parse(&self.text)
            .into_iter()
            .map(|s| s.to_lowercase())
            .collect::<BTreeSet<_>>();
        for value in values {
            let s = value.trim();
            if allowed(s) && seen.insert(s.to_lowercase()) {
                if !self.text.is_empty() && !self.text.ends_with('\n') {
                    self.text.push('\n');
                }
                self.text.push_str(s);
            }
        }
        self.error.clear();
    }
    fn collect_tags(&mut self) {
        self.extend(self.counts.keys().cloned().collect::<Vec<_>>());
    }
    fn raci(&mut self) {
        self.extend(["R", "A", "C", "I"].map(str::to_owned));
    }
    fn apply(&self, doc: &mut Session) -> anyhow::Result<()> {
        anyhow::ensure!(
            doc.revision() == self.revision,
            "Проект изменился. Откройте настройки матрицы заново."
        );
        let labels = parse(&self.text);
        doc.edit("Название и метки матрицы", |p| {
            p.db.configure_matrix(self.attribute, &self.name, &labels)
        })
    }
    pub(in crate::desktop) fn guard(&mut self) -> bool {
        self.discard = self.original.0 != self.name || self.original.1 != self.text;
        self.discard
    }
}
pub(in crate::desktop::catalog) fn picker(
    ui: &mut Ui,
    db: &tamus::Database,
    a: Id,
    text: &mut String,
) {
    let labels = db.matrix_labels(a);
    if labels.is_empty() {
        return;
    }
    ui.menu_button("Выбрать", |ui| {
        if ui.selectable_label(text.is_empty(), "Без метки").clicked() {
            text.clear();
            ui.close();
        }
        ui.separator();
        ScrollArea::vertical().max_height(240.).show(ui, |ui| {
            for label in &labels {
                if ui
                    .add(egui::Button::selectable(label == text, label).wrap())
                    .clicked()
                {
                    text.clone_from(label);
                    ui.close();
                }
            }
        });
    });
}

impl Editor {
    pub(in crate::desktop) fn open_matrix_labels(&mut self, attr: Id) {
        if let Some(d) = Draft::new(&self.doc, attr) {
            self.dialog = Some(Dialog::MatrixLabels(Box::new(d)));
        }
    }
    pub(in crate::desktop) fn matrix_labels_dialog(&mut self, ui: &mut Ui, d: &mut Draft) -> bool {
        let size = ui.ctx().screen_rect().size();
        let width = (size.x - 90.).clamp(420., 755.);
        let h = (size.y - 352.).clamp(98., 335.);
        ui.set_width(width);
        let mut keep = true;
        ui.horizontal(|ui| {
            ui.heading("Метки матрицы");
            ui.label(subtle(format!("#{}", d.attribute)));
        });
        if d.discard {
            ui.label("Закрыть без сохранения названия и меток?");
            ui.horizontal_wrapped(|ui| {
                if primary(ui, "Продолжить правку").clicked() {
                    d.discard = false;
                }
                if ui.button("Закрыть без сохранения").clicked() {
                    keep = false;
                }
            });
            return keep;
        }
        let enter = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        ui.label("Название матрицы");
        if ui
            .add_sized([width, 26.], TextEdit::singleline(&mut d.name))
            .changed()
        {
            d.error.clear();
        }
        ui.add_space(6.);
        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            ui.label(bold("Варианты для выбора", 14.));
            ui.label(subtle("Одна метка в каждой строке"));
            ScrollArea::vertical()
                .id_salt("labels")
                .max_height(h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let w = ui.available_width();
                    if ui
                        .add_sized(
                            [w, h],
                            TextEdit::multiline(&mut d.text).hint_text("Например, Согласует"),
                        )
                        .changed()
                    {
                        d.error.clear();
                    }
                });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!d.counts.is_empty(), egui::Button::new("Из связей"))
                    .on_hover_text("Добавить однострочные метки этой матрицы")
                    .clicked()
                {
                    d.collect_tags();
                }
                if ui.button("+ RACI").clicked() {
                    d.raci();
                }
                if ui
                    .add_enabled(!d.text.is_empty(), egui::Button::new("Очистить"))
                    .clicked()
                {
                    d.text.clear();
                    d.error.clear();
                }
            });
            let ui = &mut cols[1];
            ui.label(bold("Метки на связях", 14.));
            ui.label(subtle("Нажмите на метку, чтобы добавить"));
            ScrollArea::vertical()
                .id_salt("used")
                .max_height(h + 30.)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if d.counts.is_empty() {
                        ui.label(subtle("Здесь появятся подписанные связи."));
                    }
                    let mut add = None;
                    for (tag, n) in &d.counts {
                        let response = ui
                            .horizontal(|ui| {
                                ui.add_sized([36., 23.], Label::new(bold(n.to_string(), 14.)));
                                ui.add_enabled(
                                    allowed(tag.trim()),
                                    egui::Button::new(tag).truncate(),
                                )
                            })
                            .inner;
                        if response.on_hover_text(tag).clicked() {
                            add = Some(tag.clone());
                        }
                    }
                    if let Some(s) = add {
                        d.extend([s]);
                    }
                });
        });
        ui.separator();
        ui.label(subtle(
            "R — исполняет, A — отвечает за результат, C — консультирует, I — получает информацию.",
        ));
        ui.label("Изменения списка сохранят метки на существующих связях.");
        if !d.error.is_empty() {
            ui.add(Label::new(RichText::new(&d.error).color(palette().danger)).wrap());
        }
        ui.horizontal_wrapped(|ui| {
            if primary(ui, "Применить").clicked() || enter {
                match d.apply(&mut self.doc) {
                    Ok(()) => {
                        self.sync_catalog();
                        self.notify("Настройки матрицы сохранены");
                        keep = false;
                    }
                    Err(e) => d.error = format!("{e:#}"),
                }
            }
            if ui.button("Отмена").clicked() {
                keep = d.guard();
            }
            ui.label(subtle(guide::shortcut("Ctrl+Enter")));
        });
        keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (Session, Draft, Id) {
        let mut p = Project::demo();
        let a = p.add_catalog("Роли").unwrap();
        let b = p.add_catalog("Документы").unwrap();
        let x = p.add_item(a, -1, "Эксперт").unwrap();
        let y = p.add_item(b, -1, "Счёт").unwrap();
        let z = p.add_item(b, -1, "Акт").unwrap();
        let attr = p.add_column(a, "Вход", "ElementList", b).unwrap();
        p.db.link(attr, x, y, Some("Согласование")).unwrap();
        p.db.link(attr, x, z, Some("Согласование")).unwrap();
        let doc = Session::new(p, true);
        let d = Draft::new(&doc, attr).unwrap();
        (doc, d, attr)
    }
    #[test]
    fn used_tags_and_raci_can_be_added_once_without_replacing_custom_entries() {
        let (mut doc, mut d, attr) = setup();
        assert_eq!(d.counts["Согласование"], 2);
        assert!(!d.guard());
        d.text = "r\r\nРазрешает\n".into();
        d.collect_tags();
        d.raci();
        d.raci();
        d.collect_tags();
        assert_eq!(
            parse(&d.text),
            ["r", "Разрешает", "Согласование", "A", "C", "I"]
        );
        assert!(d.guard());
        let before = doc.project().rsf().unwrap();
        d.name = "Распределение".into();
        d.apply(&mut doc).unwrap();
        assert_eq!(doc.project().db.matrix_labels(attr), parse(&d.text));
        assert_eq!(doc.project().db.matrix_info()[0].tagged, 2);
        assert_eq!(doc.project().db.matrix_info()[0].name, "Распределение");
        assert!(doc.undo());
        assert_eq!(doc.project().rsf().unwrap(), before);
    }
    #[test]
    fn duplicate_names_and_stale_labels_never_partially_rename() {
        let (mut doc, mut d, _) = setup();
        d.name = "Название".into();
        d.text = " A\na".into();
        let before = doc.project().rsf().unwrap();
        assert!(d.apply(&mut doc).is_err());
        assert_eq!(doc.project().rsf().unwrap(), before);
        d.text.clear();
        doc.edit("Правка", |p| p.add_catalog("Работа")).unwrap();
        assert!(d.apply(&mut doc).is_err());
        assert_eq!(doc.project().db.matrix_info()[0].name, "Вход");
    }
}
