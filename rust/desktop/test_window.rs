//! Drive egui using the labels rendered in the actual frame. Use the clipped
//! text rectangles so a hidden or off-screen button cannot pass the test.
use super::{Editor, theme};
use eframe::egui::{
    Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, Vec2,
};

mod menus;
mod report_files;
mod workflows;

pub(super) struct Window {
    ctx: Context,
    size: Vec2,
    visible: Vec<(String, Rect)>,
    pub(super) copied: Vec<String>,
    opened: Vec<String>,
}

pub(super) fn text_positions(shape: &Shape, clip: Rect, labels: &mut Vec<(String, Rect)>) {
    match shape {
        Shape::Vec(group) => {
            for s in group {
                text_positions(s, clip, labels);
            }
        }
        Shape::Text(text) => {
            // The position may be a right or centre anchor. Hit the painted
            // letters, including rotated text, not the box after the anchor.
            let rect = text.visual_bounding_rect().intersect(clip);
            if rect.is_positive() {
                labels.push((text.galley.text().to_owned(), rect));
            }
        }
        _ => {}
    }
}

impl Window {
    pub(super) fn new(app: &mut Editor, size: Vec2) -> Self {
        let ctx = Context::default();
        theme::install(&ctx);
        ctx.style_mut(|v| v.animation_time = 0.);
        let mut window = Self {
            ctx,
            size,
            visible: vec![],
            copied: vec![],
            opened: vec![],
        };
        window.redraw(app);
        window
    }
    pub(super) fn resize(&mut self, app: &mut Editor, size: Vec2) {
        self.size = size;
        self.redraw(app);
    }
    fn input(&mut self, app: &mut Editor, events: Vec<Event>, modifiers: Modifiers) {
        self.render(app, events, modifiers);
    }
    fn render(
        &mut self,
        app: &mut Editor,
        events: Vec<Event>,
        modifiers: Modifiers,
    ) -> Option<eframe::egui::accesskit::TreeUpdate> {
        let screen = Rect::from_min_size(Pos2::ZERO, self.size);
        let mut input = RawInput {
            screen_rect: Some(screen),
            focused: true,
            predicted_dt: 0.1,
            events,
            modifiers,
            ..Default::default()
        };
        eframe::App::raw_input_hook(app, &self.ctx, &mut input);
        let frame = self.ctx.run(input, |ctx| app.frame(ctx));
        for output in frame.platform_output.commands {
            use eframe::egui::OutputCommand;
            match output {
                OutputCommand::CopyText(text) => self.copied.push(text),
                OutputCommand::OpenUrl(target) => self.opened.push(target.url),
                _ => {}
            }
        }
        self.visible.clear();
        for clipped in frame.shapes {
            text_positions(
                &clipped.shape,
                clipped.clip_rect.intersect(screen),
                &mut self.visible,
            );
        }
        frame.platform_output.accesskit_update
    }
    pub(super) fn accessible_button(&mut self, app: &mut Editor, label: &str) {
        self.accessible_action(app, label, eframe::egui::accesskit::Action::Click);
    }
    fn accessible_action(
        &mut self,
        app: &mut Editor,
        label: &str,
        action: eframe::egui::accesskit::Action,
    ) {
        use eframe::egui::accesskit::{ActionRequest, Role};
        self.ctx.enable_accesskit();
        let tree = self.render(app, vec![], Modifiers::NONE).unwrap();
        let mut matches = tree.nodes.iter().filter(|(_, b)| {
            b.role() == Role::Button
                && b.label() == Some(label)
                && !b.is_disabled()
                && b.supports_action(action)
        });
        let (target, _) = matches
            .next()
            .unwrap_or_else(|| panic!("Недоступна кнопка «{label}»"));
        assert!(matches.next().is_none(), "Кнопка «{label}» неоднозначна");
        let action = ActionRequest {
            action,
            target: *target,
            data: None,
        };
        self.input(
            app,
            vec![Event::AccessKitActionRequest(action)],
            Modifiers::NONE,
        );
        self.redraw(app);
    }
    pub(super) fn redraw(&mut self, app: &mut Editor) {
        for _ in 0..3 {
            self.input(app, vec![], Modifiers::NONE);
        }
    }
    pub(super) fn workspace(&self) -> Rect {
        self.ctx.available_rect()
    }
    pub(super) fn text_bounds(&self, label: &str) -> Option<Rect> {
        self.visible
            .iter()
            .find(|(text, _)| text == label)
            .map(|(_, bounds)| *bounds)
    }
    pub(super) fn text_in(&self, label: &str, region: Rect) -> Option<Rect> {
        self.visible
            .iter()
            .find(|(text, bounds)| text == label && region.contains(bounds.center()))
            .map(|(_, bounds)| *bounds)
    }
    pub(super) fn shows(&self, label: &str) -> bool {
        self.visible.iter().any(|(s, _)| s.contains(label))
    }
    pub(super) fn click(&mut self, app: &mut Editor, label: &str) {
        if matches!(label, "Файл" | "Правка" | "Вид" | "Модель" | "Справка")
            && self.text_bounds(label).is_none()
            && self.text_bounds("Ещё").is_some()
        {
            self.click_at(app, self.text_bounds("Ещё").unwrap().center());
        }
        self.click_from_end(app, label, 0);
    }
    pub(super) fn click_from_end(&mut self, app: &mut Editor, label: &str, skip: usize) {
        let pos = self
            .visible
            .iter()
            .rev()
            .filter(|(t, _)| t.trim() == label)
            .nth(skip)
            .unwrap_or_else(|| {
                panic!(
                    "Не видно кнопки «{label}» · {:?}",
                    self.visible.iter().map(|(s, _)| s).collect::<Vec<_>>()
                )
            })
            .1
            .center();
        self.click_at(app, pos);
    }
    pub(super) fn menu(&mut self, app: &mut Editor, top: &str, action: &str) {
        let submenu = matches!(top, "Файл" | "Правка" | "Вид" | "Модель" | "Справка")
            && self.text_bounds("Ещё").is_some();
        if submenu {
            self.click(app, "Ещё");
        }
        let mut matches = self.visible.iter().filter(|(s, _)| s.trim() == top);
        // The model inspector also has a «Модель» field. A popup is
        // painted above the workspace, regardless of its vertical position.
        let pos = if submenu {
            matches.next_back()
        } else {
            matches.min_by(|a, b| a.1.top().total_cmp(&b.1.top()))
        }
        .unwrap_or_else(|| panic!("Меню «{top}» не видно"))
        .1
        .center();
        self.click_at(app, pos);
        self.click(app, action);
    }
    pub(super) fn double_click(&mut self, app: &mut Editor, pos: Pos2) {
        self.input(app, vec![Event::PointerMoved(pos)], Modifiers::NONE);
        for _ in 0..2 {
            let click = [true, false]
                .into_iter()
                .map(|pressed| Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                })
                .collect();
            self.input(app, click, Modifiers::NONE);
        }
        self.redraw(app);
    }
    pub(super) fn click_at(&mut self, app: &mut Editor, pos: Pos2) {
        self.pointer(app, pos, Modifiers::NONE);
    }
    fn pointer(&mut self, app: &mut Editor, pos: Pos2, modifiers: Modifiers) {
        self.input(app, vec![Event::PointerMoved(pos)], modifiers);
        for pressed in [true, false] {
            self.input(
                app,
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers,
                }],
                modifiers,
            );
        }
        self.redraw(app);
    }
    pub(super) fn text(&mut self, app: &mut Editor, value: &str) {
        self.input(app, vec![Event::Text(value.into())], Modifiers::NONE);
        self.redraw(app);
    }
    pub(super) fn key(&mut self, app: &mut Editor, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.input(
                app,
                vec![Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed,
                    repeat: false,
                    modifiers,
                }],
                modifiers,
            );
        }
        self.redraw(app);
    }

    /// The project tree is the leftmost occurrence of a name which may also
    /// be the title of the active view. Keep the pointer down while crossing
    /// the row between the source and destination.
    pub(super) fn drag_branch(&mut self, app: &mut Editor, from: &str, to: &str) {
        let find = |key: &str| {
            self.visible
                .iter()
                .filter(|(s, _)| s == key)
                .min_by(|a, b| a.1.left().total_cmp(&b.1.left()))
                .unwrap_or_else(|| panic!("Нет записи в дереве · {key}"))
                .1
                .center()
        };
        let start = find(from);
        let end = find(to);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.input(app, vec![Event::PointerMoved(start)], Modifiers::NONE);
        self.input(app, vec![button(start, true)], Modifiers::NONE);
        for at in [0.25, 0.5, 0.75, 1., 1.] {
            self.input(
                app,
                vec![Event::PointerMoved(start.lerp(end, at))],
                Modifiers::NONE,
            );
        }
        self.input(app, vec![button(end, false)], Modifiers::NONE);
        self.redraw(app);
    }
}

