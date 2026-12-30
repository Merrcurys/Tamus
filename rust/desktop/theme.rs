use eframe::egui::{
    self, Color32 as Color, FontId, Pos2, Rect, RichText, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use tamus::render;

pub const ROW_HEIGHT: f32 = 26.;
pub const TAB_HEIGHT: f32 = 36.;
pub const BAR_HEIGHT: f32 = 42.;
pub const ICON_SIZE: f32 = 18.;

pub struct Palette {
    pub dark: bool,
    pub ink: Color,
    pub muted: Color,
    pub wire: Color,
    pub success: Color,
    pub primary: Color,
    pub edge: Color,
    pub line: Color,
    pub paper: Color,
    pub base: Color,
    pub board: Color,
    pub select: Color,
    pub accent: Color,
    pub ocean: Color,
    pub danger: Color,
    pub amber: Color,
    pub purple: Color,
    pub mint: Color,
    pub lilac: Color,
}
const LIGHT: Palette = Palette {
    dark: false,
    ink: Color::from_rgb(28, 32, 37),
    muted: Color::from_rgb(87, 97, 110),
    line: Color::from_rgb(220, 223, 227),
    paper: Color::from_rgb(255, 255, 255),
    base: Color::from_rgb(255, 255, 255),
    board: Color::from_rgb(248, 249, 250),
    select: Color::from_rgb(221, 238, 255),
    accent: Color::from_rgb(18, 104, 204),
    ocean: Color::from_rgb(8, 121, 98),
    danger: Color::from_rgb(196, 46, 55),
    amber: Color::from_rgb(183, 116, 14),
    purple: Color::from_rgb(133, 83, 198),
    mint: Color::from_rgb(225, 245, 236),
    lilac: Color::from_rgb(237, 230, 252),
    wire: Color::from_rgb(98, 106, 117),
    success: Color::from_rgb(25, 131, 72),
    primary: Color::from_rgb(18, 104, 204),
    edge: Color::from_rgb(187, 193, 201),
};
const DARK: Palette = Palette {
    dark: true,
    ink: Color::from_rgb(241, 242, 244),
    muted: Color::from_rgb(178, 182, 190),
    line: Color::from_rgb(56, 58, 62),
    paper: Color::from_rgb(27, 28, 30),
    base: Color::from_rgb(23, 24, 26),
    board: Color::from_rgb(33, 34, 37),
    select: Color::from_rgb(28, 54, 87),
    accent: Color::from_rgb(50, 152, 255),
    ocean: Color::from_rgb(85, 220, 154),
    danger: Color::from_rgb(255, 130, 126),
    amber: Color::from_rgb(247, 205, 96),
    purple: Color::from_rgb(196, 144, 255),
    mint: Color::from_rgb(30, 56, 46),
    lilac: Color::from_rgb(55, 41, 70),
    wire: Color::from_rgb(176, 179, 185),
    success: Color::from_rgb(105, 222, 119),
    primary: Color::from_rgb(18, 104, 204),
    edge: Color::from_rgb(81, 83, 87),
};

// Painting helpers run on the egui thread. Set this once per frame, even
// when switching between two editor contexts hosted by the same thread.
thread_local! {
    static CURRENT: std::cell::Cell<&'static Palette> = const { std::cell::Cell::new(&LIGHT) };
    static CUSTOM: std::cell::Cell<Option<render::SheetStyle>> = const { std::cell::Cell::new(None) };
    static QUALITY: std::cell::Cell<(bool,bool)> = const {std::cell::Cell::new((true,true))};
}
pub fn palette() -> &'static Palette {
    CURRENT.get()
}
pub(super) fn screen_options(options: &super::settings::Options) {
    CUSTOM.set(Some(options.sheet_style()));
    QUALITY.set((options.smooth, options.cache));
}
pub(super) fn quality() -> (bool, bool) {
    QUALITY.get()
}
pub fn sheet_style() -> render::SheetStyle {
    CUSTOM.get().unwrap_or(render::SheetStyle::Original)
}
pub fn tone(light: [u8; 3], dark: [u8; 3]) -> Color {
    let [r, g, b] = if palette().dark { dark } else { light };
    Color::from_rgb(r, g, b)
}
pub fn activate(ctx: &egui::Context, dark: bool) {
    CUSTOM.set(None);
    QUALITY.set((true, true));
    CURRENT.set(if dark { &DARK } else { &LIGHT });
    let mode = if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    if ctx.theme() != mode {
        ctx.set_theme(mode);
        ctx.request_repaint();
    }
}

