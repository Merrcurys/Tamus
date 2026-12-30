//! A scratchpad for one explicit, bounded, read-only command. No console
//! text or history is included in project files or local preferences.
use super::*;
use crate::desktop::picker::OptionsMenu as _;
use egui::{ComboBox, ScrollArea, TextEdit};
use std::sync::mpsc::{self, TryRecvError};
use tamus::script;
mod debugger;

const EXAMPLE: &str = r#"var rows = data.getBaseRows();
for (var i = 0; i < rows.size(); i++) {
    var row = rows.get(i);
    print(i + 1, row.getName());
}
rows.size();
"#;
const SIMPLE: &str = "function sum(a, b) { return a + b; }\nconsole.log('Сумма', sum(2, 3));\n";
const PREVIEW: usize = 32 * 1024;
type Reply = Result<script::Output>;

enum Replace {
    Close,
    Import(String),
    Example,
}
pub(super) struct Console {
    base: Option<Id>,
    debugger: Option<debugger::Trace>,
    lines: std::collections::BTreeSet<usize>,
    source: String,
    saved: String,
    message: String,
    output: String,
    error: bool,
    steps: usize,
    export: Option<files::Export>,
    confirm: Option<Replace>,
    read_path: Option<String>,
    task: Option<mpsc::Receiver<Reply>>,
    focus: bool,
}

