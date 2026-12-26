//! Atomic actions shared by the desktop and non-graphical clients. A failed
//! gesture (e.g. creating a branch and then cancelling the connection) must
//! leave the model, including its ID allocator, intact.
use crate::{Arrow, Block, End, Id, Page, Point, Project, Rect, model::Note};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Block(Id),
    Arrow(Id),
    Note(usize),
}
impl Selection {
    pub fn all(sheet: &Page) -> Vec<Self> {
        sheet
            .blocks
            .iter()
            .map(|b| Self::Block(b.id))
            .chain(sheet.arrows.iter().map(|a| Self::Arrow(a.id)))
            .chain((0..sheet.notes.len()).map(Self::Note))
            .collect()
    }
    pub fn bounds(self, page: &Page) -> Option<Rect> {
        self.bounds_in(page, None)
    }
    pub fn bounds_in(
        self,
        page: &Page,
        geometry: Option<&[crate::layout::ArrowGeometry]>,
    ) -> Option<Rect> {
        match self {
            Self::Block(id) => Some(page.block(id)?.rect),
            Self::Note(i) => Some(page.notes.get(i)?.rect),
            Self::Arrow(id) => {
                let a = page.arrow(id)?;
                if let Some(label) = a.label {
                    return Some(label);
                }
                let computed;
                let layout = if let Some(layout) = geometry {
                    layout
                } else {
                    computed = page.arrow_geometry();
                    &computed
                };
                layout
                    .iter()
                    .find(|line| line.id == id)
                    .map(|line| line.label)
            }
        }
    }
}

/// One displacement shared by the preview, the committed edit and keyboard
/// movement. Clamp the whole selection before moving any individual object.
struct Translation {
    items: Vec<(Selection, Rect, Option<f64>)>,
    delta: Point,
}

impl Translation {
    fn new(d: &Page, selected: &[Selection], requested: Point) -> Self {
        let area = d.area();
        let blocks = d.block_area();
        let geometry = selected
            .iter()
            .any(|s| matches!(s, Selection::Arrow(_)))
            .then(|| d.arrow_geometry());
        let mut min = Point::new(-f64::INFINITY, -f64::INFINITY);
        let mut max = Point::new(f64::INFINITY, f64::INFINITY);
        let mut items = Vec::with_capacity(selected.len());
        for &s in selected {
            let Some(rect) = s.bounds_in(d, geometry.as_deref()) else {
                continue;
            };
            let mut leader = None;
            let limit = match s {
                Selection::Block(_) => blocks,
                Selection::Arrow(id) => {
                    let Some(a) = d.arrow(id) else { continue };
                    // A marquee around a block also catches captions lying on
                    // its routes. Keep generated ones eligible for relayout.
                    if a.hidden
                        || ((a.label.is_none() || a.label == a.cached_label)
                            && a.ends()
                                .iter()
                                .filter_map(|e| e.block())
                                .any(|n| selected.contains(&Selection::Block(n))))
                    {
                        continue;
                    }
                    leader = geometry
                        .as_ref()
                        .and_then(|g| g.iter().find(|line| line.id == id))
                        .and_then(|g| g.leader);
                    area
                }
                Selection::Note(_) => area,
            };
            let lo = limit.min() - rect.min();
            let hi = limit.max() - rect.max();
            min.x = min.x.max(lo.x);
            min.y = min.y.max(lo.y);
            max.x = max.x.min(hi.x);
            max.y = max.y.min(hi.y);
            items.push((s, rect, leader));
        }
        let bound = |v: f64, lo: f64, hi: f64| {
            if lo > hi || v == 0. {
                0.
            } else {
                // An imported block may already extend into a connection
                // strip. Permit movement away without a jump on the other axis.
                v.clamp(lo.min(0.), hi.max(0.))
            }
        };
        let delta = if items.is_empty() {
            Point::default()
        } else {
            Point::new(
                bound(requested.x, min.x, max.x),
                bound(requested.y, min.y, max.y),
            )
        };
        Self { items, delta }
    }
    fn apply(self, d: &mut Page) {
        if self.delta == Point::default() {
            return;
        }
        let blocks = self
            .items
            .iter()
            .filter_map(|(s, r, _)| match s {
                Selection::Block(n) => Some((*n, r.moved(self.delta))),
                _ => None,
            })
            .collect();
        d.place_blocks(blocks, Some(self.delta));
        for (s, r, leader) in self.items {
            let rect = r.moved(self.delta);
            match s {
                Selection::Block(_) => {}
                Selection::Arrow(n) => {
                    if let Some(a) = d.arrows.iter_mut().find(|a| a.id == n) {
                        a.fix_label(rect, leader);
                    }
                }
                Selection::Note(i) => d.notes[i].rect = rect,
            }
        }
    }
}

