//! Source editing is explicit. Drafts are local until the user applies them.
//! A parse error or failed recalculation keeps the editor and draft intact.
use super::*;
use crate::desktop::picker::OptionsMenu as _;
use egui::{ComboBox, ScrollArea, TextEdit};
use tamus::script;
const MODULE: &str = "function sum(a, b) {\n    return a.doubleValue() + b.doubleValue();\n}\n";
const TEMPLATE: &str = r#"<h1>Список элементов</h1>
<table>
<tr><th>№</th><th>Название</th></tr>
<% var rows = data.getBaseRows();
   for (var i = 0; i < rows.size(); i++) {
     var row = rows.get(i); %>
<tr>
  <td><%= i + 1 %></td>
  <td><%= row.getName() %></td>
</tr>
<% } %>
</table>"#;

#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum Confirm {
    #[default]
    None,
    Discard,
    Remove,
}
#[derive(Default)]
pub(super) struct Draft {
    report: bool,
    id: Option<Id>,
    parent: Option<Id>,
    name: String,
    body: String,
    base: Option<Id>,
    docbook: bool,
    new: bool,
    dirty: bool,
    confirm: Confirm,
    before_format: Option<(String, bool, &'static str)>,
    row_hints: std::cell::OnceCell<script::RowAccess>,
    expr: String,
    message: String,
    problem: bool,
    names: Vec<script::ModuleInfo>,
    initial_focus: bool,
    export: Option<files::Export>,
    source: Option<files::Source>,
}
impl Draft {
    fn module(p: &Project, name: Option<&str>) -> Result<Self> {
        let names = p.db.modules();
        let mut next = Self {
            new: name.is_none(),
            names,
            ..Default::default()
        };
        if let Some(name) = name {
            next.name = name.to_owned();
            next.body = p.db.module_source(name)?.to_owned();
            if let Some(error) = next
                .names
                .iter()
                .find(|m| m.name == name)
                .and_then(|m| m.issue.as_ref())
            {
                next.message = error.clone();
                next.problem = true;
            }
        } else {
            next.name = "Вычисления".into();
            let mut index = 1;
            while next
                .names
                .iter()
                .any(|m| m.name.to_lowercase() == format!("{}.js", next.name.to_lowercase()))
            {
                index += 1;
                next.name = format!("Вычисления {index}");
            }
            let taken = next
                .names
                .iter()
                .flat_map(|m| &m.functions)
                .map(|f| f.name.as_str())
                .collect::<std::collections::BTreeSet<_>>();
            let mut function = "sum".to_owned();
            let mut suffix = 1;
            while taken.contains(function.as_str()) {
                suffix += 1;
                function = format!("sum{suffix}");
            }
            next.body = MODULE.replace("sum", &function);
            next.expr = format!("{function}(2; 2)");
        }
        Ok(next)
    }
    fn report(p: &Project, id: Option<Id>, copy: bool) -> Result<Self> {
        let mut next = Self {
            report: true,
            id: id.filter(|_| !copy),
            new: id.is_none() || copy,
            ..Default::default()
        };
        if let Some(id) = id {
            next.name = p.db.label(id).to_owned();
            next.body = p.db.jssp(id)?.to_owned();
            next.parent = Some(p.db.parent(id));
            next.base = p.db.report_base(id);
            next.docbook = p.db.report_type(id) == "DOC_BOOK";
            if copy {
                next.name.push_str(" · копия");
            }
        } else {
            next.name = "Список элементов".into();
            next.body = TEMPLATE.to_string();
            next.base = p.report_sources().first().map(|r| r.qualifier());
        }
        Ok(next)
    }
    fn ext(&self) -> &'static str {
        if self.report { "jssp" } else { "js" }
    }
    pub(super) fn guard(&mut self) -> bool {
        if self.export.take().is_some() || self.source.take().is_some() {
            return true;
        }
        if self.dirty {
            self.confirm = Confirm::Discard;
        }
        self.dirty
    }
    fn feedback(&mut self, result: Result<String>) {
        self.problem = result.is_err();
        self.message = result.unwrap_or_else(|e| format!("{e:#}"));
    }
    fn row_access(&self) -> script::RowAccess {
        *self.row_hints.get_or_init(|| {
            if self.report
                && ["getRow", "getId", "id"]
                    .iter()
                    .any(|s| self.body.contains(s))
            {
                script::row_access(&self.body).unwrap_or_default()
            } else {
                script::RowAccess::default()
            }
        })
    }
    fn check(&self, p: &Project) -> Result<String> {
        if self.report {
            use tamus::report::Block;
            let doc = p.preview_jssp(&self.name, &self.body, self.base, &[])?;
            let n = doc
                .blocks
                .iter()
                .map(|block| match block {
                    Block::Table(t) => t.rows.len(),
                    Block::Line(_) => 0,
                })
                .sum::<usize>();
            let sample = doc
                .blocks
                .iter()
                .find_map(|block| match block {
                    Block::Table(t) => t.rows.first().map(|row| row.join("  ·  ")),
                    _ => None,
                })
                .or_else(|| {
                    doc.blocks.first().and_then(|b| {
                        if let Block::Line(line) = b {
                            Some(line.text.clone())
                        } else {
                            None
                        }
                    })
                })
                .unwrap_or_default();
            let mut hint = String::new();
            let calls = self.row_access();
            if calls.indices + calls.expressions > 0 {
                hint.push_str("Проверьте getRow для Ramus. Для позиции используйте get(i). ");
            }
            if calls.possible_row_ids > 0 {
                hint.push_str(
                    "У строки getId() и id дают номер в группе. Идентификатор — getElementId(). ",
                );
            }
            Ok(format!(
                "{hint}Готово   ·   блоков {}   ·   строк таблиц {n}   ·   {sample}",
                doc.blocks.len()
            ))
        } else {
            let info = script::inspect(&self.name, &self.body)?;
            if self.expr.trim().is_empty() {
                return Ok(info
                    .iter()
                    .map(|s| s.label())
                    .collect::<Vec<_>>()
                    .join("   ·   "));
            }
            let value = script::try_formula(&self.name, &self.body, &self.expr)?;
            Ok(format!("{}   =   {}", self.expr, value.as_text()))
        }
    }
    fn import(&mut self, manual: bool) {
        if !self.dirty && self.confirm == Confirm::None {
            let kind = if self.report {
                files::SourceKind::Jssp
            } else {
                files::SourceKind::Module
            };
            self.source = files::Source::pick(kind, manual);
        }
    }