impl Console {
    fn new(base: Option<Id>) -> Self {
        let text = if base.is_some() { EXAMPLE } else { SIMPLE };
        Self {
            base,
            debugger: None,
            lines: Default::default(),
            source: text.to_owned(),
            saved: text.to_owned(),
            message: String::new(),
            output: String::new(),
            error: false,
            steps: 0,
            export: None,
            confirm: None,
            read_path: None,
            task: None,
            focus: false,
        }
    }
    fn reset_result(&mut self) {
        self.steps = 0;
        self.output.clear();
        self.message.clear();
        self.error = false;
    }
    fn run(&mut self, p: &Project) {
        if self.task.is_some() || self.source.trim().is_empty() {
            return;
        }
        self.reset_result();
        let data = p.clone();
        let base = self.base;
        let script = self.source.clone();
        let (send, result) = mpsc::channel();
        match std::thread::Builder::new()
            .name("script-reader".into())
            .spawn(move || {
                let _ = send.send(data.run_script(&script, base, &[]));
            }) {
            Ok(_) => self.task = Some(result),
            Err(e) => self.fail(e.into()),
        }
    }
    fn fail(&mut self, error: anyhow::Error) {
        self.error = true;
        self.message = format!("{error:#}");
    }
    fn finish(&mut self, result: Reply) {
        self.task = None;
        self.reset_result();
        match result {
            Err(e) => self.fail(e),
            Ok(result) => {
                self.steps = result.steps;
                self.output = result.text;
                if let Some(value) = result.result {
                    if !self.output.is_empty() && !self.output.ends_with('\n') {
                        self.output.push('\n');
                    }
                    self.output.push_str(&value);
                }
                if self.output.is_empty() {
                    self.message = "Команда выполнена без вывода".into();
                }
            }
        }
    }
    fn poll(&mut self, ctx: &Context) {
        let Some(task) = &self.task else {
            return;
        };
        match task.try_recv() {
            Ok(answer) => self.finish(answer),
            Err(TryRecvError::Disconnected) => {
                self.finish(Err(anyhow::anyhow!("Вычисление прервалось")))
            }
            Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(70)),
        }
    }
    fn replace(&mut self, what: Replace) -> bool {
        self.confirm = None;
        let text = match what {
            Replace::Close => return false,
            Replace::Import(text) => text,
            Replace::Example => {
                if self.base.is_some() {
                    EXAMPLE.into()
                } else {
                    SIMPLE.into()
                }
            }
        };
        self.reset_result();
        self.lines.clear();
        self.saved.clone_from(&text);
        self.source = text;
        self.message = "Текст загружен. Проверьте его перед запуском.".into();
        self.focus = true;
        true
    }
    fn request(&mut self, what: Replace) -> bool {
        if self.source == self.saved {
            self.replace(what)
        } else {
            self.confirm = Some(what);
            true
        }
    }
    pub(super) fn guard(&mut self) -> bool {
        if self.debugger.take().is_some() {
            return true;
        }
        if self.task.is_some() {
            return true;
        }
        if self.export.take().is_some() || self.read_path.take().is_some() {
            return true;
        }
        self.request(Replace::Close)
    }
    fn load(&mut self, path: &Path) {
        match script::read_command(path) {
            Ok(text) => {
                self.read_path = None;
                self.request(Replace::Import(text));
            }
            Err(e) => self.fail(e),
        }
    }
    fn saved_file(&mut self, path: &Path) {
        self.saved.clone_from(&self.source);
        self.message = format!("Сохранено · {}", path.display());
        self.error = false;
    }
    fn save(&mut self, file: Option<&Path>, manual: bool) {
        let mut export = files::Export::new(
            "Команда",
            "js",
            self.source.as_bytes().to_vec(),
            file.and_then(Path::parent),
        );
        match export.pick(manual) {
            files::Saved::Done(path) => self.saved_file(&path),
            files::Saved::Pending => self.export = Some(export),
            files::Saved::Cancelled => (),
        }
    }

    fn tools(&mut self, ui: &mut Ui, p: &Project, path: Option<&Path>) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Источник");
            let title = self
                .base
                .and_then(|id| p.db.qualifier(id))
                .map(|r| r.get("QUALIFIER_NAME"))
                .unwrap_or("Без источника");
            let old = self.base;
            ComboBox::from_id_salt("command-base")
                .width(206.)
                .truncate()
                .selected_text(title)
                .choices(ui, crate::desktop::theme::Glyph::Rows, |ui| {
                    ui.selectable_value(&mut self.base, None, "Без источника");
                    for row in p.report_sources() {
                        ui.selectable_value(
                            &mut self.base,
                            Some(row.qualifier()),
                            format!("{} · #{}", row.get("QUALIFIER_NAME"), row.qualifier()),
                        );
                    }
                });
            if old != self.base {
                self.reset_result();
            }
            if ui.button("Пример").clicked() {
                self.request(Replace::Example);
            }
            if ui
                .button("Открыть JS…")
                .on_hover_text("Shift · ввести путь к файлу")
                .clicked()
            {
                if ui.input(|i| i.modifiers.shift) || !files::native_available() {
                    self.read_path = Some(String::new());
                } else if let Some(path) = rfd::FileDialog::new()
                    .add_filter("JavaScript", &["js"])
                    .pick_file()
                {
                    self.load(&path);
                }
            }
            if ui.button("Сохранить JS…").clicked()
                || ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::S))
            {
                self.save(path, ui.input(|i| i.modifiers.shift));
            }
        });
    }

    fn input(&mut self, ui: &mut Ui, height: f32) {
        let width = ui.available_width();
        egui::Frame::new()
            .fill(palette().base)
            .stroke(Stroke::new(1_f32, palette().line))
            .corner_radius(6.)
            .inner_margin(7)
            .show(ui, |ui| {
                ui.set_width(width - 16.);
                ScrollArea::both()
                    .id_salt("command-source")
                    .auto_shrink([false, false])
                    .max_height(height)
                    .show(ui, |ui| {
                        let mut layout = |ui: &Ui, buf: &dyn egui::TextBuffer, _: f32| {
                            let job = scripts::highlight(buf.as_str(), false);
                            ui.fonts(|fonts| fonts.layout_job(job))
                        };
                        let input = ui.add(
                            TextEdit::multiline(&mut self.source)
                                .code_editor()
                                .char_limit(256 * 1024)
                                .frame(false)
                                .desired_rows(5)
                                .desired_width(width - 24.)
                                .min_size(vec2(width - 24., height - 3.))
                                .layouter(&mut layout),
                        );
                        if input.changed() {
                            self.lines.clear();
                            self.reset_result();
                        }
                        if std::mem::take(&mut self.focus) {
                            input.request_focus();
                        }
                    });
            });
    }
    fn results(&mut self, ui: &mut Ui, height: f32) {
        ui.horizontal(|ui| {
            ui.label(bold("Результат", 14.));
            if self.steps > 0 {
                ui.label(subtle(format!("Шагов {}", self.steps)));
            }
            if self.output.len() > PREVIEW {
                ui.label(subtle("Показано начало. Копируется целиком."));
            }
            if !self.output.is_empty() && ui.button("Копировать").clicked() {
                ui.ctx().copy_text(self.output.clone());
            }
        });
        ScrollArea::vertical().id_salt("command-output").max_height(height).auto_shrink([false,false]).show(ui,|ui|{
            ui.set_min_height((height-3.).max(42.));
            if !self.message.is_empty(){
                ui.colored_label(if self.error{palette().danger}else{palette().ocean},&self.message);
            }
            if self.output.is_empty()&&self.message.is_empty()&&self.task.is_none(){
                ui.label(subtle("Для вывода используйте print(…) или console.log(…). Последнее выражение показывает своё значение."));
            }
            if !self.output.is_empty(){
                let display=&self.output[..self.output.floor_char_boundary(PREVIEW.min(self.output.len()))];
                ui.add(egui::Label::new(RichText::new(display).monospace()).selectable(true).wrap());
            }
        });
    }

    pub(super) fn show(&mut self, ui: &mut Ui, p: &Project, path: Option<&Path>) -> bool {
        self.poll(ui.ctx());
        if let Some(output) = &mut self.export {
            match output.show(ui) {
                files::Saved::Done(path) => {
                    self.export = None;
                    self.saved_file(&path);
                }
                files::Saved::Cancelled => self.export = None,
                files::Saved::Pending => (),
            }
            return true;
        }
        let screen = ui.ctx().screen_rect();
        let width = (screen.width() - 78.).clamp(580., 900.);
        ui.set_width(width);
        ui.horizontal(|ui| {
            ui.heading(if self.debugger.is_some() {
                "Отладчик команд"
            } else {
                "Выполнить команду"
            });
            ui.label(subtle("JavaScript · Подмножество Tamus · Только чтение"));
        });
        if let Some(mut trace) = self.debugger.take() {
            if trace.show(ui, p, self) {
                self.debugger = Some(trace);
            }
            return true;
        }
        if self.confirm.is_some() {
            ui.label("Текст изменён. Отбросить несохранённые правки?");
            let mut keep = true;
            ui.horizontal(|ui| {
                if primary(ui, "Продолжить правку").clicked() {
                    self.confirm = None;
                }
                if ui.button("Отбросить правки").clicked()
                    && let Some(change) = self.confirm.take()
                {
                    keep = self.replace(change);
                }
            });
            return keep;
        }
        if let Some(value) = &mut self.read_path {
            ui.label("Путь к файлу JavaScript в UTF-8");
            let input = ui.add(TextEdit::singleline(value).desired_width(width - 12.));
            if self.error {
                ui.colored_label(palette().danger, &self.message);
            }
            let mut pick = None;
            let mut cancel = false;
            ui.horizontal(|ui| {
                if primary(ui, "Открыть текст").clicked()
                    || input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                {
                    pick = Some(PathBuf::from(value.trim()));
                }
                cancel = ui.button("Отмена").clicked();
            });
            if cancel {
                self.read_path = None;
            } else if let Some(file) = pick {
                self.load(&file);
            }
            return true;
        }
        let height = (screen.height() - 245.).clamp(221., 625.);
        let busy = self.task.is_some();
        let shortcut =
            !busy && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
        ui.add_enabled_ui(!busy, |ui| {
            self.tools(ui, p, path);
            self.input(ui, height * 0.58);
        });
        let mut close = false;
        ui.horizontal_wrapped(|ui| {
            let can_run = !busy
                && !self.source.trim().is_empty()
                && self.export.is_none()
                && self.read_path.is_none()
                && self.confirm.is_none();
            if ui
                .add_enabled_ui(can_run, |ui| primary(ui, "Выполнить"))
                .inner
                .clicked()
                || (shortcut && can_run)
            {
                self.run(p);
                ui.ctx().request_repaint();
            }
            if self.task.is_some() {
                ui.spinner();
                ui.label("Вычисление…");
                ui.ctx().request_repaint_after(Duration::from_millis(70));
            } else {
                ui.label(subtle(guide::shortcut("Ctrl+Enter")));
            }
            if ui
                .add_enabled(
                    can_run && self.task.is_none(),
                    egui::Button::new("Отладчик…"),
                )
                .on_hover_text("Точки остановки, пошаговое выполнение и просмотр переменных")
                .clicked()
            {
                self.debugger = Some(debugger::Trace::default());
            }
            if self.source != self.saved {
                ui.label(subtle("Изменения не сохранены"));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui
                    .add_enabled(self.task.is_none(), egui::Button::new("Закрыть"))
                    .clicked()
                    && !self.guard();
            });
        });
        ui.separator();
        self.results(ui, height * 0.38);
        !close
    }
}

