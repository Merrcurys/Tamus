//! TextEdit reports character positions. The project keeps byte ranges.
//! Keep styles synchronized in the text buffer itself, including cut/paste
//! and IME updates. A layout callback sees only the latest read-only view.
use super::*;
use egui::{
    TextBuffer, TextFormat,
    text::{CCursor, CCursorRange, LayoutJob},
};
use std::{cell::RefCell, collections::VecDeque, ops::Range, rc::Rc};

#[derive(Clone)]
struct Snapshot {
    page: Arc<Description>,
    cursor: CCursorRange,
}
struct Buffer {
    page: Arc<Description>,
    view: Rc<RefCell<Arc<Description>>>,
    typing: Option<(usize, u8)>,
}
impl Buffer {
    fn new(page: Arc<Description>, typing: Option<(usize, u8)>) -> Self {
        Self {
            view: Rc::new(RefCell::new(page.clone())),
            page,
            typing,
        }
    }
    fn sync(&self) {
        *self.view.borrow_mut() = self.page.clone();
    }
}
impl TextBuffer for Buffer {
    fn is_mutable(&self) -> bool {
        true
    }
    fn as_str(&self) -> &str {
        self.page.text()
    }
    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Self>()
    }
    fn insert_text(&mut self, text: &str, at: usize) -> usize {
        let style = self
            .typing
            .filter(|(pos, _)| *pos == at)
            .map_or_else(|| self.page.style_at(at), |(_, style)| style);
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let count = text.chars().count();
        Arc::make_mut(&mut self.page).replace(at..at, &text, style);
        self.typing = Some((at + count, style));
        self.sync();
        count
    }
    fn delete_char_range(&mut self, range: Range<usize>) {
        // egui removes the selection before every insert, even if it is
        // empty. A no-op must keep the style chosen for the next word.
        if range.is_empty() {
            return;
        }
        self.typing = Some((range.start, self.page.common_style(range.clone())));
        Arc::make_mut(&mut self.page).replace(range, "", 0);
        self.sync();
    }
}

pub(super) fn layout(page: &Description, width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    for (flags, text) in page.runs() {
        let line = |bit: u8| {
            if flags & bit != 0 {
                Stroke::new(1.0_f32, palette().ink)
            } else {
                Stroke::NONE
            }
        };
        job.append(
            text,
            0.,
            TextFormat {
                font_id: if flags & BOLD != 0 {
                    bold_font(16.)
                } else {
                    FontId::proportional(16.)
                },
                color: palette().ink,
                italics: flags & ITALIC != 0,
                underline: line(UNDERLINE),
                strikethrough: line(STRIKE),
                line_height: Some(23.),
                ..Default::default()
            },
        );
    }
    job
}

