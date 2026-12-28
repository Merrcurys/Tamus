//! Rich descriptions stay local to the dialog until Apply. Looking at the
//! page, switching tabs or opening an older file does not normalize HTML.
use super::*;
use std::{borrow::Cow, sync::Arc};
use tamus::description::{self as html, BOLD, Description, ITALIC, STRIKE, UNDERLINE};
mod field;
use field::Field;
mod exchange;
mod external;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Edit,
    Preview,
    Source,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Confirm {
    Convert,
    Discard,
}

pub(in crate::desktop) struct Draft {
    id: Id,
    attr: Id,
    rev: u64,
    name: String,
    title: String,
    original: Arc<String>,
    source: Arc<String>,
    base: Arc<Description>,
    field: Field,
    mode: Mode,
    code: String,
    code_focus: bool,
    converted: bool,
    confirm: Option<Confirm>,
    external: external::External,
    export: Option<files::Export>,
    import: Option<(String, bool)>,
    error: String,
    message: String,
}

impl Draft {
    fn new(doc: &Session, id: Id, attr: Id) -> Result<Self> {
        let db = &doc.project().db;
        let q = db.element(id).context("Элемент не найден")?.qualifier();
        ensure!(
            db.kind(attr) == "HTMLText" && db.columns(q).iter().any(|a| a.attr() == attr),
            "Нет поля описания"
        );
        let raw = db
            .file(&format!("elements/{id}/{attr}/Core/index.html"))
            .unwrap_or_default();
        let source = Arc::new(html::decode(raw)?);
        let base = Arc::new(Description::parse(&source)?);
        let mode = if base.needs_conversion() {
            Mode::Preview
        } else {
            Mode::Edit
        };
        Ok(Self {
            id,
            attr,
            rev: doc.revision(),
            name: db.label(id).to_owned(),
            title: db
                .attribute(attr)
                .context("Поле не найдено")?
                .get("ATTRIBUTE_NAME")
                .to_owned(),
            original: source.clone(),
            source,
            field: Field::new(base.clone()),
            base,
            mode,
            code: String::new(),
            code_focus: false,
            converted: false,
            confirm: None,
            external: external::External::default(),
            export: None,
            import: None,
            error: String::new(),
            message: String::new(),
        })
    }
    fn render(&self) -> Cow<'_, str> {
        if self.field.page() == &self.base {
            Cow::Borrowed(self.source.as_str())
        } else {
            Cow::Owned(self.field.page().html())
        }
    }
    fn value(&self) -> Cow<'_, str> {
        if self.mode == Mode::Source {
            Cow::Borrowed(&self.code)
        } else {
            self.render()
        }
    }
    fn dirty(&self) -> bool {
        if self.mode == Mode::Source {
            return self.code != *self.original;
        }
        self.source != self.original || self.field.page() != &self.base
    }
    fn load(&mut self, source: String) -> Result<()> {
        let base = Arc::new(Description::parse(&source)?);
        self.mode = if base.needs_conversion() {
            Mode::Preview
        } else {
            Mode::Edit
        };
        self.field = Field::new(base.clone());
        self.base = base;
        self.source = Arc::new(source);
        self.converted = false;
        self.error.clear();
        Ok(())
    }
    fn change_mode(&mut self, next: Mode) -> Result<()> {
        if self.mode == next {
            return Ok(());
        }
        if self.mode == Mode::Source && self.render() != self.code {
            self.load(self.code.clone())?;
        }
        self.error.clear();
        if next == Mode::Edit && self.base.needs_conversion() && !self.converted {
            self.mode = Mode::Preview;
            self.confirm = Some(Confirm::Convert);
            return Ok(());
        }
        if next == Mode::Source {
            self.code = self.render().into_owned();
            self.code_focus = true;
        }
        if next == Mode::Edit {
            self.field.focus();
        }
        self.mode = next;
        Ok(())
    }
    fn apply(&self, doc: &mut Session) -> Result<()> {
        ensure!(
            doc.revision() == self.rev,
            "Проект изменился. Откройте описание заново."
        );
        if !self.dirty() {
            return Ok(());
        }
        let text = self.value();
        if text.as_ref() == self.original.as_str() {
            return Ok(());
        }
        // Never save a page that cannot be reopened in the editor.
        Description::parse(&text)?;
        doc.edit("Описание", |p| {
            p.set_user_cell(self.id, self.attr, &text)
        })
    }
    pub(in crate::desktop) fn guard(&mut self) -> bool {
        if self.external.guard() {
            return true;
        }
        if self.export.take().is_some()
            || self.import.take().is_some()
            || self.confirm.take().is_some()
        {
            self.error.clear();
            return true;
        }
        if self.dirty() {
            self.confirm = Some(Confirm::Discard);
            true
        } else {
            false
        }
    }
    fn confirm(&mut self, ui: &mut Ui, action: Confirm) -> bool {
        let mut keep = true;
        match action {
            Confirm::Convert => {
                ui.heading("Править текст с основным оформлением?");
                ui.label("Если изменить текст и сохранить, останутся переносы строк, жирный шрифт, курсив, подчёркивание и зачёркивание. Ссылки, таблицы и дополнительные стили заменятся их текстом.");
                ui.label(subtle(
                    "Чтобы оставить исходную разметку, продолжайте во вкладке HTML.",
                ));
                ui.horizontal(|ui| {
                    if primary(ui, "Править текст").clicked() {
                        self.converted = true;
                        self.confirm = None;
                        self.mode = Mode::Edit;
                        self.field.focus();
                    }
                    if ui.button("Открыть HTML").clicked() {
                        self.confirm = None;
                        if let Err(e) = self.change_mode(Mode::Source) {
                            self.error = e.to_string();
                        }
                    }
                    if ui.button("Назад").clicked() {
                        self.confirm = None;
                    }
                });
            }
            Confirm::Discard => {
                ui.heading("Закрыть без сохранения описания?");
                ui.label("Правки в этом окне будут потеряны.");
                ui.horizontal(|ui| {
                    if primary(ui, "Продолжить правку").clicked() {
                        self.confirm = None;
                    }
                    if ui.button("Закрыть без сохранения").clicked() {
                        keep = false;
                    }
                });
            }
        }
        keep
    }
    fn body(&mut self, ui: &mut Ui, height: f32) {
        let edit_id = ui.make_persistent_id(("description", self.id, self.attr, self.mode as u8));
        if self.mode == Mode::Edit {
            self.field.toolbar(ui);
        }
        let width = ui.available_width();
        egui::Frame::new()
            .fill(palette().base)
            .stroke(Stroke::new(1.0_f32, palette().line))
            .corner_radius(6.)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.set_width(width - 22.);
                ScrollArea::vertical()
                    .id_salt(edit_id)
                    .auto_shrink([false, false])
                    .max_height(height)
                    .show(ui, |ui| {
                        ui.set_min_height(height - 3.);
                        match self.mode {
                            Mode::Edit => self.field.edit(ui, edit_id, height - 3.),
                            Mode::Source => {
                                let focus =
                                    self.code_focus && ui.is_visible() && !ui.is_sizing_pass();
                                if focus {
                                    egui::text_edit::TextEditState::default()
                                        .store(ui.ctx(), edit_id);
                                    ui.memory_mut(|m| m.request_focus(edit_id));
                                    self.code_focus = false;
                                }
                                let r = ui.add(
                                    TextEdit::multiline(&mut self.code)
                                        .id(edit_id)
                                        .code_editor()
                                        .frame(false)
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(5)
                                        .min_size(vec2(ui.available_width(), height - 3.)),
                                );
                                if focus {
                                    r.request_focus();
                                }
                                if r.changed() {
                                    self.error.clear();
                                    self.message.clear();
                                }
                            }
                            Mode::Preview => {
                                if self.field.page().text().is_empty() {
                                    ui.label(subtle("Пока нет текста"));
                                } else {
                                    let job =
                                        field::layout(self.field.page(), ui.available_width());
                                    ui.add(egui::Label::new(job).wrap().selectable(true));
                                }
                            }
                        }
                    });
            });
    }
}
impl Editor {
    pub(super) fn open_description(&mut self, id: Id, a: Id) {
        if let Some(f) = self.result(Draft::new(&self.doc, id, a)) {
            self.dialog = Some(Dialog::Description(Box::new(f)));
        }
    }
    pub(in crate::desktop) fn description_dialog(&mut self, ui: &mut Ui, f: &mut Draft) -> bool {
        if let Some(action) = f.confirm {
            return f.confirm(ui, action);
        }
        if f.external.active {
            f.external_dialog(ui, &mut self.prefs);
            return true;
        }
        if f.exchange_dialog(ui) {
            return true;
        }
        let size = ui.ctx().screen_rect().size();
        ui.set_width((size.x - 88.).clamp(580., 844.));
        ui.spacing_mut().item_spacing.y = 8.;
        ui.horizontal(|ui| {
            ui.heading("Описание");
            let title = format!("{}   /   {}", f.name, f.title);
            ui.add(egui::Label::new(subtle(&title)).truncate())
                .on_hover_text(title);
        });
        ui.horizontal_wrapped(|ui| {
            for (mode, label) in [
                (Mode::Edit, "Текст"),
                (Mode::Preview, "Просмотр"),
                (Mode::Source, "HTML"),
            ] {
                if ui.selectable_label(f.mode == mode, label).clicked()
                    && let Err(e) = f.change_mode(mode)
                {
                    f.error = format!("{e:#}");
                }
            }
            ui.separator();
            f.exchange_buttons(ui);
            if ui
                .button("Внешний редактор…")
                .on_hover_text("Настроить программу и открыть копию HTML")
                .clicked()
            {
                f.external_options(&self.prefs);
            }
        });
        let height =
            (size.y - 252.).clamp(132., 445.) + if f.mode == Mode::Edit { 0. } else { 34. };
        let submit = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
        f.body(ui, height);
        if !f.error.is_empty() {
            ui.add(egui::Label::new(RichText::new(&f.error).color(palette().danger)).truncate())
                .on_hover_text(&f.error);
        } else if !f.message.is_empty() {
            ui.add(egui::Label::new(subtle(&f.message)).truncate())
                .on_hover_text(&f.message);
        } else {
            ui.label(subtle(guide::present(match f.mode {
                Mode::Source => {
                    "Исходный код HTML. Сценарии не выполняются, внешние ресурсы не загружаются."
                }
                Mode::Preview if f.base.needs_conversion() && !f.converted => {
                    "Упрощённый просмотр. Дополнительная разметка доступна во вкладке HTML."
                }
                Mode::Preview => {
                    "Выделите фрагмент, чтобы скопировать его. Для изменений выберите «Текст»."
                }
                Mode::Edit if f.converted => {
                    "После изменения останется только текст с основным оформлением."
                }
                Mode::Edit => {
                    "Выделите текст или выберите стиль перед вводом. Ctrl+Enter сохраняет описание."
                }
            },cfg!(target_os="macos"))));
        }
        ui.separator();
        let mut keep = true;
        ui.horizontal(|ui| {
            if primary(ui, "Сохранить").clicked() || submit {
                match f.apply(&mut self.doc) {
                    Ok(()) => keep = false,
                    Err(e) => f.error = format!("{e:#}"),
                }
            }
            if ui.button("Отмена").clicked() {
                keep = f.guard();
            }
            ui.add_space(12.);
            ui.add_enabled_ui(!f.dirty(), |ui| {
                self.formula_button(
                    ui,
                    tamus::formula::Target::Cell {
                        element: f.id,
                        attribute: f.attr,
                    },
                )
            });
        });
        keep
    }
    #[cfg(feature = "screenshot")]
    pub(in crate::desktop) fn test_description(&mut self, view: &str) {
        self.switch(View::Catalog);
        let mut items = self
            .project()
            .db
            .files()
            .filter_map(|(path, _)| {
                let (id, attr) = path
                    .strip_prefix("elements/")?
                    .strip_suffix("/Core/index.html")?
                    .split_once('/')?;
                Some((id.parse::<Id>().ok()?, attr.parse::<Id>().ok()?))
            })
            .collect::<Vec<_>>();
        items.sort_unstable();
        let (id, a) = items[usize::from(view == "description-preview")];
        let q = self.project().db.element(id).unwrap().qualifier();
        self.select_data_source(q);
        self.catalog.item = id;
        self.edit_cell(id, a);
        if let Some(Dialog::Description(f)) = &mut self.dialog {
            if view == "description-source" {
                f.change_mode(Mode::Source).unwrap();
            }
            if view == "description-editor" || view == "description-compare" {
                f.external_options(&self.prefs);
                if view == "description-compare" {
                    f.test_comparison();
                }
            }
        }
    }
}
