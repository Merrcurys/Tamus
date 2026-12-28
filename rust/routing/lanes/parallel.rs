//! Ordered channels between facing sides of the same two blocks. If the
//! terminal order agrees and every bend is in the same direction, turning
//! the outermost run last gives crossing-free routes of minimum length.
use super::*;
use crate::Side;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
struct Pair {
    index: usize,
    source: f64,
    target: f64,
    middle: Run,
}

fn arrange(
    page: &Page,
    paths: &[Vec<Point>],
    side: Side,
    group: &mut [Pair],
) -> Option<Vec<Vec<Point>>> {
    let n = group.len();
    if n < 3 {
        return None;
    }
    group.sort_by(|a, b| a.source.total_cmp(&b.source));
    let down = group[0].target > group[0].source;
    if group
        .windows(2)
        .any(|p| p[1].source - p[0].source < EPS || p[1].target - p[0].target < EPS)
        || group.iter().any(|p| (p.target > p.source) != down)
    {
        return None;
    }

    let normal = side.normal();
    let forward = |p: Point| p.x * normal.x + p.y * normal.y;
    let first = &paths[group[0].index];
    let room = forward(first[3]) - forward(first[0]) - 2. * STUB;
    let pitch = PITCH.min(room / (n - 1) as f64);
    if pitch < 1.5 {
        return None;
    }
    let proposed = group
        .iter()
        .enumerate()
        .map(|(i, pair)| {
            let path = &paths[pair.index];
            let k = if down { n - 1 - i } else { i };
            let turn = STUB + (room - pitch * (n - 1) as f64) * 0.5 + k as f64 * pitch;
            let p = path[0] + normal * turn;
            let q = path[3] + normal * (forward(p) - forward(path[3]));
            vec![path[0], p, q, path[3]]
        })
        .collect::<Vec<_>>();
    // Already spaced lines need no individual detours, even when the
    // distance between the ports is less than the usual clearance.
    if group
        .iter()
        .zip(&proposed)
        .all(|(item, path)| *path == paths[item.index])
    {
        return Some(proposed);
    }
    if !group
        .iter()
        .enumerate()
        .any(|(i, a)| group[..i].iter().any(|b| a.middle.intersects(b.middle)))
    {
        return None;
    }

    let mut member = vec![false; paths.len()];
    for item in group.iter() {
        member[item.index] = true;
    }
    let outside = Neighbors::excluding(page, paths, |i, _| member[i]);
    for (item, path) in group.iter().zip(&proposed) {
        let a = &page.arrows[item.index];
        if !outside.free(page, a.ends(), path, &paths[item.index]) {
            return None;
        }
        let before = outside.cost(&paths[item.index]);
        let after = outside.cost(path);
        if after.overlap > before.overlap
            || after.close > before.close
            || after.touches > before.touches
            || after.crossings > before.crossings
        {
            return None;
        }
    }
    Some(proposed)
}

pub(super) fn separate(
    page: &mut Page,
    paths: &mut [Vec<Point>],
    order: &mut Vec<(Id, usize)>,
    changed: &mut [bool],
) {
    let mut groups = BTreeMap::<(Id, Id, Side), Vec<Pair>>::new();
    for &(_, index) in order.iter() {
        let a = &page.arrows[index];
        let [End::Block(src, side, _), End::Block(dst, to, _)] = a.ends() else {
            continue;
        };
        if src == dst || side.normal() + to.normal() != Point::default() {
            continue;
        }
        let [start, b, c, end] = paths[index].as_slice() else {
            continue;
        };
        let transverse = |p: Point| if side.vertical() { p.x } else { p.y };
        let Some(middle) = Run::new(*b, *c) else {
            continue;
        };
        if start.distance(page.pos(a.a)) > EPS
            || end.distance(page.pos(a.b)) > EPS
            || middle.vertical == side.vertical()
            || (transverse(*start) - transverse(*b)).abs() > EPS
            || (transverse(*end) - transverse(*c)).abs() > EPS
        {
            continue;
        }
        groups.entry((src, dst, side)).or_default().push(Pair {
            index,
            source: transverse(*start),
            target: transverse(*end),
            middle,
        });
    }
    let mut settled = vec![false; paths.len()];
    for ((_, _, side), mut group) in groups {
        if let Some(proposed) = arrange(page, paths, side, &mut group) {
            for (p, path) in group.iter().zip(proposed) {
                let i = p.index;
                settled[i] = true;
                if paths[i] != path {
                    let a = &mut page.arrows[i];
                    a.invalidate_caption();
                    a.points.clone_from(&path);
                    paths[i] = path;
                    changed[i] = true;
                }
            }
        }
    }
    order.retain(|&(_, i)| !settled[i]);
}
