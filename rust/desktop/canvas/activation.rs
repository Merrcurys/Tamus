//! egui counts successive clicks across the entire window. A sheet has many
//! targets inside a single widget, and opening one changes the next hit map.
use super::*;

pub(super) struct Click {
    page: Id,
    revision: u64,
    target: Selection,
    pos: Pos2,
    at: f64,
}

impl Canvas {
    pub(super) fn track_click(&mut self, response: &egui::Response) {
        if self.last_click.is_some()
            && (response.drag_started()
                || response.ctx.input(|i| {
                    !i.focused
                        || i.events.iter().any(|e| match e {
                            egui::Event::PointerButton {
                                pos,
                                button,
                                modifiers,
                                ..
                            } => {
                                *button != PointerButton::Primary
                                    || !modifiers.is_none()
                                    || !response.interact_rect.contains(*pos)
                            }
                            egui::Event::Key { pressed: true, .. }
                            | egui::Event::MouseWheel { .. }
                            | egui::Event::PointerGone
                            | egui::Event::WindowFocused(false) => true,
                            _ => false,
                        })
                }))
        {
            self.last_click = None;
        }
    }

    pub(super) fn repeated_click(
        &mut self,
        doc: &Session,
        selection: Option<Selection>,
        pos: Pos2,
        at: f64,
    ) -> bool {
        let previous = self.last_click.take();
        let Some(target) = selection else {
            return false;
        };
        let page = doc.page_id();
        let revision = doc.revision();
        if previous.is_some_and(|p| {
            p.page == page
                && p.revision == revision
                && p.target == target
                && doc.selected() == Some(target)
                && p.pos.distance(pos) <= 6.
                && (0.0..=0.5).contains(&(at - p.at))
        }) {
            return true;
        }
        self.last_click = Some(Click {
            page,
            revision,
            target,
            pos,
            at,
        });
        false
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use egui::{CentralPanel, Event, Modifiers, RawInput};

    struct Diagram {
        ctx: Context,
        app: Editor,
        time: f64,
        child: Id,
    }
    impl Diagram {
        fn new() -> Self {
            let ctx = Context::default();
            theme::install(&ctx);
            let mut app = Editor::new(Preferences::default());
            app.request(Request::Demo);
            let child = app.doc.page().unwrap().blocks[0].id;
            let mut d = Self {
                ctx,
                app,
                time: 0.,
                child,
            };
            d.pass(0., vec![]);
            d
        }
        fn pass(&mut self, dt: f64, events: Vec<Event>) -> Transform {
            self.time += dt;
            let mut data = RawInput {
                screen_rect: Some(Screen::from_min_size(Pos2::ZERO, vec2(1160., 760.))),
                focused: true,
                time: Some(self.time),
                events,
                ..Default::default()
            };
            self.app.ordered.prepare(&self.ctx, &mut data);
            let mut t = None;
            let _ = self.ctx.run(data, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let area = self.app.doc.page().unwrap().area();
                    t = Some(
                        self.app
                            .canvas
                            .transform(ui.available_rect_before_wrap(), area),
                    );
                    self.app.diagram(ui);
                });
            });
            t.unwrap()
        }
        fn block(&mut self, n: usize) -> Pos2 {
            let t = self.pass(0.005, vec![]);
            t.point(self.app.doc.page().unwrap().blocks[n].rect.center())
        }
        fn click(&mut self, dt: f64, pos: Pos2) {
            self.pass(dt, click_events(pos, Modifiers::NONE));
        }
    }

    fn click_events(pos: Pos2, modifiers: Modifiers) -> Vec<Event> {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        };
        vec![Event::PointerMoved(pos), button(true), button(false)]
    }

    #[test]
    fn ramus_command_click_follows_a_process_and_empty_space_returns_to_parent() {
        let mut d = Diagram::new();
        let parent = d.app.doc.page_id();
        let center = d.block(0);
        d.pass(0.1, click_events(center, Modifiers::COMMAND));
        assert_eq!(d.app.doc.page_id(), parent);
        assert_eq!(d.app.doc.selected(), Some(Selection::Block(d.child)));
        d.app.prefs.ramus_keys = true;
        d.pass(0.1, click_events(center, Modifiers::COMMAND));
        assert_eq!(d.app.doc.page_id(), d.child);
        let first = d.block(0);
        d.pass(0.1, click_events(first, Modifiers::SHIFT));
        assert!(d.app.dialog.is_none());
        let next = d.block(1);
        d.pass(0.1, click_events(next, Modifiers::SHIFT));
        assert_eq!(d.app.doc.selection().len(), 2);
        let t = d.pass(0.05, vec![]);
        d.pass(
            0.1,
            click_events(t.point(Point::new(48., 400.)), Modifiers::COMMAND),
        );
        assert_eq!(d.app.doc.page_id(), parent);
        assert_eq!(d.app.doc.selected(), Some(Selection::Block(d.child)));
        d.pass(0.1, click_events(center, Modifiers::COMMAND));
        let leaf = d.block(0);
        d.pass(0.1, click_events(leaf, Modifiers::COMMAND));
        assert!(matches!(d.app.dialog, Some(Dialog::Decompose(_))));
        assert!(!d.app.doc.dirty() && !d.app.doc.undo());
    }

    #[test]
    fn leader_click_sets_a_point_keeps_text_fixed_and_shift_removes_it() {
        let mut d = Diagram::new();
        let root = d.app.doc.page_id();
        let paths = d.app.doc.page().unwrap().arrow_geometry();
        let g = &paths[0];
        let near = g.points[0] * 0.75 + g.points[1] * 0.25;
        let t = d.pass(0.01, vec![]);
        d.app.canvas.select_tool(Tool::Leader);
        let at = t.point(near);
        d.pass(0.02, vec![Event::PointerMoved(at)]);
        assert!(!d.app.doc.dirty());
        d.click(0.1, at);
        assert_eq!(d.app.doc.selected(), Some(Selection::Arrow(g.id)));
        assert!(d.app.doc.dirty());
        let revision = d.app.doc.revision();
        d.click(0.1, at);
        assert_eq!(d.app.doc.revision(), revision);
        let project = Project::from_rsf(&d.app.project().rsf().unwrap()).unwrap();
        let arrow = project.page(root).unwrap().arrow(g.id).unwrap();
        assert_eq!(arrow.label, Some(g.label));
        assert!(arrow.leader);
        assert!(g.callout_at(arrow.leader_at).unwrap().0.distance(near) < 0.001);
        d.pass(0.1, click_events(at, Modifiers::SHIFT));
        let removed = d.app.doc.page().unwrap().arrow(g.id).unwrap();
        assert!(!removed.leader);
        assert_eq!(removed.label, Some(g.label));
        assert!(d.app.doc.undo());
        assert!(d.app.doc.page().unwrap().arrow(g.id).unwrap().leader);
        assert!(d.app.doc.undo() && !d.app.doc.dirty());
    }

    #[test]
    fn fast_selection_of_two_processes_never_opens_decomposition() {
        let mut d = Diagram::new();
        d.app.go(d.child, None);
        let one = d.block(0);
        let two = d.block(1);
        d.click(0.1, one);
        d.click(0.12, two);
        assert!(d.app.dialog.is_none());
        let target = d.app.doc.page().unwrap().blocks[1].id;
        assert_eq!(d.app.doc.selected(), Some(Selection::Block(target)));
        d.click(0.16, two);
        assert!(matches!(d.app.dialog, Some(Dialog::Decompose(_))));
    }

    #[test]
    fn rapid_double_clicks_enter_two_levels_and_accept_a_relaxed_second_click() {
        let mut d = Diagram::new();
        let root = d.block(0);
        d.click(0.1, root);
        d.click(0.15, root);
        assert_eq!(d.app.doc.page_id(), d.child);
        let center = d.block(1);
        d.click(0.1, center);
        assert!(d.app.dialog.is_none());
        d.click(0.38, center + vec2(2., -1.));
        assert!(matches!(d.app.dialog, Some(Dialog::Decompose(_))));
    }

    #[test]
    fn shift_and_large_pointer_jumps_do_not_open_the_selected_process() {
        let mut d = Diagram::new();
        let pos = d.block(0);
        let page = d.app.doc.page_id();
        d.pass(0.09, click_events(pos, Modifiers::SHIFT));
        d.click(0.12, pos);
        assert_eq!(d.app.doc.page_id(), page);
        d.click(0.12, pos + vec2(16., 1.));
        assert_eq!(d.app.doc.page_id(), page);
        d.click(0.81, pos + vec2(17., 1.));
        assert_eq!(d.app.doc.page_id(), page);
    }

    #[test]
    fn coalesced_clicks_and_pointer_motion_hit_their_actual_targets() {
        let mut d = Diagram::new();
        d.app.go(d.child, None);
        let first = d.block(0);
        let next = d.block(1);
        let target = d.app.doc.page().unwrap().blocks[0].id;
        let mut events = click_events(first, Modifiers::NONE);
        events.push(Event::PointerMoved(next));
        d.pass(0.1, events);
        assert_eq!(d.app.doc.selected(), Some(Selection::Block(target)));
        d.pass(0.01, vec![]);
        let mut events = click_events(next, Modifiers::NONE);
        events.extend(click_events(next, Modifiers::NONE));
        d.pass(0.08, events);
        assert!(d.app.dialog.is_none());
        d.pass(0.01, vec![]);
        assert!(matches!(d.app.dialog, Some(Dialog::Decompose(_))));
    }
}
