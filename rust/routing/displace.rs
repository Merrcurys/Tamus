//! Translate a selection in one pass so that order never affects the wires.
//! A branch is internal when every terminal in its connected junction graph
//! belongs to a moving block. Border and free ends stay anchored to the sheet.
use super::{EPS, GAP, crosses};
use crate::{Block, End, Id, Page, Point, Rect};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Junction {
    pos: Point,
    adjacent: Vec<Id>,
    moving: bool,
    anchored: bool,
}

fn components(page: &Page, blocks: &BTreeMap<Id, Rect>) -> BTreeMap<Id, Junction> {
    let mut nodes = BTreeMap::<Id, Junction>::new();
    for a in &page.arrows {
        for (port, other) in [(a.a, a.b), (a.b, a.a)] {
            if let End::Joint(id, pos) = port {
                let node = nodes.entry(id).or_default();
                node.pos = pos;
                match other {
                    End::Joint(next, _) => node.adjacent.push(next),
                    End::Block(n, ..) if blocks.contains_key(&n) => node.moving = true,
                    _ => node.anchored = true,
                }
            }
        }
    }
    nodes
}

fn carried(nodes: &BTreeMap<Id, Junction>) -> BTreeSet<Id> {
    let mut seen = BTreeSet::new();
    let mut moving = BTreeSet::new();
    for &id in nodes.keys() {
        if !seen.insert(id) {
            continue;
        }
        let mut group = vec![id];
        let (mut attached, mut anchored) = (false, false);
        let mut i = 0;
        while let Some(&j) = group.get(i) {
            let item = &nodes[&j];
            attached |= item.moving;
            anchored |= item.anchored;
            group.extend(item.adjacent.iter().copied().filter(|n| seen.insert(*n)));
            i += 1;
        }
        if attached && !anchored {
            moving.extend(group);
        }
    }
    moving
}

fn free_joint(
    p: Point,
    area: Rect,
    blocks: &[Block],
    occupied: impl Fn(Point) -> bool,
) -> Option<Point> {
    // A stationary branch only moves if a block would cover its junction.
    // Prefer a perpendicular escape. Corners also work between nearby blocks.
    let inside =
        |q: Point| area.contains(q) && !blocks.iter().any(|b| b.rect.contains(q)) && !occupied(q);
    let at = Point::new(
        p.x.clamp(area.x, area.max().x),
        p.y.clamp(area.y, area.max().y),
    );
    if inside(at) {
        return Some(at);
    }
    for gap in [GAP, 1.] {
        let best = blocks
            .iter()
            .flat_map(|b| {
                let r = b.rect.expand(gap);
                let (l, t, u, v) = (r.x, r.y, r.max().x, r.max().y);
                [
                    Point::new(l, at.y),
                    Point::new(u, at.y),
                    Point::new(at.x, t),
                    Point::new(at.x, v),
                    Point::new(l, t),
                    Point::new(u, t),
                    Point::new(l, v),
                    Point::new(u, v),
                ]
            })
            .filter(|&q| inside(q))
            .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)));
        if best.is_some() {
            return best;
        }
    }
    None
}

fn junctions(page: &Page, moved: &BTreeMap<Id, Rect>, delta: Option<Point>) -> BTreeMap<Id, Point> {
    let nodes = components(page, moved);
    if nodes.is_empty() {
        return BTreeMap::new();
    }
    let internal = carried(&nodes);
    let mut positions = BTreeMap::new();
    let area = page.area().expand(-1.);
    for (&id, node) in &nodes {
        let translating = delta.is_some() && internal.contains(&id);
        if !translating && !moved.values().any(|r| r.contains(node.pos)) {
            continue;
        }
        let target = if translating {
            node.pos + delta.unwrap_or_default()
        } else {
            node.pos
        };
        let taken = |p: Point| {
            nodes.iter().any(|(&n, other)| {
                if n == id {
                    return false;
                }
                let origin = if internal.contains(&n) {
                    other.pos + delta.unwrap_or_default()
                } else {
                    other.pos
                };
                let q = positions.get(&n).copied().unwrap_or(origin);
                (p.x - q.x).abs() < 0.1 && (p.y - q.y).abs() < 0.1
            })
        };
        if let Some(q) = free_joint(target, area, &page.blocks, taken)
            && q != node.pos
        {
            positions.insert(id, q);
        }
    }
    positions
}

impl Page {
    pub(crate) fn pasted_junction(&self, point: Point) -> Point {
        free_joint(point, self.area().expand(-1.), &self.blocks, |p| {
            self.arrows
                .iter()
                .flat_map(crate::Arrow::ends)
                .any(|e| matches!(e,End::Joint(_,q) if p.distance(q)<0.1))
        })
        .unwrap_or(point)
    }

    /// All rectangles are final before obstacle checks. When both ends have
    /// the same displacement, saved orthogonal bends can travel with them.
    pub(crate) fn place_blocks(&mut self, moved: BTreeMap<Id, Rect>, delta: Option<Point>) {
        if moved.is_empty() {
            return;
        }
        for block in &mut self.blocks {
            if let Some(rect) = moved.get(&block.id) {
                block.rect = *rect;
            }
        }
        let joints = junctions(self, &moved, delta);
        let area = self.area();
        let mut changed = BTreeSet::new();
        for e in &mut self.arrows {
            let mut attached = false;
            let mut rigid = delta.is_some();
            for port in [&mut e.a, &mut e.b] {
                match *port {
                    End::Block(n, ..) if moved.contains_key(&n) => attached = true,
                    End::Joint(n, p) if joints.contains_key(&n) => {
                        let q = joints[&n];
                        *port = End::Joint(n, q);
                        attached = true;
                        rigid &= delta.is_some_and(|d| q.distance(p + d) < EPS);
                    }
                    _ => rigid = false,
                }
            }
            if attached {
                e.invalidate_caption();
                if rigid {
                    e.translate_bends(delta.unwrap_or_default(), area, &self.blocks);
                } else {
                    e.points.clear();
                }
                if e.points.is_empty() {
                    changed.insert(e.id);
                }
            } else if e
                .points
                .windows(2)
                .any(|p| moved.values().any(|r| crosses(p[0], p[1], *r)))
            {
                e.reroute();
                changed.insert(e.id);
            } else if e
                .label
                .is_some_and(|r| moved.values().any(|b| r.overlaps(*b)))
            {
                e.invalidate_caption();
            }
        }
        if !changed.is_empty() {
            self.separate_where(true, |a| changed.contains(&a.id));
        }
    }
}

impl crate::Arrow {
    pub(crate) fn translate_bends(&mut self, delta: Point, area: Rect, blocks: &[Block]) {
        for point in &mut self.points {
            *point = *point + delta;
        }
        if self.points.len() < 2
            || !self.points.iter().all(|&p| area.contains(p))
            || self.points.windows(2).any(|p| {
                ((p[0].x - p[1].x).abs() >= EPS && (p[0].y - p[1].y).abs() >= EPS)
                    || blocks.iter().any(|b| crosses(p[0], p[1], b.rect))
            })
        {
            self.points.clear();
        }
    }
}