impl Editor {
    pub(super) fn open_debugger(&mut self) {
        self.open_console();
        if let Some(Dialog::Console(c)) = self.dialog.as_mut() {
            c.debugger = Some(debugger::Trace::default());
        }
    }

    pub(super) fn open_console(&mut self) {
        let base = if self.view == View::Catalog
            && self
                .project()
                .report_sources()
                .iter()
                .any(|q| q.qualifier() == self.catalog.q)
        {
            Some(self.catalog.q)
        } else {
            self.doc.model().map(|m| m.qualifier).or_else(|| {
                self.project()
                    .report_sources()
                    .first()
                    .map(|r| r.qualifier())
            })
        };
        self.canvas.stop();
        self.dialog = Some(Dialog::Console(Box::new(Console::new(base))));
    }
    #[cfg(feature = "screenshot")]
    pub(super) fn test_console(&mut self) {
        self.open_console();
        let Some(Dialog::Console(mut c)) = self.dialog.take() else {
            panic!()
        };
        c.finish(self.project().run_script(&c.source, c.base, &[]));
        assert!(!c.error, "{}", c.message);
        self.dialog = Some(Dialog::Console(c));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn importing_a_console_draft_never_runs_it_or_discards_unsaved_text() {
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        app.open_console();
        let Some(Dialog::Console(mut c)) = app.dialog.take() else {
            panic!()
        };
        let p = app.project();
        let path = tempfile::tempdir().unwrap();
        let file = path.path().join("test.js");
        std::fs::write(&file, b"21*2;").unwrap();
        assert_eq!(c.base, Some(p.models[0].qualifier));
        c.run(p);
        let result = c
            .task
            .take()
            .unwrap()
            .recv_timeout(Duration::from_secs(8))
            .unwrap();
        c.finish(result);
        assert!(
            c.output.contains("Выполнить заказ"),
            "{} · {}",
            c.message,
            c.output
        );
        c.source.push('\n');
        c.load(&file);
        assert!(c.confirm.is_some());
        assert_ne!(c.source, "21*2;");
        let replace = c.confirm.take().unwrap();
        assert!(c.replace(replace));
        assert_eq!(c.source, "21*2;");
        assert!(c.output.is_empty() && c.task.is_none());
        c.source.push(' ');
        assert!(c.guard());
        c.confirm = None;
        c.run(p);
        assert!(c.guard() && c.confirm.is_none());
        let result = c
            .task
            .take()
            .unwrap()
            .recv_timeout(Duration::from_secs(8))
            .unwrap();
        c.finish(result);
        assert_eq!(c.output, "42");
        assert!(!app.doc.dirty());
    }
}