pub fn install(ctx: &egui::Context) {
    CUSTOM.set(None);
    QUALITY.set((true, true));
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Tamus".into(),
        egui::FontData::from_static(include_bytes!("../fonts/GolosText-Regular.ttf")).into(),
    );
    fonts.font_data.insert(
        "Tamus Bold".into(),
        egui::FontData::from_static(include_bytes!("../fonts/GolosText-SemiBold.ttf")).into(),
    );
    fonts.font_data.insert(
        "Liberation".into(),
        egui::FontData::from_static(render::REGULAR).into(),
    );
    let family = fonts
        .families
        .get_mut(&egui::FontFamily::Proportional)
        .unwrap();
    family.insert(0, "Liberation".into());
    family.insert(0, "Tamus".into());
    let mut bold = family.clone();
    bold.insert(0, "Tamus Bold".into());
    fonts
        .families
        .insert(egui::FontFamily::Name("Bold".into()), bold);
    ctx.set_fonts(fonts);
    for (mode, palette) in [(egui::Theme::Dark, &DARK), (egui::Theme::Light, &LIGHT)] {
        CURRENT.set(palette);
        ctx.set_style_of(mode, style(palette.dark));
    }
    ctx.set_theme(egui::Theme::Light);
    // Keep application zoom independent from diagram zoom.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
}

fn style(dark: bool) -> egui::Style {
    let mut style = egui::Style::default();
    use egui::TextStyle::*;
    style.text_styles.insert(Body, FontId::proportional(14.));
    style.text_styles.insert(Button, FontId::proportional(14.));
    style.text_styles.insert(Heading, bold_font(18.));
    style.text_styles.insert(Small, FontId::proportional(12.));
    style.spacing.item_spacing = vec2(6., 5.);
    style.spacing.interact_size = vec2(32., 26.);
    style.spacing.button_padding = vec2(8., 4.);
    style.spacing.menu_margin = egui::Margin::same(6);
    style.spacing.window_margin = egui::Margin::same(18);
    let v = &mut style.visuals;
    *v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.warn_fg_color = palette().amber;
    v.error_fg_color = palette().danger;
    v.panel_fill = palette().paper;
    v.window_fill = palette().paper;
    v.extreme_bg_color = palette().base;
    v.faint_bg_color = palette().base;
    v.code_bg_color = palette().base;
    v.hyperlink_color = palette().accent;
    v.selection.bg_fill = palette().select;
    v.selection.stroke = Stroke::new(1.3_f32, palette().accent);
    v.window_stroke = Stroke::new(1_f32, palette().line);
    v.window_corner_radius = 10.into();
    for (w, fill, fg, stroke) in [
        (
            &mut v.widgets.noninteractive,
            palette().paper,
            palette().ink,
            palette().line,
        ),
        (
            &mut v.widgets.inactive,
            palette().base,
            palette().ink,
            palette().edge,
        ),
        (
            &mut v.widgets.hovered,
            palette().select,
            palette().accent,
            tone([150, 185, 235], [78, 118, 170]),
        ),
        (
            &mut v.widgets.active,
            palette().select,
            palette().accent,
            palette().accent,
        ),
        (
            &mut v.widgets.open,
            palette().select,
            palette().accent,
            palette().select,
        ),
    ] {
        w.weak_bg_fill = fill;
        w.bg_fill = fill;
        w.bg_stroke = Stroke::new(1_f32, stroke);
        w.fg_stroke = Stroke::new(1.4_f32, fg);
        w.corner_radius = 5.into();
        w.expansion = 0.;
    }
    style
}

pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("Bold".into()))
}
pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(bold_font(size))
}
pub fn subtle(text: impl Into<String>) -> RichText {
    RichText::new(text).color(palette().muted).size(12.5)
}
pub fn section(ui: &mut Ui, label: &str) {
    ui.add_space(5.);
    ui.label(bold(label, 13.).color(palette().muted));
}
pub fn primary(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(bold(text, 14.).color(Color::WHITE))
            .min_size(vec2(0., 30.))
            .fill(palette().primary)
            .stroke(Stroke::new(1_f32, palette().accent)),
    )
}

