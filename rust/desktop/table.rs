//! Render only visible cells. Keep row labels and column headings anchored
//! while the remaining grid scrolls in two directions.
use super::*;
use egui::{Align, Layout, ScrollArea, UiBuilder};
use std::sync::Arc;
use tamus::{Database, Row, tabular::MatrixAxes};

const STEP: f32 = 30.;
type Items = Arc<Vec<(Id, usize)>>;

pub(super) struct Rows {
    revision: u64,
    qualifier: Id,
    nested: Option<(Id, Id)>,
    all: Items,
    visible: Items,
    matched: String,
}
impl Rows {
    pub(super) fn matches(db: &Database, columns: &[&Row], id: Id, needle: &str) -> bool {
        needle.is_empty()
            || columns.iter().any(|c| {
                db.display_cell(id, c.attr())
                    .to_lowercase()
                    .contains(needle)
            })
    }
    pub(super) fn get(
        cache: &mut Option<Self>,
        db: &Database,
        revision: u64,
        qualifier: Id,
        nested: Option<(Id, Id)>,
        filter: &str,
        columns: &[&Row],
    ) -> Items {
        if cache
            .as_ref()
            .is_none_or(|r| (r.revision, r.qualifier, r.nested) != (revision, qualifier, nested))
        {
            let all = Arc::new(nested.map_or_else(
                || db.item_tree(qualifier),
                |(id, a)| db.table_rows(id, a).into_iter().map(|n| (n, 0)).collect(),
            ));
            *cache = Some(Self {
                revision,
                qualifier,
                nested,
                visible: all.clone(),
                all,
                matched: String::new(),
            });
        }
        let state = cache.as_mut().unwrap();
        let needle = filter.trim().to_lowercase();
        if state.matched != needle {
            state.visible = if needle.is_empty() {
                state.all.clone()
            } else {
                // Appending text can only narrow the previous result.
                let source = if needle.starts_with(&state.matched) {
                    &state.visible
                } else {
                    &state.all
                };
                Arc::new(
                    source
                        .iter()
                        .copied()
                        .filter(|(id, _)| Self::matches(db, columns, *id, &needle))
                        .collect(),
                )
            };
            state.matched = needle;
        }
        state.visible.clone()
    }
}

pub(super) struct Projection {
    pub axes: MatrixAxes,
    pub revision: u64,
    pub attribute: Id,
    pub rows: Vec<(Id, usize)>,
    pub columns: Vec<(Id, usize)>,
    pub links: Vec<((Id, Id), String)>,
}
impl Projection {
    pub(super) fn get<'a>(
        cache: &'a mut Option<Self>,
        db: &Database,
        revision: u64,
        a: Id,
        groups: (Id, Id),
        axes: MatrixAxes,
    ) -> &'a Self {
        if cache
            .as_ref()
            .is_none_or(|r| (r.revision, r.attribute, r.axes) != (revision, a, axes))
        {
            let (left, right) = axes.orient(groups);
            let links = db
                .rows("element_lists")
                .iter()
                .filter(|r| r.live() && r.attr() == a)
                .map(|r| {
                    (
                        axes.orient((r.id("ELEMENT1_ID"), r.id("ELEMENT2_ID"))),
                        r.get("CONNECTION_TYPE").to_owned(),
                    )
                })
                .collect::<std::collections::BTreeMap<_, _>>()
                .into_iter()
                .collect();
            *cache = Some(Self {
                revision,
                attribute: a,
                axes,
                rows: db.item_tree(left),
                columns: db.item_tree(right),
                links,
            });
        }
        cache.as_ref().unwrap()
    }
    pub(super) fn value(&self, x: Id, y: Id) -> Option<&str> {
        self.links
            .binary_search_by_key(&(x, y), |(key, _)| *key)
            .ok()
            .map(|i| self.links[i].1.as_str())
    }
}

