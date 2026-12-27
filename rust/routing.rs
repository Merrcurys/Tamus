//! Orthogonal visibility grid. Only coordinates of ports and obstacle edges
//! matter. Dijkstra keeps the incoming axis to charge for each bend.
use crate::{End, Id, Page, Point, Rect};
use anyhow::{Context, Result, ensure};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

mod displace;
mod lanes;

const EPS: f64 = 1e-6;
const GAP: f64 = 7.;
const STUB: f64 = 14.;
const TURN: i64 = 22_000;

pub fn crosses(a: Point, b: Point, r: Rect) -> bool {
    // Clip the segment against the open rectangle. Following an edge is OK.
    let mut lo: f64 = 0.;
    let mut hi: f64 = 1.;
    for (p, v, min, max) in [
        (a.x, b.x - a.x, r.x, r.x + r.w),
        (a.y, b.y - a.y, r.y, r.y + r.h),
    ] {
        if v.abs() < EPS {
            if p <= min + EPS || p >= max - EPS {
                return false;
            }
        } else {
            let u = (min - p) / v;
            let w = (max - p) / v;
            lo = lo.max(u.min(w));
            hi = hi.min(u.max(w));
            if hi - lo < EPS {
                return false;
            }
        }
    }
    true
}

pub fn clean(points: impl IntoIterator<Item = Point>) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::new();
    for p in points {
        if out.last().is_some_and(|q| q.distance(p) < EPS) {
            continue;
        }
        if out.len() >= 2 {
            let b = out[out.len() - 1];
            let a = out[out.len() - 2];
            if b.distance(b.project(a, p)) < EPS {
                out.pop();
            }
        }
        out.push(p);
    }
    out
}

fn valid(pts: &[Point], obstacles: &[Rect]) -> bool {
    pts.windows(2)
        .all(|p| obstacles.iter().all(|&r| !crosses(p[0], p[1], r)))
}

fn path(
    a: Point,
    b: Point,
    area: Rect,
    obstacles: &[Rect],
    start: Option<bool>,
    end: Option<bool>,
) -> Option<Vec<Point>> {
    if (a.x == b.x || a.y == b.y) && valid(&[a, b], obstacles) {
        return Some(vec![a, b]);
    }
    let center = (a + b) * 0.5;
    let mut candidates = vec![
        vec![a, Point::new(b.x, a.y), b],
        vec![a, Point::new(a.x, b.y), b],
        vec![a, Point::new(center.x, a.y), Point::new(center.x, b.y), b],
        vec![a, Point::new(a.x, center.y), Point::new(b.x, center.y), b],
    ];
    candidates.sort_by_key(|pts| {
        let first = pts[1].x == a.x;
        let last = pts[pts.len() - 2].x == b.x;
        pts.len()
            + usize::from(start.is_some_and(|s| s != first))
            + usize::from(end.is_some_and(|s| s != last))
    });
    if let Some(p) = candidates.into_iter().find(|p| valid(p, obstacles)) {
        return Some(p);
    }
    let mut xs = vec![a.x, b.x, center.x, area.x + 2., area.max().x - 2.];
    let mut ys = vec![a.y, b.y, center.y, area.y + 2., area.max().y - 2.];
    for r in obstacles {
        xs.extend(
            [r.x, r.x + r.w]
                .into_iter()
                .filter(|x| *x >= area.x && *x <= area.max().x),
        );
        ys.extend(
            [r.y, r.y + r.h]
                .into_iter()
                .filter(|y| *y >= area.y && *y <= area.max().y),
        );
    }
    for coords in [&mut xs, &mut ys] {
        coords.sort_by(f64::total_cmp);
        coords.dedup();
    }
    let width = xs.len();
    let count = width.checked_mul(ys.len())?;
    if count > 200_000 {
        return None;
    }
    let index = |p: Point| {
        Some(ys.iter().position(|y| *y == p.y)? * width + xs.iter().position(|x| *x == p.x)?)
    };
    let point = |i: usize| Point::new(xs[i % width], ys[i / width]);
    let first = index(a)?;
    let last = index(b)?;
    let mut costs = vec![i64::MAX; 2 * count];
    let mut prev = vec![None; 2 * count];
    let mut queue = BinaryHeap::new();
    for v in 0..2 {
        let n = first * 2 + v;
        costs[n] = if start.is_some_and(|axis| axis as usize != v) {
            TURN
        } else {
            0
        };
        queue.push(Reverse((costs[n], n)));
    }
    while let Some(Reverse((cost, current))) = queue.pop() {
        if cost != costs[current] {
            continue;
        }
        let at = current / 2;
        if at == last {
            let mut answer = vec![b];
            let mut i = current;
            while let Some(parent) = prev[i] {
                answer.push(point(parent / 2));
                i = parent;
            }
            answer.reverse();
            return Some(answer);
        }
        let p = point(at);
        for (next, vertical) in [
            ((at % width > 0).then(|| at - 1), 0),
            ((at % width + 1 < width).then_some(at + 1), 0),
            (at.checked_sub(width), 1),
            ((at + width < count).then_some(at + width), 1),
        ] {
            let Some(to) = next else { continue };
            let q = point(to);
            let new = to * 2 + vertical;
            let bends = i64::from(vertical != current % 2)
                + i64::from(to == last && end.is_some_and(|v| v as usize != vertical));
            let new_cost = cost + (p.distance(q) * 1000.).round() as i64 + TURN * bends;
            if new_cost >= costs[new] || !valid(&[p, q], obstacles) {
                continue;
            }
            costs[new] = new_cost;
            prev[new] = Some(current);
            queue.push(Reverse((new_cost, new)));
        }
    }
    None
}