pub const ICON_SVG: &str = include_str!("../../packaging/tamus.svg");
pub fn icon_data() -> egui::IconData {
    let pix = render::pixmap(ICON_SVG, 1.).expect("embedded icon");
    egui::IconData {
        width: pix.width(),
        height: pix.height(),
        rgba: pix.take(),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Glyph {
    Logo,
    File,
    FolderClosed,
    Process,
    Forward,
    More,
    Export,
    Settings,
    Focus,
    Minus,
    Close,
    Chevron,
    Refresh,
    History,
    Send,
    Plug,
    Chip,
    Terminal,
    Code,
    Lock,
    Keyboard,
    Sliders,
    Target,
    Clock,
    Layers,
    Chat,
    Folder,
    Save,
    Undo,
    Redo,
    Select,
    Block,
    Arrow,
    Leader,
    Note,
    Hand,
    Brush,
    Grid,
    Fit,
    Inspect,
    Tree,
    Up,
    Search,
    Check,
    Rows,
    Matrix,
    Links,
    Report,
    Chart,
    Expand,
    Collapse,
    ExpandAll,
    CollapseAll,
    Remove,
    Plus,
    Copy,
    Sun,
    Moon,
    Display,
}

pub fn glyph(p: &egui::Painter, r: Rect, c: Color, g: Glyph) {
    let origin = r.min;
    let scale = r.width() / 24.;
    let pt = |x: f32, y: f32| origin + vec2(x, y) * scale;
    let rect = |x, y, w, h| Rect::from_min_size(pt(x, y), vec2(w, h) * scale);
    let pen = Stroke::new(1.75 * scale, c);
    let line = |xy: &[(f32, f32)]| {
        p.line(xy.iter().map(|(x, y)| pt(*x, *y)).collect(), pen);
    };
    let frame = |x, y, w, h| {
        p.rect_stroke(rect(x, y, w, h), 1.5, pen, StrokeKind::Middle);
    };
    use Glyph::*;
    match g {
        Chat => {
            line(&[
                (8., 18.),
                (3., 21.),
                (3., 6.),
                (5., 4.),
                (19., 4.),
                (21., 6.),
                (21., 16.),
                (19., 18.),
                (8., 18.),
            ]);
            for x in [8., 12., 16.] {
                p.circle_filled(pt(x, 11.), 1.2 * scale, c);
            }
        }
        Display => {
            frame(2., 4., 20., 13.);
            line(&[(12., 17.), (12., 20.)]);
            line(&[(7., 20.), (17., 20.)]);
        }
        Logo => {
            let blue = palette().accent;
            let pen = Stroke::new(2.15 * scale, blue);
            p.line_segment([pt(7.5, 5.), pt(16.5, 5.)], pen);
            p.line_segment([pt(12., 8.), pt(12., 15.)], pen);
            for (x, y) in [(4., 5.), (20., 5.), (12., 19.)] {
                p.circle_filled(pt(x, y), 2.95 * scale, blue);
            }
        }
        File => {
            line(&[
                (14., 2.),
                (5., 2.),
                (5., 22.),
                (20., 22.),
                (20., 8.),
                (14., 2.),
                (14., 8.),
                (20., 8.),
            ]);
        }
        FolderClosed => line(&[
            (2., 5.),
            (9., 5.),
            (11., 8.),
            (22., 8.),
            (22., 20.),
            (2., 20.),
            (2., 5.),
        ]),
        Process => {
            frame(2., 4., 20., 16.);
            frame(4., 12., 6., 6.);
            frame(14., 6., 6., 6.);
            line(&[(10., 15.), (12., 15.), (12., 9.), (14., 9.)]);
        }
        Forward => {
            line(&[(2., 12.), (22., 12.)]);
            line(&[(15., 5.), (22., 12.), (15., 19.)]);
        }
        More => {
            for x in [4., 12., 20.] {
                p.circle_filled(pt(x, 12.), 1.8 * scale, c);
            }
        }
        Export => {
            line(&[(3., 12.), (3., 21.), (21., 21.), (21., 12.)]);
            line(&[(12., 16.), (12., 3.)]);
            line(&[(6., 9.), (12., 3.), (18., 9.)]);
        }
        Settings => {
            let points = (0..32)
                .map(|i| {
                    let a = std::f32::consts::TAU * i as f32 / 32.;
                    let radius = if i % 4 == 1 || i % 4 == 2 { 10.5 } else { 8. };
                    pt(12. + radius * a.cos(), 12. + radius * a.sin())
                })
                .collect();
            p.add(egui::Shape::closed_line(points, pen));
            p.circle_stroke(pt(12., 12.), 3.3 * scale, pen);
        }
        Focus => {
            for (x, y) in [(-1., -1.), (-1., 1.), (1., -1.), (1., 1.)] {
                line(&[
                    (12. + x * 4., 12. + y * 10.),
                    (12. + x * 10., 12. + y * 10.),
                    (12. + x * 10., 12. + y * 4.),
                ]);
            }
        }
        Minus => line(&[(5., 12.), (19., 12.)]),
        Close => {
            line(&[(5., 5.), (19., 19.)]);
            line(&[(5., 19.), (19., 5.)]);
        }
        Chevron => line(&[(5., 9.), (12., 16.), (19., 9.)]),
        Refresh | History | Clock => {
            let arc = |a: f32| pt(12. + 9. * a.cos(), 12. + 9. * a.sin());
            p.line(
                (0..=32)
                    .map(|i| {
                        arc((if g == Clock {
                            std::f32::consts::TAU
                        } else {
                            5.4
                        }) * i as f32
                            / 32.
                            + if g == Refresh { -0.77 } else { 3.1 })
                    })
                    .collect(),
                pen,
            );
            if g == Refresh {
                line(&[(21., 1.), (21., 8.), (14., 8.)]);
            } else {
                if g == History {
                    line(&[(1., 5.), (2., 12.), (8., 10.)]);
                }
                line(&[(12., 6.), (12., 12.), (16., 15.)]);
            }
        }
        Send => {
            line(&[(12., 21.), (12., 4.)]);
            line(&[(4., 12.), (12., 4.), (20., 12.)]);
        }
        Plug => {
            line(&[(8., 2.), (8., 8.)]);
            line(&[(16., 2.), (16., 8.)]);
            line(&[
                (5., 8.),
                (19., 8.),
                (19., 14.),
                (15., 18.),
                (9., 18.),
                (5., 14.),
                (5., 8.),
            ]);
            line(&[(12., 18.), (12., 22.)]);
        }
        Chip => {
            frame(5., 5., 14., 14.);
            frame(9., 9., 6., 6.);
            for v in [8., 12., 16.] {
                for (u, w) in [(2., 5.), (19., 22.)] {
                    line(&[(u, v), (w, v)]);
                    line(&[(v, u), (v, w)]);
                }
            }
        }
        Terminal => {
            line(&[(3., 5.), (10., 12.), (3., 19.)]);
            line(&[(12., 19.), (22., 19.)]);
        }
        Code => {
            line(&[(7., 6.), (1., 12.), (7., 18.)]);
            line(&[(17., 6.), (23., 12.), (17., 18.)]);
            line(&[(14., 2.), (10., 22.)]);
        }
        Lock => {
            frame(5., 10., 14., 11.);
            line(&[
                (8., 10.),
                (8., 6.),
                (10., 3.),
                (14., 3.),
                (16., 6.),
                (16., 10.),
            ]);
        }
        Keyboard => {
            frame(1., 5., 22., 14.);
            for y in [9., 12.] {
                for x in [5., 8.5, 12., 15.5, 19.] {
                    p.circle_filled(pt(x, y), 0.9 * scale, c);
                }
            }
            line(&[(8., 16.), (16., 16.)]);
        }
        Sliders => {
            for (y, x) in [(5., 7.), (12., 16.), (19., 10.)] {
                line(&[(2., y), (x - 2., y)]);
                line(&[(x + 2., y), (22., y)]);
                p.circle_stroke(pt(x, y), 2. * scale, pen);
            }
        }
        Target => {
            p.circle_stroke(pt(12., 12.), 7. * scale, pen);
            p.circle_filled(pt(12., 12.), 2. * scale, c);
            for v in [-1., 1.] {
                line(&[(12. + v * 6., 12.), (12. + v * 11., 12.)]);
                line(&[(12., 12. + v * 6.), (12., 12. + v * 11.)]);
            }
        }
        Layers => {
            line(&[(2., 7.), (12., 2.), (22., 7.), (12., 12.), (2., 7.)]);
            for y in [12., 17.] {
                line(&[(2., y), (12., y + 5.), (22., y)]);
            }
        }
        Links => {
            for (x, y) in [(5., 5.), (19., 5.), (5., 19.), (19., 19.)] {
                line(&[(12., 12.), (x, y)]);
                p.circle(pt(x, y), 2.6 * scale, palette().paper, pen);
            }
            p.circle(pt(12., 12.), 3.8 * scale, palette().paper, pen);
        }
        Folder => {
            line(&[
                (3., 19.),
                (2., 5.),
                (9., 5.),
                (11., 8.),
                (20., 8.),
                (20., 11.),
            ]);
            line(&[(3., 19.), (6., 11.), (22., 11.), (19., 19.), (3., 19.)]);
        }
        Save => {
            line(&[
                (3., 3.),
                (16., 3.),
                (21., 8.),
                (21., 21.),
                (3., 21.),
                (3., 3.),
            ]);
            frame(7., 3., 8., 6.);
            frame(7., 13., 10., 8.);
        }
        Undo => {
            line(&[(8., 4.), (3., 9.), (8., 14.)]);
            line(&[(3., 9.), (13., 9.), (17., 10.), (20., 13.), (21., 19.)]);
        }
        Redo => {
            line(&[(16., 4.), (21., 9.), (16., 14.)]);
            line(&[(21., 9.), (11., 9.), (7., 10.), (4., 13.), (3., 19.)]);
        }
        Select => {
            line(&[
                (5., 3.),
                (8., 20.),
                (12., 15.),
                (17., 21.),
                (20., 18.),
                (15., 13.),
                (21., 11.),
                (5., 3.),
            ]);
        }
        Block => frame(2., 5., 20., 14.),
        Arrow => {
            line(&[(2., 6.), (11., 6.), (11., 17.), (22., 17.)]);
            line(&[(17., 12.), (22., 17.), (17., 22.)]);
        }
        Leader => {
            frame(11., 3., 11., 6.);
            line(&[(2., 20.), (22., 20.)]);
            line(&[(6., 20.), (7., 13.), (12., 16.), (16., 9.)]);
            p.circle_filled(pt(6., 20.), 2. * scale, c);
        }
        Note => {
            line(&[(4., 8.), (4., 4.), (20., 4.), (20., 8.)]);
            line(&[(12., 4.), (12., 20.)]);
            line(&[(8., 20.), (16., 20.)]);
        }
        Brush => {
            frame(3., 3., 15., 6.);
            line(&[(18., 6.), (21., 6.), (21., 12.), (11., 12.), (11., 15.)]);
            frame(9., 15., 4., 7.);
        }
        Hand => {
            line(&[
                (8., 21.),
                (3., 13.),
                (4., 11.),
                (8., 14.),
                (8., 5.),
                (10., 4.),
                (11., 5.),
                (11., 11.),
                (11., 3.),
                (13., 2.),
                (14., 3.),
                (14., 11.),
                (14., 5.),
                (16., 4.),
                (17., 5.),
                (17., 12.),
                (17., 8.),
                (19., 7.),
                (20., 8.),
                (20., 15.),
                (17., 21.),
                (8., 21.),
            ]);
        }
        Grid => {
            for x in [5., 12., 19.] {
                for y in [5., 12., 19.] {
                    p.circle_filled(pt(x, y), 1.65 * scale, c);
                }
            }
        }
        Fit => {
            for (x, y, dx, dy) in [
                (3., 3., 6., 6.),
                (21., 3., -6., 6.),
                (3., 21., 6., -6.),
                (21., 21., -6., -6.),
            ] {
                line(&[(x + dx, y), (x, y), (x, y + dy)]);
            }
        }
        Inspect => {
            frame(2., 4., 20., 16.);
            line(&[(14., 4.), (14., 20.)]);
        }
        Tree => {
            frame(2., 3., 7., 6.);
            frame(14., 4., 8., 6.);
            frame(14., 15., 8., 6.);
            line(&[(5., 9.), (5., 18.), (14., 18.)]);
            line(&[(5., 12.), (10., 12.), (10., 7.), (14., 7.)]);
        }
        Up => {
            line(&[(4., 12.), (12., 4.), (20., 12.)]);
            line(&[(12., 4.), (12., 21.)]);
        }
        Search => {
            p.circle_stroke(pt(10., 10.), 7. * scale, pen);
            line(&[(15., 15.), (22., 22.)]);
        }
        Check => {
            p.circle_stroke(pt(12., 12.), 9.5 * scale, pen);
            line(&[(7., 12.), (11., 16.), (17., 8.)]);
        }
        Rows => {
            frame(2., 3., 20., 18.);
            line(&[(2., 9.), (22., 9.)]);
            line(&[(2., 15.), (22., 15.)]);
            line(&[(9., 3.), (9., 21.)]);
        }
        Matrix => {
            for x in [3., 14.] {
                for y in [3., 14.] {
                    frame(x, y, 7., 7.);
                }
            }
            p.rect_filled(rect(3., 14., 7., 7.), 1., c);
        }
        Chart => {
            line(&[(20., 13.), (11., 13.), (11., 4.)]);
            line(
                &(0..=24)
                    .map(|i| {
                        let t = std::f32::consts::PI * 1.5 * (i as f32) / 24.;
                        (11. + 9. * t.cos(), 13. + 9. * t.sin())
                    })
                    .collect::<Vec<_>>(),
            );
            line(&[
                (14., 2.),
                (14., 10.),
                (22., 10.),
                (21., 6.),
                (18., 3.),
                (14., 2.),
            ]);
        }
        Report => {
            frame(4., 2., 16., 20.);
            for (i, h) in [(8., 5.), (12., 12.), (16., 8.)] {
                line(&[(i, 18.), (i, 18. - h)]);
            }
        }
        ExpandAll => {
            line(&[(6., 6.), (12., 11.), (18., 6.)]);
            line(&[(6., 13.), (12., 18.), (18., 13.)]);
        }
        CollapseAll => {
            line(&[(6., 11.), (12., 6.), (18., 11.)]);
            line(&[(6., 18.), (12., 13.), (18., 18.)]);
        }
        Expand => line(&[(8., 5.), (15., 12.), (8., 19.)]),
        Collapse => line(&[(5., 9.), (12., 16.), (19., 9.)]),
        Remove => {
            frame(5., 7., 14., 14.);
            line(&[(2., 6.), (22., 6.)]);
            line(&[(9., 3.), (15., 3.)]);
            line(&[(10., 10.), (10., 18.)]);
            line(&[(14., 10.), (14., 18.)]);
        }
        Plus => {
            line(&[(4., 12.), (20., 12.)]);
            line(&[(12., 4.), (12., 20.)]);
        }
        Sun => {
            p.circle_stroke(pt(12., 12.), 4.25 * scale, pen);
            for i in 0..8 {
                let v = Vec2::angled(std::f32::consts::FRAC_PI_4 * i as f32) * scale;
                p.line_segment([pt(12., 12.) + v * 7., pt(12., 12.) + v * 10.], pen);
            }
        }
        Moon => {
            let outer = (0..=24).map(|i| {
                let a = 0.13 + (4.38 - 0.13) * i as f32 / 24.;
                pt(12., 12.) + Vec2::angled(a) * (8.9 * scale)
            });
            let inner = (1..=15).map(|i| {
                let a = 3.2 - 2.08 * i as f32 / 16.;
                pt(17.4, 4.2) + Vec2::angled(a) * (8.6 * scale)
            });
            p.add(egui::Shape::closed_line(outer.chain(inner).collect(), pen));
        }
        Copy => {
            frame(3., 3., 13., 14.);
            p.rect_filled(rect(8., 8., 13., 14.), 1., palette().paper);
            frame(8., 8., 13., 14.);
        }
    }
}

/// Compact, keyboard-accessible command with a single hit target.
pub(super) fn command(
    ui: &mut Ui,
    icon: Glyph,
    text: &str,
    help: &str,
    tint: Color,
    active: bool,
) -> egui::Response {
    let c = palette();
    let font = if active {
        bold_font(14.)
    } else {
        FontId::proportional(14.)
    };
    let label = ui.painter().layout_no_wrap(text.into(), font, c.ink);
    let width = if text.is_empty() {
        30.
    } else {
        label.size().x + 44.
    };
    let (r, hit) = ui.allocate_exact_size(vec2(width, 30.), egui::Sense::click());
    hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, hit.enabled(), help));
    if active || hit.hovered() || hit.has_focus() {
        let border = if active || hit.has_focus() {
            Stroke::new(1_f32, c.accent)
        } else {
            Stroke::NONE
        };
        ui.painter().rect(
            r,
            4.,
            if active {
                c.select.gamma_multiply(0.52)
            } else {
                c.board
            },
            border,
            StrokeKind::Inside,
        );
    }
    let pos = if text.is_empty() {
        r.center()
    } else {
        r.left_center() + vec2(17., 0.)
    };
    glyph(
        ui.painter(),
        Rect::from_center_size(pos, Vec2::splat(ICON_SIZE)),
        tint,
        icon,
    );
    if !text.is_empty() {
        ui.painter().galley(
            r.left_center() + vec2(34., -label.size().y * 0.5),
            label,
            c.ink,
        );
    }
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(help)
}

