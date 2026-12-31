//! Draw the Windows caption inside the existing menu strip. Leave drag,
//! snap, maximize, minimize and edge resizing to the OS via winit.
use super::*;
use egui::{
    CursorIcon, Frame, PointerButton, Rect as BoxRect, ResizeDirection, Sense, UiBuilder,
    ViewportCommand as Cmd,
};

const BUTTON: f32 = 46.;
const EDGE: f32 = 5.;
const CORNER: f32 = 11.;

pub(super) fn custom() -> bool {
    if cfg!(test) {
        return false;
    }
    #[cfg(feature = "screenshot")]
    if std::env::var("TAMUS_TEST_FRAME").as_deref() == Ok("1") {
        return true;
    }
    cfg!(windows)
}

fn maximized(ctx: &Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

// egui treats a press lasting more than max_click_duration as a drag.
// Waiting for a slow Windows redraw must not swallow a stationary click.
// Keep this exception local to the caption. Canvas gestures, keyboard,
// accessibility, touch context menus and real drags use the usual rules.
#[derive(Clone, Copy, Default)]
struct CaptionPress {
    at: f64,
    origin: Pos2,
    full: bool,
}

impl CaptionPress {
    fn accepts(self, r: &egui::Response, pos: Pos2, limit: f32) -> bool {
        r.interact_rect.contains(pos) && self.origin.distance(pos) <= limit
    }
}

fn caption_clicked(r: &egui::Response, full: bool) -> bool {
    use egui::{Event, PointerButton::Primary};
    let ctx = &r.ctx;
    let key = r.id.with(("caption-press", ctx.viewport_id()));
    let old = ctx.data_mut(|d| d.remove_temp::<CaptionPress>(key));
    if r.clicked() {
        return true;
    }
    if !r.enabled() || !r.contains_pointer() {
        return false;
    }
    let limit = ctx.options(|o| o.input_options.max_click_dist);
    let timeout = ctx.options(|o| o.input_options.max_click_duration);
    let mut pending = None;
    let clicked = ctx.input(|i| {
        let p = &i.pointer;
        if !i.focused || i.any_touches() || i.key_pressed(egui::Key::Escape) {
            return false;
        }
        let Some(pos) = p.latest_pos() else {
            return false;
        };
        if !r.interact_rect.contains(pos) {
            return false;
        }
        let press = if p.primary_pressed() {
            if !r.is_pointer_button_down_on() {
                return false;
            }
            CaptionPress {
                at: i.time,
                origin: p.press_origin().unwrap_or(pos),
                full,
            }
        } else if let Some(press) = old {
            press
        } else {
            return false;
        };
        let inside = |point| press.accepts(r, point, limit);
        if press.full != full || !inside(pos) || !inside(press.origin) {
            return false;
        }
        for event in &i.events {
            match event {
                Event::PointerMoved(point) if !inside(*point) => return false,
                Event::PointerGone | Event::WindowFocused(false) => return false,
                Event::PointerButton { button, .. } if *button != Primary => return false,
                _ => {}
            }
        }
        if p.primary_down() {
            pending = Some(press);
        }
        p.primary_released() && !p.primary_down() && i.time - press.at > timeout
    });
    if let Some(press) = pending {
        ctx.data_mut(|d| d.insert_temp(key, press));
    }
    clicked
}

fn edge(r: BoxRect, p: Pos2) -> Option<(ResizeDirection, CursorIcon)> {
    use ResizeDirection::*;
    if !r.contains(p) {
        return None;
    }
    let (x, y) = (p.x - r.left(), p.y - r.top());
    let (right, bottom) = (r.right() - p.x, r.bottom() - p.y);
    if x.min(y).min(right).min(bottom) > EDGE {
        return None;
    }
    Some(
        match (x < CORNER, right < CORNER, y < CORNER, bottom < CORNER) {
            (true, _, true, _) => (NorthWest, CursorIcon::ResizeNwSe),
            (true, _, _, true) => (SouthWest, CursorIcon::ResizeNeSw),
            (_, true, true, _) => (NorthEast, CursorIcon::ResizeNeSw),
            (_, true, _, true) => (SouthEast, CursorIcon::ResizeNwSe),
            (true, _, _, _) => (West, CursorIcon::ResizeHorizontal),
            (_, true, _, _) => (East, CursorIcon::ResizeHorizontal),
            (_, _, true, _) => (North, CursorIcon::ResizeVertical),
            _ => (South, CursorIcon::ResizeVertical),
        },
    )
}

#[derive(Clone, Copy)]
enum Action {
    Minimize,
    Toggle,
    Close,
}
impl Action {
    fn label(self, full: bool) -> &'static str {
        match self {
            Self::Minimize => "Свернуть",
            Self::Toggle if full => "Восстановить",
            Self::Toggle => "Развернуть",
            Self::Close => "Закрыть",
        }
    }

    fn draw(self, ui: &Ui, r: BoxRect, full: bool, hover: bool, down: bool) {
        let p = ui.painter();
        let close = matches!(self, Self::Close);
        let fg = if hover && close {
            Color::WHITE
        } else {
            palette().ink
        };
        if hover || down {
            let paint = match (close, down) {
                (true, true) => Color::from_rgb(182, 33, 49),
                (true, false) => Color::from_rgb(220, 43, 61),
                (false, true) => palette().select,
                _ => tone([225, 235, 248], [46, 65, 88]),
            };
            p.rect_filled(r, 0., paint);
        }
        let c = r.center();
        let pen = Stroke::new(1.25_f32, fg);
        let line = |x: f32, y: f32, xx: f32, yy: f32| {
            p.line_segment([c + vec2(x, y), c + vec2(xx, yy)], pen);
        };
        match self {
            Self::Minimize => line(-5.4, 0.5, 5.4, 0.5),
            Self::Toggle if full => {
                let box1 = BoxRect::from_center_size(c + vec2(-1.5, 1.5), Vec2::splat(8.));
                p.rect_stroke(box1, 1.2, pen, StrokeKind::Middle);
                p.line(
                    vec![
                        c + vec2(-2.5, -4.),
                        c + vec2(-2.5, -5.5),
                        c + vec2(5.5, -5.5),
                        c + vec2(5.5, 2.5),
                        c + vec2(4., 2.5),
                    ],
                    pen,
                );
            }
            Self::Toggle => {
                p.rect_stroke(
                    BoxRect::from_center_size(c, Vec2::splat(10.)),
                    1.4,
                    pen,
                    StrokeKind::Middle,
                );
            }
            Self::Close => {
                line(-5., -5., 5., 5.);
                line(5., -5., -5., 5.);
            }
        }
    }
}

