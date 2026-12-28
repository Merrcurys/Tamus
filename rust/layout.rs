//! Joint placement of automatic flow captions. Manual rectangles are fixed
//! and are obstacles even when their sector occurs later in the file.
use crate::{Arrow, Id, Page, Point, Rect};
#[derive(Clone, Debug)]
pub struct ArrowGeometry {
    pub id: Id,
    pub points: Vec<Point>,
    pub label: Rect,
    /// Effective leader fraction, including a short automatic callout when space is tight.
    pub leader: Option<f64>,
}

impl ArrowGeometry {
    /// Endpoints of the same callout used for painting and IDL.
    pub fn callout(&self) -> Option<(Point, Point)> {
        self.callout_at(self.leader?)
    }
    /// The anchor is measured along the entire polyline, even after a bend.
    pub fn leader_position(&self, p: Point) -> f64 {
        leader_at(&self.points, &[p])
    }
    pub fn callout_at(&self, t: f64) -> Option<(Point, Point)> {
        let mut dist = t.clamp(0., 1.)
            * self
                .points
                .windows(2)
                .map(|p| p[0].distance(p[1]))
                .sum::<f64>();
        let mut anchor = *self.points.last()?;
        for seg in self.points.windows(2) {
            let len = seg[0].distance(seg[1]);
            if dist < len {
                anchor = seg[0] + (seg[1] - seg[0]) * (dist / len);
                break;
            }
            dist -= len;
        }
        let (side, t, _) = self.label.nearest(anchor);
        Some((anchor, self.label.at_side(side, t)))
    }
}

/// Four vertices shared by the interactive tool and the output renderer.
pub fn squiggle(anchor: Point, edge: Point) -> [Point; 4] {
    let mid = (anchor + edge) * 0.5;
    let v = anchor - edge;
    let n = Point::new(-v.y, v.x) * (2.5 / anchor.distance(edge).max(1.));
    [anchor, mid + n, mid - n, edge]
}