    fn import_text(&mut self, name: String, text: String) {
        if self.new && !name.is_empty() {
            self.name = name;
        }
        self.body = text;
        self.expr.clear();
        self.changed();
        self.feedback(Ok("Текст загружен. Сначала проверьте его.".into()));
    }
    fn format_markup(&mut self) {
        if !self.report || self.confirm != Confirm::None {
            return;
        }
        match script::format_template(&self.body) {
            Ok(body) if body != self.body => {
                let before = (
                    std::mem::replace(&mut self.body, body),
                    self.dirty,
                    "Отменить форматирование",
                );
                self.changed();
                self.before_format = Some(before);
                self.feedback(Ok(
                    "Отступы обновлены в черновике. Проверьте шаблон перед применением.".into(),
                ));
            }
            Ok(_) => self.feedback(Ok("Разметка уже отформатирована".into())),
            Err(error) => self.feedback(Err(error)),
        }
    }
    fn portable_rows(&mut self) {
        if !self.report || self.confirm != Confirm::None {
            return;
        }
        match script::portable_row_indices(&self.body) {
            Ok(fix) if fix.replaced > 0 => {
                let before = (std::mem::replace(&mut self.body, fix.source), self.dirty, "Отменить замену");
                self.changed();
                self.before_format = Some(before);
                self.feedback(Ok(format!("В черновике getRow → get · {}. Выражений без правки · {}. Проверьте результат.", fix.replaced, fix.expressions)));
            }
            Ok(fix) if fix.expressions > 0 => self.feedback(Ok(format!(
                "Проверьте выражения в getRow · {}. Для позиции используйте get(i), для идентификатора — getRow(r.getElementId()).",
                fix.expressions
            ))),
            Ok(_) => self.feedback(Ok("Индексов для замены нет".into())),
            Err(error) => self.feedback(Err(error)),
        }
    }
    fn undo_format(&mut self) {
        if let Some((source, dirty, _)) = self.before_format.take() {
            self.body = source;
            self.changed();
            self.dirty = dirty;
        }
    }
    fn changed(&mut self) {
        self.row_hints.take();
        self.before_format = None;
        self.dirty = true;
        self.message.clear();
        self.problem = false;
        self.confirm = Confirm::None;
    }
    fn toolbar(&mut self, ui: &mut Ui, p: &Project) {
        ui.horizontal(|ui| {
            ui.heading(if self.report {
                "Шаблон отчёта"
            } else {
                "Функции проекта"
            });
            if self.report {
                ui.add_enabled_ui(self.new, |ui| {
                    ComboBox::from_id_salt("doc-type")
                        .width(98.)
                        .selected_text(if self.docbook { "DocBook" } else { "JSSP" })
                        .choices(ui, crate::desktop::theme::Glyph::Note, |ui| {
                            for (v, s) in [(false, "JSSP"), (true, "DocBook")] {
                                if ui.selectable_value(&mut self.docbook, v, s).changed() {
                                    self.changed();
                                }
                            }
                        });
                });
            } else {
                let mut selected = None;
                ui.add_enabled_ui(!self.dirty, |ui| {
                    ComboBox::from_id_salt("current-module")
                        .width(170.)
                        .truncate()
                        .selected_text(if self.new {
                            "Новый модуль"
                        } else {
                            &self.name
                        })
                        .choices(ui, crate::desktop::theme::Glyph::Links, |ui| {
                            for m in &self.names {
                                let title = if m.issue.is_some() {
                                    format!("!  {}", m.name)
                                } else {
                                    m.name.clone()
                                };
                                if ui
                                    .selectable_label(!self.new && m.name == self.name, title)
                                    .clicked()
                                {
                                    selected = Some(Some(m.name.clone()));
                                }
                            }
                        });
                    if ui.button("+ Новый").clicked() {
                        selected = Some(None);
                    }
                });
                if let Some(name) = selected {
                    match Self::module(p, name.as_deref()) {
                        Ok(next) => *self = next,
                        Err(e) => self.feedback(Err(e)),
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("В файл…").clicked() {
                    let ext = self.ext();
                    let stem = self.name.strip_suffix(".js").unwrap_or(&self.name);
                    let mut out =
                        files::Export::new(stem, ext, self.body.as_bytes().to_vec(), None);
                    match out.pick(ui.input(|i| i.modifiers.shift)) {
                        files::Saved::Done(path) => {
                            self.feedback(Ok(format!("Сохранено · {}", path.display())))
                        }
                        files::Saved::Pending => self.export = Some(out),
                        files::Saved::Cancelled => {}
                    }
                }
                if ui
                    .add_enabled(!self.dirty, egui::Button::new("Из файла…"))
                    .on_hover_text("Файл UTF-8. С Shift можно ввести путь вручную.")
                    .clicked()
                {
                    self.import(ui.input(|i| i.modifiers.shift));
                }
            });
        });
        ui.horizontal(|ui| {
            if self.new {
                ui.label("Название");
                let field = ui.add(TextEdit::singleline(&mut self.name).desired_width(219.));
                if field.changed() {
                    self.changed();
                }
                if !self.initial_focus {
                    field.request_focus();
                    self.initial_focus = true;
                }
                if !self.report {
                    ui.label(subtle(".js"));
                }
            } else if self.report {
                ui.add_sized(
                    vec2(220., 25.),
                    egui::Label::new(bold(&self.name, 14.)).truncate(),
                )
                .on_hover_text(&self.name);
            }
            if self.report {
                ui.label("Источник");
                ComboBox::from_id_salt("base-for-jssp")
                    .width(215.)
                    .truncate()
                    .selected_text(
                        self.base
                            .and_then(|id| p.db.qualifier(id))
                            .map_or("Из шаблона", |q| q.get("QUALIFIER_NAME")),
                    )
                    .choices(ui, crate::desktop::theme::Glyph::Rows, |ui| {
                        if ui
                            .selectable_value(&mut self.base, None, "Из шаблона")
                            .changed()
                        {
                            self.changed();
                        }
                        for q in p.report_sources() {
                            if ui
                                .selectable_value(
                                    &mut self.base,
                                    Some(q.qualifier()),
                                    q.get("QUALIFIER_NAME"),
                                )
                                .changed()
                            {
                                self.changed();
                            }
                        }
                    });
            } else if !self.new {
                ui.label(subtle(
                    "Имена функций учитывают регистр. В формулах разделяйте аргументы знаком «;».",
                ));
            }
        });
    }
    fn editor(&mut self, ui: &mut Ui, height: f32) {
        let start = ui.cursor().min.y;
        let width = ui.available_width();
        let frame = egui::Frame::new()
            .fill(palette().base)
            .stroke(Stroke::new(1_f32, palette().line))
            .corner_radius(6.)
            .inner_margin(8);
        frame.show(ui, |ui| {
            ui.set_width(width - 18.);
            ScrollArea::both()
                .id_salt(("script-source", &self.name, self.id))
                .auto_shrink([false, false])
                .max_height(height)
                .show(ui, |ui| {
                    let mut layouter = |ui: &Ui, source: &dyn egui::TextBuffer, _: f32| {
                        let job = highlight(source.as_str(), self.report);
                        ui.fonts(|f| f.layout_job(job))
                    };
                    let response = ui.add(
                        TextEdit::multiline(&mut self.body)
                            .code_editor()
                            .frame(false)
                            .desired_width(width - 24.)
                            .desired_rows(5)
                            .min_size(vec2(width - 24., height - 3.))
                            .layouter(&mut layouter),
                    );
                    if response.changed() {
                        self.changed();
                    }
                });
        });
        if ui.cursor().min.y < start + height {
            ui.add_space(start + height - ui.cursor().min.y);
        }
    }
}

pub(super) fn highlight(source: &str, report: bool) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let font = FontId::monospace(14.);
    let mut append = |text: &str, color: Color| {
        job.append(text, 0., egui::TextFormat::simple(font.clone(), color))
    };
    let c = palette();
    if source.len() > 64 * 1024 {
        append(source, c.ink);
        return job;
    }
    let mut tail = source;
    while let Some(ch) = tail.chars().next() {
        let (n, color) = if tail.starts_with("//") {
            (tail.find('\n').unwrap_or(tail.len()), c.muted)
        } else if let Some(comment) = tail.strip_prefix("/*") {
            (comment.find("*/").map_or(tail.len(), |i| i + 4), c.muted)
        } else if report && (tail.starts_with("<%") || tail.starts_with("%>")) {
            (2, c.purple)
        } else if report
            && ch == '<'
            && tail[1..].starts_with(|s: char| s == '/' || s.is_ascii_alphabetic())
        {
            (tail.find('>').map_or(ch.len_utf8(), |i| i + 1), c.accent)
        } else if ch == '"' || ch == '\'' {
            let mut escaped = false;
            let mut end = tail.len();
            for (i, s) in tail[1..].char_indices() {
                if s == '\n' {
                    end = i + 1;
                    break;
                }
                if !escaped && s == ch {
                    end = i + 2;
                    break;
                }
                escaped = !escaped && s == '\\';
            }
            (end, c.ocean)
        } else if ch.is_alphabetic() || ch == '_' || ch == '$' {
            let n = tail
                .find(|s: char| !(s.is_alphanumeric() || matches!(s, '_' | '$')))
                .unwrap_or(tail.len());
            let color = match &tail[..n] {
                "function" | "var" | "let" | "const" | "return" | "if" | "else" | "for"
                | "while" | "break" | "continue" | "true" | "false" | "null" => c.purple,
                _ if tail[n..].starts_with('(') => c.accent,
                _ => c.ink,
            };
            (n, color)
        } else if ch.is_ascii_digit() {
            (
                tail.find(|s: char| !(s.is_ascii_digit() || s == '.'))
                    .unwrap_or(tail.len()),
                c.amber,
            )
        } else if ch.is_whitespace() {
            (
                tail.find(|s: char| !s.is_whitespace())
                    .unwrap_or(tail.len()),
                c.ink,
            )
        } else {
            (ch.len_utf8(), c.ink)
        };
        let (token, rest) = tail.split_at(n);
        append(token, color);
        tail = rest;
    }
    job
}