// A port exit can overshoot a nearby joint, or meet an opposing
// exit in a narrow gap. Erase retraced segments on automatic paths
// only. The manual path cleaner intentionally keeps reversals.
fn simplify_exits(path: Vec<Point>) -> Vec<Point> {
    let mut result = Vec::<Point>::with_capacity(path.len());
    for point in path {
        while result.len() >= 2 {
            let b = result[result.len() - 1];
            let a = result[result.len() - 2];
            if (a.x - b.x).abs() < EPS && (point.x - b.x).abs() < EPS
                || (a.y - b.y).abs() < EPS && (point.y - b.y).abs() < EPS
            {
                result.pop();
            } else {
                break;
            }
        }
        if result.last().is_none_or(|p| point.distance(*p) >= EPS) {
            result.push(point);
        }
    }
    result
}

pub fn route(page: &Page, start: End, end: End) -> Vec<Point> {
    let from = page.pos(start);
    let to = page.pos(end);
    let area = page.area();
    // On a tight bend leave room for an eight-unit arrowhead before
    // accepting a minimal clearance or a path following the block edge.
    for (gap, tail, head) in [(GAP, STUB, STUB), (6., 6., 8.), (1., 1., 1.), (0., 0., 0.)] {
        let obstacles = page
            .blocks
            .iter()
            .map(|b| b.rect.expand(gap))
            .collect::<Vec<_>>();
        let a = from + start.normal() * tail;
        let b = to + end.normal() * head;
        if !area.contains(a) || !area.contains(b) {
            continue;
        }
        if page
            .blocks
            .iter()
            .any(|o| crosses(from, a, o.rect) || crosses(b, to, o.rect))
        {
            continue;
        }
        if let Some(mid) = path(
            a,
            b,
            area,
            &obstacles,
            start.side().map(|s| s.vertical()),
            end.side().map(|s| s.vertical()),
        ) {
            let pts = simplify_exits(clean([from].into_iter().chain(mid).chain([to])));
            if pts.len() >= 2
                && [(start, pts[1] - from), (end, pts[pts.len() - 2] - to)]
                    .iter()
                    .all(|(port, step)| {
                        let n = port.normal();
                        port.side().is_none() || n.x * step.x + n.y * step.y > EPS
                    })
            {
                return pts;
            }
        }
    }
    // Even overlapping blocks must remain editable. Validation reports the
    // intersection rather than silently dropping a link.
    if from.x == to.x || from.y == to.y {
        vec![from, to]
    } else {
        vec![from, Point::new(to.x, from.y), to]
    }
}

