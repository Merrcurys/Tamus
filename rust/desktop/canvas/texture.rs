//! Choose between one reusable sheet and a high-resolution crop around
//! the viewport. All hit-testing and routing stay in full model coordinates.
use super::*;
use render::PixelWindow;

#[derive(Clone, Copy, Debug)]
pub(super) struct Sampling {
    pub scale: f32,
    pub window: Option<PixelWindow>,
}

impl Sampling {
    pub(super) fn plan(
        t: Transform,
        viewport: Screen,
        size: Vec2,
        density: f32,
        texture_limit: usize,
        moving: bool,
    ) -> Self {
        let target = t.scale * density;
        let (limit, pixels, ideal) = if moving {
            (
                texture_limit.min(1800),
                2_000_000.,
                (target * 1.25).ceil().min(target.clamp(1.5, 6.)),
            )
        } else {
            (
                texture_limit.min(6000),
                12_000_000.,
                (target * 1.25).ceil().clamp(1.5, 8.),
            )
        };
        let maximum = |size: Vec2| {
            ((limit.saturating_sub(3).max(1) as f32) / size.max_elem())
                .min((pixels / (size.x * size.y)).sqrt() * 0.995)
        };
        let full = maximum(size).min(ideal);
        let visible = viewport.intersect(t.sheet);
        if full >= target.min(ideal) || !visible.is_positive() {
            return Self {
                scale: full,
                window: None,
            };
        }

        // Draw a little beyond each edge so a pan need not rebuild the
        // image for every pixel. Keep a fixed budget even on a HiDPI screen.
        let margin = visible.size() * 0.14;
        let padded = visible.expand2(margin).intersect(t.sheet);
        let scale = maximum(padded.size() / t.scale).min(ideal);
        let origin = (padded.min - t.sheet.min) / t.scale;
        let end = (padded.max - t.sheet.min) / t.scale;
        let span = |from: f32, to: f32, extent: f32| {
            let total = (extent * scale).round().max(1.) as u32;
            let first = ((from * scale).floor() as u32).min(total - 1);
            let stop = ((to * scale).ceil() as u32).min(total).max(first + 1);
            (first, stop - first)
        };
        let (left, width) = span(origin.x, end.x, size.x);
        let (top, height) = span(origin.y, end.y, size.y);
        Self {
            scale,
            window: Some(PixelWindow {
                left,
                top,
                width,
                height,
            }),
        }
    }

    pub(super) fn bounds(self, t: Transform) -> Screen {
        let Some(window) = self.window else {
            return t.sheet;
        };
        let factor = t.scale / self.scale;
        let lo = t.sheet.min + vec2(window.left as f32, window.top as f32) * factor;
        let mut hi = lo + vec2(window.width as f32, window.height as f32) * factor;
        // A rounded final pixel still owns the very edge of the paper.
        if (hi.x - t.sheet.max.x).abs() <= factor * 0.51 {
            hi.x = t.sheet.max.x;
        }
        if (hi.y - t.sheet.max.y).abs() <= factor * 0.51 {
            hi.y = t.sheet.max.y;
        }
        Screen::from_min_max(lo, hi)
    }

    pub(super) fn usable(self, t: Transform, viewport: Screen, desired: Self) -> bool {
        self.scale + 0.001 >= desired.scale
            && self
                .bounds(t)
                .expand(0.01)
                .contains_rect(viewport.intersect(t.sheet))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pan_keeps_a_sharp_crop_until_its_edge_reaches_the_viewport() {
        let size = vec2(16000., 1110.);
        let viewport = Screen::from_min_size(pos2(200., 120.), vec2(920., 630.));
        let t = Transform {
            sheet: Screen::from_center_size(viewport.center(), size * 2.),
            scale: 2.,
        };
        let draw = |t| Sampling::plan(t, viewport, size, 1., 8192, false);
        let sample = draw(t);
        assert!(sample.scale >= t.scale && sample.window.is_some());
        let close = Transform {
            sheet: Screen::from_center_size(viewport.center(), size * 6.),
            scale: 6.,
        };
        for moving in [true, false] {
            let at_zoom = Sampling::plan(close, viewport, size, 1., 8192, moving);
            assert!(at_zoom.scale >= 6. && at_zoom.window.is_some());
        }
        for shift in [-35., 0., 80., 530., 12000.] {
            let frame = Transform {
                sheet: t.sheet.translate(vec2(shift, 0.)),
                ..t
            };
            assert_eq!(sample.usable(frame, viewport, draw(frame)), shift < 100.);
        }
        let ordinary = vec2(800., 555.);
        let t = Transform {
            sheet: Screen::from_center_size(viewport.center(), ordinary),
            scale: 1.,
        };
        assert!(
            Sampling::plan(t, viewport, ordinary, 1., 4096, false)
                .window
                .is_none()
        );
    }

    #[test]
    fn wide_sheet_viewport_coverage_and_memory_budgets_hold_at_every_edge() {
        for viewport in [vec2(340., 380.), vec2(860., 604.), vec2(3850., 2100.)] {
            let view = Screen::from_min_size(pos2(160., 76.), viewport);
            for size in [vec2(16000., 1110.), vec2(8000., 555.), vec2(800., 555.)] {
                for scale in [0.026, 0.1, 0.394, 0.7, 1., 1.26, 3.8, 6.] {
                    for align in [0., 0.07, 0.5, 0.96, 1.] {
                        let t = Transform {
                            sheet: Screen::from_min_size(
                                view.min + (viewport - size * scale) * align,
                                size * scale,
                            ),
                            scale,
                        };
                        for moving in [true, false] {
                            for max in [1024, 4096, 8192] {
                                let s = Sampling::plan(t, view, size, 2., max, moving);
                                let bounds = s.bounds(t);
                                assert!(s.usable(t, view, s), "{s:?} {t:?} {view:?} {bounds:?}");
                                let (w, h) = s.window.map_or_else(
                                    || {
                                        (
                                            (size.x * s.scale).round() as u32,
                                            (size.y * s.scale).round() as u32,
                                        )
                                    },
                                    |r| (r.width, r.height),
                                );
                                assert!(w.min(h) > 0 && (w.max(h) as usize) <= max);
                                assert!(
                                    w * h <= if moving { 2_000_000 } else { 12_000_000 },
                                    "{s:?} {w} {h}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}