struct Caption {
    w: f64,
    h: f64,
}
impl Caption {
    fn new(a: &Arrow, size: f64, max_width: f64) -> Self {
        let lines = a
            .font
            .family()
            .wrap(&a.name, max_width - 5., size, a.font.style);
        let width = lines
            .iter()
            .map(|s| a.font.family().measure(s, size, a.font.style))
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
    fn protect_leader(&mut self, g: &ArrowGeometry) {
        let Some((a, b)) = g.callout() else {
            return;
        };
        let len = a.distance(b);
        if len <= 1. {
            return;
        }
        let count = (len / 12.).ceil().clamp(1., 32.) as usize;
        let delta = (b - a) * (1. / count as f64);
        for n in 0..count {
            let p = a + delta * n as f64;
            let q = p + delta;
            self.lines.push(
                Rect::new(p.x.min(q.x), p.y.min(q.y), delta.x.abs(), delta.y.abs()).expand(1.),
            );
        }
    }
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
    // Return the closest available position along a horizontal or vertical
    // segment. The forbidden intervals are inflated by half the label so
    // the whole caption, not just its centre, fits between obstacles.
    fn free_slot(&self, a: Point, b: Point, r: Rect, area: Rect, vertical: bool) -> Option<Rect> {
        let axis = |p: Point| if vertical { p.y } else { p.x };
        let normal = |p: Point| if vertical { p.x } else { p.y };
        let center = axis(r.center());
        let half = (axis(r.max()) - axis(r.min())) / 2.;
        let margin = 8_f64.min((axis(a) - axis(b)).abs() * 0.22);
        let mut lo = (axis(a).min(axis(b)) + margin).max(axis(area.min()) + half);
        let hi = (axis(a).max(axis(b)) - margin).min(axis(area.max()) - half);
        if hi < lo || normal(r.min()) < normal(area.min()) || normal(r.max()) > normal(area.max()) {
            return None;
        }
        let mut gaps = Vec::new();
        for other in self.fixed.iter().chain(&self.lines) {
            if normal(other.min()) >= normal(r.max()) || normal(other.max()) <= normal(r.min()) {
                continue;
            }
            let edge = (
                axis(other.min()) - half - 0.25,
                axis(other.max()) + half + 0.25,
            );
            if edge.0 <= hi && edge.1 >= lo {
                gaps.push(edge);
            }
        }
        gaps.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut answer = None;
        for (start, end) in gaps.into_iter().chain([(hi + 1., hi + 1.)]) {
            if lo > hi {
                break;
            }
            if start > lo {
                let v = center.clamp(lo, hi.min(start));
                if answer.is_none_or(|old: f64| (v - center).abs() < (old - center).abs()) {
                    answer = Some(v);
                }
                if start >= center {
                    break;
                }
            }
            lo = lo.max(end);
        }
        let delta = answer? - center;
        Some(r.moved(if vertical {
            Point::new(0., delta)
        } else {
            Point::new(delta, 0.)
        }))
    }

    // On densely packed outputs even a shifted label will not fit next
    // to its own line. A new free strip begins at an obstacle edge. Check
    // those strips before accepting any collision with existing objects.
    fn callout(
        &self,
        points: &[Point],
        segments: &[(Point, Point, f64)],
        sizes: &[(f64, f64, f64)],
        area: Rect,
    ) -> Option<(Rect, Option<f64>)> {
        let mut best = f64::INFINITY;
        let mut answer = None;
        for &(start, end, len) in segments.iter().take(4) {
            let mid = (start + end) * 0.5;
            let unit = (end - start) * (1. / len);
            let pad = (len * 0.25).min(9.);
            for &(w, h, penalty) in sizes {
                if w > area.w || h > area.h {
                    continue;
                }
                let radius = h / 2. + 0.5;
                let mut rows = vec![mid.y, area.y + radius, area.max().y - radius];
                for b in self.fixed.iter().chain(&self.lines) {
                    rows.extend([b.y - radius, b.max().y + radius]);
                }
                rows.retain(|&y| y >= area.y + h / 2. && y <= area.max().y - h / 2.);
                rows.sort_unstable_by(|a, b| {
                    (a - mid.y)
                        .abs()
                        .total_cmp(&(b - mid.y).abs())
                        .then_with(|| a.total_cmp(b))
                });
                rows.dedup_by(|a, b| (*a - *b).abs() < 0.1);
                // Bound the work on unusually large imported sheets.
                for y in rows.into_iter().take(96) {
                    if (y - mid.y).abs() - h / 2. - len * 0.5 + penalty >= best {
                        break;
                    }
                    let trial = Rect::at(Point::new(mid.x, y), w, h);
                    let Some(r) = self.free_slot(area.min(), area.max(), trial, area, false) else {
                        continue;
                    };
                    let anchor = r.center().project(start + unit * pad, end - unit * pad);
                    let (side, t, dist) = r.nearest(anchor);
                    let edge = r.at_side(side, t);
                    let mut cost =
                        dist + penalty + (segments[0].2 - len) * 0.03 + mid.distance(anchor) * 0.08;
                    if cost >= best {
                        continue;
                    }
                    for b in &self.fixed {
                        if crate::routing::crosses(anchor, edge, *b) {
                            cost += 400.;
                        }
                    }
                    cost += self
                        .lines
                        .iter()
                        .filter(|b| {
                            !b.contains(anchor) && crate::routing::crosses(anchor, edge, **b)
                        })
                        .count() as f64
                        * 24.;
                    if cost < best {
                        best = cost;
                        answer = Some((r, Some(leader_at(points, &[anchor]))));
                    }
                }
            }
        }
        answer
    }

    fn constrained(
        &self,
        arrow: &Arrow,
        points: &[Point],
        segments: &[(Point, Point, f64)],
        variants: &[Caption],
        area: Rect,
    ) -> Option<(Rect, Option<f64>)> {
        let mut best = f64::INFINITY;
        let mut label = None;
        let mut sizes = Vec::new();
        for (i, c) in variants.iter().enumerate() {
            sizes.push((c.w, c.h, 12. * i as f64));
            // Narrow the Java compatibility margin only if a normal
            // caption would otherwise cover a neighbouring line.
            sizes.push((
                ((c.w - 6.) / 1.22 * 1.08 + 4.).max(26.),
                c.h,
                22. + i as f64 * 12.,
            ));
        }
        // A single short line can sit in a narrow strip between two
        // parallel flows. Keep its original type size and horizontal safety
        // margin. Only the unused top and bottom padding is reduced.
        let size = arrow.font.size.clamp(4, 240) as f64;
        if arrow.name.lines().count() == 1 && variants[0].h <= size * 1.35 + 1.1 && size >= 8. {
            sizes.push((variants[0].w, size * 1.08, 35.));
        }
        let clearance = arrow.stroke.half_width(arrow.width).clamp(0.25, 4.) + 0.9;
        for &(start, end, len) in segments.iter().take(8) {
            let vertical = (end.y - start.y).abs() > (end.x - start.x).abs();
            let normal = if vertical {
                Point::new(1., 0.)
            } else {
                Point::new(0., -1.)
            };
            let mid = (start + end) * 0.5;
            for extra in [0., 12., 22., 34., 46., 62., 80.] {
                for &(w, h, penalty) in &sizes {
                    let dist = (if vertical { w } else { h }) / 2. + clearance + extra;
                    let base = (segments[0].2 - len) * 0.15
                        + penalty
                        + if extra == 0. { 0. } else { 60. + extra };
                    if base >= best {
                        continue;
                    }
                    for sign in [1., -1.] {
                        let trial = Rect::at(mid + normal * (dist * sign), w, h);
                        let Some(r) = self.free_slot(start, end, trial, area, vertical) else {
                            continue;
                        };
                        let mut cost = base
                            + r.center().distance(trial.center()) * 0.5
                            + if sign < 0. { 3. } else { 0. };
                        let anchor = r.center().project(start, end);
                        let leader = if extra > 0. {
                            let tip = anchor + normal * (clearance + extra) * sign;
                            // Avoid directing a callout through another object, or
                            // across a neighbouring arrow that it could refer to.
                            if self
                                .fixed
                                .iter()
                                .any(|b| crate::routing::crosses(anchor, tip, *b))
                            {
                                continue;
                            }
                            cost += self
                                .lines
                                .iter()
                                .filter(|b| {
                                    !b.contains(anchor) && crate::routing::crosses(anchor, tip, **b)
                                })
                                .count() as f64
                                * 140.;
                            Some(leader_at(points, &[anchor]))
                        } else {
                            None
                        };
                        if cost < best {
                            best = cost;
                            label = Some((r, leader));
                        }
                    }
                }
            }
        }
        label.or_else(|| self.callout(points, segments, &sizes, area))
    }

    fn place(&self, a: &Arrow, points: &[Point], area: Rect) -> (Rect, Option<f64>) {
        if let Some(r) = a.label {
            return (r, None);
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
            return (default, None);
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
                                return (answer, None);
                            }
                        }
                    }
                }
            }
        }
        if best >= 1000. {
            if a.name.len() < 4096 && variants[0].w > 78. {
                let longest_word = a
                    .name
                    .split_whitespace()
                    .map(|s| a.font.family().measure(s, size, a.font.style))
                    .fold(0., f64::max);
                let narrower = Caption::new(a, size, (longest_word + 6.).max(66.));
                if variants.iter().all(|c| narrower.w < c.w - 0.1) {
                    variants.push(narrower);
                }
            }
            if let Some(clear) = self.constrained(a, points, &segments, &variants, boundary) {
                return clear;
            }
        }
        (answer, None)
    }
}
impl Arrow {
    /// Ramus needs explicit coordinates even for generated labels.
    /// Keep a materialized caption still until its own path changes.
    pub fn invalidate_caption(&mut self) {
        if self
            .cached_label
            .take()
            .is_some_and(|r| self.label == Some(r))
        {
            self.reset_caption();
        }
    }

