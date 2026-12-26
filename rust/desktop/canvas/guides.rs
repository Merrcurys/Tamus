//! Match edges and centres in screen space. The same choice drives both the
//! transient routing pass and the edit committed on release.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Match {
    offset: f64,
    reference: Option<Id>,
    slot: usize,
    distance: f64,
    separation: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Guides {
    block: Option<Id>,
    axes: [Option<Match>; 2],
}

fn anchors(r: Rect, axis: usize) -> [f64; 3] {
    if axis == 0 {
        [r.x, r.center().x, r.max().x]
    } else {
        [r.y, r.center().y, r.max().y]
    }
}

pub(super) fn adjust(
    doc: &Session,
    hit: Hit,
    raw: Point,
    scale: f32,
    prefs: &Preferences,
    free: bool,
) -> (Point, Guides) {
    let mut hints = Guides::default();
    if free {
        return (raw, hints);
    }
    let mut delta = if prefs.snap { raw.grid(5.) } else { raw };
    let (id, resize) = match hit {
        Hit::Move(Selection::Block(id)) => (id, false),
        Hit::Resize(Selection::Block(id)) => (id, true),
        _ => return (delta, hints),
    };
    if !prefs.guides {
        return (delta, hints);
    }
    let Some(d) = doc.page() else {
        return (delta, hints);
    };
    let Some(b) = d.block(id) else {
        return (delta, hints);
    };
    hints.block = Some(id);
    let scale = f64::from(scale);
    let threshold = (5. / scale).min(8.);
    let targets = d
        .blocks
        .iter()
        .filter(|v| v.id != id && (resize || !doc.selection().contains(&Selection::Block(v.id))))
        .map(|v| (Some(v.id), v.rect))
        .chain(std::iter::once((None, d.area())));
    for (reference, r) in targets {
        let separation = if reference.is_some() {
            r.center().distance(b.rect.center() + raw)
        } else {
            f64::INFINITY
        };
        for (axis, travel) in [raw.x, raw.y].into_iter().enumerate() {
            let from = anchors(b.rect, axis);
            let to = anchors(r, axis);
            let slots: &[usize] = if resize {
                if reference.is_none() {
                    continue;
                }
                &[2]
            } else if reference.is_some() {
                &[1, 0, 2]
            } else {
                &[1]
            };
            for &slot in slots {
                let offset = to[slot] - from[slot];
                let distance = (travel - offset).abs();
                // Do not move an untouched axis toward a nearby object.
                if distance > threshold || (travel.abs() * scale < 1.6 && offset.abs() > 1e-7) {
                    continue;
                }
                let candidate = Match {
                    offset,
                    reference,
                    slot,
                    distance,
                    separation,
                };
                if hints.axes[axis].is_none_or(|old| {
                    distance < old.distance - 1e-7
                        || ((distance - old.distance).abs() < 1e-7 && separation < old.separation)
                }) {
                    hints.axes[axis] = Some(candidate);
                }
            }
        }
    }
    if let Some(m) = hints.axes[0] {
        delta.x = m.offset
    }
    if let Some(m) = hints.axes[1] {
        delta.y = m.offset
    }
    (delta, hints)
}

