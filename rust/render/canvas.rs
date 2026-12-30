//! Editor-only raster. The sheet frame, printer colour modes and exported
//! scene are intentionally absent here. Routes, labels and notation symbols
//! come from the same model primitives as the original document.
use super::*;
use crate::layout::ArrowGeometry;
use resvg::tiny_skia::Pixmap;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct CanvasStyle {
    pub dark: bool,
    pub board: u32,
    pub surface: u32,
    pub ink: u32,
    pub line: u32,
    pub accent: u32,
    pub green: u32,
    pub secondary: u8,
    pub zoom: f32,
    pub arrow: Option<Id>,
}

impl CanvasStyle {
    fn ink(self, rgb: u32, default: u32) -> u32 {
        if rgb == 0 {
            default
        } else if self.dark {
            SheetStyle::Dark.ink(rgb)
        } else {
            rgb
        }
    }

    fn process(self, svg: &mut Svg, b: &Block, code: &str, leaf: bool) {
        let r = b.rect;
        let zoom = f64::from(self.zoom);
        // The plan builder uses a blue process swatch and navy default
        // text. Adapt that pair together. Other author colours stay distinct.
        let generated = b.fill == 0xeaf0ff && b.ink == 0x20324c;
        let fill = match b.fill {
            _ if generated && self.dark => self.surface,
            0xffffff | 0xffffeb => self.surface,
            other if self.dark => SheetStyle::Dark.block(other),
            other => other,
        };
        let pen_color = if generated && self.dark { 0 } else { b.ink };
        let outline = self.ink(pen_color, self.line);
        let ink = self.ink(pen_color, self.ink);
        let plain = b.font == Font::default();
        let mut font = b.font.clone();
        let mut body = r.expand(-4.);
        let header = (r.h * 0.37).min(28.);
        let space = body.h - header;
        let size = if plain {
            (16. / zoom).clamp(15., 18.)
        } else {
            f64::from(font.size.clamp(4, 240))
        };
        let weight = if plain { 1 } else { font.style };
        let fits = |height: f64, size: f64| {
            let lines = font
                .family()
                .wrap(&b.name, (body.w - 3.).max(1.), size, weight);
            height >= lines.len() as f64 * size * 1.24
        };
        let decorated = zoom * header >= 16.
            && r.w * zoom > 68.
            && r.w > 40. + measure(code, 14., 0)
            && fits(space, size.round());
        if plain && fits(if decorated { space } else { body.h }, size.round()) {
            font.style = weight;
            font.size = size.round() as i32;
        }
        let pen = (1. / zoom).clamp(0.7, 2.);
        write!(
            svg.0,
            r##"<g stroke="#{outline:06x}" stroke-width="{pen}">"##
        )
        .unwrap();
        svg.rect(r, &format!("#{fill:06x}"), &format!("#{outline:06x}"), 2.5);
        if decorated {
            let y = r.y + header;
            svg.line(Point::new(r.x, y), Point::new(r.max().x, y));
            let (x, v) = (r.x + 10., r.y + header * 0.5 - 6.);
            let icon = if generated || matches!(b.fill, 0xffffff | 0xffffeb) {
                self.green
            } else {
                ink
            };
            let green = format!("#{icon:06x}");
            svg.rect(Rect::new(x, v, 15., 12.), "none", &green, 1.);
            svg.rect(Rect::new(x + 2., v + 6., 4.5, 4.), "none", &green, 0.5);
            svg.rect(Rect::new(x + 8.5, v + 2., 4.5, 4.), "none", &green, 0.5);
            svg.text(
                Point::new(x + 23., v + 10.5),
                "start",
                code,
                14.,
                i32::from(!leaf),
                ink,
            );
            body.y += header;
            body.h -= header;
        }
        svg.with_font(&font, |s| s.paragraph(body, &b.name, &font, ink, true));
        svg.0.push_str("</g>");
    }

    /// Keep the notation painter (external entity edges, store partition,
    /// process numbers and DFDS roles). Only adapt an ordinary screen font
    /// inside the existing name area. User fonts and IDs remain untouched.
    fn symbol(
        self,
        svg: &mut Svg,
        m: &Model,
        notation: Notation,
        b: &Block,
        leaf: bool,
        code: &str,
    ) {
        let style = svg.1;
        svg.1 = SheetStyle::Display {
            dark: self.dark,
            background: self.board,
            secondary: self.secondary,
        };
        let mut screen = b.clone();
        if self.dark && b.ink == 0x20324c && matches!(b.fill, 0xeaf0ff | 0xe5f5f2 | 0xfff2d9) {
            screen.ink = self.ink;
        }
        if notation == Notation::Dfd && b.font == Font::default() {
            let width = b.rect.w - if b.kind == 1002 { 29. } else { 9. };
            let height = b.rect.h - if b.process() { 22. } else { 8. };
            let size = (14. / f64::from(self.zoom)).clamp(13., 17.).round();
            let weight = i32::from(b.process());
            let lines = b.font.family().wrap(&b.name, width.max(1.), size, weight);
            if height >= lines.len() as f64 * size * 1.25 {
                screen.font.size = size as i32;
                screen.font.style = weight;
            }
        }
        svg.with_font(&screen.font, |s| s.block(m, &screen, notation, leaf, code));
        svg.1 = style;
    }