impl Draft {
    fn apply(&self, project: &mut Project) -> Result<Option<Id>> {
        ensure!(!self.name.trim().is_empty(), "Укажите название");
        if self.report {
            let id = if let Some(id) = self.id {
                project.set_jssp(id, &self.body, self.base)?;
                id
            } else {
                project.add_jssp(
                    self.parent.unwrap_or(-1),
                    self.name.trim(),
                    &self.body,
                    self.base,
                    self.docbook,
                )?
            };
            Ok(Some(id))
        } else {
            let stem = self.name.trim();
            let file = if stem.ends_with(".js") {
                stem.to_owned()
            } else {
                format!("{stem}.js")
            };
            ensure!(
                !self.new
                    || !project
                        .db
                        .modules()
                        .iter()
                        .any(|m| m.name.to_lowercase() == file.to_lowercase()),
                "Модуль {file} уже существует. Выберите другое имя."
            );
            project.set_module(&self.name, &self.body)?;
            Ok(None)
        }
    }
}

impl Editor {
    pub(super) fn open_module(&mut self, preferred: Option<&str>) {
        let first = self
            .project()
            .db
            .modules()
            .into_iter()
            .find(|m| self.project().db.module_source(&m.name).is_ok());
        let name = preferred.or_else(|| first.as_ref().map(|m| m.name.as_str()));
        if let Some(draft) = self.result(Draft::module(self.project(), name)) {
            self.dialog = Some(Dialog::Script(Box::new(draft)));
        }
    }
    pub(super) fn new_nested_jssp(&mut self, parent: Id) {
        if let Some(mut draft) = self.result(Draft::report(self.project(), None, false)) {
            draft.parent = Some(parent);
            self.dialog = Some(Dialog::Script(Box::new(draft)));
        }
    }
    pub(super) fn open_jssp(&mut self, id: Option<Id>, copy: bool) {
        if let Some(draft) = self.result(Draft::report(self.project(), id, copy)) {
            self.dialog = Some(Dialog::Script(Box::new(draft)));
        }
    }
    pub(super) fn open_passport(&mut self, q: Id) {
        let Some(body) = self.result(self.project().process_passport(q)) else {
            return;
        };
        let title = "Паспорт процессов";
        let reports = self.project().db.reports();
        let mut name = title.to_string();
        let mut n = 1;
        while reports.iter().any(|r| r.name == name) {
            n += 1;
            name = format!("{title} {n}");
        }
        let mut draft = Draft {
            new: true,
            report: true,
            base: Some(q),
            body,
            name,
            ..Default::default()
        };
        draft.feedback(draft.check(self.project()));
        self.dialog = Some(Dialog::Script(Box::new(draft)));
    }

