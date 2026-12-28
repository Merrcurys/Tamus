//! Consistent drop feedback and disclosure arrows for project trees.
use super::*;

pub(super) enum DropZone {
    Before,
    Inside,
    After,
}

pub(super) fn hint(ui: &Ui, r: egui::Rect, place: Option<DropZone>) {
    let p = ui.painter();
    match place {
        Some(DropZone::Inside) => {
            p.rect_stroke(
                r,
                5.,
                Stroke::new(1.7_f32, palette().accent),
                StrokeKind::Inside,
            );
        }
        Some(DropZone::Before) | Some(DropZone::After) => {
            let y = if matches!(place, Some(DropZone::Before)) {
                r.top()
            } else {
                r.bottom()
            };
            let start = pos2(r.left() + 6., y);
            p.line_segment(
                [start, pos2(r.right(), y)],
                Stroke::new(2_f32, palette().accent),
            );
            p.circle_filled(start, 3.3, palette().accent);
        }
        None => {
            ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
            return;
        }
    }
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
}

pub(super) fn caret(ui: &Ui, cursor: Pos2, closed: bool, hovered: bool) {
    let link = if closed {
        [vec2(-2., -4.), vec2(2., 0.), vec2(-2., 4.)]
    } else {
        [vec2(-4., -2.), vec2(0., 2.), vec2(4., -2.)]
    };
    let pen = Stroke::new(
        1.65_f32,
        if hovered {
            palette().accent
        } else {
            palette().muted
        },
    );
    ui.painter()
        .line_segment([cursor + link[0], cursor + link[1]], pen);
    ui.painter()
        .line_segment([cursor + link[1], cursor + link[2]], pen);
}

pub(super) fn scroll(ui: &Ui, pointer: Option<Pos2>) {
    let visible = ui.clip_rect();
    if let Some(p) = pointer
        && visible.contains(p)
    {
        let dy = if p.y < visible.top() + 24. {
            7.
        } else if p.y > visible.bottom() - 24. {
            -7.
        } else {
            0.
        };
        if dy != 0. {
            ui.scroll_with_delta(vec2(0., dy));
            ui.ctx().request_repaint();
        }
    }
}
