//! Separate coincident runs without changing ports or the branch graph.
//! Only a new or displaced sector is eligible during direct manipulation.
//! An explicit sheet command can also revisit routes loaded from Ramus.
use super::{EPS, STUB, clean, crosses, move_segment, route};
use crate::{Arrow, End, Id, Page, Point, Rect};

mod parallel;

const CLEARANCE: f64 = 5.;
const PITCH: f64 = 9.;

#[derive(Clone, Copy)]
struct Run {
    vertical: bool,
    at: f64,
    lo: f64,
    hi: f64,
}

impl Run {
    fn new(a: Point, b: Point) -> Option<Self> {
        let vertical = (a.x - b.x).abs() < EPS;
        if !vertical && (a.y - b.y).abs() >= EPS {
            return None;
        }
        let (at, x, y) = if vertical {
            (a.x, a.y, b.y)
        } else {
            (a.y, a.x, b.x)
        };
        ((x - y).abs() >= EPS).then_some(Self {
            vertical,
            at,
            lo: x.min(y),
            hi: x.max(y),
        })
    }
    fn contains(self, v: f64) -> bool {
        v >= self.lo - EPS && v <= self.hi + EPS
    }
    fn inside(self, v: f64) -> bool {
        v > self.lo + EPS && v < self.hi - EPS
    }
    fn overlap(self, other: Self) -> f64 {
        self.hi.min(other.hi) - self.lo.max(other.lo)
    }
    fn intersects(self, other: Self) -> bool {
        if self.vertical == other.vertical {
            (self.at - other.at).abs() < EPS && self.overlap(other) >= -EPS
        } else {
            self.contains(other.at) && other.contains(self.at)
        }
    }
}

fn runs(path: &[Point]) -> impl Iterator<Item = Run> + '_ {
    path.windows(2).filter_map(|s| Run::new(s[0], s[1]))
}

struct Neighbors {
    lines: Vec<Run>,
    text: Vec<Rect>,
}

#[derive(Default, Debug, PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
struct Cost {
    overlap: u64,
    touches: usize,
    close: u64,
    crossings: usize,
    ink: u64,
}

impl Cost {
    fn conflict(self) -> bool {
        self.overlap != 0 || self.close != 0 || self.touches != 0
    }

    fn accepts(self, next: Self) -> bool {
        // A shorter shared run isn't an improvement if it cuts a new
        // line or introduces a misleading T-shaped contact elsewhere.
        next < self
            && next.crossings <= self.crossings
            && next.touches <= self.touches
            && (next.overlap < self.overlap
                || next.touches < self.touches
                || self.close > 0 && next.close == 0 && next.ink <= self.ink + 45)
    }
}

impl Neighbors {
    fn cost(&self, points: &[Point]) -> Cost {
        let mut cost = Cost {
            ink: 18 * points.len() as u64,
            ..Cost::default()
        };
        for r in runs(points) {
            cost.ink += (r.hi - r.lo).round() as u64;
            for &other in &self.lines {
                if r.vertical == other.vertical {
                    let dist = (r.at - other.at).abs();
                    if dist >= CLEARANCE {
                        continue;
                    }
                    let length = r.overlap(other);
                    if length <= EPS {
                        continue;
                    }
                    if dist < 1. {
                        cost.overlap += (length * 10.).ceil() as u64;
                    } else if length >= CLEARANCE {
                        cost.close += length.ceil() as u64;
                    }
                } else if r.intersects(other) {
                    // A true joint is at the tip of both participating
                    // sectors, never in the middle of one of their runs.
                    match (r.inside(other.at), other.inside(r.at)) {
                        (true, true) => cost.crossings += 1,
                        (false, false) => {}
                        _ => cost.touches += 1,
                    }
                }
            }
        }
        cost
    }

    fn free(&self, page: &Page, ends: [End; 2], path: &[Point], before: &[Point]) -> bool {
        let area = page.area();
        if path.len() < 2 || path.iter().any(|&p| !area.contains(p)) {
            return false;
        }
        let last = path.len() - 1;
        for (port, i, j) in [(ends[0], 0, 1), (ends[1], last, last - 1)] {
            if path[i].distance(page.pos(port)) > EPS {
                return false;
            }
            let d = path[j] - path[i];
            let n = port.normal();
            let tip = if i == 0 { 6. } else { 8. };
            if port.side().is_some() && d.x * n.x + d.y * n.y < tip - EPS {
                return false;
            }
        }
        for (i, s) in path.windows(2).enumerate() {
            let Some(r) = Run::new(s[0], s[1]) else {
                return false;
            };
            if r.hi - r.lo < 3. {
                return false;
            }
            if page.blocks.iter().any(|block| {
                let adjacent = i == 0 && ends[0].block() == Some(block.id)
                    || i + 2 == path.len() && ends[1].block() == Some(block.id);
                let rect = if adjacent {
                    block.rect
                } else {
                    block.rect.expand(3.)
                };
                crosses(s[0], s[1], rect)
            }) {
                return false;
            }
            // Adjacent turns share an endpoint by construction. A second
            // intersection with the same route makes a loop or retrace.
            if i > 0 {
                if let Some(prev) = Run::new(path[i - 1], s[0])
                    && prev.vertical == r.vertical
                {
                    return false;
                }
                if runs(&path[..i]).any(|prev| prev.intersects(r)) {
                    return false;
                }
            }
        }
        // A legacy run may already be under its pinned caption. Allow
        // changes elsewhere but never cover more text on that caption.
        self.text.iter().all(|&rect| {
            let after = under_text(path, rect);
            after <= EPS || after <= under_text(before, rect) + EPS
        })
    }
}