    pub fn reset_caption(&mut self) {
        self.cached_label = None;
        self.label = None;
        self.leader = false;
        self.leader_at = 0.;
    }

    pub fn pin_caption(&mut self) {
        self.cached_label = None;
    }

    pub fn reroute(&mut self) {
        self.points.clear();
        self.invalidate_caption();
    }

    /// The RSF sector schema has no automatic/manual flag. Reject non-native
    /// font metrics before considering a saved caption for exact comparison.
    pub(crate) fn check_materialized_label(&mut self, r: Rect) {
        let line = self.font.size.clamp(4, 240) as f64 * 1.35;
        let h = (((r.h - 1.) / line).round().max(1.) * line + 1.).max(12.);
        if (h - r.h).abs() < 0.0001 && !self.hidden && !self.name.trim().is_empty() {
            self.cached_label = Some(r);
        }
    }

    /// Freeze both the rectangle and its visible leader when the user
    /// drags a generated caption into a manual position.
    pub fn fix_label(&mut self, r: Rect, leader: Option<f64>) {
        self.pin_caption();
        self.label = Some(r);
        if let Some(t) = leader {
            self.leader = true;
            self.leader_at = t;
        }
    }
    /// Isolated label placement for callers without a containing diagram.
    pub fn label_box(&self, points: &[Point], area: Rect) -> Rect {
        Obstacles::default().place(self, points, area).0
    }
}
impl Page {
    /// Only recognize a position when the *whole* original geometry,
    /// including leader attachment and size, can be reproduced. A guessed
    /// match by proximity would destroy manually positioned captions.
    pub(crate) fn recognize_captions(&mut self) {
        if !self.arrows.iter().any(|a| a.cached_label.is_some()) {
            return;
        }
        // The layout search is quadratic. Keep the saved positions on
        // unusually large sheets instead of blocking the entire import.
        if self.arrows.len() > 160
            || self.blocks.len() + self.notes.len() > 512
            || self
                .arrows
                .iter()
                .any(|a| a.name.len() > 4096 || a.points.len() > 128)
        {
            for a in &mut self.arrows {
                a.pin_caption();
            }
            return;
        }
        let mut sample = self.clone();
        for a in &mut sample.arrows {
            a.invalidate_caption();
        }
        for (a, geometry) in self.arrows.iter_mut().zip(sample.arrow_geometry()) {
            if let Some(r) = a.cached_label
                && (r.min().distance(geometry.label.min()) > 0.0001
                    || r.max().distance(geometry.label.max()) > 0.0001
                    || a.leader != geometry.leader.is_some()
                    || geometry
                        .leader
                        .is_some_and(|at| (at - a.leader_at).abs() > 0.0001))
            {
                a.pin_caption();
            }
        }
    }

