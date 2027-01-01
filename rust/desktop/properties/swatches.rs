use super::*;

const COLORS: [u32; 32] = [
    0xffffff, 0xf1f3f5, 0xd4dae2, 0xa0a8b5, 0x697586, 0x434c5b, 0x202733, 0x000000, 0xffe6e6,
    0xffedd7, 0xffffeb, 0xe1f6df, 0xd8f7f2, 0xe2edff, 0xeee7ff, 0xfce1ed, 0xef4444, 0xf58224,
    0xf4c431, 0x30a452, 0x0bafa4, 0x2563eb, 0x8756df, 0xdb438a, 0x991b1b, 0x984310, 0x866100,
    0x196638, 0x006962, 0x193e98, 0x57309c, 0x942653,
];

fn tint(value: u32) -> Color {
    let [_, r, g, b] = value.to_be_bytes();
    Color::from_rgb(r, g, b)
}

fn parse_hex(text: &str) -> Option<u32> {
    let value = text.trim();
    let value = value.strip_prefix('#').unwrap_or(value);
    if value.len() != 6 || !value.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(value, 16).ok()
}

pub(in crate::desktop) fn color(ui: &mut Ui, label: &str, rgb: &mut u32) {
    let full = matches!(label, "Цвет текста" | "Заливка" | "Цвет листа")
        && ui.layout().main_dir().is_vertical();
    let mut button = egui::Button::new((picker::mark(), label)).corner_radius(6.);
    if full {
        button = button
            .min_size(vec2(ui.available_width(), 30.))
            .right_text(subtle(format!("#{:06X}", *rgb)));
    }
    let layout = button.atom_ui(ui);
    if let Some(r) = layout.rect(egui::Id::NULL) {
        ui.painter().rect(
            r,
            4.,
            tint(*rgb),
            egui::Stroke::new(1_f32, palette().muted),
            egui::StrokeKind::Inside,
        );
    }
    let hit = layout
        .response
        .on_hover_text(format!("{label} · #{:06X}", *rgb));
    let key = hit.id.with("hex");
    if hit.clicked() {
        ui.data_mut(|d| d.remove::<String>(key));
    }
    egui::Popup::from_toggle_button_response(&hit)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(264.)
        .show(|ui| {
            ui.set_width(248.);
            ui.spacing_mut().item_spacing = vec2(8., 8.);
            ui.horizontal(|ui| {
                ui.label(bold(label, 15.));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if sized_tool(ui, Glyph::Close, "Закрыть палитру", false, 24.).clicked()
                    {
                        ui.close();
                    }
                });
            });
            if label == "Цвет листа" {
                ui.horizontal(|ui| {
                    for (value, title) in [(0xffffeb, "Жёлтый  Alt+1"), (0xffffff, "Белый  Alt+2")]
                    {
                        if ui.selectable_label(*rgb == value, title).clicked() {
                            *rgb = value;
                            ui.data_mut(|d| d.remove::<String>(key));
                        }
                    }
                });
            }
            spectrum(ui, key, rgb);
            for row in COLORS.as_chunks::<8>().0 {
                ui.horizontal(|ui| {
                    for &value in row {
                        let name = format!("#{value:06X}");
                        let (r, swatch) =
                            ui.allocate_exact_size(Vec2::splat(24.), egui::Sense::click());
                        swatch.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::Button,
                                true,
                                value == *rgb,
                                &name,
                            )
                        });
                        let fill = tint(value);
                        ui.painter().rect(
                            r,
                            5.,
                            fill,
                            egui::Stroke::new(1_f32, palette().line),
                            egui::StrokeKind::Inside,
                        );
                        if value == *rgb {
                            glyph(
                                ui.painter(),
                                r.shrink(3.),
                                if fill.intensity() > 0.53 {
                                    Color::BLACK
                                } else {
                                    Color::WHITE
                                },
                                Glyph::Check,
                            );
                        }
                        if swatch.hovered() || swatch.has_focus() || value == *rgb {
                            ui.painter().rect_stroke(
                                r.expand(2.),
                                6.,
                                egui::Stroke::new(1.5_f32, palette().accent),
                                egui::StrokeKind::Outside,
                            );
                        }
                        if swatch
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(name)
                            .clicked()
                        {
                            *rgb = value;
                            ui.data_mut(|d| d.remove::<String>(key));
                            ui.close();
                        }
                    }
                });
            }
            ui.separator();
            let mut hex = ui
                .data(|d| d.get_temp::<String>(key))
                .unwrap_or_else(|| format!("#{:06X}", *rgb));
            ui.horizontal(|ui| {
                ui.label("HEX");
                let field = ui.add(
                    TextEdit::singleline(&mut hex)
                        .desired_width(105.)
                        .char_limit(7),
                );
                if field.changed() {
                    if let Some(value) = parse_hex(&hex) {
                        *rgb = value;
                    }
                    ui.data_mut(|d| d.insert_temp(key, hex.clone()));
                }
                if bare(ui, Glyph::Copy, "Скопировать HEX", false).clicked() {
                    ui.ctx().copy_text(format!("#{:06X}", *rgb));
                }
                let (r, _) = ui.allocate_exact_size(vec2(38., 26.), egui::Sense::hover());
                ui.painter().rect(
                    r,
                    5.,
                    tint(*rgb),
                    egui::Stroke::new(1_f32, palette().line),
                    egui::StrokeKind::Inside,
                );
            });
            if parse_hex(&hex).is_none() {
                ui.colored_label(palette().danger, "Введите 6 цифр, например #2054D4");
            }
            let mut bytes = rgb.to_be_bytes();
            ui.spacing_mut().slider_width = 156.;
            for (part, title) in bytes[1..].iter_mut().zip(["R", "G", "B"]) {
                ui.horizontal(|ui| {
                    ui.label(title);
                    if ui.add(egui::Slider::new(part, 0..=255)).changed() {
                        ui.data_mut(|d| d.remove::<String>(key));
                    }
                });
            }
            *rgb = u32::from_be_bytes(bytes);
        });
}