/// A full-width secondary command with room for an optional shortcut.
pub(super) fn action(ui: &mut Ui, icon: Glyph, name: &str, shortcut: &str) -> egui::Response {
    let c = palette();
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 35.), egui::Sense::click());
    hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, hit.enabled(), name));
    let hot = hit.hovered() || hit.has_focus();
    ui.painter().rect(
        r,
        5.,
        if hot { c.board } else { c.paper },
        Stroke::new(1_f32, if hot { c.accent } else { c.edge }),
        StrokeKind::Inside,
    );
    glyph(
        ui.painter(),
        Rect::from_center_size(r.left_center() + vec2(21., 0.), Vec2::splat(18.)),
        c.ink,
        icon,
    );
    let bounds = ui.painter().text(
        r.right_center() - vec2(12., 0.),
        egui::Align2::RIGHT_CENTER,
        shortcut,
        FontId::proportional(13.),
        c.muted,
    );
    label_at(
        ui,
        r.left_center() + vec2(41., 0.),
        bounds.left() - 5.,
        name,
        14.,
        false,
        c.ink,
    );
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn tab(ui: &mut Ui, text: &str, icon: Option<Glyph>, active: bool) -> egui::Response {
    let c = palette();
    let font = if active {
        bold_font(14.)
    } else {
        FontId::proportional(14.)
    };
    let galley = ui.painter().layout_no_wrap(text.into(), font, c.ink);
    let dx = if icon.is_some() { 25. } else { 0. };
    let (r, hit) = ui.allocate_exact_size(
        vec2(galley.size().x + dx + 22., TAB_HEIGHT),
        egui::Sense::click(),
    );
    selectable_name(&hit, text, active);
    if hit.hovered() || hit.has_focus() {
        ui.painter().rect_filled(r, 3., c.board);
    }
    if let Some(icon) = icon {
        glyph(
            ui.painter(),
            Rect::from_center_size(r.left_center() + vec2(19., 0.), Vec2::splat(ICON_SIZE)),
            c.ink,
            icon,
        );
    }
    ui.painter().galley(
        r.left_center() + vec2(dx + 11., -galley.size().y * 0.5),
        galley,
        c.ink,
    );
    if active {
        ui.painter().rect_filled(
            Rect::from_min_size(r.left_bottom() - vec2(0., 2.5), vec2(r.width(), 2.5)),
            0.,
            c.accent,
        );
    }
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn search_box(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> egui::Response {
    let response = ui.add(
        egui::TextEdit::singleline(text)
            .desired_width((width - 35.).max(40.))
            .hint_text(hint)
            .margin(egui::Margin {
                left: 29,
                right: 6,
                top: 6,
                bottom: 6,
            }),
    );
    glyph(
        ui.painter(),
        Rect::from_center_size(
            response.rect.left_center() + vec2(15., 0.),
            Vec2::splat(16.),
        ),
        palette().muted,
        Glyph::Search,
    );
    response
}

pub fn tool(ui: &mut Ui, g: Glyph, help: &str, active: bool) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(Vec2::splat(30.), egui::Sense::click());
    if active || response.hovered() {
        ui.painter().rect_filled(
            r,
            5.,
            if active {
                palette().select
            } else {
                palette().board
            },
        );
    }
    let col = if active {
        palette().accent
    } else if ui.is_enabled() {
        palette().ink
    } else {
        palette().line
    };
    if active {
        ui.painter().rect_stroke(
            r,
            4.,
            Stroke::new(1_f32, palette().accent),
            StrokeKind::Inside,
        );
    }
    glyph(
        ui.painter(),
        Rect::from_center_size(r.center(), Vec2::splat(ICON_SIZE)),
        col,
        g,
    );
    response.widget_info(|| {
        let label = help.lines().next().unwrap_or(help);
        if active {
            egui::WidgetInfo::selected(egui::WidgetType::Button, response.enabled(), true, label)
        } else {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label)
        }
    });
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(help)
}
/// Painted labels have no native control. Give the same response a name and
/// a selection state, so keyboard or assistive activation follows its click.
pub(super) fn selectable_name(hit: &egui::Response, label: &str, active: bool) {
    hit.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            hit.enabled(),
            active,
            label,
        )
    });
}

