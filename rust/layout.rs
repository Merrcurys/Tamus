//! Joint placement of automatic flow captions. Manual rectangles are fixed
//! and are obstacles even when their sector occurs later in the file.
use crate::{
    Arrow, Id, Page, Point, Rect,
    render::{measure, wrap},
};
#[derive(Clone, Debug)]
pub struct ArrowGeometry {
    pub id: Id,
    pub points: Vec<Point>,
    pub label: Rect,
}

struct Caption {
    w: f64,
    h: f64,
}
impl Caption {
    fn new(a: &Arrow, size: f64, max_width: f64) -> Self {
        let lines = wrap(&a.name, max_width - 5., size, a.font.style);
        let width = lines
            .iter()
            .map(|s| measure(s, size, a.font.style))
            .fold(0., f64::max);
        Self {
            // The same rectangle is also consumed by Ramus with Java's
            // logical font (wider Cyrillic than bundled Liberation Sans).
            // Leave room for it on generated labels only.
            w: (width * 1.22 + 6.).clamp(28., max_width * 1.22 + 1.),
            h: (lines.len().max(1) as f64 * size * 1.35 + 1.).max(12.),
        }
    }
}
#[derive(Default)]
struct Obstacles {
    fixed: Vec<Rect>,
    lines: Vec<Rect>,
}
fn overlap(a: Rect, b: Rect) -> f64 {
    let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    w.max(0.) * h.max(0.)
}
impl Obstacles {
    fn penalty(&self, r: Rect, mut score: f64, best: f64) -> f64 {
        // Prefer a small shift or an extra line of text over touching another
        // flow. Avoid covering a process or an existing caption first.
        for &b in &self.fixed {
            if r.overlaps(b) {
                score += 100_000. + overlap(r, b) * 300.;
                if score >= best {
                    return score;
                }
            }
        }
        for &b in &self.lines {
            if r.overlaps(b) {
                score += 1000. + overlap(r, b) * 1.5;
                if score >= best {
                    return score;
                }
            }
        }
        score
    }
    fn place(&self, a: &Arrow, points: &[Point], area: Rect) -> Rect {
        if let Some(r) = a.label {
            return r;
        }
        let size = a.font.size.clamp(4, 240) as f64;
        let width = (size * 18.).clamp(135., 300.);
        let preferred = Caption::new(a, size, width);
        let boundary = area.expand(-2.);
        let default = Rect::at(area.center(), preferred.w, preferred.h).inside(boundary);
        let mut segments = points
            .windows(2)
            .filter_map(|s| {
                let len = s[0].distance(s[1]);
                (len > 0.1).then_some((s[0], s[1], len))
            })
            .collect::<Vec<_>>();
        segments.sort_by(|a, b| b.2.total_cmp(&a.2));
        let Some(&(_, _, longest)) = segments.first() else {
            return default;
        };
        let mut best = f64::INFINITY;
        let mut answer = default;
        let mut variants = vec![preferred];
        if variants[0].w > 112. && a.name.len() < 4096 {
            variants.push(Caption::new(a, size, 105.));
        }
        for (k, c) in variants.iter().enumerate() {
            let (w, h) = (c.w, c.h);
            for &(a, b, len) in segments.iter().take(12) {
                let vertical = (b.y - a.y).abs() > (b.x - a.x).abs();
                let span = if vertical { h } else { w };
                let offset = if vertical {
                    Point::new(w / 2. + 2.5, 0.)
                } else {
                    Point::new(0., -h / 2. - 1.5)
                };
                let cost = (longest - len) * 0.1 + (span - len).max(0.) * 0.8 + k as f64 * 14.;
                if cost >= best {
                    continue;
                }
                for t in [0.5_f64, 0.3, 0.7, 0.15, 0.85] {
                    let mid = a + (b - a) * t;
                    let shift = (t - 0.5).abs() * len * 0.25;
                    for sign in [1., -1.] {
                        let center = mid + offset * sign;
                        let r = Rect::at(center, w, h).inside(boundary);
                        let base = cost
                            + shift
                            + if sign == 1. { 0. } else { 3. }
                            + center.distance(r.center()) * 5.;
                        if base >= best {
                            continue;
                        }
                        let score = self.penalty(r, base, best);
                        if score < best {
                            best = score;
                            answer = r;
                            if best == 0. {
                                return answer;
                            }
                        }
                    }
                }
            }
        }
        answer
    }
}
impl Arrow {
    /// Isolated label placement for callers without a containing diagram.
    pub fn label_box(&self, points: &[Point], area: Rect) -> Rect {
        Obstacles::default().place(self, points, area)
    }
}
impl Page {
    /// Routes and labels in original arrow order, shared by drawing, hit
    /// testing and the sector properties written for Java.
    pub fn arrow_geometry(&self) -> Vec<ArrowGeometry> {
        let mut result = self
            .arrows
            .iter()
            .map(|a| ArrowGeometry {
                id: a.id,
                points: self.route(a),
                label: a.label.unwrap_or_default(),
            })
            .collect::<Vec<_>>();
        let mut todo = vec![];
        let mut obstacles = Obstacles::default();
        for (i, a) in self.arrows.iter().enumerate() {
            let display = !a.hidden && !a.name.trim().is_empty();
            if let Some(label) = a.label {
                if display {
                    obstacles.fixed.push(label.expand(1.));
                }
            } else if display {
                todo.push(i);
            } else {
                result[i].label = Rect::at(
                    result[i].points.first().copied().unwrap_or_default(),
                    32.,
                    16.,
                )
                .inside(self.area());
            }
        }
        if todo.is_empty() {
            return result;
        }
        obstacles
            .fixed
            .extend(self.blocks.iter().map(|b| b.rect.expand(3.)));
        obstacles
            .fixed
            .extend(self.notes.iter().map(|n| n.rect.expand(2.)));
        for (i, geo) in result.iter().enumerate() {
            let delta = self.arrows[i].width.clamp(0.5, 8.) / 2. + 0.7;
            for seg in geo.points.windows(2) {
                let (p, q) = (seg[0], seg[1]);
                obstacles.lines.push(
                    Rect::new(
                        p.x.min(q.x),
                        p.y.min(q.y),
                        (p.x - q.x).abs(),
                        (p.y - q.y).abs(),
                    )
                    .expand(delta),
                );
            }
        }
        // Give the longest captions first choice of space. The id keeps
        // equal-length ties stable after parsing a different table order.
        todo.sort_by_key(|&i| {
            (
                std::cmp::Reverse(self.arrows[i].name.len()),
                self.arrows[i].id,
            )
        });
        for i in todo {
            let r = obstacles.place(&self.arrows[i], &result[i].points, self.area());
            obstacles.fixed.push(r.expand(1.));
            result[i].label = r;
        }
        result
    }
}

/// Path fraction nearest to a supplied leader endpoint.
pub(crate) fn leader_at(path: &[Point], candidates: &[Point]) -> f64 {
    let (mut closest, mut best, mut total) = (f64::INFINITY, 0., 0.);
    for pair in path.windows(2) {
        for &c in candidates {
            let q = c.project(pair[0], pair[1]);
            let delta = c.distance(q);
            if delta < closest {
                closest = delta;
                best = total + pair[0].distance(q);
            }
        }
        total += pair[0].distance(pair[1]);
    }
    (best / total.max(0.001)).clamp(0., 1.)
}
