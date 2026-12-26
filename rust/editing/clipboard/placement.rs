//! Find a common, in-bounds translation. Search obstacle edges in displacement
//! space rather than stepping pixel by pixel across a large sheet.
use super::*;

struct Limits {
    min: Point,
    max: Point,
}
impl Limits {
    fn include(&mut self, r: Rect, area: Rect) {
        let start = area.min() - r.min();
        let end = area.max() - r.max();
        self.min.x = self.min.x.max(start.x);
        self.min.y = self.min.y.max(start.y);
        self.max.x = self.max.x.min(end.x);
        self.max.y = self.max.y.min(end.y);
    }
    fn clamp(&self, d: Point) -> Point {
        Point::new(
            d.x.clamp(self.min.x, self.max.x),
            d.y.clamp(self.min.y, self.max.y),
        )
    }
    fn fits(&self) -> bool {
        self.min.x <= self.max.x && self.min.y <= self.max.y
    }
}

impl Fragment {
    pub(super) fn position(&self, page: &Page, delta: Point, near: bool) -> Result<(Point, bool)> {
        ensure!(delta.valid(), "Неверное смещение");
        let mut limits = Limits {
            min: Point::new(-1e7, -1e7),
            max: Point::new(1e7, 1e7),
        };
        let margin = page.block_area();
        for b in &self.blocks {
            limits.include(b.rect, margin);
        }
        let area = page.area();
        for n in &self.notes {
            limits.include(n.rect, area);
        }
        for a in &self.arrows {
            for e in a.ends() {
                if let End::Joint(_, p) = e {
                    limits.include(Rect::at(p, 0., 0.), area);
                }
            }
        }
        ensure!(
            limits.fits(),
            "Выделенная группа не помещается на этом листе. Увеличьте формат листа или выберите меньше объектов."
        );
        let requested = limits.clamp(delta);
        if !near || self.blocks.is_empty() || page.blocks.is_empty() {
            return Ok((requested, true));
        }
        let mut rects = self.blocks.iter().map(|b| b.rect).collect::<Vec<_>>();
        // A pasted junction must not land inside an existing block, and a
        // new block must not cover an existing junction.
        fn junction_areas(arrows: &[Arrow]) -> impl Iterator<Item = Rect> {
            let mut seen = BTreeSet::new();
            arrows
                .iter()
                .flat_map(Arrow::ends)
                .filter_map(move |end| match end {
                    End::Joint(id, p) if seen.insert(id) => Some(Rect::at(p, 0.2, 0.2)),
                    _ => None,
                })
        }
        rects.extend(junction_areas(&self.arrows));
        let existing = page
            .blocks
            .iter()
            .map(|b| b.rect)
            .chain(junction_areas(&page.arrows))
            .collect::<Vec<_>>();
        if rects.len().saturating_mul(existing.len()) > 512 {
            // Keep the search bounded for a dense selection. An empty
            // bounding rectangle guarantees room for every selected block.
            let bounds = rects
                .iter()
                .copied()
                .reduce(|a, b| {
                    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                    Rect::new(
                        x,
                        y,
                        a.max().x.max(b.max().x) - x,
                        a.max().y.max(b.max().y) - y,
                    )
                })
                .unwrap();
            rects = vec![bounds];
        }
        for gap in [14., 0.] {
            let obstacles = existing
                .iter()
                .flat_map(|b| {
                    rects.iter().map(move |r| {
                        let lo = b.min() - r.max();
                        Rect::new(lo.x, lo.y, b.w + r.w, b.h + r.h).expand(gap)
                    })
                })
                .filter(|r| {
                    r.x < limits.max.x
                        && r.max().x > limits.min.x
                        && r.y < limits.max.y
                        && r.max().y > limits.min.y
                })
                .collect::<Vec<_>>();
            if let Some(at) = nearest(requested, &limits, &obstacles) {
                return Ok((at, true));
            }
        }
        // If a crowded sheet offers no free location, avoid hiding the copy
        // exactly under the original when the lower-right corner is full.
        let alternate = limits.clamp(delta * -1.);
        let at = if requested == Point::default() {
            alternate
        } else {
            requested
        };
        Ok((at, false))
    }
}

fn nearest(wanted: Point, limits: &Limits, blocks: &[Rect]) -> Option<Point> {
    let mut xs = vec![wanted.x, limits.min.x, limits.max.x];
    // For very large drawings also consider the edges closest to the pointer.
    xs.extend(
        blocks
            .iter()
            .flat_map(|r| [r.x, r.max().x])
            .filter(|x| *x >= limits.min.x && *x <= limits.max.x),
    );
    xs.sort_unstable_by(f64::total_cmp);
    xs.dedup();
    xs.sort_by(|a, b| (a - wanted.x).abs().total_cmp(&(b - wanted.x).abs()));
    let mut best = None;
    let mut distance = f64::INFINITY;
    let mut intervals = Vec::new();
    for x in xs.into_iter().take(1050) {
        if (x - wanted.x).abs() >= distance {
            break;
        }
        intervals.clear();
        intervals.extend(
            blocks
                .iter()
                .filter(|r| r.x < x && x < r.max().x)
                .map(|r| (r.y, r.max().y)),
        );
        intervals.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut consider = |lo: f64, hi: f64| {
            if lo > hi {
                return;
            }
            let point = Point::new(x, wanted.y.clamp(lo, hi));
            let score = point.distance(wanted);
            if score < distance {
                distance = score;
                best = Some(point);
            }
        };
        let mut y = limits.min.y;
        for &(start, end) in &intervals {
            consider(y, start.min(limits.max.y));
            y = y.max(end);
            if y > limits.max.y {
                break;
            }
        }
        consider(y, limits.max.y);
    }
    best
}
