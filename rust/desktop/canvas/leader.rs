//! Direct placement of a title callout (Ramus "tilde"). Hit-test only the
//! visible polyline, even if the click lands under a label or a port.
use super::*;

struct Placement {
    id: Id,
    fraction: f64,
    line: [Point; 4],
    label: Rect,
    visible: bool,
    has_leader: bool,
}

fn nearest(
    d: &Page,
    paths: &[ArrowGeometry],
    point: Point,
    tolerance: f64,
    selected: Option<Selection>,
) -> Option<Placement> {
    let (a, g, _, anchor) = d
        .arrows
        .iter()
        .zip(paths)
        .rev()
        .filter_map(|(a, g)| {
            let (_, anchor, distance) = nearest_segment(&g.points, point)?;
            (distance <= tolerance).then_some((a, g, distance, anchor))
        })
        .min_by(|a, b| {
            let priority = |id| selected != Some(Selection::Arrow(id));
            a.2.total_cmp(&b.2)
                .then_with(|| priority(a.0.id).cmp(&priority(b.0.id)))
        })?;
    let fraction = g.leader_position(anchor);
    let (origin, edge) = g.callout_at(fraction)?;
    Some(Placement {
        id: a.id,
        fraction,
        line: tamus::layout::squiggle(origin, edge),
        label: g.label,
        visible: !a.hidden && !a.name.trim().is_empty(),
        has_leader: g.leader.is_some(),
    })
}
impl Editor {
    fn leader_target(&self, q: Point, tolerance: f64) -> Option<Placement> {
        let page = self.doc.page()?;
        let computed;
        let paths = if let Some(paths) = self.canvas.geometry(&self.doc) {
            paths
        } else {
            computed = page.arrow_geometry();
            &computed
        };
        nearest(page, paths, q, tolerance, self.doc.selected())
    }
    pub(super) fn place_leader(&mut self, q: Point, tolerance: f64, remove: bool) {
        let Some(target) = self.leader_target(q, tolerance) else {
            self.notify("Щёлкните на линии стрелки с видимой подписью");
            return;
        };
        let id = target.id;
        self.doc.select(Some(Selection::Arrow(id)));
        if !target.visible {
            self.notify("Сначала задайте и покажите подпись стрелки в свойствах");
            return;
        }
        let Some(a) = self.doc.page().and_then(|d| d.arrow(id)) else {
            return;
        };
        if remove && !target.has_leader {
            return;
        }
        if !remove
            && a.leader
            && (a.leader_at - target.fraction).abs() < 0.000001
            && a.label == Some(target.label)
        {
            return;
        }
        self.edit_page(
            if remove {
                "Убрать выноску"
            } else {
                "Поставить выноску"
            },
            |page| {
                if let Some(a) = page.arrows.iter_mut().find(|a| a.id == id) {
                    // Pin the displayed label even when removing an automatically
                    // generated leader. Otherwise layout would add it back.
                    a.fix_label(target.label, Some(target.fraction));
                    if remove {
                        a.leader = false;
                        a.leader_at = 0.;
                    }
                }
            },
        );
    }
    pub(super) fn leader_preview(&self, p: &Painter, t: Transform, q: Point) {
        let Some(target) = self.leader_target(q, t.threshold()) else {
            return;
        };
        let remove = p.ctx().input(|i| i.modifiers.shift);
        let color = if !target.visible || remove && !target.has_leader {
            palette().muted
        } else if remove {
            palette().danger
        } else {
            palette().accent
        };
        let pen = Stroke::new(1.7_f32, color);
        if target.visible {
            if !remove {
                t.path(p, target.line.to_vec(), pen);
            }
            p.rect_stroke(
                t.rect(target.label).expand(1.5),
                2.,
                pen,
                StrokeKind::Outside,
            );
        }
        p.circle(t.point(target.line[0]), 4., palette().paper, pen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hit_after_a_bend_is_a_fraction_of_the_entire_path_and_keeps_selected_crossing() {
        let mut p = Project::demo();
        let root = p.models[0].root;
        let d = p.page_mut(root).unwrap();
        d.arrows.truncate(2);
        let id = d.arrows[0].id;
        let other = d.arrows[1].id;
        let mut paths = d.arrow_geometry();
        paths[0].points = vec![
            Point::new(1., 10.),
            Point::new(51., 10.),
            Point::new(51., 110.),
            Point::new(101., 110.),
        ];
        paths[1].points = vec![Point::new(1., 60.), Point::new(101., 60.)];
        let at = Point::new(51., 60.);
        let first = nearest(d, &paths, at, 2., Some(Selection::Arrow(id))).unwrap();
        assert_eq!(first.id, id);
        assert_eq!(first.fraction, 0.5);
        assert_eq!(first.line[0], at);
        assert_eq!(nearest(d, &paths, at, 2., None).unwrap().id, other);
        assert!(nearest(d, &paths, Point::new(57., 70.), 2., None).is_none());
        let next = nearest(d, &paths, Point::new(77., 111.), 2., None).unwrap();
        assert_eq!(next.line[0], Point::new(77., 110.));
        assert_eq!(next.fraction, 176. / 200.);
    }
    #[test]
    fn no_leader_on_blank_line_or_hidden_text() {
        let mut app = Editor::new(Preferences::default());
        let mut p = Project::demo();
        let d = p.page_mut(p.models[0].root).unwrap();
        d.arrows[0].hidden = true;
        d.arrows[1].name.clear();
        let paths = d.arrow_geometry();
        app.doc = Session::new(p, true);
        for g in &paths[..2] {
            let at = (g.points[0] + g.points[1]) * 0.5;
            app.place_leader(at, 2., false);
            assert_eq!(app.doc.selected(), Some(Selection::Arrow(g.id)));
            assert!(!app.doc.dirty() && !app.doc.undo());
        }
    }
}
