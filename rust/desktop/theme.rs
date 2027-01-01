use eframe::egui::{
    self, Color32 as Color, FontId, Pos2, Rect, RichText, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use tamus::render;

pub struct Palette {
    pub dark: bool,
    pub ink: Color,
    pub muted: Color,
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
    ink: Color::from_rgb(25, 41, 62),
    muted: Color::from_rgb(87, 107, 130),
    line: Color::from_rgb(215, 224, 233),
    paper: Color::WHITE,
    base: Color::from_rgb(247, 249, 252),
    board: Color::from_rgb(228, 234, 242),
    select: Color::from_rgb(221, 235, 255),
    accent: Color::from_rgb(30, 90, 197),
    ocean: Color::from_rgb(6, 119, 108),
    danger: Color::from_rgb(176, 45, 57),
    amber: Color::from_rgb(164, 91, 16),
    purple: Color::from_rgb(112, 60, 182),
    mint: Color::from_rgb(231, 248, 244),
    lilac: Color::from_rgb(244, 239, 254),
};
const DARK: Palette = Palette {
    dark: true,
    ink: Color::from_gray(241),
    muted: Color::from_gray(176),
    line: Color::from_gray(62),
    paper: Color::from_gray(34),
    base: Color::from_gray(43),
    board: Color::from_gray(17),
    select: Color::from_rgb(34, 54, 91),
    accent: Color::from_rgb(126, 175, 255),
    ocean: Color::from_rgb(135, 187, 255),
    danger: Color::from_rgb(255, 139, 134),
    amber: Color::from_rgb(255, 197, 107),
    purple: Color::from_rgb(223, 190, 247),
    mint: Color::from_rgb(32, 49, 78),
    lilac: Color::from_gray(48),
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
    // Neutralize old blue surfaces, retaining contrast and semantic colors.
    if palette().dark && b > g && g >= r {
        return Color::from_gray(if g < 128 { g.saturating_sub(10) } else { g });
    }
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
    style.spacing.item_spacing = vec2(7., 6.);
    style.spacing.interact_size = vec2(32., 26.);
    style.spacing.button_padding = vec2(9., 5.);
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
    v.extreme_bg_color = palette().paper;
    v.faint_bg_color = palette().base;
    v.code_bg_color = palette().base;
    v.hyperlink_color = palette().accent;
    v.selection.bg_fill = palette().select;
    v.selection.stroke = Stroke::new(1.3_f32, palette().accent);
    v.window_stroke = Stroke::new(1_f32, palette().line);
    v.window_corner_radius = 18.into();
    v.menu_corner_radius = 14.into();
    style.spacing.combo_height = 210.;
    style.spacing.scroll.bar_width = 6.;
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
            palette().line,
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
        w.corner_radius = 6.into();
        w.expansion = 0.;
    }
    v.widgets.noninteractive.bg_fill = palette().board;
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
pub fn solid_accent() -> Color {
    LIGHT.accent
}
pub fn primary(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(bold(text, 14.).color(Color::WHITE))
            .min_size(vec2(0., 30.))
            .fill(solid_accent())
            .stroke(Stroke::NONE),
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
    Down,
    Maximize,
    Close,
    Robot,
    Github,
    Settings,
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
            // Share the window artwork across themes and rasterize once per display size.
            let ctx = p.ctx();
            let side = (r.width() * ctx.pixels_per_point())
                .round()
                .clamp(16., 256.) as usize;
            let key = egui::Id::new(("tamus-logo", side));
            let texture = ctx
                .data(|d| d.get_temp::<egui::TextureHandle>(key))
                .unwrap_or_else(|| {
                    let pix = render::pixmap(ICON_SVG, side as f32 / 256.).expect("embedded icon");
                    let image = egui::ColorImage::from_rgba_premultiplied(
                        [pix.width() as usize, pix.height() as usize],
                        pix.data(),
                    );
                    let handle = ctx.load_texture("Tamus", image, egui::TextureOptions::LINEAR);
                    ctx.data_mut(|d| d.insert_temp(key, handle.clone()));
                    handle
                });
            p.image(
                texture.id(),
                r,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                Color::WHITE,
            );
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
        Down => {
            line(&[(4., 12.), (12., 20.), (20., 12.)]);
            line(&[(12., 20.), (12., 3.)]);
        }
        Close => {
            line(&[(6., 6.), (18., 18.)]);
            line(&[(6., 18.), (18., 6.)]);
        }
        Maximize => {
            line(&[(13., 4.), (20., 4.), (20., 11.)]);
            line(&[(20., 4.), (13., 11.)]);
            line(&[(4., 13.), (4., 20.), (11., 20.)]);
            line(&[(4., 20.), (11., 13.)]);
        }
        Robot => {
            // A rounded visor with a short speech tail.
            p.rect_stroke(rect(2., 6., 20., 14.), 6. * scale, pen, StrokeKind::Middle);
            for x in [9., 15.] {
                p.rect_filled(rect(x - 1.25, 10.5, 2.5, 5.), 1.25 * scale, c);
            }
            line(&[(12., 6.), (12., 3.)]);
            p.circle_filled(pt(12., 2.5), 1.8 * scale, c);
            line(&[(11., 20.), (7., 23.), (7., 20.)]);
        }
        Github => {
            p.circle_filled(pt(12., 12.), 11. * scale, c);
            let bg = palette().board;
            p.circle_filled(pt(12., 11.), 6.3 * scale, bg);
            for x in [6., 14.] {
                p.add(egui::Shape::convex_polygon(
                    vec![pt(x, 10.), pt(x + 0.5, 4.5), pt(x + 5., 8.)],
                    bg,
                    Stroke::NONE,
                ));
            }
            p.rect_filled(rect(9., 15., 6., 9.), 2., bg);
            p.line(
                vec![pt(10., 19.), pt(7., 18.), pt(4.5, 15.)],
                Stroke::new(1.7 * scale, bg),
            );
        }
        Settings => {
            let at = pt(12., 12.);
            p.circle_stroke(at, 3. * scale, pen);
            let mut path = Vec::new();
            for i in 0..=32 {
                let angle = (i as f32 - 0.5) * std::f32::consts::TAU / 32.;
                path.push(at + Vec2::angled(angle) * scale * if i % 4 < 2 { 10.5 } else { 8. });
            }
            p.line(path, pen);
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

pub fn empty_workspace(ui: &mut Ui, icon: Glyph, title: &str, hint: &str) {
    ui.separator();
    ui.add_space((ui.available_height() * 0.22).clamp(8., 145.));
    ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(44.), egui::Sense::hover());
        glyph(ui.painter(), r, palette().accent, icon);
        ui.add_space(8.);
        ui.label(bold(title, 18.));
        ui.label(subtle(hint));
    });
}