impl Editor {
    // The title bar, Alt+F4 and a close requested by the OS must use the
    // same checks for pending writes and drafts (including a modal opened
    // during the same frame).
    pub(super) fn defer_close(&mut self) -> bool {
        self.updater.installing()
            || self.team.writing()
            || self.printing.busy()
            || self.dialog.as_mut().is_some_and(Dialog::guard_draft)
    }
    fn window_action(&mut self, ctx: &Context, action: Action) {
        match action {
            Action::Minimize => ctx.send_viewport_cmd(Cmd::Minimized(true)),
            Action::Toggle => ctx.send_viewport_cmd(Cmd::Maximized(!maximized(ctx))),
            Action::Close if self.windows.nested => {
                if !self.dialog.as_mut().is_some_and(Dialog::guard_draft) {
                    self.windows.closing = true;
                }
                ctx.request_repaint();
            }
            Action::Close if self.windows.busy().is_some() => {
                if let Some(id) = self.windows.busy() {
                    ctx.send_viewport_cmd_to(id, Cmd::Focus);
                }
            }
            Action::Close if self.defer_close() => {
                ctx.request_repaint();
            }
            Action::Close => {
                self.request(Request::Quit);
                // After a restore there may be no further redraw. Send Close
                // on the release frame if the request has already been accepted.
                if self.quitting {
                    ctx.send_viewport_cmd(Cmd::Close);
                } else {
                    ctx.request_repaint();
                }
            }
        }
    }

    pub(super) fn drag_strip(&mut self, ui: &mut Ui, rect: BoxRect) {
        let response = ui.interact(rect, ui.id().with("window-drag"), Sense::click_and_drag());
        if response.double_clicked_by(PointerButton::Primary) {
            self.window_action(ui.ctx(), Action::Toggle);
        } else if response.drag_started_by(PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(Cmd::StartDrag);
        }
        response.context_menu(|ui| {
            let full = maximized(ui.ctx());
            for action in [Action::Minimize, Action::Toggle, Action::Close] {
                if ui.button(action.label(full)).clicked() {
                    ui.close();
                    self.window_action(ui.ctx(), action);
                }
            }
        });
    }

