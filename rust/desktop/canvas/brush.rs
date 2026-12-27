use super::*;
use tamus::appearance::Brush;

impl Editor {
    pub(in crate::desktop) fn toggle_brush(&mut self) {
        if self.canvas.tool == Tool::Brush {
            self.canvas.select_tool(Tool::Select);
            self.status = None;
            return;
        }
        let Some(sheet) = self.doc.page() else { return };
        if let Some(selected) = self.doc.selected() {
            let sample = Brush::sample(sheet, selected);
            let Some(sample) = self.result(sample) else {
                return;
            };
            self.canvas.brush = Some(sample);
            self.notify("Щёлкните по получателям. Shift сохранит размер. Esc для выхода.");
        } else {
            self.canvas.brush = None;
            self.notify("Выберите блок, надпись или стрелку как образец. Esc для выхода.");
        }
        self.flow = None;
        self.canvas.select_tool(Tool::Brush);
    }

    pub(super) fn brush_click(&mut self, target: Selection, size: bool) {
        let Some(sample) = self.canvas.brush.as_ref() else {
            self.doc.select(Some(target));
            self.canvas.select_tool(Tool::Select);
            self.toggle_brush();
            return;
        };
        let page = self.doc.page_id();
        let change = self.doc.edit_counted("Оформление по образцу", |p| {
            let changed = sample.paint(p.page_mut(page).context("Нет листа")?, target, size)?;
            Ok(usize::from(changed))
        });
        if let Some(count) = self.result(change) {
            self.doc.select(Some(target));
            self.notify(if count == 0 {
                "Оформление уже совпадает. Esc для выхода."
            } else {
                "Применено. Можно выбрать следующий объект или нажать Esc."
            });
        }
    }

    pub(super) fn brush_cursor(&self, ctx: &Context, pos: Pos2, target: bool) {
        ctx.set_cursor_icon(if target {
            CursorIcon::PointingHand
        } else {
            CursorIcon::Crosshair
        });
        let p = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("brush-hint"),
        ));
        let sample = self.canvas.brush.is_none();
        let label = if sample {
            "Образец"
        } else {
            "Нанести"
        };
        let offset = vec2(
            if pos.x + 110. > ctx.screen_rect().right() {
                -106.
            } else {
                16.
            },
            if pos.y + 45. > ctx.screen_rect().bottom() {
                -40.
            } else {
                18.
            },
        );
        let row = Screen::from_min_size(pos + offset, vec2(91., 25.));
        let color = if target {
            palette().accent
        } else {
            palette().muted
        };
        p.rect(
            row,
            5.,
            palette().paper,
            Stroke::new(1_f32, color),
            StrokeKind::Inside,
        );
        glyph(
            &p,
            Screen::from_min_size(row.min + vec2(4., 4.), Vec2::splat(17.)),
            color,
            Glyph::Brush,
        );
        p.text(
            row.left_center() + vec2(25., 0.),
            egui::Align2::LEFT_CENTER,
            label,
            FontId::proportional(12.),
            palette().ink,
        );
    }
}