impl Page {
    pub fn shift_selection(&mut self, selected: &[Selection], delta: Point) {
        if delta != Point::default() {
            Translation::new(self, selected, delta).apply(self);
        }
    }
}

#[derive(Clone)]
pub struct State {
    pub project: Project,
    pub page: Id,
    pub selection: Vec<Selection>,
    revision: u64,
}

pub struct Session {
    state: State,
    past: VecDeque<(&'static str, State)>,
    future: Vec<(&'static str, State)>,
    saved: Option<u64>,
    serial: u64,
    group: Option<u64>,
}

impl Session {
    pub fn new(project: Project, saved: bool) -> Self {
        let page = project.models.first().map_or(-1, |m| m.root);
        Self {
            state: State {
                project,
                page,
                selection: vec![],
                revision: 0,
            },
            saved: saved.then_some(0),
            past: VecDeque::new(),
            future: vec![],
            serial: 0,
            group: None,
        }
    }
    pub fn project(&self) -> &Project {
        &self.state.project
    }
    /// Refresh the in-memory table view of the current diagram revision.
    /// No user data changes, so opening the grid adds no undo step.
    pub fn materialize(&mut self) -> Result<()> {
        self.state.project.materialize()
    }
    pub fn page_id(&self) -> Id {
        self.state.page
    }
    pub fn page(&self) -> Option<&Page> {
        self.state.project.page(self.state.page)
    }
    pub fn model(&self) -> Option<&crate::Model> {
        self.state.project.model(self.state.page)
    }
    pub fn selection(&self) -> &[Selection] {
        &self.state.selection
    }
    pub fn selected(&self) -> Option<Selection> {
        self.selection().last().copied()
    }
    pub fn dirty(&self) -> bool {
        self.saved != Some(self.revision())
    }
    pub fn revision(&self) -> u64 {
        self.state.revision
    }
    pub fn mark_saved(&mut self) {
        self.saved = Some(self.revision());
        self.end_group();
    }
    pub fn select(&mut self, target: Option<Selection>) {
        self.select_many(target.into_iter().collect());
    }
    pub fn select_many(&mut self, targets: Vec<Selection>) {
        self.state.selection = targets;
        self.end_group();
    }
    pub fn toggle(&mut self, s: Selection) {
        if let Some(i) = self.selection().iter().position(|&x| x == s) {
            self.state.selection.remove(i);
        } else {
            self.state.selection.push(s);
        }
        self.end_group();
    }
    pub fn navigate(&mut self, id: Id) -> bool {
        if self.project().page(id).is_none() {
            return false;
        }
        self.state.page = id;
        self.select(None);
        true
    }
    pub fn end_group(&mut self) {
        self.group = None;
    }
    pub fn edit<T>(
        &mut self,
        label: &'static str,
        f: impl FnOnce(&mut Project) -> Result<T>,
    ) -> Result<T> {
        self.edit_group(label, None, f)
    }
    pub fn edit_group<T>(
        &mut self,
        label: &'static str,
        group: Option<u64>,
        f: impl FnOnce(&mut Project) -> Result<T>,
    ) -> Result<T> {
        let mut next = self.state.project.clone();
        let value = f(&mut next)?;
        let merge = group.is_some()
            && self.group == group
            && self.past.back().is_some_and(|(l, _)| *l == label);
        self.group = group;
        self.serial += 1;
        let current = next.page(self.page_id()).is_some();
        let page = if current {
            self.page_id()
        } else {
            next.models.first().map_or(-1, |m| m.root)
        };
        let new = State {
            project: next,
            page,
            selection: if current {
                self.selection().to_vec()
            } else {
                vec![]
            },
            revision: self.serial,
        };
        let old = std::mem::replace(&mut self.state, new);
        if !merge {
            self.past.push_back((label, old));
            if self.past.len() > 80 {
                self.past.pop_front();
            }
        }
        self.future.clear();
        Ok(value)
    }
    pub fn can_undo(&self) -> Option<&'static str> {
        self.past.back().map(|v| v.0)
    }
    pub fn can_redo(&self) -> Option<&'static str> {
        self.future.last().map(|v| v.0)
    }
    pub fn undo(&mut self) -> bool {
        let Some((label, old)) = self.past.pop_back() else {
            return false;
        };
        self.future
            .push((label, std::mem::replace(&mut self.state, old)));
        self.end_group();
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some((label, new)) = self.future.pop() else {
            return false;
        };
        self.past
            .push_back((label, std::mem::replace(&mut self.state, new)));
        self.end_group();
        true
    }
    pub fn remove(&mut self) -> Result<()> {
        let selection = self.selection().to_vec();
        let sheet = self.page_id();
        ensure!(!selection.is_empty(), "Не выбран объект");
        self.edit("Удаление", move |p| {
            let d = p.page_mut(sheet).context("Нет листа")?;
            d.arrows
                .retain(|a| !selection.contains(&Selection::Arrow(a.id)));
            for i in (0..d.notes.len()).rev() {
                if selection.contains(&Selection::Note(i)) {
                    d.notes.remove(i);
                }
            }
            for s in selection {
                if let Selection::Block(id) = s {
                    p.delete_block(sheet, id)?;
                }
            }
            Ok(())
        })?;
        self.select(None);
        Ok(())
    }
    pub fn copy(&self) -> Option<Fragment> {
        let d = self.page()?;
        let s = self.selection();
        if s.is_empty() {
            return None;
        }
        let mut fragment = Fragment::default();
        for b in &d.blocks {
            if s.contains(&Selection::Block(b.id)) {
                fragment.blocks.push(b.clone());
            }
        }
        for (i, n) in d.notes.iter().enumerate() {
            if s.contains(&Selection::Note(i)) {
                fragment.notes.push(n.clone());
            }
        }
        let included = |e: End| {
            e.block()
                .is_some_and(|id| s.contains(&Selection::Block(id)))
        };
        for a in &d.arrows {
            if s.contains(&Selection::Arrow(a.id)) || (included(a.a) && included(a.b)) {
                let mut arrow = a.clone();
                for e in [&mut arrow.a, &mut arrow.b] {
                    if e.block().is_some() && !included(*e) || matches!(e, End::Border(..)) {
                        *e = End::Free(d.pos(*e));
                    }
                }
                fragment.arrows.push(arrow);
            }
        }
        Some(fragment)
    }
    pub fn paste(&mut self, f: &Fragment, delta: Point) -> Result<()> {
        let sheet = self.page_id();
        let selected = self.edit("Вставка", |p| f.insert(p, sheet, delta))?;
        self.select_many(selected);
        Ok(())
    }

