//! Windows Enhanced Metafile, MS-EMF. Draw only the primitives emitted by
//! our sheet renderer. Text uses the same bundled glyph outlines as the
//! PNG renderer, with no machine-specific GDI font lookup or raster preview.
use anyhow::{Result, bail, ensure};
use resvg::{
    tiny_skia::{Path, PathSegment, Point, Transform},
    usvg::{self, FillRule, Node, Paint, PaintOrder},
};

// Retain subpixel coordinates while keeping the physical frame at 96 dpi.
const UNITS: u32 = 32;
const WHITE_BRUSH: u32 = 0x80000000;
struct Writer {
    data: Vec<u8>,
    records: u32,
    bounds: [u32; 4],
    brush: Option<u32>,
}
impl Writer {
    fn record(&mut self, kind: u32, fields: &[u32]) {
        self.records += 1;
        let size = 8 + std::mem::size_of_val(fields) as u32;
        for value in [kind, size].iter().chain(fields) {
            self.data.extend_from_slice(&value.to_le_bytes());
        }
    }

    fn new(w: u32, h: u32) -> Self {
        let bounds = [0, 0, w - 1, h - 1];
        let mut out = Self {
            data: vec![],
            records: 0,
            bounds,
            brush: None,
        };
        let frame = |px: u32| (px * 2540 + 48) / 96;
        out.record(
            1,
            &[
                0,
                0,
                w - 1,
                h - 1,
                0,
                0,
                frame(w),
                frame(h),
                0x464d4520,
                0x10000,
                0,
                0,
                2, // file length and record count are patched at the end
                0,
                0,
                0,
                1920,
                1920,
                508,
                508, // reference device at exactly 96 dpi
                0,
                0,
                0,
                508000,
                508000,
            ],
        );
        out.record(17, &[8]); // MM_ANISOTROPIC
        out.record(9, &[w * UNITS, h * UNITS]);
        out.record(11, &[w, h]);
        out
    }

    fn release(&mut self) {
        if self.brush.take().is_some() {
            self.record(37, &[WHITE_BRUSH]);
            self.record(40, &[1]);
        }
    }

    fn set_brush(&mut self, paint: &Paint) -> Result<()> {
        let Paint::Color(c) = paint else {
            bail!("EMF не поддерживает сложную заливку рисунка")
        };
        let rgb = u32::from_le_bytes([c.red, c.green, c.blue, 0]);
        if self.brush != Some(rgb) {
            self.release();
            self.record(39, &[1, 0, rgb, 0]); // CREATEBRUSHINDIRECT, solid
            self.record(37, &[1]);
            self.brush = Some(rgb);
        }
        Ok(())
    }

    fn draw(
        &mut self,
        path: &Path,
        transform: Transform,
        paint: &Paint,
        rule: FillRule,
    ) -> Result<()> {
        ensure!(
            self.data.len() + path.points().len().saturating_mul(64) < 256 * 1024 * 1024,
            "Слишком большой рисунок для EMF"
        );
        self.set_brush(paint)?;
        self.record(19, &[if rule == FillRule::EvenOdd { 1 } else { 2 }]);
        self.record(59, &[]); // BEGINPATH
        let point = |mut p: Point| {
            transform.map_point(&mut p);
            [p.x, p.y].map(|v| (v * UNITS as f32).round() as i32 as u32)
        };
        let mut current = Point::from_xy(0., 0.);
        let mut first = current;
        let cubic = |w: &mut Writer, a, b, c| {
            let [x, y] = point(a);
            let [u, v] = point(b);
            let [s, t] = point(c);
            let [l, top, r, bottom] = w.bounds;
            w.record(5, &[l, top, r, bottom, 3, x, y, u, v, s, t]);
        };
        for part in path.segments() {
            match part {
                PathSegment::MoveTo(p) => {
                    self.record(27, &point(p));
                    current = p;
                    first = p;
                }
                PathSegment::LineTo(p) => {
                    self.record(54, &point(p));
                    current = p;
                }
                PathSegment::QuadTo(k, p) => {
                    let control =
                        |a: Point| Point::from_xy((a.x + 2. * k.x) / 3., (a.y + 2. * k.y) / 3.);
                    cubic(self, control(current), control(p), p);
                    current = p;
                }
                PathSegment::CubicTo(a, b, p) => {
                    cubic(self, a, b, p);
                    current = p;
                }
                PathSegment::Close => {
                    self.record(61, &[]);
                    current = first;
                }
            }
        }
        self.record(60, &[]); // ENDPATH
        let bounds = self.bounds;
        self.record(62, &bounds);
        Ok(())
    }

    fn paint(&mut self, p: &usvg::Path, t: Transform) -> Result<()> {
        if !p.is_visible() {
            return Ok(());
        }
        let path = p.data();
        let fill_first = p.paint_order() == PaintOrder::FillAndStroke;
        for fill in [fill_first, !fill_first] {
            if fill {
                if let Some(f) = p.fill()
                    && path.bounds().width() > 0.
                    && path.bounds().height() > 0.
                {
                    ensure!(
                        f.opacity().get() == 1.,
                        "Полупрозрачную заливку можно сохранить в SVG"
                    );
                    self.draw(path, t, f.paint(), f.rule())?;
                }
            } else if let Some(s) = p.stroke() {
                ensure!(
                    s.opacity().get() == 1.,
                    "Полупрозрачные линии можно сохранить в SVG"
                );
                let mut stroke = s.to_tiny_skia();
                let dashed;
                let geometry = if let Some(dash) = stroke.dash.take() {
                    let Some(d) = path.dash(&dash, 4.) else {
                        continue;
                    };
                    dashed = d;
                    &dashed
                } else {
                    path
                };
                if let Some(outline) = geometry.stroke(&stroke, 4.) {
                    self.draw(&outline, t, s.paint(), FillRule::NonZero)?;
                }
            }
        }
        Ok(())
    }
    fn group(&mut self, g: &usvg::Group, t: Transform) -> Result<()> {
        ensure!(!g.should_isolate(), "Для слоёв с эффектами выберите SVG");
        let transform = t.pre_concat(g.transform());
        for child in g.children() {
            match child {
                Node::Group(group) => self.group(group, transform)?,
                Node::Text(text) => self.group(text.flattened(), transform)?,
                Node::Path(path) => self.paint(path, transform)?,
                Node::Image(_) => bail!("Для встроенных изображений выберите SVG"),
            }
        }
        Ok(())
    }
    fn finish(mut self) -> Vec<u8> {
        self.release();
        self.record(14, &[0, 0, 20]); // EOF
        let length = self.data.len() as u32;
        self.data[48..52].copy_from_slice(&length.to_le_bytes());
        self.data[52..56].copy_from_slice(&self.records.to_le_bytes());
        self.data
    }
}
pub(super) fn write(tree: &usvg::Tree, w: u32, h: u32, scale: f32) -> Result<Vec<u8>> {
    let mut out = Writer::new(w, h);
    out.group(tree.root(), Transform::from_scale(scale, scale))?;
    Ok(out.finish())
}
