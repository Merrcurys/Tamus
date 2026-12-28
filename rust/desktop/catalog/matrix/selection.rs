//! Select a rectangle by stable record IDs. A revision invalidates the range,
//! so a change in the ordering can never extend a pending bulk operation.
use super::*;
use egui::{Color32, Modifiers};
use tamus::tabular::MatrixBlock;

#[derive(Clone, Copy)]
pub(super) struct Anchor {
    revision: u64,
    first: (Id, Id),
    all: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Area {
    first: (usize, usize),
    last: (usize, usize),
    pub(super) all: bool,
}
impl Area {
    pub(super) fn origin(self, p: &Projection) -> (Id, Id) {
        (p.rows[self.first.0].0, p.columns[self.first.1].0)
    }
    pub(super) fn dimensions(self) -> (usize, usize) {
        (
            self.last.0 - self.first.0 + 1,
            self.last.1 - self.first.1 + 1,
        )
    }
    pub(super) fn row(self, i: usize) -> bool {
        (self.first.0..=self.last.0).contains(&i)
    }
    pub(super) fn col(self, j: usize) -> bool {
        (self.first.1..=self.last.1).contains(&j)
    }
    pub(super) fn copy(self, p: &Projection) -> anyhow::Result<String> {
        let (rows, cols) = self.dimensions();
        MatrixBlock::from_values(rows, cols, |i, j| {
            p.value(p.rows[self.first.0 + i].0, p.columns[self.first.1 + j].0)
        })?
        .clipboard()
    }
    pub(super) fn paint(self, ui: &Ui, r: egui::Rect, row: usize, col: usize) {
        if !self.row(row) || !self.col(col) {
            return;
        }
        let accent = palette().accent;
        ui.painter().rect_filled(
            r,
            0.,
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 36),
        );
        let stroke = Stroke::new(1.7_f32, accent);
        let painter = ui.painter();
        if self.first.0 == row {
            painter.hline(r.x_range(), r.top() + 1., stroke);
        }
        if self.last.0 == row {
            painter.hline(r.x_range(), r.bottom() - 1., stroke);
        }
        if self.first.1 == col {
            painter.vline(r.left() + 1., r.y_range(), stroke);
        }
        if self.last.1 == col {
            painter.vline(r.right() - 1., r.y_range(), stroke);
        }
    }
}
impl Cursor {
    pub(super) fn flip(&mut self, attribute: Id) {
        if self.attribute != Some(attribute) {
            return;
        }
        self.pair = self.pair.map(|(x, y)| (y, x));
        if let Some(anchor) = &mut self.anchor {
            anchor.first = (anchor.first.1, anchor.first.0);
        }
        self.reveal = true;
        self.offset = Vec2::ZERO;
    }
    pub(super) fn area(&self, p: &Projection) -> Option<Area> {
        let a = self.anchor?;
        if self.attribute != Some(p.attribute)
            || a.revision != p.revision
            || p.rows.is_empty()
            || p.columns.is_empty()
        {
            return None;
        }
        if a.all {
            return Some(Area {
                first: (0, 0),
                last: (p.rows.len() - 1, p.columns.len() - 1),
                all: true,
            });
        }
        let (x, y) = self.pair?;
        let i = p.rows.iter().position(|v| v.0 == a.first.0)?;
        let j = p.columns.iter().position(|v| v.0 == a.first.1)?;
        let end_i = p.rows.iter().position(|v| v.0 == x)?;
        let end_j = p.columns.iter().position(|v| v.0 == y)?;
        (i != end_i || j != end_j).then_some(Area {
            first: (i.min(end_i), j.min(end_j)),
            last: (i.max(end_i), j.max(end_j)),
            all: false,
        })
    }
    pub(super) fn select_all(&mut self, p: &Projection) {
        if let Some(first) = self.pair {
            self.anchor = Some(Anchor {
                revision: p.revision,
                first,
                all: true,
            });
        }
    }
    pub(super) fn span(&mut self, p: &Projection, extend: bool) {
        if !extend {
            self.anchor = None;
            return;
        }
        if let Some(first) = self.pair
            && self
                .anchor
                .is_none_or(|a| a.revision != p.revision || a.all)
        {
            self.anchor = Some(Anchor {
                revision: p.revision,
                first,
                all: false,
            });
        }
    }
    pub(super) fn refresh_anchor(&mut self, p: &Projection) {
        if self.anchor.is_some_and(|a| a.revision != p.revision) {
            self.anchor = None;
        }
    }
}

pub(super) enum Action {
    Copy(bool),
    Paste(String),
    Key(Key, Modifiers),
}

pub(super) fn actions(ctx: &Context) -> Vec<Action> {
    ctx.input_mut(|input| {
        // egui-winit maps the actual Ctrl/Cmd+C press to Copy. A release
        // in this frame may still have the original Shift modifier.
        let shift = input.modifiers.shift
            || input
                .events
                .iter()
                .any(|e| matches!(e,egui::Event::Key{key:Key::C,modifiers,..} if modifiers.shift));
        input
            .events
            .iter_mut()
            .filter_map(|e| match e {
                egui::Event::Paste(s) => Some(Action::Paste(std::mem::take(s))),
                egui::Event::Copy => Some(Action::Copy(shift)),
                egui::Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat,
                    ..
                } if !modifiers.alt
                    && (!*repeat
                        || !matches!(
                            key,
                            Key::Space | Key::Enter | Key::F2 | Key::Delete | Key::C
                        )) =>
                {
                    if *key == Key::C && modifiers.command {
                        Some(Action::Copy(modifiers.shift))
                    } else {
                        Some(Action::Key(*key, *modifiers))
                    }
                }
                _ => None,
            })
            .collect()
    })
}

pub(super) fn clicked_modifiers(ui: &Ui) -> Modifiers {
    ui.input(|input| {
        input
            .events
            .iter()
            .rev()
            .find_map(|e| match e {
                egui::Event::PointerButton {
                    pressed: false,
                    modifiers,
                    ..
                } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or(input.modifiers)
    })
}
