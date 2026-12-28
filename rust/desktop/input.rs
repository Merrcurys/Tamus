//! Widget focus and editor shortcuts are decided before text fields consume
//! events in egui. If a slow frame accumulated typing *then* a click or Save,
//! finish the input first. Never reorder or synthesize the user's events.
use eframe::egui::{Context, Event, ImeEvent, Key, RawInput};

#[derive(Default)]
pub(super) struct OrderedInput {
    pending: Vec<Event>,
    paste_seen: bool,
}

fn changes_text(event: &Event) -> bool {
    matches!(
        event,
        Event::Text(_)
            | Event::Ime(ImeEvent::Commit(_))
            | Event::Paste(_)
            | Event::Cut
            | Event::Key {
                key: Key::Delete | Key::Backspace,
                pressed: true,
                ..
            }
    )
}

fn changes_focus_or_submits(event: &Event) -> bool {
    match event {
        Event::PointerButton { pressed: true, .. } => true,
        Event::Key {
            key,
            modifiers,
            pressed: true,
            ..
        } => {
            matches!(key, Key::Tab | Key::Enter | Key::Escape)
                || (modifiers.command
                    && matches!(
                        key,
                        Key::S
                            | Key::O
                            | Key::P
                            | Key::K
                            | Key::N
                            | Key::F
                            | Key::L
                            | Key::J
                            | Key::H
                            | Key::W
                    ))
        }
        _ => false,
    }
}
// Shortcuts are dispatched before dialogs and the active view. Two actions
// collected while drawing can target different states (Paste, Apply, Save,
// Undo…). Keep ranges of arrow keys and normal typing in the same frame.
fn command_boundary(event: &Event) -> bool {
    match event {
        Event::Key {
            pressed: true,
            key,
            modifiers,
            ..
        } => {
            changes_focus_or_submits(event)
                || matches!(key, Key::F2 | Key::F3)
                || (modifiers.command && matches!(key, Key::Z | Key::Y | Key::D))
        }
        Event::Paste(_) | Event::Cut => true,
        _ => false,
    }
}
impl OrderedInput {
    pub fn prepare(&mut self, ctx: &Context, input: &mut RawInput) {
        if !self.pending.is_empty() {
            self.pending.append(&mut input.events);
            std::mem::swap(&mut self.pending, &mut input.events);
        }
        // egui resolves all controls at one pointer position per frame. A
        // motion after release must not move that click to a different button.
        // Leave the entire press/drag/release in order, even on a slow frame.
        let writing = ctx.wants_keyboard_input();
        let mut edited = false;
        let mut previous_action = false;
        let mut dispatched = false;
        let mut released = None;
        for (index, event) in input.events.iter().enumerate() {
            let action = matches!(
                event,
                Event::Key { pressed: true, .. } | Event::Copy | Event::Cut | Event::Paste(_)
            );
            let command = command_boundary(event);
            if (action && previous_action && (command || dispatched))
                || (dispatched && matches!(event, Event::PointerButton { pressed: true, .. }))
                || (edited && changes_focus_or_submits(event))
                || released.is_some_and(|end| match event {
                    Event::PointerMoved(pos) => *pos != end,
                    Event::PointerButton { pressed: true, .. }
                    | Event::Key { pressed: true, .. } => true,
                    _ => changes_text(event),
                })
            {
                self.pending = input.events.split_off(index);
                ctx.request_repaint();
                break;
            }
            if let Event::PointerButton {
                pos,
                pressed: false,
                ..
            } = event
            {
                released = Some(*pos);
            }
            edited |= writing && changes_text(event);
            previous_action |= action;
            dispatched |= command;
        }
    }