    /// Reset only visible captions on this sheet. Never change routing,
    /// the visibility of branch labels or the positions of notes.
    pub fn reflow_captions(&mut self) {
        for a in &mut self.arrows {
            if !a.hidden && !a.name.trim().is_empty() {
                a.reset_caption();
            }
        }
        // This is an explicit user command, including for older sheets
        // without any sector_properties. Materialize the result so Java can
        // show it and so a later move leaves unrelated captions alone.
        let paths = self.arrow_geometry();
        for (a, g) in self.arrows.iter_mut().zip(paths) {
            if !a.hidden && !a.name.trim().is_empty() {
                a.fix_label(g.label, g.leader);
                a.cached_label = a.label;
            }
        }
    }

    // Resolve the remaining conflicts by testing the free horizontal intervals
    // adjacent to a candidate anchor, including ones offset from both ends of
    // the segment. Never move a fixed caption or hide a repeated branch label.
    fn reposition(
        &self,
        i: usize,
        paths: &[ArrowGeometry],
        obstacles: &Obstacles,
    ) -> Option<(Rect, f64)> {
        let g = &paths[i];
        let arrow = &self.arrows[i];
        if arrow.leader || arrow.name.len() > 4096 {
            return None;
        }
        let size = arrow.font.size.clamp(4, 240) as f64;
        let mut sizes = Vec::new();
        let longest = arrow
            .name
            .split_whitespace()
            .map(|w| arrow.font.family().measure(w, size, arrow.font.style))
            .fold(0., f64::max);
        for max in [200., 118., (longest + 5.).clamp(54., 104.), 78., 62., 48.] {
            let c = Caption::new(arrow, size, max);
            let w = ((c.w - 6.) / 1.22 * 1.1 + 4.).max(26.);
            if sizes
                .iter()
                .all(|(width, _, _): &(f64, f64, f64)| (*width - w).abs() > 1.)
            {
                sizes.push((w, c.h, if max < longest + 5. { 120. } else { 0. }));
            }
        }
        let area = self.area().expand(-2.);
        let mut best = f64::INFINITY;
        let mut result = None;
        let mut blocks = obstacles.fixed.clone();
        let mut guards = Vec::new();
        for (j, other) in paths.iter().enumerate() {
            let a = &self.arrows[j];
            if j == i || a.hidden || a.name.trim().is_empty() {
                continue;
            }
            if a.label.is_none() {
                blocks.push(other.label.expand(0.7));
            }
            if let Some(line) = other.callout() {
                guards.push(line);
            }
        }
        let objects = Obstacles {
            fixed: blocks,
            lines: obstacles.lines.clone(),
        };
        for seg in g.points.windows(2).take(16) {
            for t in [0.5, 0.2, 0.8, 0.07, 0.93] {
                let p = seg[0] + (seg[1] - seg[0]) * t;
                for &(w, h, penalty) in &sizes {
                    if w > area.w || h > area.h || penalty >= best {
                        continue;
                    }
                    // Candidate centres just to the left, right, and above or below
                    // each obstacle. Keep checks bounded on large sheets.
                    let mut rows = vec![p.y, area.y + h / 2., area.max().y - h / 2.];
                    for b in objects.fixed.iter().chain(&objects.lines) {
                        rows.extend([b.y - h / 2. - 0.3, b.max().y + h / 2. + 0.3]);
                    }
                    rows.retain(|y| *y >= area.y + h / 2. && *y <= area.max().y - h / 2.);
                    rows.sort_unstable_by(|a, b| {
                        (a - p.y)
                            .abs()
                            .total_cmp(&(b - p.y).abs())
                            .then_with(|| a.total_cmp(b))
                    });
                    rows.dedup_by(|a, b| (*a - *b).abs() < 0.3);
                    for y in rows.into_iter().take(78) {
                        if (y - p.y).abs() - h / 2. + penalty >= best {
                            break;
                        }
                        for shift in [0., w * 0.52, -w * 0.52] {
                            let trial = Rect::at(Point::new(p.x + shift, y), w, h);
                            let Some(r) =
                                objects.free_slot(area.min(), area.max(), trial, area, false)
                            else {
                                continue;
                            };
                            let (side, t, dist) = r.nearest(p);
                            let q = r.at_side(side, t);
                            let cost = dist + penalty;
                            if cost >= best
                                || objects
                                    .fixed
                                    .iter()
                                    .any(|b| crate::routing::crosses(p, q, *b))
                                || guards
                                    .iter()
                                    .any(|(a, b)| crate::routing::crosses(*a, *b, r))
                            {
                                continue;
                            }
                            best = cost;
                            result = Some((r, leader_at(&g.points, &[p])));
                        }
                    }
                }
            }
        }
        result
    }