fn under_text(path: &[Point], rect: Rect) -> f64 {
    runs(path)
        .map(|r| {
            let (lo, hi, at, limit) = if r.vertical {
                (rect.y, rect.max().y, rect.x, rect.max().x)
            } else {
                (rect.x, rect.max().x, rect.y, rect.max().y)
            };
            if r.at > at && r.at < limit {
                (r.hi.min(hi) - r.lo.max(lo)).max(0.)
            } else {
                0.
            }
        })
        .sum()
}

impl Neighbors {
    fn new(page: &Page, paths: &[Vec<Point>], skip: Option<Id>) -> Self {
        Self::excluding(page, paths, |_, id| Some(id) == skip)
    }
    fn excluding(page: &Page, paths: &[Vec<Point>], skip: impl Fn(usize, Id) -> bool) -> Self {
        let mut lines = Vec::new();
        let mut text = page
            .notes
            .iter()
            .map(|n| n.rect.expand(1.))
            .collect::<Vec<_>>();
        for (i, (a, path)) in page.arrows.iter().zip(paths).enumerate() {
            if !skip(i, a.id) {
                lines.extend(runs(path));
            }
            if let Some(r) = a.label
                && !a.hidden
                && a.cached_label != Some(r)
                && !a.name.trim().is_empty()
            {
                text.push(r.expand(1.));
            }
        }
        Self { lines, text }
    }

    fn improve(
        &self,
        page: &Page,
        ends: [End; 2],
        path: &[Point],
        saved: bool,
    ) -> Option<Vec<Point>> {
        let mut best = self.cost(path);
        if !best.conflict() || !(2..=26).contains(&path.len()) {
            return None;
        }
        let from = page.pos(ends[0]);
        let to = page.pos(ends[1]);
        // Do not complete or normalize a partial sector from an old file.
        if ends.iter().any(|e| matches!(e, End::Free(_)))
            && ends.iter().any(|e| matches!(e, End::Border(..)))
            && path.len() == 2
            || from.distance(to) < 0.1
            || path[0].distance(from) > EPS
            || path.last()?.distance(to) > EPS
            || runs(path).count() != path.len() - 1
        {
            return None;
        }
        let original = best;
        let mut choice = None;
        let mut consider = |p: Vec<Point>| {
            if p == path || p.len() > path.len() + 4 || !self.free(page, ends, &p, path) {
                return;
            }
            let score = self.cost(&p);
            if score < best && original.accepts(score) && score.ink <= original.ink + 225 {
                choice = Some(p);
                best = score;
            }
        };
        // A single offset is often sufficient, including when a manually
        // edited trunk passes through a constrained strip between blocks.
        for (i, pair) in path.windows(2).enumerate() {
            let r = Run::new(pair[0], pair[1])?;
            if !self.lines.iter().any(|&s| {
                if r.vertical == s.vertical {
                    (r.at - s.at).abs() < CLEARANCE && r.overlap(s) > EPS
                } else {
                    r.intersects(s) && r.inside(s.at) != s.inside(r.at)
                }
            }) {
                continue;
            }
            for offset in [
                PITCH,
                -PITCH,
                6.,
                -6.,
                2. * PITCH,
                -2. * PITCH,
                3. * PITCH,
                -3. * PITCH,
            ] {
                consider(move_segment(path, i, pair[0] + Point::new(offset, offset)));
            }
        }
        if saved {
            consider(route(page, ends[0], ends[1]));
        }
        let a = from + ends[0].normal() * STUB;
        let b = to + ends[1].normal() * STUB;
        let mid = (a + b) * 0.5;
        for bend in [Point::new(a.x, b.y), Point::new(b.x, a.y)] {
            consider(clean([from, a, bend, b, to]));
        }
        // Try lanes next to each port and around the shared midpoint.
        // This avoids displacing the short final run of an arrowhead.
        for p in [mid, a, b] {
            for off in [0., PITCH, -PITCH, 2. * PITCH, -2. * PITCH] {
                let (x, y) = (p.x + off, p.y + off);
                // Feedback paths can need more space at one end. Widen
                // the return leg to clear captions close to either port.
                let n = ends[0].normal();
                if n != Point::default()
                    && n + ends[1].normal() == Point::default()
                    && (to.x - from.x) * n.x + (to.y - from.y) * n.y < 0.
                {
                    for extra in [PITCH, 2. * PITCH, 4. * PITCH] {
                        for (s, t) in [(a + n * extra, b), (a, b - n * extra)] {
                            if n.x != 0. {
                                consider(clean([
                                    from,
                                    s,
                                    Point::new(s.x, y),
                                    Point::new(t.x, y),
                                    t,
                                    to,
                                ]));
                            } else {
                                consider(clean([
                                    from,
                                    s,
                                    Point::new(x, s.y),
                                    Point::new(x, t.y),
                                    t,
                                    to,
                                ]));
                            }
                        }
                    }
                }
                consider(clean([
                    from,
                    a,
                    Point::new(x, a.y),
                    Point::new(x, b.y),
                    b,
                    to,
                ]));
                consider(clean([
                    from,
                    a,
                    Point::new(a.x, y),
                    Point::new(b.x, y),
                    b,
                    to,
                ]));
            }
        }
        choice
    }
}