    /// Make a regular tip legible at fit-to-window zoom. Keep its apex
    /// on the Ramus port and stay inside the final straight segment.
    fn tip(self, svg: &mut Svg, points: &[Point], color: u32, selected: bool) {
        let Some(&tip) = points.last() else { return };
        let Some(&start) = points.iter().rev().find(|p| p.distance(tip) > 0.01) else {
            return;
        };
        let length = tip.distance(start);
        let zoom = f64::from(self.zoom);
        let size = (if selected { 12. } else { 10. } / zoom)
            .min(14.)
            .min(length - 1.);
        if size <= 8. {
            return;
        }
        let dir = (tip - start) * (1. / length);
        let normal = Point::new(dir.y, -dir.x) * (size * 0.46);
        let base = tip - dir * size;
        let (a, b) = (base + normal, base - normal);
        write!(
            svg.0,
            r##"<path d="M{} {}L{} {}L{} {}Z" fill="#{color:06x}" stroke="none"/>"##,
            tip.x, tip.y, a.x, a.y, b.x, b.y
        )
        .unwrap();
    }

    fn compose(self, m: &Model, p: &Page) -> (String, Vec<ArrowGeometry>, preview::Parts) {
        let (w, h) = (p.area().w, p.area().h + TOP + BOTTOM);
        let mut svg = Svg(
            format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" font-family="Liberation Sans, Arial, sans-serif" fill="none">"#
            ),
            SheetStyle::Display {
                dark: false,
                background: self.board,
                secondary: self.secondary,
            },
        );
        let mut parts = preview::Parts {
            header: svg.0.len(),
            frame: svg.0.len(),
            ..Default::default()
        };
        write!(svg.0, r#"<g transform="translate(0 {TOP})">"#).unwrap();
        parts.breaks.push(svg.0.len());
        let nodes = m.tree();
        let links = Interfaces::new(m);
        let paths = p.arrow_geometry();
        let zoom = f64::from(self.zoom);
        for (a, path) in p.arrows.iter().zip(&paths) {
            let mut line = a.clone();
            let selected = self.arrow == Some(a.id);
            line.color = if selected {
                self.accent
            } else {
                self.ink(a.color, self.line)
            };
            if !line.stroke.kind.repeated() && line.width == 1. {
                line.width = (if selected { 2.35 } else { 1.65 } / zoom).clamp(1.2, 3.2);
            }
            svg.arrow(p.id, &line, &path.points, &links, &nodes);
            if a.width == 1.
                && !a.stroke.kind.repeated()
                && matches!(a.b, End::Block(..) | End::Border(..))
                && matches!(
                    links.state(Port::new(p.id, a.id, 1)),
                    Interface::Local | Interface::Linked(_)
                )
            {
                self.tip(&mut svg, &path.points, line.color, selected);
            }
            parts.breaks.push(svg.0.len());
        }
        let mut stores = 0;
        let mut processes = 0;
        for b in &p.blocks {
            let leaf = m
                .pages
                .get(&b.id)
                .is_none_or(|d| !d.blocks.iter().any(Block::process));
            if p.notation == Notation::Idef0 && b.process() {
                let code = nodes.iter().find(|n| n.id == b.id).map_or("", |n| &n.code);
                self.process(&mut svg, b, code, leaf);
            } else {
                let code = if b.kind == 1002 {
                    stores += 1;
                    format!("D{stores}")
                } else if b.process() && p.notation == Notation::Dfd {
                    processes += 1;
                    processes.to_string()
                } else {
                    String::new()
                };
                self.symbol(&mut svg, m, p.notation, b, leaf, &code);
            }
            parts.breaks.push(svg.0.len());
        }
        for (a, path) in p.arrows.iter().zip(&paths) {
            let mut label = a.clone();
            label.color = if self.arrow == Some(a.id) {
                self.accent
            } else {
                self.ink(a.color, self.ink)
            };
            if a.font == Font::default() && a.name.lines().count() == 1 {
                // A manual caption is also a mouse target. Its box is fixed.
                let weight = i32::from(self.arrow == Some(a.id));
                for size in [15, 14, 13, 12] {
                    if path.label.h >= f64::from(size) * 1.08
                        && measure(&a.name, f64::from(size), weight) <= path.label.w - 3.
                    {
                        label.font.size = size;
                        label.font.style = weight;
                        break;
                    }
                }
            }
            svg.with_font(&label.font, |s| s.label(&label, path));
            parts.breaks.push(svg.0.len());
        }
        for note in &p.notes {
            svg.with_font(&note.font, |s| {
                s.paragraph(
                    note.rect,
                    &note.text,
                    &note.font,
                    self.ink(note.color, self.ink),
                    false,
                )
            });
            parts.breaks.push(svg.0.len());
        }
        svg.0.push_str("</g></svg>");
        (svg.0, paths, parts)
    }

    pub fn draw(
        self,
        m: &Model,
        p: &Page,
        scale: f32,
        window: Option<PixelWindow>,
        cache: Option<&mut LiveSheet>,
    ) -> Result<(Pixmap, Vec<ArrowGeometry>)> {
        ensure!(
            scale.is_finite() && scale > 0. && self.zoom.is_finite() && self.zoom > 0.,
            "Некорректный масштаб"
        );
        let (svg, geometry, parts) = self.compose(m, p);
        let image = match cache {
            Some(live) => live.raster_parts(&svg, &parts, scale, window)?,
            None => rasterize(&tree(&svg)?, scale, window)?,
        };
        Ok((image, geometry))
    }
}