    /// egui-winit consumes a Ctrl/Command+V press even with no clipboard
    /// text. Its release still arrives. If the system clipboard is cleared
    /// afterwards, we can still use the internal selection for this shortcut.
    pub fn released_paste(&mut self, ctx: &Context) -> bool {
        ctx.input(|input| {
            let mut missing = false;
            for e in &input.events {
                match e {
                    Event::Paste(_)
                    | Event::Key {
                        key: Key::V,
                        pressed: true,
                        ..
                    } => self.paste_seen = true,
                    Event::Key {
                        key: Key::V,
                        pressed: false,
                        modifiers,
                        ..
                    } => {
                        missing |= !self.paste_seen && modifiers.command && !modifiers.alt;
                        self.paste_seen = false;
                    }
                    Event::WindowFocused(false) => self.paste_seen = false,
                    _ => {}
                }
            }
            missing
        })
    }

    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{self, Id, Modifiers, PointerButton, Pos2};

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            modifiers,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
        }
    }
    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }
    fn edit_frame(
        ctx: &Context,
        events: Vec<Event>,
        order: &mut OrderedInput,
        text: &mut String,
        applied: &mut String,
        first: bool,
    ) -> Pos2 {
        let mut data = RawInput {
            events,
            focused: true,
            ..Default::default()
        };
        order.prepare(ctx, &mut data);
        let mut center = Pos2::ZERO;
        let _ = ctx.run(data, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let editor = ui.add(egui::TextEdit::singleline(text).id(Id::new("term")));
                if first {
                    editor.request_focus();
                }
                let apply = ui.button("Применить");
                center = apply.rect.center();
                if apply.clicked() {
                    applied.clone_from(text);
                }
            });
        });
        center
    }

    #[test]
    fn typing_and_clicking_apply_in_one_event_batch_keeps_every_character() {
        let ctx = Context::default();
        let mut order = OrderedInput::default();
        let mut text = "1".to_owned();
        let mut applied = String::new();
        let pos = edit_frame(&ctx, vec![], &mut order, &mut text, &mut applied, true);
        let input = vec![
            Event::Text("2".into()),
            Event::Text(" ч".into()),
            Event::PointerMoved(pos),
            button(pos, true),
            button(pos, false),
        ];
        edit_frame(&ctx, input, &mut order, &mut text, &mut applied, false);
        assert!(order.has_pending());
        assert_eq!(text, "12 ч");
        edit_frame(&ctx, vec![], &mut order, &mut text, &mut applied, false);
        assert_eq!(applied, "12 ч");
        assert!(!order.has_pending());
    }

    #[test]
    fn paste_then_save_then_continue_typing_retains_event_order() {
        let ctx = Context::default();
        ctx.memory_mut(|m| m.request_focus(Id::new("entry")));
        let mut order = OrderedInput::default();
        let mut input = RawInput {
            events: vec![Event::Paste("Акт".into()), key(Key::S, Modifiers::COMMAND)],
            ..Default::default()
        };
        order.prepare(&ctx, &mut input);
        assert!(matches!(&input.events[..], [Event::Paste(_)]));
        input.events = vec![
            Event::Ime(ImeEvent::Commit("甲".into())),
            key(Key::Tab, Modifiers::NONE),
        ];
        order.prepare(&ctx, &mut input);
        assert!(matches!(
            &input.events[..],
            [Event::Key { key: Key::S, .. }, Event::Ime(_)]
        ));
        input.events.clear();
        order.prepare(&ctx, &mut input);
        assert!(matches!(
            &input.events[..],
            [Event::Key { key: Key::Tab, .. }]
        ));
        assert!(!order.has_pending());
    }

    #[test]
    fn fast_clicks_on_adjacent_buttons_are_applied_in_order() {
        let ctx = Context::default();
        let mut order = OrderedInput::default();
        let mut hits = vec![];
        let mut positions = [Pos2::ZERO; 2];
        let mut events = vec![];
        for frame in 0..=3 {
            let mut input = RawInput {
                events: std::mem::take(&mut events),
                focused: true,
                ..Default::default()
            };
            order.prepare(&ctx, &mut input);
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        for (i, pos) in positions.iter_mut().enumerate() {
                            let b = ui.button(if i == 0 { "6" } else { "Сетка" });
                            *pos = b.rect.center();
                            if b.clicked() {
                                hits.push(i);
                            }
                        }
                    });
                });
            });
            if frame == 0 {
                for pos in positions {
                    events.extend([
                        Event::PointerMoved(pos),
                        button(pos, true),
                        button(pos, false),
                    ]);
                }
            }
        }
        assert_eq!(hits, [0, 1]);
        assert!(!order.has_pending());
    }

    #[test]
    fn mouse_drag_and_diagram_shortcuts_do_not_get_split() {
        let ctx = Context::default();
        let mut order = OrderedInput::default();
        let events = vec![
            key(Key::B, Modifiers::NONE),
            Event::Text("b".into()),
            button(Pos2::ZERO, true),
            Event::PointerMoved(egui::pos2(45., 50.)),
            button(Pos2::ZERO, false),
        ];
        let mut input = RawInput {
            events: events.clone(),
            ..Default::default()
        };
        order.prepare(&ctx, &mut input);
        assert!(!order.has_pending());
        assert_eq!(input.events, events);
    }
}