    // A leader from a tightly packed bundle may have to start off-centre
    // to clear a row of captions. Adjust only generated anchors.
    fn clear_leaders(&self, paths: &mut [ArrowGeometry]) {
        for i in 0..paths.len() {
            let g = &paths[i];
            if self.arrows[i].leader {
                continue;
            }
            let Some((a, b)) = g.callout() else {
                continue;
            };
            let clear = |p: Point, q: Point| {
                !self
                    .blocks
                    .iter()
                    .any(|b| crate::routing::crosses(p, q, b.rect.expand(0.7)))
                    && !self
                        .notes
                        .iter()
                        .any(|n| crate::routing::crosses(p, q, n.rect.expand(0.7)))
                    && !paths.iter().zip(&self.arrows).any(|(l, r)| {
                        l.id != g.id
                            && !r.hidden
                            && !r.name.is_empty()
                            && crate::routing::crosses(p, q, l.label.expand(0.7))
                    })
            };
            if clear(a, b) {
                continue;
            }
            let mut best = f64::INFINITY;
            let mut anchor = None;
            for seg in g.points.windows(2).take(100) {
                for j in 1..16 {
                    let p = seg[0] + (seg[1] - seg[0]) * (j as f64 / 16.);
                    let (side, t, dist) = g.label.nearest(p);
                    let q = g.label.at_side(side, t);
                    let cost = dist + p.distance(a) * 0.1;
                    if cost >= best || !clear(p, q) {
                        continue;
                    }
                    best = cost;
                    anchor = Some(p);
                }
            }
            if let Some(p) = anchor {
                paths[i].leader = Some(leader_at(&g.points, &[p]));
            }
        }
    }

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
                leader: a.leader.then_some(a.leader_at),
            })
            .collect::<Vec<_>>();
        let mut todo = vec![];
        let mut obstacles = Obstacles::default();
        for (i, a) in self.arrows.iter().enumerate() {
            let display = !a.hidden && !a.name.trim().is_empty();
            if let Some(label) = a.label {
                if display {
                    obstacles.fixed.push(label.expand(1.));
                    obstacles.protect_leader(&result[i]);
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
        // A wide Ramus sheet can be printed as consecutive paper panels.
        // Prefer a small shift along a line over cutting a word at a seam.
        let panels = self.panels();
        if panels > 1 {
            let area = self.area();
            for index in 1..panels {
                let x = area.w * f64::from(index) / f64::from(panels);
                obstacles.lines.push(Rect::new(x - 3., 0., 6., area.h));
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
        let base_fixed = obstacles.fixed.len();
        let base_lines = obstacles.lines.len();
        // If a leader would have to go through a process, try giving that
        // arrow its space first. Retain the best complete layout.
        let mut best_score = f64::INFINITY;
        let mut best = None;
        let attempts = if todo.len() <= 96 { 7 } else { 1 };
        let span = |i: usize| {
            result[i]
                .points
                .windows(2)
                .map(|p| p[0].distance(p[1]))
                .fold(0., f64::max)
        };
        let ratios = self
            .arrows
            .iter()
            .enumerate()
            .map(|(i, a)| span(i) / (a.name.chars().count().max(1) as f64))
            .collect::<Vec<_>>();
        let mut last_order = Vec::new();
        for attempt in 0..attempts {
            if attempt == 2 {
                todo.sort_by(|&a, &b| {
                    ratios[a]
                        .total_cmp(&ratios[b])
                        .then_with(|| self.arrows[a].id.cmp(&self.arrows[b].id))
                });
            }
            if attempt == 5 {
                todo.sort_by_key(|&i| self.arrows[i].id);
            }
            if todo == last_order {
                todo.rotate_left(1);
            }
            last_order.clone_from(&todo);
            obstacles.fixed.truncate(base_fixed);
            obstacles.lines.truncate(base_lines);
            let mut conflicts = vec![];
            for &i in &todo {
                let arrow = &self.arrows[i];
                let (r, leader) = obstacles.place(arrow, &result[i].points, self.area());
                result[i].leader = arrow.leader.then_some(arrow.leader_at).or(leader);
                result[i].label = r;
                obstacles.fixed.push(r.expand(1.));
                obstacles.protect_leader(&result[i]);
            }
            self.clear_leaders(&mut result);
            // Judge the final visible geometry, not the conservative
            // collision rectangles around generated leaders.
            let mut score = 0.;
            obstacles.fixed.truncate(base_fixed);
            obstacles.lines.truncate(base_lines);
            for &i in &todo {
                let r = result[i].label;
                score += obstacles.penalty(r, 0., f64::INFINITY) * 100.;
                obstacles.fixed.push(r.expand(0.1));
            }

            for (slot, &i) in todo.iter().enumerate() {
                if let Some((a, b)) = result[i].callout() {
                    let hits = obstacles
                        .fixed
                        .iter()
                        .enumerate()
                        .filter(|(j, r)| {
                            *j != slot + base_fixed && crate::routing::crosses(a, b, **r)
                        })
                        .count();
                    if hits > 0 {
                        if todo.len() <= 96 && attempt <= 2 {
                            obstacles.fixed.truncate(base_fixed);
                            let new = self.reposition(i, &result, &obstacles);
                            // The only free side of a short branch may be
                            // occupied by another automatic caption.
                            if new.is_none()
                                && hits == 1
                                && let Some(&j) = todo.iter().find(|&&j| {
                                    i != j
                                        && crate::routing::crosses(
                                            a,
                                            b,
                                            result[j].label.expand(0.1),
                                        )
                                })
                                && let Some((r, t)) = self.reposition(j, &result, &obstacles)
                            {
                                result[j].label = r;
                                result[j].leader = Some(t);
                                for &k in &todo {
                                    obstacles.fixed.push(result[k].label.expand(0.1));
                                }
                                continue;
                            }
                            for &j in &todo {
                                obstacles.fixed.push(result[j].label.expand(0.1));
                            }
                            if let Some((r, t)) = new {
                                result[i].label = r;
                                result[i].leader = Some(t);
                                obstacles.fixed[base_fixed + slot] = r.expand(0.1);
                                continue;
                            }
                        }
                        conflicts.push(i);
                    }
                    score += hits as f64 * 700. + a.distance(b) * 0.01;
                }
            }
            if conflicts.is_empty() && score < 500. {
                return result;
            }
            if score < best_score {
                best_score = score;
                best = Some(
                    result
                        .iter()
                        .map(|g| (g.label, g.leader))
                        .collect::<Vec<_>>(),
                );
            }
            todo.sort_by_key(|i| !conflicts.contains(i));
            if let Some(i) = conflicts.last()
                && todo.first() != Some(i)
            {
                todo[..conflicts.len()].rotate_right(1);
            }
        }
        if let Some(positions) = best {
            for (g, (r, leader)) in result.iter_mut().zip(positions) {
                g.label = r;
                g.leader = leader;
            }
        }
        self.clear_leaders(&mut result);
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