/// Expand and collapse are distinct from opening a sheet. Honour only the
/// action that changes the current state, including on repeated input.
pub(super) fn disclosure(hit: &egui::Response, open: bool) -> bool {
    use egui::accesskit::Action;
    let action = if open {
        Action::Collapse
    } else {
        Action::Expand
    };
    let enabled = hit.enabled();
    let visible = hit.ctx.accesskit_node_builder(hit.id, |node| {
        node.set_expanded(open);
        if enabled {
            node.add_action(action);
        }
    });
    visible.is_some()
        && enabled
        && hit
            .ctx
            .input(|i| i.has_accesskit_action_request(hit.id, action))
}

pub fn nav_item(ui: &mut Ui, icon: Glyph, name: &str, active: bool) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), ui.spacing().interact_size.y.max(31.)),
        egui::Sense::click(),
    );
    selectable_name(&response, name, active);
    if active || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(
            r,
            5.,
            if active {
                palette().select
            } else {
                palette().base
            },
        );
    }
    let c = if active {
        palette().accent
    } else {
        palette().ink
    };
    glyph(
        ui.painter(),
        Rect::from_center_size(r.left_center() + vec2(19., 0.), Vec2::splat(18.)),
        c,
        icon,
    );
    label_at(
        ui,
        r.left_center() + vec2(39., 0.),
        r.right() - 6.,
        name,
        14.,
        active,
        palette().ink,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
/// Возвращает true, если текст пришлось сократить до ширины строки.
pub fn label_at(
    ui: &Ui,
    anchor: Pos2,
    right: f32,
    text: &str,
    size: f32,
    heavy: bool,
    col: Color,
) -> bool {
    let p = ui
        .painter()
        .with_clip_rect(ui.clip_rect().intersect(Rect::from_min_max(
            pos2(anchor.x, anchor.y - 15.),
            pos2(right, anchor.y + 15.),
        )));
    let font = if heavy {
        bold_font(size)
    } else {
        FontId::proportional(size)
    };
    let width = (right - anchor.x).max(0.);
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, col, width);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let galley = p.layout_job(job);
    let truncated = galley.elided;
    p.galley(anchor - vec2(0., galley.size().y * 0.5), galley, col);
    truncated
}

