//! An explicit debugging session. At most one pause can be outstanding.
//! Returning to the draft drops the resume channel and cancels the worker.
use super::*;
use script::{DebugAction, DebugControl, Location, Pause};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

enum Event {
    Paused(Pause),
    Finished(Reply),
}

struct Job {
    resume: mpsc::Sender<DebugControl>,
    events: mpsc::Receiver<Event>,
    cancelled: Arc<AtomicBool>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}
impl Job {
    fn start(ctx: &Context, project: &Project, console: &Console) -> Result<Self> {
        let (send, events) = mpsc::channel();
        let (resume, control) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let stopping = cancelled.clone();
        let ctx = ctx.clone();
        let data = project.clone();
        let source = console.source.clone();
        let base = console.base;
        std::thread::Builder::new()
            .name("script-debugger".into())
            .spawn(move || {
                let result = data.debug_script(&source, base, &[], &stopping, |point| {
                    if send.send(Event::Paused(point)).is_err() {
                        return DebugAction::Stop.into();
                    }
                    ctx.request_repaint();
                    control.recv().unwrap_or_else(|_| DebugAction::Stop.into())
                });
                let _ = send.send(Event::Finished(result));
                ctx.request_repaint();
            })?;
        Ok(Self {
            resume,
            events,
            cancelled,
        })
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Tab {
    #[default]
    Variables,
    Stack,
    Output,
}
#[derive(Default)]
pub(super) struct Trace {
    job: Option<Job>,
    paused: Option<Pause>,
    tab: Tab,
    follow: bool,
    look: Option<usize>,
    done: bool,
}

impl Trace {
    fn run(&mut self, ctx: &Context, project: &Project, console: &mut Console) {
        if self.job.is_some() || console.task.is_some() || console.source.trim().is_empty() {
            return;
        }
        console.reset_result();
        *self = Self::default();
        match Job::start(ctx, project, console) {
            Ok(job) => self.job = Some(job),
            Err(e) => console.fail(e),
        }
    }
    fn finish(&mut self, c: &mut Console, result: Reply) {
        self.job = None;
        self.paused = None;
        self.tab = Tab::Output;
        self.done = true;
        c.finish(result);
    }
    fn poll(&mut self, c: &mut Console) {
        let Some(job) = self.job.as_ref() else { return };
        if self.paused.is_some() {
            return;
        }
        match job.events.try_recv() {
            Ok(Event::Paused(s)) => {
                self.look = Some(s.current.line);
                self.follow = true;
                self.paused = Some(s)
            }
            Ok(Event::Finished(result)) => self.finish(c, result),
            Err(TryRecvError::Disconnected) => {
                self.finish(c, Err(anyhow::anyhow!("Потеряно соединение с отладчиком")))
            }
            Err(TryRecvError::Empty) => {}
        }
    }
    fn stop(&mut self, c: &mut Console) {
        self.job = None;
        if let Some(pause) = self.paused.take() {
            c.output = pause.text;
            c.steps = pause.steps;
        }
        self.done = true;
        self.tab = Tab::Output;
        c.message = "Отладка остановлена. Текст команды сохранён в редакторе.".into();
    }
    fn control(&mut self, console: &mut Console, action: DebugAction) {
        let Some(job) = self.job.as_ref() else { return };
        if self.paused.take().is_none() {
            return;
        }
        if job
            .resume
            .send(action.until(console.lines.iter().copied()))
            .is_err()
        {
            self.finish(
                console,
                Err(anyhow::anyhow!("Не удалось продолжить отладку")),
            );
        }
    }

    fn tools(&mut self, ui: &mut Ui, p: &Project, c: &mut Console) -> bool {
        let running = self.job.is_some();
        let paused = self.paused.is_some();
        let mut leave = false;
        let mut action = None;
        let mut stop = false;
        ui.horizontal_wrapped(|ui| {
            leave = ui
                .button("К тексту")
                .on_hover_text("Остановить отладку и вернуться к редактированию  ·  Esc")
                .clicked();
            if running {
                stop = ui
                    .button("Стоп")
                    .on_hover_text("Остановить выполнение  ·  Shift+F5")
                    .clicked()
                    || ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, Key::F5));
            }
            ui.add_enabled_ui(!running || paused, |ui| {
                let title = if paused {
                    "Продолжить"
                } else {
                    "Начать"
                };
                if primary(ui, title).on_hover_text("F5").clicked() {
                    action = Some(DebugAction::Continue);
                }
            });
            for (title, hint, how, key, mods) in [
                (
                    "Шаг",
                    "Выполнить следующую команду без захода в функцию  ·  F10",
                    DebugAction::Over,
                    Key::F10,
                    egui::Modifiers::NONE,
                ),
                (
                    "Войти",
                    "Войти в функцию  ·  F11",
                    DebugAction::Into,
                    Key::F11,
                    egui::Modifiers::NONE,
                ),
                (
                    "Выйти",
                    "Выполнить до возврата из функции  ·  Shift+F11",
                    DebugAction::Out,
                    Key::F11,
                    egui::Modifiers::SHIFT,
                ),
            ] {
                if ui
                    .add_enabled(paused, egui::Button::new(title))
                    .on_hover_text(hint)
                    .clicked()
                    || (paused && ui.input_mut(|i| i.consume_key(mods, key)))
                {
                    action = Some(how)
                }
            }
            if (!running || paused)
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::F5))
            {
                action = Some(DebugAction::Continue)
            }
        });
        if leave {
            if running {
                self.stop(c)
            }
            return false;
        } else if stop {
            self.stop(c);
        } else if let Some(mode) = action {
            if running {
                self.control(c, mode)
            } else {
                self.run(ui.ctx(), p, c)
            }
        }
        true
    }

    fn source(&mut self, ui: &mut Ui, c: &mut Console, height: f32) {
        let rows = c.source.lines().collect::<Vec<_>>();
        let current = self.paused.as_ref().map(|p| p.current.line);
        let change = self.job.is_none() || current.is_some();
        ui.horizontal_wrapped(|ui| {
            if let Some(p) = &self.paused {
                let mut function = p.current.function.chars().take(24).collect::<String>();
                if function.len() < p.current.function.len() {
                    function.push('…');
                }
                let b = ui
                    .button(format!("{function}  ·  строка {}", p.current.line))
                    .on_hover_text(format!(
                        "{}  ·  показать строку {}",
                        p.current.function, p.current.line
                    ));
                if b.clicked() {
                    self.look = current;
                    self.follow = true;
                }
                ui.label(subtle(format!("Шагов {}", p.steps)));
            } else if self.job.is_some() {
                ui.spinner();
                ui.label("Выполнение…");
                ui.ctx().request_repaint_after(Duration::from_millis(100));
            } else if self.done {
                ui.label(subtle(if c.error {
                    "Выполнение прервано"
                } else {
                    "Выполнение завершено"
                }));
            } else {
                ui.label(subtle(
                    "Начните с первой команды или отметьте строки для остановки.",
                ));
            }
            if !c.lines.is_empty() {
                ui.label(subtle(format!("Точек остановки · {}", c.lines.len())));
                if ui
                    .add_enabled(change, egui::Button::new("Снять все"))
                    .clicked()
                {
                    c.lines.clear()
                }
            }
        });
        let width = ui.available_width();
        egui::Frame::new()
            .fill(palette().base)
            .stroke(Stroke::new(1_f32, palette().line))
            .corner_radius(6.)
            .inner_margin(5)
            .show(ui, |ui| {
                ui.set_width(width - 12.);
                let row_h = ui.spacing().interact_size.y.max(24.);
                let mut list = ScrollArea::both()
                    .id_salt("debug-source")
                    .auto_shrink([false, false])
                    .max_height(height);
                if std::mem::take(&mut self.follow)
                    && let Some(n) = self.look
                {
                    list = list.vertical_scroll_offset(
                        ((row_h + ui.spacing().item_spacing.y) * (n - 1) as f32 - height * 0.36)
                            .max(0.),
                    );
                }
                list.show_rows(ui, row_h, rows.len(), |ui, range| {
                    for index in range {
                        let n = index + 1;
                        let active = current == Some(n);
                        let marked = c.lines.contains(&n);
                        let text = rows[index];
                        ui.horizontal(|ui| {
                            let mut button =
                                egui::Button::new(RichText::new(n.to_string()).monospace())
                                    .min_size(vec2(57., row_h));
                            if marked {
                                button = button
                                    .stroke(Stroke::new(1.8_f32, palette().danger))
                                    .fill(tone([255, 232, 231], [85, 40, 47]));
                            }
                            if ui
                                .add_enabled(change, button)
                                .on_hover_text(if marked {
                                    "Снять точку остановки"
                                } else {
                                    "Остановиться перед командой на этой строке"
                                })
                                .clicked()
                                && !c.lines.remove(&n)
                            {
                                c.lines.insert(n);
                            }
                            let mut color = palette().base;
                            if active {
                                color = palette().select;
                            }
                            if self.look == Some(n) && !active {
                                color = palette().line
                            }
                            let preview = text
                                .char_indices()
                                .nth(2048)
                                .map_or(text, |(i, _)| &text[..i]);
                            let job = scripts::highlight(preview, false);
                            egui::Frame::NONE
                                .fill(color)
                                .corner_radius(3.)
                                .inner_margin(2)
                                .show(ui, |ui| {
                                    ui.set_min_width((width - 108.).max(60.));
                                    ui.horizontal(|ui| {
                                        if active {
                                            ui.colored_label(palette().accent, "→");
                                        }
                                        ui.add(egui::Label::new(job).extend());
                                        if preview.len() != text.len() {
                                            ui.label(subtle("…"));
                                        }
                                    });
                                });
                        });
                    }
                });
            });
    }

    fn location(&mut self, ui: &mut Ui, item: &Location) {
        if ui
            .link(format!("{}  ·  строка {}", item.function, item.line))
            .clicked()
        {
            self.look = Some(item.line);
            self.follow = true;
        }
    }

    fn inspect(&mut self, ui: &mut Ui, c: &mut Console, height: f32) {
        let Some(point) = self.paused.take() else {
            if self.done || c.error {
                c.results(ui, height)
            } else {
                ui.label(subtle("Нажмите номер строки, чтобы поставить точку остановки. Она действует на строках с исполняемыми командами. Вызовы и переменные появятся на паузе."));
            }
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.tab, Tab::Variables, "Переменные");
            ui.selectable_value(&mut self.tab, Tab::Stack, "Стек вызовов");
            ui.selectable_value(&mut self.tab, Tab::Output, "Вывод");
            if self.tab == Tab::Output
                && !point.text.is_empty()
                && ui.button("Копировать").clicked()
            {
                ui.ctx().copy_text(point.text.clone());
            }
        });
        ScrollArea::vertical()
            .id_salt(("debug-inspect", self.tab as u8))
            .auto_shrink([false, false])
            .max_height(height)
            .show(ui, |ui| match self.tab {
                Tab::Stack => {
                    self.location(ui, &point.current);
                    for caller in &point.callers {
                        self.location(ui, caller)
                    }
                }
                Tab::Variables => {
                    if point.locals.is_empty() && point.globals.is_empty() {
                        ui.label(subtle("В этом месте нет переменных."));
                    }
                    for (title, vars) in [
                        ("Текущая область", &point.locals),
                        ("Общие переменные", &point.globals),
                    ] {
                        if vars.is_empty() {
                            continue;
                        }
                        ui.label(subtle(title));
                        for var in vars {
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [ui.available_width() * 0.32, 22.],
                                    egui::Label::new(bold(&var.name, 14.)).truncate(),
                                )
                                .on_hover_text(&var.name);
                                ui.add(
                                    egui::Label::new(RichText::new(&var.value).monospace())
                                        .truncate(),
                                )
                                .on_hover_text(&var.value);
                            });
                        }
                    }
                }
                Tab::Output => {
                    if point.text.is_empty() {
                        ui.label(subtle("Пока нет вывода."));
                    } else {
                        let n = point
                            .text
                            .floor_char_boundary(PREVIEW.min(point.text.len()));
                        ui.monospace(&point.text[..n]);
                        if n < point.text.len() {
                            ui.label(subtle("Показано начало. Копируется целиком."));
                        }
                    }
                }
            });
        self.paused = Some(point);
    }

    pub(super) fn show(&mut self, ui: &mut Ui, p: &Project, c: &mut Console) -> bool {
        // A running interpreter briefly has neither a result nor locals.
        // Reserve their space so that the centred toolbar stays under
        // the cursor between steps and on completion.
        ui.set_min_height((ui.ctx().screen_rect().height() - 54.).clamp(345., 842.));
        self.poll(c);
        if !self.tools(ui, p, c) {
            return false;
        }
        let height = (ui.ctx().screen_rect().height() - 224.).clamp(195., 690.);
        self.source(ui, c, height * 0.55);
        self.inspect(ui, c, height * 0.40);
        true
    }
}