    pub(super) fn caption(&mut self, ui: &mut Ui, name: &str) {
        let width = ui.available_width().max(0.);
        let (r, _) = ui.allocate_exact_size(vec2(width, 30.), Sense::hover());
        if width <= 5. {
            return;
        }
        let mut touch = r.expand2(vec2(0., 6.));
        if !maximized(ui.ctx()) {
            touch.min.y = touch.min.y.max(EDGE);
        }
        self.drag_strip(ui, touch);
        let color = if self.doc.dirty() {
            palette().accent
        } else {
            palette().muted
        };
        let galley =
            ui.painter()
                .layout_no_wrap(name.to_owned(), FontId::proportional(13.5), color);
        let x = r.center().x - galley.size().x.min(r.width() - 6.) * 0.5;
        label_at(
            ui,
            pos2(x, r.center().y),
            r.right() - 3.,
            name,
            13.5,
            false,
            color,
        );
    }

    pub(super) fn window_bar(&mut self, ctx: &Context) {
        let home = self.view == View::Home;
        let h = if home { 55. } else { 44. };
        let full = maximized(ctx);
        egui::TopBottomPanel::top("window-bar")
            .exact_height(h)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(palette().board))
            .show(ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
                let mut strip = r;
                strip.max.x -= 3. * BUTTON + 7.;
                if !home {
                    strip.min += vec2(13., 7.);
                    strip.max.y -= 7.;
                }
                let mut child = ui.new_child(UiBuilder::new().max_rect(strip));
                if self.windows.nested {
                    self.caption(&mut child, &self.title.clone());
                } else if home {
                    self.banner(&mut child);
                } else {
                    self.top(&mut child);
                }
                let p = ui.painter();
                let x = strip.right() + 6.;
                p.line_segment(
                    [pos2(x, r.top() + 10.), pos2(x, r.bottom() - 10.)],
                    Stroke::new(1_f32, palette().line),
                );
                for (i, action) in [Action::Close, Action::Toggle, Action::Minimize]
                    .into_iter()
                    .enumerate()
                {
                    let mut area = r;
                    area.max.x -= i as f32 * BUTTON;
                    area.min.x = area.max.x - BUTTON;
                    let mut hit = area;
                    if !full {
                        hit.min.y += EDGE;
                        hit.max.x = hit.max.x.min(r.right() - EDGE);
                    }
                    let response =
                        ui.interact(hit, ui.id().with(("caption-action", i)), Sense::click());
                    let label = action.label(full);
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label)
                    });
                    action.draw(
                        ui,
                        area,
                        full,
                        response.hovered() || response.has_focus(),
                        response.is_pointer_button_down_on(),
                    );
                    if caption_clicked(&response.on_hover_text(label), full) {
                        self.window_action(ctx, action);
                    }
                }
            });
    }

    pub(super) fn window_edges(&self, ctx: &Context) {
        if maximized(ctx) || ctx.input(|i| i.viewport().fullscreen == Some(true)) {
            return;
        }
        let screen = ctx.screen_rect();
        let pen = if ctx.input(|i| i.focused) {
            tone([152, 183, 224], [54, 79, 115])
        } else {
            palette().line
        };
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            "frame-edge".into(),
        ))
        .rect_stroke(screen, 0., Stroke::new(1_f32, pen), StrokeKind::Inside);
        if self.dialog.is_some() || egui::Popup::is_any_open(ctx) {
            return;
        }
        let (pos, press, down) = ctx.input(|i| {
            (
                i.pointer.hover_pos(),
                i.pointer.primary_pressed(),
                i.pointer.any_down(),
            )
        });
        if down && !press {
            return;
        }
        if let Some((dir, cursor)) = pos.and_then(|p| edge(screen, p)) {
            ctx.set_cursor_icon(cursor);
            if press {
                ctx.send_viewport_cmd(Cmd::BeginResize(dir));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, RawInput, ViewportId};

    fn frame(ctx: &Context, app: &mut Editor, full: bool, events: Vec<Event>) -> Vec<Cmd> {
        render(ctx, app, full, events).viewport_output[&ViewportId::ROOT]
            .commands
            .clone()
    }
    fn render(ctx: &Context, app: &mut Editor, full: bool, events: Vec<Event>) -> egui::FullOutput {
        timed(ctx, app, full, events, None)
    }
    fn timed(
        ctx: &Context,
        app: &mut Editor,
        full: bool,
        events: Vec<Event>,
        time: Option<f64>,
    ) -> egui::FullOutput {
        let mut input = RawInput {
            time,
            screen_rect: Some(BoxRect::from_min_size(Pos2::ZERO, vec2(820., 560.))),
            events,
            focused: true,
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&ViewportId::ROOT)
            .unwrap()
            .maximized = Some(full);
        ctx.run(input, |ctx| app.frame(ctx))
    }
    fn button(pos: Pos2, pressed: bool) -> Vec<Event> {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]
    }
    fn click(ctx: &Context, app: &mut Editor, pos: Pos2, full: bool) -> Vec<Cmd> {
        frame(ctx, app, full, button(pos, true));
        frame(ctx, app, full, button(pos, false))
    }
    fn editor(home: bool) -> (Context, Editor) {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.custom_frame = true;
        if !home {
            app.request(Request::Demo);
        }
        for _ in 0..3 {
            frame(&ctx, &mut app, false, vec![]);
        }
        (ctx, app)
    }

    fn delayed(ctx: &Context, app: &mut Editor, full: bool, events: Vec<Event>) -> Vec<Cmd> {
        let now = ctx.input(|i| i.time) + 1.5;
        timed(ctx, app, full, events, Some(now)).viewport_output[&ViewportId::ROOT]
            .commands
            .clone()
    }

    #[test]
    fn slow_caption_click_works_once_and_preserves_a_dirty_project() {
        let (ctx, mut app) = editor(false);
        app.edit_page("Изменить статус", |d| d.status = 1);
        let toggle = pos2(820. - BUTTON * 1.5, 22.);
        let close = pos2(820. - BUTTON * 0.5, 22.);
        for full in [false, true] {
            let cmd = Cmd::Maximized(!full);
            let down = button(toggle, true);
            assert!(!frame(&ctx, &mut app, full, down).contains(&cmd));
            if full {
                assert!(!delayed(&ctx, &mut app, full, vec![]).contains(&cmd));
            }
            let up = button(toggle + vec2(1., 0.), false);
            let events = delayed(&ctx, &mut app, full, up);
            assert_eq!(events.iter().filter(|c| **c == cmd).count(), 1);
            assert!(!frame(&ctx, &mut app, !full, vec![]).contains(&cmd));
        }
        frame(&ctx, &mut app, false, button(close, true));
        let up = button(close, false);
        assert!(!delayed(&ctx, &mut app, false, up).contains(&Cmd::Close));
        assert!(matches!(app.dialog, Some(Dialog::Confirm(Request::Quit))));
        assert!(app.doc.dirty() && !app.quitting);
    }

    #[test]
    fn slow_caption_click_cancels_on_drag_exit_or_focus_loss() {
        let (ctx, mut app) = editor(false);
        let close = pos2(820. - BUTTON * 0.5, 22.);
        for event in [
            Event::PointerMoved(close + vec2(-15., 0.)),
            Event::PointerMoved(close - vec2(BUTTON, 0.)),
            Event::PointerGone,
            Event::WindowFocused(false),
        ] {
            frame(&ctx, &mut app, false, button(close, true));
            delayed(&ctx, &mut app, false, vec![event]);
            let up = button(close, false);
            assert!(!delayed(&ctx, &mut app, false, up).contains(&Cmd::Close));
            assert!(!app.quitting && app.dialog.is_none());
        }
        let toggle = pos2(820. - BUTTON * 1.5, 22.);
        frame(&ctx, &mut app, false, button(toggle, true));
        let release = delayed(&ctx, &mut app, false, button(close, false));
        assert!(!release.contains(&Cmd::Maximized(true)));
        assert!(!release.contains(&Cmd::Close));
        assert!(!app.quitting && app.dialog.is_none());
    }

    #[test]
    fn restored_clean_project_closes_without_waiting_for_a_redraw() {
        let (ctx, mut app) = editor(false);
        let button = pos2(820. - BUTTON * 0.5, 22.);
        let events = click(&ctx, &mut app, button, false);
        assert!(events.contains(&Cmd::Close));
        assert!(app.quitting && app.dialog.is_none() && !app.doc.dirty());
    }

    #[test]
    fn native_caption_commands_are_independent_from_save_and_undo() {
        for home in [true, false] {
            let (ctx, mut app) = editor(home);
            let invoke = |app: &mut Editor, i: f32, full| {
                click(&ctx, app, pos2(820. - (i + 0.5) * BUTTON, 22.), full)
            };
            assert!(invoke(&mut app, 2., false).contains(&Cmd::Minimized(true)));
            assert!(invoke(&mut app, 1., false).contains(&Cmd::Maximized(true)));
            assert!(invoke(&mut app, 1., true).contains(&Cmd::Maximized(false)));
            assert!(!app.doc.dirty() && !app.quitting && app.dialog.is_none());
            if !home {
                app.edit_page("Изменить статус", |d| d.status = 1);
                assert!(app.doc.dirty());
                assert!(!invoke(&mut app, 0., false).contains(&Cmd::Close));
                assert!(matches!(app.dialog, Some(Dialog::Confirm(Request::Quit))));
                assert!(app.doc.dirty() && !app.quitting);
            } else {
                assert!(invoke(&mut app, 0., false).contains(&Cmd::Close));
                assert!(app.quitting);
                assert!(frame(&ctx, &mut app, false, vec![]).contains(&Cmd::Close));
            }
        }
    }

    #[test]
    fn accessible_caption_buttons_invoke_the_same_commands_and_keep_unsaved_changes_safe() {
        use egui::accesskit::{Action, ActionRequest, Role};
        for dirty in [false, true] {
            let (ctx, mut app) = editor(false);
            ctx.enable_accesskit();
            if dirty {
                app.edit_page("Изменить статус", |d| d.status = 1);
            }
            let mut invoke = |label: &str, index: f32, full| {
                let tree = render(&ctx, &mut app, full, vec![])
                    .platform_output
                    .accesskit_update
                    .unwrap();
                let x = f64::from(820. - (index + 0.5) * BUTTON);
                let mut buttons = tree.nodes.iter().filter(|(_, b)| {
                    b.role() == Role::Button
                        && b.label() == Some(label)
                        && b.supports_action(Action::Click)
                        && b.bounds()
                            .is_some_and(|r| r.x0 <= x && x < r.x1 && r.y0 <= 22. && r.y1 > 22.)
                });
                let (target, _) = buttons
                    .next()
                    .unwrap_or_else(|| panic!("Missing button {label}"));
                assert!(buttons.next().is_none());
                let action = ActionRequest {
                    action: Action::Click,
                    target: *target,
                    data: None,
                };
                frame(
                    &ctx,
                    &mut app,
                    full,
                    vec![Event::AccessKitActionRequest(action)],
                )
            };
            assert!(invoke("Развернуть", 1., false).contains(&Cmd::Maximized(true)));
            assert!(invoke("Восстановить", 1., true).contains(&Cmd::Maximized(false)));
            assert!(invoke("Свернуть", 2., false).contains(&Cmd::Minimized(true)));
            assert_eq!(invoke("Закрыть", 0., false).contains(&Cmd::Close), !dirty);
            assert_eq!(app.doc.dirty(), dirty);
            assert_eq!(app.quitting, !dirty);
            assert_eq!(
                matches!(app.dialog, Some(Dialog::Confirm(Request::Quit))),
                dirty
            );
        }
    }

    #[test]
    fn caption_double_click_drag_theme_and_edge_resize() {
        for home in [true, false] {
            let (ctx, mut app) = editor(home);
            let p = pos2(if home { 220. } else { 510. }, 22.);
            click(&ctx, &mut app, p, false);
            assert!(
                click(&ctx, &mut app, p, false).contains(&Cmd::Maximized(true)),
                "home={home}"
            );
            frame(&ctx, &mut app, false, button(p, true));
            let q = p + vec2(28., 15.);
            assert!(
                frame(&ctx, &mut app, false, vec![Event::PointerMoved(q)])
                    .contains(&Cmd::StartDrag)
            );
            frame(&ctx, &mut app, false, button(q, false));
            let mode = pos2(
                if home {
                    820. - 3. * BUTTON - 7. - 14. - 129.
                } else {
                    820. - 3. * BUTTON - 7. - 15. - 2. * 33.
                },
                22.,
            );
            click(&ctx, &mut app, mode, false);
            assert!(app.prefs.dark);
            let e = pos2(818., 558.);
            let resize = Cmd::BeginResize(ResizeDirection::SouthEast);
            assert!(frame(&ctx, &mut app, false, button(e, true)).contains(&resize));
            frame(&ctx, &mut app, false, button(e, false));
            assert!(!frame(&ctx, &mut app, true, button(e, true)).contains(&resize));
            assert!(!app.quitting && !app.doc.dirty());
        }
    }

    #[test]
    fn resize_hotspots_are_limited_to_the_perimeter() {
        use ResizeDirection::*;
        let rect = BoxRect::from_min_size(pos2(0., 0.), vec2(820., 560.));
        for (x, y, dir) in [
            (0., 1., NorthWest),
            (8., 558., SouthWest),
            (819., 554., SouthEast),
            (817., 2., NorthEast),
            (3., 135., West),
            (819., 76., East),
            (300., 2., North),
            (225., 559., South),
        ] {
            assert_eq!(edge(rect, pos2(x, y)).map(|a| a.0), Some(dir));
        }
        assert!(edge(rect, pos2(800., 21.)).is_none());
        assert!(edge(rect, pos2(-1., 1.)).is_none());
    }
}