// Bound work in the pointer path. The normal obstacle router remains
// available for very large imports and for incomplete legacy diagrams.
fn eligible(page: &Page, live: bool) -> bool {
    let n = if live { 128 } else { 512 };
    page.arrows.len() <= n
        && page.notes.len() <= n
        && page.blocks.len() <= n
        && page
            .arrows
            .iter()
            .map(|a| a.points.len().max(2))
            .sum::<usize>()
            <= n * 8
}

impl Page {
    /// Preview a new sector or the replacement of an existing sector.
    pub fn draft_route(&self, start: End, end: End, replace: Option<Id>) -> Vec<Point> {
        let path = route(self, start, end);
        if self.arrows.is_empty() || !eligible(self, true) {
            return path;
        }
        let paths = self
            .arrows
            .iter()
            .map(|a| self.route(a))
            .collect::<Vec<_>>();
        Neighbors::new(self, &paths, replace)
            .improve(self, [start, end], &path, false)
            .unwrap_or(path)
    }

    /// Keep a normal automatic path implicit. Only a successful detour
    /// needs explicit bends in the RSF sector.
    pub fn separate_arrow(&mut self, id: Id) -> bool {
        self.separate_where(true, |a| a.id == id) > 0
    }

    pub fn can_separate_routes(&self) -> bool {
        eligible(self, false)
    }

    /// Revisit coincident runs on this sheet. No port positions,
    /// stream identities, links, notes or manual captions are changed.
    pub fn separate_routes(&mut self) -> usize {
        self.separate_where(false, |_| true)
    }

    pub(crate) fn separate_where(
        &mut self,
        live: bool,
        eligible_arrow: impl Fn(&Arrow) -> bool,
    ) -> usize {
        if self.arrows.len() < 2 || !eligible(self, live) {
            return 0;
        }
        let mut order = self
            .arrows
            .iter()
            .enumerate()
            .filter(|(_, a)| eligible_arrow(a))
            .map(|(i, a)| (a.id, i))
            .collect::<Vec<_>>();
        if order.is_empty() {
            return 0;
        }
        order.sort_unstable_by(|a, b| b.cmp(a));
        let mut paths = self
            .arrows
            .iter()
            .map(|a| self.route(a))
            .collect::<Vec<_>>();
        let mut changed = vec![false; self.arrows.len()];
        if order.len() >= 3 {
            parallel::separate(self, &mut paths, &mut order, &mut changed);
        }
        // Moving the middle line of a bundle can open a lane for an
        // earlier line. Revisit the bundle until stable, keeping a bound
        // on pointer work. A single new sector must match its draft.
        let passes = if live && order.len() == 1 {
            1
        } else if live {
            3
        } else {
            6
        };
        for _ in 0..passes {
            let mut progress = false;
            for &(id, index) in &order {
                let arrow = &self.arrows[index];
                let others = Neighbors::new(self, &paths, Some(id));
                if let Some(path) =
                    others.improve(self, arrow.ends(), &paths[index], !arrow.points.is_empty())
                {
                    let a = &mut self.arrows[index];
                    a.invalidate_caption();
                    a.points.clone_from(&path);
                    paths[index] = path;
                    progress = true;
                    changed[index] = true;
                }
            }
            if !progress {
                break;
            }
        }
        changed.into_iter().filter(|v| *v).count()
    }
}