impl super::Editor {
    fn system_theme(&self, ctx: &egui::Context) -> Option<egui::Theme> {
        #[cfg(target_os = "linux")]
        if let Some(theme) = self.appearance.theme() {
            return Some(theme);
        }
        ctx.system_theme()
    }
    pub(super) fn effective_dark(&self, ctx: &egui::Context) -> bool {
        if self.prefs.follow_system
            && let Some(theme) = self.system_theme(ctx)
        {
            return theme == egui::Theme::Dark;
        }
        self.prefs.dark
    }

    pub(super) fn choose_theme(&mut self, choice: egui::ThemePreference) {
        self.prefs.follow_system = choice == egui::ThemePreference::System;
        if !self.prefs.follow_system {
            self.prefs.dark = choice == egui::ThemePreference::Dark;
        }
        self.prefs.persist();
    }

    pub(super) fn toggle_theme(&mut self, ctx: &egui::Context) {
        self.choose_theme(if self.effective_dark(ctx) {
            egui::ThemePreference::Light
        } else {
            egui::ThemePreference::Dark
        });
        ctx.request_repaint();
    }

    pub(super) fn theme_menu(&mut self, ui: &mut Ui) {
        use egui::ThemePreference::{Dark, Light, System};
        let current = if self.prefs.follow_system {
            System
        } else if self.prefs.dark {
            Dark
        } else {
            Light
        };
        for (choice, label) in [
            (System, "Как в системе"),
            (Light, "Светлая"),
            (Dark, "Тёмная"),
        ] {
            if ui.radio(choice == current, label).clicked() {
                self.choose_theme(choice);
                ui.ctx().request_repaint();
                ui.close();
            }
        }
        if self.system_theme(ui.ctx()).is_none() {
            ui.separator();
            ui.label(subtle("Тема ОС недоступна"));
            ui.label(subtle(if self.prefs.dark {
                "Сейчас выбрана тёмная"
            } else {
                "Сейчас выбрана светлая"
            }));
        }
    }
    pub(super) fn theme_button(&mut self, ui: &mut Ui, rect: Rect) {
        let (icon, label) = if self.effective_dark(ui.ctx()) {
            (Glyph::Sun, "Светлая тема")
        } else {
            (Glyph::Moon, "Тёмная тема")
        };
        let response = ui.interact(rect, ui.id().with("appearance"), egui::Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        response.context_menu(|ui| self.theme_menu(ui));
        let color = if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(rect, 6., palette().select);
            palette().accent
        } else {
            palette().ink
        };
        glyph(
            ui.painter(),
            Rect::from_center_size(rect.center(), Vec2::splat(21.)),
            color,
            icon,
        );
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{label}\nПравая кнопка мыши — выбор темы"))
            .clicked()
        {
            self.toggle_theme(ui.ctx());
        }
    }
}

