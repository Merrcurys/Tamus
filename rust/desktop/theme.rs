use eframe::egui::{
    self, Color32 as Color, FontId, Pos2, Rect, RichText, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use tamus::render;

pub const INK: Color = Color::from_rgb(25, 41, 62);
pub const MUTED: Color = Color::from_rgb(87, 107, 130);
pub const LINE: Color = Color::from_rgb(215, 224, 233);
pub const PAPER: Color = Color::WHITE;
pub const BASE: Color = Color::from_rgb(247, 249, 252);
pub const BOARD: Color = Color::from_rgb(228, 234, 242);
pub const SELECT: Color = Color::from_rgb(221, 235, 255);
pub const ACCENT: Color = Color::from_rgb(30, 90, 197);
pub const OCEAN: Color = Color::from_rgb(6, 119, 108);
pub const DANGER: Color = Color::from_rgb(176, 45, 57);
pub const AMBER: Color = Color::from_rgb(164, 91, 16);

pub fn install(ctx: &egui::Context) {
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
    ctx.set_theme(egui::Theme::Light);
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
    *v = egui::Visuals::light();
    v.panel_fill = PAPER;
    v.window_fill = PAPER;
    v.extreme_bg_color = PAPER;
    v.faint_bg_color = BASE;
    v.code_bg_color = BASE;
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = SELECT;
    v.selection.stroke = Stroke::new(1.3_f32, ACCENT);
    v.window_stroke = Stroke::new(1_f32, LINE);
    v.window_corner_radius = 10.into();
    for (w, fill, fg, stroke) in [
        (&mut v.widgets.noninteractive, PAPER, INK, LINE),
        (&mut v.widgets.inactive, BASE, INK, LINE),
        (
            &mut v.widgets.hovered,
            SELECT,
            ACCENT,
            Color::from_rgb(150, 185, 235),
        ),
        (&mut v.widgets.active, SELECT, ACCENT, ACCENT),
        (&mut v.widgets.open, SELECT, ACCENT, SELECT),
    ] {
        w.weak_bg_fill = fill;
        w.bg_fill = fill;
        w.bg_stroke = Stroke::new(1_f32, stroke);
        w.fg_stroke = Stroke::new(1.4_f32, fg);
        w.corner_radius = 5.into();
        w.expansion = 0.;
    }
    ctx.set_style(style);
    // Keep application zoom independent from diagram zoom.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
}

pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("Bold".into()))
}
pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(bold_font(size))
}
pub fn subtle(text: impl Into<String>) -> RichText {
    RichText::new(text).color(MUTED).size(12.5)
}
pub fn section(ui: &mut Ui, label: &str) {
    ui.add_space(5.);
    ui.label(bold(label, 13.).color(MUTED));
}
pub fn primary(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(bold(text, 14.).color(PAPER))
            .min_size(vec2(0., 30.))
            .fill(ACCENT)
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
    Folder,
    Save,
    Undo,
    Redo,
    Select,
    Block,
    Arrow,
    Note,
    Hand,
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
    Remove,
    Plus,
    Copy,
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
        Logo => {
            p.rect_filled(r, r.width() / 4., ACCENT);
            p.line_segment([pt(6., 8.), pt(18., 8.)], Stroke::new(2.6 * scale, PAPER));
            p.line_segment([pt(12., 8.), pt(12., 18.)], Stroke::new(2.6 * scale, PAPER));
            for (x, y) in [(6., 8.), (18., 8.), (12., 18.)] {
                p.circle_filled(
                    pt(x, y),
                    2.6 * scale,
                    if y > 14. {
                        Color::from_rgb(98, 239, 201)
                    } else {
                        PAPER
                    },
                );
            }
        }
        Links => {
            for (x, y) in [(5., 5.), (19., 5.), (5., 19.), (19., 19.)] {
                line(&[(12., 12.), (x, y)]);
                p.circle(pt(x, y), 2.6 * scale, PAPER, pen);
            }
            p.circle(pt(12., 12.), 3.8 * scale, PAPER, pen);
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
        Note => {
            line(&[(4., 8.), (4., 4.), (20., 4.), (20., 8.)]);
            line(&[(12., 4.), (12., 20.)]);
            line(&[(8., 20.), (16., 20.)]);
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
        Copy => {
            frame(3., 3., 13., 14.);
            p.rect_filled(rect(8., 8., 13., 14.), 1., PAPER);
            frame(8., 8., 13., 14.);
        }
    }
}

pub fn tool(ui: &mut Ui, g: Glyph, help: &str, active: bool) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(Vec2::splat(30.), egui::Sense::click());
    if active || response.hovered() {
        ui.painter()
            .rect_filled(r, 5., if active { SELECT } else { BOARD });
    }
    let col = if active {
        ACCENT
    } else if ui.is_enabled() {
        INK
    } else {
        LINE
    };
    glyph(ui.painter(), r.shrink(5.), col, g);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(help)
}
pub fn nav_item(ui: &mut Ui, icon: Glyph, name: &str, active: bool) -> egui::Response {
    let (r, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 31.), egui::Sense::click());
    if active || response.hovered() {
        ui.painter()
            .rect_filled(r, 5., if active { SELECT } else { BASE });
    }
    let c = if active { ACCENT } else { INK };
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
pub fn label_at(ui: &Ui, anchor: Pos2, right: f32, text: &str, size: f32, heavy: bool, col: Color) {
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
    p.galley(anchor - vec2(0., galley.size().y * 0.5), galley, col);
}