#[cfg(any(test, feature = "screenshot"))]
const EXAMPLE_DEBUG: &str = r#"var ставка = 420;
function стоимость(часы) {
    var сумма = часы * ставка;
    return сумма;
}
print("Подготовка", стоимость(2));
print("Расчёт", стоимость(5));"#;

#[cfg(feature = "screenshot")]
impl Editor {
    pub(in crate::desktop) fn test_debugger(&mut self, view: &str) {
        self.open_debugger();
        let Some(Dialog::Console(mut c)) = self.dialog.take() else {
            panic!()
        };
        c.source = EXAMPLE_DEBUG.to_owned();
        c.saved = c.source.clone();
        c.lines.insert(4);
        let trace = c.debugger.as_mut().unwrap();
        if view != "debug-start" {
            self.project()
                .debug_script(EXAMPLE_DEBUG, None, &[], &AtomicBool::new(false), |snap| {
                    if snap.current.line == 4 {
                        trace.paused = Some(snap);
                    }
                    DebugAction::Continue.until([4])
                })
                .unwrap();
            assert!(trace.paused.is_some());
            if view == "debug-stack" {
                trace.tab = Tab::Stack;
            }
        }
        self.dialog = Some(Dialog::Console(c));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn next(trace: &mut Trace, c: &mut Console) {
        let start = Instant::now();
        while trace.paused.is_none() && trace.job.is_some() {
            trace.poll(c);
            if start.elapsed() > Duration::from_secs(30) {
                panic!("Нет ответа отладчика")
            }
            std::thread::yield_now()
        }
        assert!(!c.error, "{}", c.message);
    }
    #[test]
    fn debugger_stops_at_a_function_shows_data_and_preserves_the_unsaved_draft() {
        let mut app = Editor::new(Preferences::default());
        let ctx = Context::default();
        theme::install(&ctx);
        app.open_debugger();
        let Some(Dialog::Console(mut c)) = app.dialog.take() else {
            panic!()
        };
        c.source = EXAMPLE_DEBUG.into();
        let mut trace = c.debugger.take().unwrap();
        assert!(trace.job.is_none() && trace.paused.is_none());
        c.lines.insert(4);
        trace.run(&ctx, app.project(), &mut c);
        next(&mut trace, &mut c);
        assert_eq!(trace.paused.as_ref().unwrap().current.line, 1);
        for (sum, caller) in [("840", 6), ("2100", 7)] {
            trace.control(&mut c, DebugAction::Continue);
            next(&mut trace, &mut c);
            let stop = trace.paused.as_ref().unwrap();
            assert_eq!(stop.current.line, 4);
            assert_eq!(stop.callers[0].line, caller);
            assert_eq!(stop.locals[1].value, sum);
            assert_eq!(stop.globals[0].value, "420");
        }
        trace.control(&mut c, DebugAction::Continue);
        next(&mut trace, &mut c);
        assert!(trace.done && trace.job.is_none());
        assert_eq!(c.output, "Подготовка 840\nРасчёт 2100\n");
        c.debugger = Some(trace);
        assert!(c.guard());
        assert!(c.debugger.is_none() && c.confirm.is_none());
        assert!(c.guard());
        assert!(matches!(c.confirm, Some(Replace::Close)));
        assert_eq!(c.source, EXAMPLE_DEBUG);
    }
    #[test]
    fn closing_a_paused_debugger_releases_the_worker_and_never_resumes_the_script() {
        let p = Project::demo();
        let ctx = Context::default();
        let mut c = Console::new(None);
        c.source = "print(1);\nwhile (true) {}".into();
        let mut trace = Trace::default();
        trace.run(&ctx, &p, &mut c);
        next(&mut trace, &mut c);
        let cancelled = trace.job.as_ref().unwrap().cancelled.clone();
        let (tx, rx) = mpsc::channel();
        let job = trace.job.as_mut().unwrap();
        let done = std::mem::replace(&mut job.events, rx);
        drop(tx);
        trace.stop(&mut c);
        assert!(cancelled.load(Ordering::Relaxed));
        let answer = done.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(matches!(answer, Event::Finished(Err(_))));
        assert!(c.output.is_empty());
    }
}