pub(super) struct Field {
    current: Snapshot,
    typing: Option<(usize, u8)>,
    past: VecDeque<Snapshot>,
    future: Vec<Snapshot>,
    consecutive: Option<(f64, CCursorRange)>,
    focus: bool,
}
impl Field {
    pub fn new(page: Arc<Description>) -> Self {
        Self {
            current: Snapshot {
                page,
                cursor: CCursorRange::one(CCursor::new(0)),
            },
            typing: None,
            past: VecDeque::new(),
            future: Vec::new(),
            consecutive: None,
            focus: true,
        }
    }
    pub fn page(&self) -> &Arc<Description> {
        &self.current.page
    }
    pub fn focus(&mut self) {
        self.focus = true;
    }
    fn remember(&mut self, previous: Snapshot, time: Option<f64>) {
        self.future.clear();
        let grouped = matches!((self.consecutive,time),(Some((last,cursor)),Some(now)) if now-last<0.7 && previous.cursor==cursor);
        self.consecutive = time.map(|t| (t, self.current.cursor));
        if !grouped {
            self.past.push_back(previous);
            let mut used = 0usize;
            let keep = self
                .past
                .iter()
                .rev()
                .take(80)
                .take_while(|s| {
                    used = used.saturating_add(2 * s.page.text().len());
                    used <= 16 * 1024 * 1024
                })
                .count()
                .max(1);
            self.past.drain(..self.past.len().saturating_sub(keep));
        }
    }
    fn history(&mut self, redo: bool) {
        if let Some(next) = if redo {
            self.future.pop()
        } else {
            self.past.pop_back()
        } {
            let previous = std::mem::replace(&mut self.current, next);
            if redo {
                self.past.push_back(previous);
            } else {
                self.future.push(previous);
            }
        }
        self.typing = None;
        self.consecutive = None;
        self.focus = true;
    }
    fn selected(&self) -> u8 {
        let range = self.current.cursor.as_sorted_char_range();
        if range.is_empty()
            && let Some((pos, flags)) = self.typing
            && range.start == pos
        {
            return flags;
        }
        self.page().common_style(range)
    }
    fn toggle(&mut self, flag: u8) {
        let range = self.current.cursor.as_sorted_char_range();
        if range.is_empty() {
            self.typing = Some((
                range.start,
                if flag == 0 { 0 } else { self.selected() ^ flag },
            ));
        } else {
            let old = self.current.clone();
            Arc::make_mut(&mut self.current.page).toggle(range, flag);
            self.typing = None;
            if old.page != self.current.page {
                self.remember(old, None);
            }
        }
        self.focus = true;
    }
    pub fn toolbar(&mut self, ui: &mut Ui) {
        let redo = ui.input_mut(|i| {
            i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Z)
                || i.consume_key(egui::Modifiers::COMMAND, Key::Y)
        });
        if redo {
            self.history(true);
        } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Z)) {
            self.history(false);
        }
        let flags = self.selected();
        ui.horizontal_wrapped(|ui| {
            for (name, label, key, flag, tip) in [
                ("Ж", bold("Ж", 15.), Key::B, BOLD, "Полужирный · Ctrl+B"),
                (
                    "К",
                    RichText::new("К").italics(),
                    Key::I,
                    ITALIC,
                    "Курсив · Ctrl+I",
                ),
                (
                    "Ч",
                    RichText::new("Ч").underline(),
                    Key::U,
                    UNDERLINE,
                    "Подчёркнутый · Ctrl+U",
                ),
                (
                    "А",
                    RichText::new("А").strikethrough(),
                    Key::S,
                    STRIKE,
                    "Зачёркнутый",
                ),
            ] {
                let click = ui
                    .push_id(name, |ui| {
                        ui.add_sized(
                            [34., 26.],
                            egui::Button::new(label).selected(flags & flag != 0),
                        )
                        .on_hover_text(guide::present(tip, cfg!(target_os = "macos")))
                        .clicked()
                    })
                    .inner;
                if click
                    || (flag != STRIKE
                        && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key)))
                {
                    self.toggle(flag);
                }
            }
            if ui.button("Снять стиль").clicked() {
                self.toggle(0);
            }
            ui.separator();
            for (redo, name, enabled) in [
                (false, "Отменить", !self.past.is_empty()),
                (true, "Повторить", !self.future.is_empty()),
            ] {
                if ui.add_enabled(enabled, egui::Button::new(name)).clicked() {
                    self.history(redo);
                }
            }
        });
    }
    pub fn edit(&mut self, ui: &mut Ui, id: egui::Id, height: f32) {
        let old = self.current.clone();
        let mut input = Buffer::new(old.page.clone(), self.typing);
        let view = input.view.clone();
        let mut format = move |ui: &Ui, s: &dyn TextBuffer, width: f32| {
            let page = view.borrow();
            let job = if s.as_str() == page.text() {
                layout(&page, width)
            } else {
                layout(&Description::plain(s.as_str()), width)
            };
            ui.fonts(|f| f.layout_job(job))
        };
        let focus = self.focus && ui.is_visible() && !ui.is_sizing_pass();
        if focus {
            let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            state.cursor.set_char_range(Some(old.cursor));
            state.clear_undoer();
            state.store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id));
            self.focus = false;
        }
        let mut output = TextEdit::multiline(&mut input)
            .id(id)
            .hint_text("Введите описание…")
            .desired_width(f32::INFINITY)
            .desired_rows(3)
            .min_size(vec2(ui.available_width(), height))
            .frame(false)
            .layouter(&mut format)
            .show(ui);
        // A toolbar click can produce both press and release in this
        // frame. TextEdit then drops focus because the press was outside.
        if focus {
            output.response.request_focus();
        }
        output.state.clear_undoer();
        if !self.focus
            && let Some(cursor) = output.state.cursor.char_range()
        {
            self.current.cursor = cursor;
        }
        output.state.store(ui.ctx(), id);
        if output.response.changed() && input.page != old.page {
            self.current.page = input.page;
            self.typing = input.typing;
            self.remember(old, Some(ui.input(|i| i.time)));
        } else if self.current.cursor != old.cursor {
            self.typing = None;
            self.consecutive = None;
        }
    }
}