/// Zero is the column header. Pinned labels are rendered once, in distinct
/// clipping regions to prevent click-through on partially visible cells.
pub(super) fn grid(
    ui: &mut Ui,
    scroll: ScrollArea,
    widths: &[f32],
    pinned: usize,
    count: usize,
    show: impl FnMut(&mut Ui, usize, usize, f32),
) {
    grid_offset(ui, scroll, widths, pinned, count, show);
}
pub(super) fn grid_offset(
    ui: &mut Ui,
    scroll: ScrollArea,
    widths: &[f32],
    pinned: usize,
    count: usize,
    mut show: impl FnMut(&mut Ui, usize, usize, f32),
) -> Vec2 {
    let mut edges = Vec::with_capacity(widths.len() + 1);
    let mut total = 0.;
    edges.push(total);
    for w in widths {
        total += w;
        edges.push(total);
    }
    scroll
        .show_viewport(ui, |ui, viewport| {
            let origin = ui.max_rect().min;
            ui.set_min_size(vec2(total, STEP * (count + 1) as f32));
            let clip = ui
                .clip_rect()
                .intersect(viewport.translate(origin.to_vec2()));
            let mut pinned = pinned.min(widths.len());
            while pinned > 0 && edges[pinned] + 95. > viewport.width() {
                pinned -= 1;
            }
            let first = edges
                .partition_point(|v| *v <= viewport.min.x + edges[pinned])
                .saturating_sub(1)
                .max(pinned);
            let last = edges
                .partition_point(|v| *v < viewport.max.x)
                .min(widths.len());
            let start = (viewport.min.y / STEP).floor().max(0.) as usize + 1;
            let end = ((viewport.max.y / STEP).ceil() as usize).min(count + 1);
            for row in (start..end).chain([0]) {
                for col in (first..last).chain(0..pinned) {
                    let x = if col < pinned {
                        viewport.min.x + edges[col]
                    } else {
                        edges[col]
                    };
                    let y = if row == 0 {
                        viewport.min.y
                    } else {
                        row as f32 * STEP
                    };
                    let rect =
                        egui::Rect::from_min_size(origin + vec2(x, y), vec2(widths[col], STEP));
                    let mut visible = clip;
                    if col >= pinned {
                        visible.min.x =
                            visible.min.x.max(origin.x + viewport.min.x + edges[pinned]);
                    }
                    if row > 0 {
                        visible.min.y = visible.min.y.max(origin.y + viewport.min.y + STEP);
                    }
                    if !visible.intersect(rect).is_positive() {
                        continue;
                    }
                    let mut child = ui.new_child(
                        UiBuilder::new()
                            .id_salt((row, col))
                            .max_rect(rect)
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    child.set_clip_rect(visible);
                    show(&mut child, row, col, widths[col]);
                }
            }
        })
        .state
        .offset
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput};
    #[test]
    fn large_grid_only_builds_visible_cells_and_anchors_labels_when_scrolled() {
        let ctx = Context::default();
        let mut drawn = vec![];
        let mut clicks = vec![];
        let mut frame = |events: Vec<Event>| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(640., 360.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        drawn.clear();
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        let scroll = ScrollArea::both().scroll_offset(vec2(5003., 3607.));
                        let start = ui.available_rect_before_wrap().min;
                        grid(ui, scroll, &vec![100.; 1500], 1, 10000, |ui, i, j, w| {
                            let (rect, response) =
                                ui.allocate_exact_size(vec2(w, STEP), egui::Sense::click());
                            drawn.push((i, j, rect.min - start));
                            if response.clicked() {
                                clicks.push((i, j));
                            }
                        });
                    });
                },
            );
        };
        frame(vec![]);
        frame(vec![]);
        for pressed in [true, false] {
            let pos = pos2(32., 22.);
            frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        assert_eq!(clicks, vec![(0, 0)]);
        assert!(
            drawn.len() < 130,
            "Скрытые строки или колонки вызвали отрисовку"
        );
        assert!(drawn.contains(&(0, 0, Vec2::ZERO)));
        assert!(drawn.iter().any(|&(r, c, p)| r == 0 && c > 50 && p.y == 0.));
        assert!(
            drawn
                .iter()
                .any(|&(r, c, p)| r > 120 && c == 0 && p.x == 0.)
        );
        assert!(drawn.iter().any(|&(r, c, _)| r > 120 && c > 50));
    }
    #[test]
    fn narrowing_and_clearing_filter_preserves_order_and_changes_invalidate_cache() {
        let mut p = Project::empty();
        let q = p.add_catalog("Отделы").unwrap();
        let x = p.add_item(q, -1, "Торговля").unwrap();
        let y = p.add_item(q, -1, "Транспорт").unwrap();
        let mut cache = None;
        let mut get = |p: &Project, revision, filter: &str| {
            Rows::get(
                &mut cache,
                &p.db,
                revision,
                q,
                None,
                filter,
                &p.db.columns(q),
            )
        };
        let original = get(&p, 0, "");
        assert_eq!(get(&p, 0, "Т").len(), 2);
        let short = get(&p, 0, "тОр");
        assert_eq!(short.as_slice(), [(x, 0)]);
        assert!(Arc::ptr_eq(&short, &get(&p, 0, "ТОР")));
        assert!(Arc::ptr_eq(&original, &get(&p, 0, "")));
        let attr = p.db.columns(q)[0].attr();
        p.db.set_cell(y, attr, "Торговый центр").unwrap();
        assert_eq!(get(&p, 1, "тор").len(), 2);
    }
}