impl Guides {
    pub(super) fn paint(self, painter: &Painter, t: Transform, d: &Page) {
        let Some(block) = self.block.and_then(|id| d.block(id)) else {
            return;
        };
        let color = palette().purple;
        let pen = Stroke::new(1.25_f32, color);
        for (axis, m) in self.axes.iter().enumerate() {
            let Some(m) = m else { continue };
            let other = m
                .reference
                .and_then(|n| d.block(n))
                .map_or_else(|| d.area(), |b| b.rect);
            let at = anchors(other, axis)[m.slot];
            // A companion in a multi-selection may have reached the border.
            if (anchors(block.rect, axis)[m.slot] - at).abs() > 1e-5 {
                continue;
            }
            let a = anchors(block.rect, 1 - axis);
            let b = anchors(other, 1 - axis);
            let place = |v| {
                if axis == 0 {
                    t.point(Point::new(at, v))
                } else {
                    t.point(Point::new(v, at))
                }
            };
            let p = place(a[0].min(b[0]));
            let q = place(a[2].max(b[2]));
            let tick = if axis == 0 {
                vec2(3.2, 0.)
            } else {
                vec2(0., 3.2)
            };
            // Break the line at block interiors so names stay legible.
            let mut covered = d
                .blocks
                .iter()
                .filter_map(|b| {
                    let v = anchors(b.rect, axis);
                    (v[0] < at && v[2] > at).then(|| anchors(b.rect, 1 - axis))
                })
                .collect::<Vec<_>>();
            covered.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]));
            let pad = 6. / f64::from(t.scale);
            let mut cursor = a[0].min(b[0]) - pad;
            let end = a[2].max(b[2]) + pad;
            let draw = |from: f64, to: f64| {
                if to > from {
                    painter.extend(egui::Shape::dashed_line(
                        &[place(from), place(to)],
                        pen,
                        6.,
                        3.5,
                    ));
                }
            };
            for v in covered {
                draw(cursor, v[0].min(end));
                cursor = cursor.max(v[2]);
                if cursor >= end {
                    break;
                }
            }
            draw(cursor, end);
            for pt in [p, q] {
                painter.line_segment([pt - tick, pt + tick], pen);
            }
        }
    }
}

