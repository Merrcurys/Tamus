//! Diagram commands share the same clipboard on every native platform.
use super::*;

impl Editor {
    // Only the explicit labels go to the OS, just like copying names in a
    // table. Geometry, links, nested pages and attachments stay in memory.
    pub(super) fn selection_text(&self) -> String {
        let Some(page) = self.doc.page() else {
            return String::new();
        };
        self.doc
            .selection()
            .iter()
            .filter_map(|s| {
                let (text, fallback) = match *s {
                    Selection::Block(id) => (&page.block(id)?.name, "Блок без названия"),
                    Selection::Arrow(id) => (&page.arrow(id)?.name, "Стрелка без названия"),
                    Selection::Note(i) => (&page.notes.get(i)?.text, "Надпись"),
                };
                Some(if text.trim().is_empty() {
                    fallback
                } else {
                    text.as_str()
                })
            })
            .collect::<Vec<&str>>()
            .join("\n")
    }

    pub(super) fn copy(&mut self, ctx: &Context) {
        if let Some(f) = self.doc.copy() {
            let text = self.selection_text().replace("\r\n", "\n");
            ctx.copy_text(text.clone());
            self.pending_move = None;
            self.clip = Some((f, text));
            self.paste_offset = 0;
            self.notify("Выделение скопировано");
        }
    }
    pub(super) fn duplicate(&mut self) {
        let Some(fragment) = self.doc.copy() else {
            return;
        };
        let result = self.doc.paste_near(&fragment, Point::new(20., 20.));
        if self.result(result) == Some(false) {
            self.notify("Мало места. Передвиньте выделенную копию или отмените дублирование");
        }
    }
    pub(super) fn cut(&mut self, ctx: &Context) {
        if let Some(pending) = self.doc.prepare_move() {
            ctx.copy_text(self.selection_text());
            self.pending_move = Some(pending);
            self.clip = None;
            self.canvas.select_tool(Tool::Select);
            self.status = None;
        }
    }

    pub(super) fn cancel_move(&mut self) -> bool {
        if self.pending_move.take().is_some() {
            self.notify("Перенос отменён. Объекты остались на исходном листе");
            return true;
        }
        false
    }

    pub(super) fn paste(&mut self) {
        if let Some(pending) = &self.pending_move {
            let r = self.doc.move_here(pending);
            if let Some(report) = self.result(r) {
                self.pending_move = None;
                if report.moved == 0 {
                    self.notify("Объекты оставлены на исходном листе");
                } else {
                    if let Some(s) = self.doc.selected() {
                        self.canvas.locate(s);
                    }
                    self.reveal(self.doc.page_id());
                    self.notify(format!(
                        "Перенесено объектов {}  ·  Продолжено стрелок {}  ·  Соединено {}",
                        report.moved, report.continued, report.joined
                    ));
                }
            }
            return;
        }
        if let Some((f, _)) = &self.clip {
            self.paste_offset = self.paste_offset % 8 + 1;
            let delta = 20. * f64::from(self.paste_offset);
            let r = self.doc.paste_near(f, Point::new(delta, delta));
            if self.result(r) == Some(false) {
                self.notify("Мало места. Передвиньте выделенную копию или отмените вставку");
            }
        }
    }
}