pub fn compact_corners(ui: &mut Ui) {
    let w = &mut ui.visuals_mut().widgets;
    for v in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        v.corner_radius = 6.into();
    }
}
pub fn bare(ui: &mut Ui, g: Glyph, label: &str, active: bool) -> egui::Response {
    let (r, hit) = ui.allocate_exact_size(Vec2::splat(30.), egui::Sense::click());
    hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    glyph(
        ui.painter(),
        r.shrink(5.),
        if active || hit.hovered() || hit.has_focus() {
            palette().accent
        } else {
            palette().ink
        },
        g,
    );
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}
pub fn tool(ui: &mut Ui, g: Glyph, help: &str, active: bool) -> egui::Response {
    sized_tool(ui, g, help, active, 30.)
}
pub fn sized_tool(ui: &mut Ui, g: Glyph, help: &str, active: bool, size: f32) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::click());
    let hover = response.hovered() || response.has_focus();
    let radius = (size * 0.26).min(8.);
    if active || hover {
        ui.painter().rect_filled(
            r,
            radius,
            if active {
                solid_accent()
            } else {
                palette().select
            },
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            r.expand(1.),
            radius,
            Stroke::new(1.5_f32, palette().accent),
            egui::StrokeKind::Inside,
        );
    }
    let col = if active {
        Color::WHITE
    } else if hover {
        palette().accent
    } else {
        palette().ink
    };
    glyph(ui.painter(), r.shrink((size / 6.).min(5.)), col, g);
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
    let (r, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 31.), egui::Sense::click());
    selectable_name(&response, name, active);
    if active || response.hovered() {
        ui.painter().rect_filled(
            r,
            14.,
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
        Rect::from_min_size(pos2(r.left() + 8., r.top() + 6.), Vec2::splat(18.)),
        c,
        icon,
    );
    label_at(
        ui,
        r.left_center() + vec2(35., 0.),
        r.right() - 6.,
        name,
        14.,
        active,
        c,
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
        for (choice, label, icon) in [
            (System, "Как в системе", Glyph::Display),
            (Light, "Светлая", Glyph::Sun),
            (Dark, "Тёмная", Glyph::Moon),
        ] {
            let button =
                egui::Button::selectable(choice == current, (super::picker::mark(), label));
            if super::picker::icon_button(ui, button, icon, choice == current).clicked() {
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

pub(super) fn dialog_surface(ctx: &egui::Context, id: egui::Id) -> egui::Modal {
    let frame = egui::Frame::window(&ctx.style())
        .inner_margin(egui::Margin::symmetric(22, 18))
        .corner_radius(12)
        .shadow(egui::epaint::Shadow {
            offset: [0, 8],
            blur: 28,
            spread: 0,
            color: Color::from_black_alpha(54),
        });
    egui::Modal::new(id)
        .frame(frame)
        .backdrop_color(Color::from_black_alpha(if ctx.style().visuals.dark_mode {
            146
        } else {
            76
        }))
}