pub fn nearest_segment(pts: &[Point], p: Point) -> Option<(usize, Point, f64)> {
    pts.windows(2)
        .enumerate()
        .map(|(i, pair)| {
            let q = p.project(pair[0], pair[1]);
            (i, q, p.distance(q))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
}

pub fn move_segment(pts: &[Point], index: usize, cursor: Point) -> Vec<Point> {
    if pts.len() < 2 || index >= pts.len() - 1 {
        return pts.to_owned();
    }
    let mut path = pts.to_owned();
    let (a, b) = (pts[index], pts[index + 1]);
    let vertical = (a.x - b.x).abs() < (a.y - b.y).abs();
    for p in &mut path[index..=index + 1] {
        if vertical {
            p.x = cursor.x
        } else {
            p.y = cursor.y
        }
    }
    // Keep ports fixed and add a short escape before the moved run.
    let delta = (b - a) * (0.25_f64.min(12. / a.distance(b).max(0.01)));
    if index + 2 == pts.len() {
        path[index + 1] = path[index + 1] - delta;
        path.extend([b - delta, b]);
    }
    if index == 0 {
        path[0] = path[0] + delta;
        path.splice(0..0, [a, a + delta]);
    }
    clean(path)
}

impl Page {
    /// Split at a projected point. Both pieces reference the original stream;
    /// Ramus represents forks and joins using a shared crosspoint number.
    pub fn split(&mut self, arrow: Id, cursor: Point, new_id: Id, joint: Id) -> Result<End> {
        ensure!(self.arrow(new_id).is_none(), "Занятый номер стрелки");
        let e = self.arrow(arrow).context("Стрелка не найдена")?;
        let pts = self.route(e);
        let (i, q, _) = nearest_segment(&pts, cursor).context("Нет сегмента")?;
        if q.distance(pts[0]) < 0.1 && matches!(e.a, End::Joint(..)) {
            return Ok(e.a);
        }
        if q.distance(*pts.last().unwrap()) < 0.1 && matches!(e.b, End::Joint(..)) {
            return Ok(e.b);
        }
        ensure!(
            q.distance(pts[0]) > 0.1 && q.distance(*pts.last().unwrap()) > 0.1,
            "Укажите точку на линии"
        );
        let end = End::Joint(joint, q);
        let e = self.arrows.iter_mut().find(|e| e.id == arrow).unwrap();
        let mut tail = e.clone();
        tail.id = new_id;
        tail.a = end;
        tail.cross[0] = joint;
        tail.tunnel[0] = 0;
        tail.hidden = true;
        tail.reset_caption();
        e.invalidate_caption();
        tail.points = clean([q].into_iter().chain(pts[i + 1..].iter().copied()));
        e.b = end;
        e.cross[1] = joint;
        e.tunnel[1] = 0;
        e.points = clean(pts[..=i].iter().copied().chain([q]));
        self.arrows.push(tail);
        Ok(end)
    }

    pub fn move_joint(&mut self, id: Id, point: Point) {
        for arrow in &mut self.arrows {
            let mut moved = false;
            for end in [&mut arrow.a, &mut arrow.b] {
                if matches!(*end,End::Joint(n,_) if n==id) {
                    *end = End::Joint(id, point);
                    moved = true;
                }
            }
            if moved {
                arrow.reroute();
            }
        }
        self.separate_where(true, |a| {
            a.ends()
                .iter()
                .any(|e| matches!(*e, End::Joint(n,_) if n==id))
        });
    }

    /// Reserve a narrow connection strip on edges with interface arrows.
    /// On other sides the original three-unit clearance is sufficient.
    pub(crate) fn block_area(&self) -> Rect {
        use crate::Side::*;
        let mut inset = [3.; 4];
        for a in &self.arrows {
            for e in a.ends() {
                if let End::Border(side, _) = e {
                    inset[side as usize] = crate::model::PORT_INSET + STUB;
                }
            }
        }
        let area = self.area();
        let [left, top, right, bottom] = [Left, Top, Right, Bottom].map(|s| inset[s as usize]);
        Rect::new(
            area.x + left,
            area.y + top,
            area.w - left - right,
            area.h - top - bottom,
        )
    }

    pub fn place(&mut self, id: Id, rect: Rect) {
        let Some(old) = self.block(id).map(|b| b.rect) else {
            return;
        };
        let rect = rect.inside(self.block_area());
        if old != rect {
            let delta = (rect.w == old.w && rect.h == old.h).then(|| rect.min() - old.min());
            self.place_blocks([(id, rect)].into(), delta);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, Notation, Side};
    #[test]
    fn feedback_and_obstacles() {
        let mut p = Page::new(1, Notation::Idef0);
        for (id, x) in [(2, 180.), (3, 400.), (4, 620.)] {
            p.blocks.push(Block::new(id, "Test", Point::new(x, 200.)));
        }
        for (a, b) in [(2, 4), (4, 2), (3, 3), (4, 3)] {
            let pts = route(
                &p,
                End::Block(a, Side::Right, 0.5),
                End::Block(b, Side::Left, 0.5),
            );
            assert!(pts[0].x < pts[1].x && pts[pts.len() - 2].x < pts.last().unwrap().x);
            assert!(
                pts.windows(2)
                    .all(|v| (v[0].x == v[1].x || v[0].y == v[1].y)
                        && p.blocks.iter().all(|b| !crosses(v[0], v[1], b.rect))),
                "{pts:?}"
            );
        }
    }
}