    pub fn shift(&mut self, delta: Point, group: Option<u64>) -> Result<()> {
        if delta == Point::default() || self.selection().is_empty() {
            return Ok(());
        }
        let shift = Translation::new(self.page().context("Нет листа")?, self.selection(), delta);
        if shift.delta == Point::default() {
            return Ok(());
        }
        let id = self.page_id();
        self.edit_group("Перемещение", group, |p| {
            let d = p.page_mut(id).context("Нет листа")?;
            shift.apply(d);
            Ok(())
        })
    }

    pub fn align(&mut self, axis: Alignment) -> Result<()> {
        let page = self.page().context("Нет листа")?;
        let mut blocks = self
            .selection()
            .iter()
            .filter_map(|s| {
                if let Selection::Block(id) = s {
                    Some((*id, page.block(*id)?.rect))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        ensure!(blocks.len() >= 2, "Выделите несколько блоков");
        let anchor = blocks[0].1;
        let horizontal = axis == Alignment::DistributeX;
        let value = |r: Rect| {
            if horizontal {
                r.center().x
            } else {
                r.center().y
            }
        };
        if matches!(axis, Alignment::DistributeX | Alignment::DistributeY) {
            blocks.sort_by(|a, b| value(a.1).total_cmp(&value(b.1)));
        }
        let start = value(blocks[0].1);
        let step = (value(blocks.last().unwrap().1) - start) / (blocks.len() - 1) as f64;
        let id = self.page_id();
        self.edit("Выравнивание", |p| {
            let d = p.page_mut(id).context("Нет листа")?;
            for (i, (block, mut r)) in blocks.into_iter().enumerate() {
                match axis {
                    Alignment::Top => r.y = anchor.y,
                    Alignment::Bottom => r.y = anchor.max().y - r.h,
                    Alignment::Left => r.x = anchor.x,
                    Alignment::Right => r.x = anchor.max().x - r.w,
                    Alignment::CenterX => r.x = anchor.center().x - r.w / 2.,
                    Alignment::CenterY => r.y = anchor.center().y - r.h / 2.,
                    Alignment::DistributeX => r.x = start + step * i as f64 - r.w / 2.,
                    Alignment::DistributeY => r.y = start + step * i as f64 - r.h / 2.,
                    Alignment::Size => {
                        r.w = anchor.w;
                        r.h = anchor.h;
                    }
                }
                d.place(block, r);
            }
            Ok(())
        })
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Alignment {
    Left,
    Right,
    Top,
    Bottom,
    CenterX,
    CenterY,
    DistributeX,
    DistributeY,
    Size,
}

#[derive(Clone, Default)]
pub struct Fragment {
    blocks: Vec<Block>,
    arrows: Vec<Arrow>,
    notes: Vec<Note>,
}
impl Fragment {
    fn insert(&self, p: &mut Project, page: Id, delta: Point) -> Result<Vec<Selection>> {
        let mut selected = vec![];
        let mut remap = BTreeMap::new();
        for b in &self.blocks {
            let n = p.add_block(page, b.rect.center() + delta, &b.name, b.kind)?;
            remap.insert(b.id, n);
            let d = p.page_mut(page).unwrap();
            let rect = b.rect.moved(delta).inside(d.block_area());
            *d.blocks.last_mut().unwrap() = Block {
                id: n,
                rect,
                ..b.clone()
            };
            selected.push(Selection::Block(n));
        }
        for n in &self.notes {
            let d = p.page_mut(page).context("Нет листа")?;
            selected.push(Selection::Note(d.notes.len()));
            d.notes.push(Note {
                rect: n.rect.moved(delta).inside(d.area()),
                ..n.clone()
            });
        }
        let mut joints = BTreeMap::new();
        let mut streams = BTreeMap::new();
        let area = p.page(page).context("Нет листа")?.area();
        for original in &self.arrows {
            let mut a = original.clone();
            a.id = p.allocate();
            a.stream = *streams.entry(a.stream).or_insert_with(|| p.allocate());
            a.alternative = false;
            a.derived = false;
            a.cross = [-1; 2];
            a.reroute();
            a.label = a.label.map(|r| r.moved(delta).inside(area));
            let shift = |pt: Point| {
                Point::new(
                    (pt.x + delta.x).clamp(0., area.w),
                    (pt.y + delta.y).clamp(0., area.h),
                )
            };
            for e in [&mut a.a, &mut a.b] {
                match *e {
                    End::Block(id, s, t) => *e = End::Block(remap[&id], s, t),
                    End::Joint(id, pt) => {
                        let count = self
                            .arrows
                            .iter()
                            .flat_map(|a| a.ends())
                            .filter(|e| matches!(*e,End::Joint(n,_) if n==id))
                            .count();
                        *e = if count > 1 {
                            End::Joint(
                                *joints.entry(id).or_insert_with(|| p.new_joint()),
                                shift(pt),
                            )
                        } else {
                            End::Free(shift(pt))
                        }
                    }
                    End::Free(pt) => *e = End::Free(shift(pt)),
                    End::Border(..) => {}
                }
            }
            selected.push(Selection::Arrow(a.id));
            p.page_mut(page).unwrap().arrows.push(a);
        }
        Ok(selected)
    }
}
