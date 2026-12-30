//! Temporary raster cache for a gesture. Recompute the route geometry each
//! frame and reuse tight crops of any primitives that are still identical.
//! Cache keys include the actual SVG, not only object IDs.
use super::{Model, Page, PixelWindow, SheetStyle, compose, rasterize, tree};
use crate::layout::ArrowGeometry;
use anyhow::{Context, Result, ensure};
use resvg::tiny_skia::{Pixmap, Transform};

#[derive(Default)]
pub(super) struct Parts {
    pub header: usize,
    pub frame: usize,
    pub breaks: Vec<usize>,
}

struct Stamp {
    source: String,
    pixels: Vec<(u32, [u8; 4])>,
}

impl Stamp {
    // A long orthogonal path covers only a small fraction of its bounding
    // rectangle. Remember the ink, so transparent regions cost nothing as
    // the same line is composited over other moving objects.
    fn apply(&self, image: &mut Pixmap) {
        let data = image.data_mut();
        for &(offset, src) in &self.pixels {
            let at = offset as usize;
            let dst = &mut data[at..at + 4];
            if src[3] == 255 {
                dst.copy_from_slice(&src);
            } else {
                // Both pixmaps contain premultiplied RGBA (source over).
                let inv = 255 - u16::from(src[3]);
                for i in 0..4 {
                    dst[i] = src[i] + ((u16::from(dst[i]) * inv + 127) / 255) as u8;
                }
            }
        }
    }
}

struct Backdrop {
    header: String,
    scale: f32,
    window: Option<PixelWindow>,
    scratch: Pixmap,
    image: Pixmap,
}

#[derive(Default)]
pub struct LiveSheet {
    backdrop: Option<Backdrop>,
    stamps: Vec<Option<Stamp>>,
}

const MAX_STAMPS: usize = 2048;
const MAX_PIXELS: usize = 1_200_000;

impl LiveSheet {
    pub fn draw(
        &mut self,
        model: &Model,
        sheet: &Page,
        style: SheetStyle,
        scale: f32,
    ) -> Result<(Pixmap, Vec<ArrowGeometry>)> {
        self.draw_window(model, sheet, style, scale, None)
    }

    pub fn draw_window(
        &mut self,
        model: &Model,
        sheet: &Page,
        style: SheetStyle,
        scale: f32,
        window: Option<PixelWindow>,
    ) -> Result<(Pixmap, Vec<ArrowGeometry>)> {
        ensure!(scale.is_finite() && scale > 0., "Некорректный масштаб");
        let mut parts = Parts::default();
        let (svg, geometry) = compose(model, sheet, style, Some(&mut parts))?;
        let map = self.raster_parts(&svg, &parts, scale, window)?;
        Ok((map, geometry))
    }

    pub(super) fn raster_parts(
        &mut self,
        svg: &str,
        parts: &Parts,
        scale: f32,
        window: Option<PixelWindow>,
    ) -> Result<Pixmap> {
        let header = &svg[..parts.frame];
        if parts.breaks.len() > MAX_STAMPS + 1 || svg.len() > 8 * 1024 * 1024 {
            *self = Self::default();
            return rasterize(&tree(svg)?, scale, window);
        }
        if self
            .backdrop
            .as_ref()
            .is_none_or(|b| b.scale != scale || b.window != window || b.header != header)
        {
            let image = rasterize(&tree(&format!("{header}</svg>"))?, scale, window)?;
            self.backdrop = Some(Backdrop {
                header: header.to_owned(),
                scale,
                window,
                scratch: Pixmap::new(image.width(), image.height())
                    .context("Неверный размер листа")?,
                image,
            });
            self.stamps.clear();
        }
        let backdrop = self.backdrop.as_mut().unwrap();
        let mut image = backdrop.image.clone();
        let scratch = &mut backdrop.scratch;
        let transform = window.map_or_else(
            || Transform::from_scale(scale, scale),
            |w| w.transform(scale),
        );
        let mut xml = format!(
            "{}{}",
            &svg[..parts.header],
            &svg[parts.frame..parts.breaks[0]]
        );
        let prefix = xml.len();

        self.stamps.resize_with(parts.breaks.len() - 1, || None);
        let mut budget = MAX_PIXELS;
        for (pair, slot) in parts.breaks.windows(2).zip(&mut self.stamps) {
            let part = &svg[pair[0]..pair[1]];
            if part.is_empty() {
                *slot = None;
                continue;
            }
            if slot
                .as_ref()
                .is_none_or(|s| s.source != part || s.pixels.len() > budget)
            {
                *slot = None;
                xml.truncate(prefix);
                xml.push_str(part);
                xml.push_str("</g></svg>");
                let scene = tree(&xml)?;
                let bounds = scene.root().abs_layer_bounding_box();
                // Keep one extra pixel for antialiasing and rounding.
                let lo = |v: f32| ((v * scale).floor() - 1.).max(0.) as i32;
                let hi = |v: f32, limit: u32| ((v * scale).ceil() + 1.).min(limit as f32) as i32;
                let x = lo(bounds.left() + transform.tx / scale);
                let y = lo(bounds.top() + transform.ty / scale);
                let w = hi(bounds.right() + transform.tx / scale, image.width()).saturating_sub(x);
                let h =
                    hi(bounds.bottom() + transform.ty / scale, image.height()).saturating_sub(y);
                if w <= 0 || h <= 0 {
                    continue;
                }
                if budget == 0 || (w as usize).saturating_mul(h as usize) > MAX_PIXELS {
                    resvg::render(&scene, transform, &mut image.as_mut());
                    continue;
                }
                // Use the full sheet coordinate system. Translating a thin
                // outline before rasterization changes subpixel rounding.
                resvg::render(&scene, transform, &mut scratch.as_mut());
                let stride = scratch.width() as usize * 4;
                let start = (y as usize) * stride + (x as usize) * 4;
                let mut pixels = Vec::new();
                let data = scratch.data_mut();
                for row in 0..h as usize {
                    let first = start + row * stride;
                    for at in (first..first + (w as usize) * 4).step_by(4) {
                        if data[at + 3] != 0 {
                            // Even the largest supported bitmap is below 200 MB.
                            let color = [data[at], data[at + 1], data[at + 2], data[at + 3]];
                            pixels.push((at as u32, color));
                            data[at..at + 4].fill(0);
                        }
                    }
                }
                let s = Stamp {
                    source: part.to_owned(),
                    pixels,
                };
                if s.pixels.len() > budget {
                    s.apply(&mut image);
                    continue;
                }
                *slot = Some(s);
            }
            if let Some(s) = slot {
                budget -= s.pixels.len();
                s.apply(&mut image);
            }
        }
        Ok(image)
    }
}