#[test]
fn palette_hex_accepts_complete_rgb_only() {
    assert_eq!(parse_hex("#00abF2"), Some(0xabf2));
    assert_eq!(parse_hex("FFFFFF"), Some(0xffffff));
    for bad in ["", "123", "-12345", "ZZ1122", "1234567", "##112233"] {
        assert_eq!(parse_hex(bad), None);
    }
}

fn spectrum(ui: &mut Ui, key: egui::Id, rgb: &mut u32) {
    use egui::ecolor::Hsva;
    let id = key.with("hsv");
    let [_, r, g, b] = rgb.to_be_bytes();
    let mut hsv = ui
        .data(|d| d.get_temp::<Hsva>(id))
        .filter(|v| v.to_srgb() == [r, g, b])
        .unwrap_or_else(|| Hsva::from_srgb([r, g, b]));
    for hue in [false, true] {
        let (rect, response) = ui.allocate_exact_size(
            vec2(ui.available_width(), if hue { 14. } else { 120. }),
            egui::Sense::click_and_drag(),
        );
        if let Some(pos) = response.interact_pointer_pos() {
            let uv = (rect.clamp(pos) - rect.min) / rect.size();
            if hue {
                hsv.h = uv.x;
            } else {
                hsv.s = uv.x;
                hsv.v = (1. - uv.y).powi(2);
            }
            let [r, g, b] = hsv.to_srgb();
            *rgb = u32::from_be_bytes([0, r, g, b]);
            ui.data_mut(|d| d.remove::<String>(key));
        }
        let mut mesh = egui::Mesh::default();
        let rows = if hue { 1 } else { 16 };
        for j in 0..=rows {
            for i in 0..=36 {
                let x = i as f32 / 36.;
                let y = j as f32 / rows as f32;
                let c = if hue {
                    Hsva::new(x, 1., 1., 1.)
                } else {
                    Hsva::new(hsv.h, x, (1. - y).powi(2), 1.)
                };
                mesh.colored_vertex(rect.min + rect.size() * vec2(x, y), Color::from(c));
                if i > 0 && j > 0 {
                    let n = j * 37 + i;
                    mesh.add_triangle(n - 38, n - 37, n);
                    mesh.add_triangle(n - 38, n, n - 1);
                }
            }
        }
        ui.painter().add(mesh);
        let marker = rect.min
            + rect.size()
                * if hue {
                    vec2(hsv.h, 0.5)
                } else {
                    vec2(hsv.s, 1. - hsv.v.sqrt())
                };
        ui.painter().circle_stroke(
            marker,
            5.,
            egui::Stroke::new(3_f32, Color::from_black_alpha(160)),
        );
        ui.painter()
            .circle_stroke(marker, 5., egui::Stroke::new(1.8_f32, Color::WHITE));
    }
    ui.data_mut(|d| d.insert_temp(id, hsv));
}