/// A shared settings row. The field receives all the space after the label.
pub(super) fn setting<R>(
    ui: &mut Ui,
    name: &str,
    width: f32,
    contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        let (r, _) = ui.allocate_exact_size(vec2(width - 6., 32.), egui::Sense::hover());
        label_at(
            ui,
            r.left_center() + vec2(2., 0.),
            r.right() - 1.,
            name,
            14.,
            false,
            palette().ink,
        );
        contents(ui)
    })
    .inner
}

pub(super) fn input(value: &mut String, width: f32) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(value)
        .margin(egui::Margin::symmetric(10, 7))
        .desired_width((width - 20.).max(40.))
}

pub(super) fn dialog_button(
    ui: &mut Ui,
    icon: Option<Glyph>,
    label: &str,
    main: bool,
) -> egui::Response {
    let c = palette();
    let color = if main { Color::WHITE } else { c.ink };
    let text = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::proportional(14.), color);
    let extra = if icon.is_some() { 26. } else { 0. };
    let w = (text.size().x + extra + 30.)
        .min(ui.available_width())
        .max(24.);
    let (r, hit) = ui.allocate_exact_size(vec2(w, 34.), egui::Sense::click());
    hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, hit.enabled(), label));
    let hot = hit.hovered() || hit.has_focus();
    let fill = match (main, hot) {
        (true, true) => c.accent,
        (true, false) => c.primary,
        (false, true) => c.board,
        (false, false) => c.paper,
    };
    ui.painter().rect(
        r,
        5.,
        fill,
        Stroke::new(1_f32, if main || hot { c.accent } else { c.edge }),
        StrokeKind::Inside,
    );
    let mut at = r.center() - vec2(((text.size().x + extra) * 0.5).min(w / 2. - 6.), 0.);
    if let Some(icon) = icon {
        glyph(
            ui.painter(),
            Rect::from_center_size(at + vec2(9., 0.), Vec2::splat(18.)),
            color,
            icon,
        );
        at.x += extra;
    }
    let short = label_at(ui, at, r.right() - 4., label, 14., false, color);
    let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
    if short { hit.on_hover_text(label) } else { hit }
}