/// During a gesture, highlight only overlaps affected by the moving blocks.
/// This feedback is transient and independent of the stored diagnostics.
pub(super) fn overlaps(p: &Painter, t: Transform, original: &Page, preview: &Page) {
    let mut conflict = false;
    for (i, (before, b)) in original.blocks.iter().zip(&preview.blocks).enumerate() {
        if before.rect == b.rect {
            continue;
        }
        for (j, other) in preview.blocks.iter().enumerate() {
            if i == j
                || (j < i && original.blocks[j].rect != other.rect)
                || !other.rect.overlaps(b.rect)
            {
                continue;
            }
            let intersection = t.rect(b.rect).intersect(t.rect(other.rect));
            let ink = palette().danger;
            p.rect(
                intersection,
                1.,
                ink.gamma_multiply(0.19),
                Stroke::new(1.6_f32, ink),
                StrokeKind::Inside,
            );
            conflict = true;
        }
    }
    if conflict {
        let bounds = p.clip_rect();
        let text = "Блоки перекрываются    ·    Esc — отменить";
        let ink = palette().danger;
        let galley = p.layout_no_wrap(text.into(), bold_font(13.), ink);
        let size = galley.size() + vec2(24., 12.);
        let at = bounds.center_bottom() - vec2(0., size.y * 0.5 + 11.);
        let box_ = Screen::from_center_size(at, size);
        if bounds.contains_rect(box_) {
            p.rect(
                box_,
                6.,
                palette().paper,
                Stroke::new(1_f32, ink),
                StrokeKind::Inside,
            );
            p.galley(at - galley.size() * 0.5, galley, ink);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (Session, Id, Id) {
        let mut p = Project::new("Колонки", Notation::Idef0);
        let page = p.models[0].root;
        let a = p
            .add_block(page, Point::new(167., 94.), "Этап 1", 3)
            .unwrap();
        let b = p
            .add_block(page, Point::new(549., 311.), "Этап 2", 3)
            .unwrap();
        let mut d = Session::new(p, true);
        d.select(Some(Selection::Block(a)));
        (d, a, b)
    }
    #[test]
    fn centre_wins_over_grid_with_a_fixed_screen_threshold_and_alt_bypasses_both() {
        let (d, a, b) = setup();
        let hit = Hit::Move(Selection::Block(a));
        let raw = Point::new(378.2, 36.1);
        let mut prefs = Preferences::default();
        let (delta, guides) = adjust(&d, hit, raw, 1., &prefs, false);
        assert_eq!(delta, Point::new(382., 35.));
        assert_eq!(guides.axes[0].unwrap().reference, Some(b));
        assert_eq!(guides.axes[0].unwrap().slot, 1);
        assert!(guides.axes[1].is_none());
        let (zoomed, hints) = adjust(&d, hit, raw, 2., &prefs, false);
        assert_eq!(zoomed, raw.grid(5.));
        assert!(hints.axes[0].is_none());
        assert_eq!(
            adjust(&d, hit, raw, 1., &prefs, true),
            (raw, Guides::default())
        );
        prefs.guides = false;
        assert_eq!(
            adjust(&d, hit, raw, 1., &prefs, false),
            (raw.grid(5.), Guides::default())
        );
    }

    #[test]
    fn sheet_centre_is_a_target_but_other_selected_blocks_are_not() {
        let (mut d, a, b) = setup();
        d.select_many(vec![Selection::Block(a), Selection::Block(b)]);
        let hit = Hit::Move(Selection::Block(a));
        let prefs = Preferences {
            snap: false,
            ..Default::default()
        };
        let raw = Point::new(378., 125.);
        let (delta, m) = adjust(&d, hit, raw, 1., &prefs, false);
        assert!(m.axes[0].is_none());
        assert_eq!(delta.x, raw.x);
        assert_eq!(delta.y, 128.);
        assert_eq!(m.axes[1].unwrap().reference, None);
    }

    #[test]
    fn different_widths_can_share_an_edge_and_resize_uses_the_moving_corner() {
        let (mut d, a, _) = setup();
        let id = d.page_id();
        d.edit("Ширина", |p| {
            p.page_mut(id).unwrap().blocks[1].rect.w += 40.;
            Ok(())
        })
        .unwrap();
        let prefs = Preferences::default();
        let raw = Point::new(379., 34.);
        let (delta, guides) = adjust(&d, Hit::Move(Selection::Block(a)), raw, 1., &prefs, false);
        assert_eq!(delta.x, 382.);
        assert_eq!(guides.axes[0].unwrap().slot, 0);
        let (delta, guides) = adjust(
            &d,
            Hit::Resize(Selection::Block(a)),
            Point::new(425., 42.),
            1.,
            &prefs,
            false,
        );
        assert_eq!(delta.x, 422.);
        assert_eq!(guides.axes[0].unwrap().slot, 2);
    }

    #[test]
    fn preview_matches_mouse_up_and_does_not_change_hit_testing_of_endpoints() {
        let (doc, a, _) = setup();
        let mut app = Editor::new(Preferences::default());
        app.doc = doc;
        let sheet = app.doc.page().unwrap().clone();
        let start = sheet.block(a).unwrap().rect.center();
        let hit = Hit::Move(Selection::Block(a));
        let cursor = start + Point::new(378., 35.);
        let t = Transform {
            sheet: Screen::from_min_size(Pos2::ZERO, vec2(800., 555.)),
            scale: 1.,
        };
        app.canvas.gesture = Some(Gesture::Drag(hit, start));
        app.canvas.cursor = Some(cursor);
        let (motion, guides) = app.canvas.motion(&app.doc, &app.prefs, false).unwrap();
        let preview = motion.apply(&sheet);
        assert!(guides.axes[0].is_some());
        assert_eq!(preview.blocks[0].rect.center().x, 549.);
        assert_eq!(app.doc.page().unwrap(), &sheet);
        app.finish_drag(hit, start, cursor, t, false);
        assert_eq!(app.doc.page().unwrap(), &preview);
        assert!(app.doc.undo() && !app.doc.dirty());
        let (delta, guides) = adjust(
            &app.doc,
            Hit::End(7, 0),
            cursor - start,
            1.,
            &app.prefs,
            false,
        );
        assert_eq!(delta, (cursor - start).grid(5.));
        assert_eq!(guides, Guides::default());
    }
}