    pub(super) fn script_dialog(&mut self, ui: &mut Ui, d: &mut Draft) -> bool {
        if let Some(source) = &mut d.source {
            let loaded = source.show(ui, |bytes| {
                let mut text = String::from_utf8(bytes).context("Нужна кодировка UTF-8")?;
                if text.starts_with('\u{feff}') {
                    text.remove(0);
                }
                Ok(text)
            });
            match loaded {
                files::Opening::Pending => {}
                files::Opening::Cancelled => d.source = None,
                files::Opening::Ready(name, text) => {
                    d.source = None;
                    d.import_text(name, text);
                }
            }
            return true;
        }
        if let Some(output) = &mut d.export {
            match output.show(ui) {
                files::Saved::Pending => {}
                files::Saved::Done(path) => {
                    d.export = None;
                    d.feedback(Ok(format!("Сохранено · {}", path.display())));
                }
                files::Saved::Cancelled => d.export = None,
            }
            return true;
        }
        let size = ui.ctx().screen_rect().size();
        let width = (size.x - 90.).clamp(670., 954.);
        ui.set_width(width);
        let mut check = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
        d.toolbar(ui, self.project());
        if d.report
            && d.confirm == Confirm::None
            && ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::F)
            })
        {
            d.format_markup();
        }
        ui.separator();
        d.editor(ui, (size.y - 325.).clamp(150., 408.));
        ui.horizontal(|ui| {
            if !d.report {
                ui.label("Проверить выражение");
                let input = ui.add(
                    TextEdit::singleline(&mut d.expr)
                        .desired_width(width - 356.)
                        .hint_text("Имя функции и аргументы"),
                );
                if input.changed() {
                    d.message.clear();
                    d.problem = false;
                }
                check |= input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            } else {
                ui.add_enabled_ui(d.confirm == Confirm::None, |ui| {
                    if ui
                        .button("Форматировать")
                        .on_hover_text("Расставить отступы в разметке · Ctrl+Shift+F")
                        .clicked()
                    {
                        d.format_markup();
                    }
                    if let Some((_, _, label)) = d.before_format {
                        if ui.button(label).clicked() {
                            d.undo_format();
                        }
                    } else if d.row_access().indices > 0 {
                        if ui.button("Индексы для Ramus")
                            .on_hover_text("Если getRow(0) означает первую строку, замените его на get(0). Только целые десятичные позиции в черновике. Имена и выражения сохранятся.")
                            .clicked() {
                            d.portable_rows();
                        }
                    } else if d.row_access().expressions > 0 {
                        ui.label(subtle("Для позиции используйте get(i)"));
                    } else {
                        ui.label(subtle("Проверка по текущим данным проекта"));
                    }
                });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                check |= ui
                    .button("Проверить")
                    .on_hover_text("Выполнить без изменения проекта · Ctrl+Enter")
                    .clicked();
            });
        });
        if check {
            let r = d.check(self.project());
            d.feedback(r);
        }
        let mut close = false;
        let mut apply = false;
        let mut remove = false;
        if d.message.is_empty() {
            ui.label(subtle(
                "Поддерживается часть синтаксиса JavaScript. Файлы, сеть и вызовы Java недоступны.",
            ));
        } else {
            ui.add(
                egui::Label::new(RichText::new(&d.message).color(if d.problem {
                    palette().danger
                } else {
                    palette().ocean
                }))
                .truncate(),
            )
            .on_hover_text(&d.message);
        }
        ui.separator();
        match d.confirm {
            Confirm::Discard | Confirm::Remove => {
                let discard = d.confirm == Confirm::Discard;
                ui.horizontal(|ui| {
                    ui.label(bold(
                        if discard {
                            "Отклонить правки в редакторе?"
                        } else {
                            "Удалить модуль из проекта?"
                        },
                        14.,
                    ));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Продолжить работу").clicked() {
                            d.confirm = Confirm::None;
                        }
                        if ui
                            .button(
                                RichText::new(if discard {
                                    "Отклонить"
                                } else {
                                    "Удалить"
                                })
                                .color(palette().danger),
                            )
                            .clicked()
                        {
                            if discard {
                                close = true;
                            } else {
                                remove = true;
                            }
                        }
                    });
                });
            }
            Confirm::None => {
                ui.horizontal(|ui| {
                    if !d.report
                        && !d.new
                        && ui
                            .add_enabled(!d.dirty, egui::Button::new("Удалить модуль…"))
                            .clicked()
                    {
                        d.confirm = Confirm::Remove;
                    }
                    ui.label(subtle(format!(
                        "Строк {}   ·   UTF-8",
                        d.body.lines().count()
                    )));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if d.new {
                            "Добавить в проект"
                        } else {
                            "Применить"
                        };
                        apply = ui
                            .add_enabled_ui(d.new || d.dirty, |ui| primary(ui, label))
                            .inner
                            .clicked();
                        if ui
                            .button(if d.dirty {
                                "Отмена"
                            } else {
                                "Закрыть"
                            })
                            .clicked()
                        {
                            close = !d.guard();
                        }
                    });
                });
            }
        }
        if remove {
            match self
                .doc
                .edit("Удалить модуль", |p| p.remove_module(&d.name))
            {
                Ok(()) => {
                    self.notify("Модуль удалён");
                    return false;
                }
                Err(e) => {
                    d.confirm = Confirm::None;
                    d.feedback(Err(e));
                }
            }
        } else if apply {
            let result = self.doc.edit(
                if d.report {
                    "Шаблон отчёта"
                } else {
                    "Функции проекта"
                },
                |p| d.apply(p),
            );
            match result {
                Ok(Some(id)) => {
                    self.report.preview(id);
                    self.switch(View::Reports);
                    self.notify("Шаблон сохранён в проекте");
                    return false;
                }
                Ok(None) => {
                    self.notify("Модуль сохранён в проекте");
                    return false;
                }
                Err(e) => d.feedback(Err(e)),
            }
        }
        !close
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn highlights_preserve_arbitrary_input_including_quotes_and_cyrillic() {
        for (text, report) in [
            (MODULE, false),
            (TEMPLATE, true),
            ("/* тест */ 'мир' // ё\n\"слово\\\"а\" 123 << >я", false),
            ("<tr><%= row %>\\'⛄\n<", true),
        ] {
            let code = highlight(text, report);
            assert_eq!(code.text, text);
            for s in code.sections {
                assert!(text.get(s.byte_range).is_some());
            }
        }
    }
    #[test]
    fn cancelling_export_does_not_discard_unsaved_code() {
        let mut d = Draft::module(&Project::demo(), None).unwrap();
        d.body.push_str("// локальная правка");
        d.changed();
        let data = d.body.clone();
        let mut file = files::Export::new(&d.name, d.ext(), data.as_bytes().to_vec(), None);
        assert!(matches!(file.pick(true), files::Saved::Pending));
        d.export = Some(file);
        assert!(d.guard() && d.export.is_none());
        assert_eq!(d.body, data);
        assert!(d.dirty && d.confirm == Confirm::None);
        assert!(d.guard() && d.confirm == Confirm::Discard);
    }
    #[test]
    fn module_and_report_drafts_only_touch_the_document_on_apply() {
        let mut editor = Editor::new(Preferences::default());
        editor.request(Request::Demo);
        let mut draft = Draft::module(editor.project(), None).unwrap();
        assert!(draft.check(editor.project()).unwrap().ends_with("=   4"));
        assert!(!editor.doc.dirty() && editor.project().db.modules().is_empty());
        draft.changed();
        assert!(draft.guard() && draft.confirm == Confirm::Discard);
        editor
            .doc
            .edit("Создать модуль", |project| {
                draft.apply(project)
            })
            .unwrap();
        assert!(editor.doc.dirty());
        assert_eq!(
            editor.project().db.evaluate("sum(3;7)").unwrap().as_text(),
            "10"
        );
        assert!(editor.doc.edit("Дубликат", |p| draft.apply(p)).is_err());
        assert!(editor.doc.undo() && !editor.doc.dirty());
        assert!(editor.project().db.modules().is_empty());
        let draft = Draft::report(editor.project(), None, false).unwrap();
        assert!(draft.check(editor.project()).is_ok());
        let id = editor
            .doc
            .edit("Шаблон", |p| draft.apply(p))
            .unwrap()
            .unwrap();
        assert!(editor.project().generate_report(id, &[]).is_ok());
        let mut updated = Draft::report(editor.project(), Some(id), false).unwrap();
        updated.body = "<% while (".into();
        assert!(
            editor
                .doc
                .edit("Некорректный шаблон", |p| updated
                    .apply(p))
                .is_err()
        );
        assert_eq!(editor.project().db.jssp(id).unwrap(), TEMPLATE);
        assert!(editor.doc.undo() && !editor.doc.dirty());
        assert!(editor.project().db.reports().is_empty());
    }
    #[test]
    fn nested_jssp_is_created_only_on_apply_and_keeps_parent() {
        let mut editor = Editor::new(Preferences::default());
        editor.request(Request::Demo);
        let id = editor
            .doc
            .edit("Создать", |p| {
                p.add_jssp(-1, "Раздел", "<p/>", None, false)
            })
            .unwrap();
        editor.new_nested_jssp(id);
        let Some(Dialog::Script(draft)) = editor.dialog.take() else {
            panic!()
        };
        assert_eq!(draft.parent, Some(id));
        assert_eq!(editor.project().db.reports().len(), 1);
        let child = editor
            .doc
            .edit("Создать", |p| draft.apply(p))
            .unwrap()
            .unwrap();
        assert_eq!(editor.project().db.parent(child), id);
        assert!(editor.doc.undo());
        assert_eq!(editor.project().db.reports().len(), 1);
    }
    #[test]
    fn formatting_a_template_can_be_undone_without_changing_the_project_or_formulas() {
        let mut p = Project::demo();
        let body = "<table><tr><td>Пример <%= 3 + 5 %></td><td>8</td></tr></table>";
        let id = p.add_jssp(-1, "Шаблон", body, None, false).unwrap();
        let before = p.rsf().unwrap();
        let mut draft = Draft::report(&p, Some(id), false).unwrap();
        let result = draft.check(&p).unwrap();
        draft.format_markup();
        assert!(
            draft.dirty
                && draft
                    .body
                    .contains("\n  <tr>\n    <td>Пример <%= 3 + 5 %></td>")
        );
        assert_eq!(draft.check(&p).unwrap(), result);
        assert_eq!(p.rsf().unwrap(), before);
        draft.undo_format();
        assert_eq!(draft.body, body);
        assert!(!draft.dirty);
        draft.body.push_str("<div>");
        draft.changed();
        let bad = draft.body.clone();
        draft.format_markup();
        assert_eq!(draft.body, bad);
        assert!(draft.dirty && draft.problem && draft.before_format.is_none());
        draft.body = body.into();
        draft.changed();
        draft.format_markup();
        draft.undo_format();
        assert!(draft.dirty);
        draft.format_markup();
        draft.body.push_str("Новая строка");
        draft.changed();
        draft.undo_format();
        assert!(draft.body.ends_with("Новая строка"));
        draft.apply(&mut p).unwrap();
        assert_eq!(p.db.jssp(id).unwrap(), draft.body);
    }
    #[test]
    fn row_index_conversion_preserves_uncommitted_text_and_rejects_malformed_templates() {
        let mut p = Project::demo();
        let body = "<article><para><%= data.getBaseRows().getRow(0) %></para></article>";
        let id = p.add_jssp(-1, "Книга", body, None, true).unwrap();
        let mut draft = Draft::report(&p, Some(id), false).unwrap();
        draft.body.push_str("\n ");
        draft.changed();
        let previous = draft.body.clone();
        assert_eq!(draft.row_access().indices, 1);
        draft.portable_rows();
        assert_eq!(draft.row_access().indices, 0);
        assert_eq!(draft.body, previous.replace("getRow", "get"));
        draft.undo_format();
        assert_eq!(draft.body, previous);
        assert_eq!(draft.row_access().indices, 1);
        assert!(draft.dirty && draft.docbook);
        draft.body.push_str("<%= rs.getRow(1)");
        draft.changed();
        let bad = draft.body.clone();
        draft.portable_rows();
        assert!(draft.problem && draft.before_format.is_none());
        assert_eq!(draft.body, bad);
        draft.body = "<%var rs=data.getBaseRows(); var i=0;%><%= rs.getRow(i) %>".into();
        draft.changed();
        assert_eq!(draft.row_access().indices, 0);
        assert_eq!(draft.row_access().expressions, 1);
        draft.portable_rows();
        assert!(draft.message.contains("get(i)") && draft.before_format.is_none());
        assert_eq!(p.db.jssp(id).unwrap(), body);
    }
    #[test]
    fn verify_shortcut_inside_the_code_does_not_insert_a_newline_or_commit() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut editor = Editor::new(Preferences::default());
        editor.request(Request::Demo);
        editor.open_module(None);
        let mut run = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(820., 560.))),
                events,
                focused: true,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| editor.frame(ctx));
        };
        run(vec![]);
        run(vec![]);
        let pos = pos2(350., 178.);
        for pressed in [true, false] {
            run(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]);
        }
        run(vec![egui::Event::Key {
            key: Key::Enter,
            physical_key: Some(Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }]);
        let Some(Dialog::Script(f)) = editor.dialog.as_ref() else {
            panic!("Нет редактора");
        };
        assert_eq!(f.body, MODULE);
        assert!(f.message.ends_with("=   4"), "{}", f.message);
        assert!(!f.dirty && !editor.doc.dirty());
    }

    #[test]
    fn closing_a_window_keeps_an_unapplied_draft_open_for_confirmation() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut editor = Editor::new(Preferences::default());
        editor.request(Request::Demo);
        editor.open_module(None);
        let Some(Dialog::Script(f)) = editor.dialog.as_mut() else {
            panic!("Нет редактора");
        };
        f.changed();
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        let output = ctx.run(input, |ctx| editor.frame(ctx));
        assert!(
            output.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::CancelClose)
        );
        assert!(matches!(editor.dialog,Some(Dialog::Script(ref d)) if d.confirm==Confirm::Discard));
        assert!(!editor.quitting && !editor.doc.dirty());
    }
}