/// A one-point change in the height of the print toolbar can resample
/// the whole page. Compare the actual paper texture's placement against
/// the previous editor spacing, including fractional display scales.
#[test]
fn print_paper_placement_is_independent_of_editor_density_and_theme() {
    use super::{Preferences, Request};
    use eframe::egui::{Theme, pos2, vec2};
    let mut app = Editor::new(Preferences::default());
    app.request(Request::Example(tamus::templates::Example::Order));
    let page = app.doc.page_id();
    let mut w = Window::new(&mut app, vec2(1440., 900.));
    w.key(&mut app, Key::P, Modifiers::COMMAND);
    let paper = |app: &mut Editor, w: &mut Window, padding: Vec2, dpi: f32, dark: bool| {
        for theme in [Theme::Light, Theme::Dark] {
            w.ctx
                .style_mut_of(theme, |s| s.spacing.button_padding = padding);
        }
        app.prefs.dark = dark;
        let mut bounds = None;
        for _ in 0..4 {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, w.size)),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(dpi);
            let frame = w.ctx.run(input, |ctx| app.frame(ctx));
            let manager = w.ctx.tex_manager();
            let textures = manager.read();
            bounds = frame.shapes.iter().find_map(|s| {
                let Shape::Mesh(mesh) = &s.shape else {
                    return None;
                };
                let meta = textures.meta(mesh.texture_id)?;
                (meta.name == format!("paper-{page}")).then_some(mesh.calc_bounds())
            });
        }
        bounds.expect("В окне печати нет изображения листа")
    };
    for dpi in [1., 1.25, 1.5] {
        let expected = paper(&mut app, &mut w, vec2(9., 5.), dpi, false);
        assert!(expected.contains(pos2(900., 460.)) && expected.width() > 730.);
        for dark in [false, true] {
            let actual = paper(&mut app, &mut w, vec2(8., 4.), dpi, dark);
            assert_eq!(actual, expected);
        }
    }
}