/// Keep the divider flush with the selected tab underline.
pub(super) fn settings_tabs(ui: &mut Ui, buttons: impl FnOnce(&mut Ui)) {
    let line = ui.painter().add(egui::Shape::Noop);
    let response = ui
        .horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8., 3.);
            buttons(ui);
        })
        .response;
    let r = response.rect;
    ui.painter().set(
        line,
        egui::Shape::hline(
            ui.max_rect().x_range(),
            r.bottom() - 0.5,
            Stroke::new(1_f32, palette().edge),
        ),
    );
    ui.add_space(match ui.ctx().screen_rect().height() {
        h if h < 660. => 2.,
        h if h >= 850. => 18.,
        _ => 11.,
    });
}

/// A text entry and its list button share a border, but keep independent
/// keyboard focus and accessibility actions.
pub(super) fn drop_input(
    ui: &mut Ui,
    edit: egui::TextEdit<'_>,
    help: &str,
) -> (egui::Response, egui::Response) {
    let c = palette();
    let w = ui.available_width();
    let background = ui.painter().add(egui::Shape::Noop);
    let response = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        let entry = ui.add(edit.frame(false));
        let button = tool(ui, Glyph::Chevron, help, false);
        (entry, button)
    });
    let (entry, button) = response.inner;
    let active = entry.has_focus() || button.has_focus() || entry.hovered() || button.hovered();
    let mut r = response.response.rect;
    r.set_width(w);
    let border = Stroke::new(1_f32, if active { c.accent } else { c.edge });
    ui.painter().set(
        background,
        egui::Shape::Vec(vec![
            egui::Shape::rect_filled(r, 5., c.base),
            egui::Shape::rect_stroke(r, 5., border, StrokeKind::Inside),
        ]),
    );
    (entry, button)
}
