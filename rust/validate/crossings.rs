//! Strict DFD crossings (ГОСТ 19.701-90, §4.2.2). Report the vertical
//! arrow once, even when it passes through an entire bundle of flows.
use crate::{Id, Point};
use std::collections::{BTreeMap, BTreeSet};

const EPS: f64 = 0.01;

struct Horizontal {
    id: Id,
    y: f64,
    left: f64,
    right: f64,
}

enum Event {
    Enter(usize),
    Leave(usize),
    Vertical(Id, f64, f64),
}

/// Sweep in x. Each horizontal has its own y rank, even for coincident
/// lines. Index changes of owner to skip any number of self-crossings in
/// one lookup. Inserting or removing a rank only affects it and its successor.
#[derive(Default)]
struct Active {
    ranks: BTreeSet<usize>,
    runs: BTreeSet<usize>,
}

impl Active {
    fn update(&mut self, rank: usize, enter: bool, rows: &[Horizontal]) {
        if enter {
            self.ranks.insert(rank);
        } else {
            self.ranks.remove(&rank);
            self.runs.remove(&rank);
        }
        let mut previous = self.ranks.range(..rank).next_back().map(|&i| rows[i].id);
        for &i in self.ranks.range(rank..).take(2) {
            if previous == Some(rows[i].id) {
                self.runs.remove(&i);
            } else {
                self.runs.insert(i);
            }
            previous = Some(rows[i].id);
        }
    }

    fn first_other(&self, id: Id, top: f64, bottom: f64, rows: &[Horizontal]) -> Option<f64> {
        let start = rows.partition_point(|row| row.y <= top);
        let end = rows.partition_point(|row| row.y < bottom);
        let &first = self.ranks.range(start..end).next()?;
        if rows[first].id != id {
            return Some(rows[first].y);
        }
        self.runs.range(first + 1..end).next().map(|&i| rows[i].y)
    }
}

pub(super) fn crossings(routes: &[(Id, Vec<Point>)]) -> BTreeMap<Id, Point> {
    let mut rows = Vec::new();
    let mut events = Vec::new();
    for (id, route) in routes {
        for segment in route.windows(2) {
            let (a, b) = (segment[0], segment[1]);
            if ![a.x, a.y, b.x, b.y].iter().all(|v| v.is_finite()) {
                continue;
            }
            if (a.y - b.y).abs() <= EPS {
                let left = a.x.min(b.x) + EPS;
                let right = a.x.max(b.x) - EPS;
                if left < right {
                    rows.push(Horizontal {
                        id: *id,
                        y: a.y.midpoint(b.y),
                        left,
                        right,
                    });
                }
            } else if (a.x - b.x).abs() <= EPS {
                let top = a.y.min(b.y) + EPS;
                let bottom = a.y.max(b.y) - EPS;
                if top < bottom {
                    events.push((a.x.midpoint(b.x), Event::Vertical(*id, top, bottom)));
                }
            }
        }
    }
    rows.sort_unstable_by(|a, b| a.y.total_cmp(&b.y));
    for (i, row) in rows.iter().enumerate() {
        events.push((row.left, Event::Enter(i)));
        events.push((row.right, Event::Leave(i)));
    }
    // Both endpoints are open. At equal x, remove before probing, add after.
    let order = |event: &Event| match event {
        Event::Leave(_) => 0,
        Event::Vertical(..) => 1,
        Event::Enter(_) => 2,
    };
    events.sort_by(|(x, a), (y, b)| {
        if x == y {
            order(a).cmp(&order(b))
        } else {
            x.total_cmp(y)
        }
    });
    let mut active = Active::default();
    let mut hits = BTreeMap::new();
    for (x, event) in events {
        match event {
            Event::Enter(i) => active.update(i, true, &rows),
            Event::Leave(i) => active.update(i, false, &rows),
            Event::Vertical(id, top, bottom) => {
                if let Some(y) = active.first_other(id, top, bottom, &rows) {
                    hits.entry(id).or_insert(Point::new(x, y));
                }
            }
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(id: Id, points: &[(f64, f64)]) -> (Id, Vec<Point>) {
        (id, points.iter().map(|&(x, y)| Point::new(x, y)).collect())
    }

    #[test]
    fn reversed_routes_report_one_crossing_per_vertical_arrow() {
        let hits = crossings(&[
            path(1, &[(10., 4.), (0., 4.)]),
            path(2, &[(0., 6.), (10., 6.)]),
            path(3, &[(5., 8.), (5., 0.)]),
            path(4, &[(7., 0.), (7., 8.)]),
        ]);
        assert_eq!(
            hits,
            BTreeMap::from([(3, Point::new(5., 4.)), (4, Point::new(7., 4.))])
        );
    }

    #[test]
    fn ignore_touches_bends_joints_overlaps_and_diagonals() {
        let hits = crossings(&[
            path(1, &[(0., 0.), (10., 0.)]),
            path(2, &[(1., 0.), (9., 0.)]),
            path(3, &[(0., -2.), (0., 0.), (0., 2.)]),
            path(4, &[(3., -2.), (3., 0.), (4., 0.)]),
            path(5, &[(6., 0.), (6., 2.)]),
            path(6, &[(7., -2.), (8., 2.)]),
            path(7, &[(10., -2.), (10., 2.)]),
        ]);
        assert!(hits.is_empty());
    }

    #[test]
    fn endpoint_tolerance_applies_to_both_axes() {
        let hits = crossings(&[
            path(1, &[(0., 0.), (10., 0.)]),
            path(2, &[(EPS, -1.), (EPS, 1.)]),
            path(3, &[(5., -EPS), (5., 1.)]),
            path(4, &[(2. * EPS, -2. * EPS), (2. * EPS, 1.)]),
        ]);
        assert_eq!(hits, BTreeMap::from([(4, Point::new(2. * EPS, 0.))]));
    }

    #[test]
    fn skip_own_segments_but_keep_other_flows_in_the_same_bundle() {
        let looping = path(
            1,
            &[
                (0., 2.),
                (10., 2.),
                (10., 4.),
                (0., 4.),
                (0., 6.),
                (5., 6.),
                (5., 0.),
            ],
        );
        let short = path(2, &[(2., 3.), (4., 3.)]);
        assert!(crossings(&[looping.clone(), short]).is_empty());
        let hits = crossings(&[looping, path(2, &[(2., 4.), (8., 4.)])]);
        assert_eq!(hits, BTreeMap::from([(1, Point::new(5., 4.))]));
    }
}
