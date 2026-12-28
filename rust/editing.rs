//! Atomic actions shared by the desktop and non-graphical clients. A failed
//! gesture (e.g. creating a branch and then cancelling the connection) must
//! leave the model, including its ID allocator, intact.
use crate::{Id, Page, Point, Project, Rect};
use anyhow::{Context, Result, ensure};
use std::{collections::VecDeque, sync::Arc};
mod clipboard;
pub use clipboard::{Fragment, MoveReport, PendingMove};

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
    origin: Arc<()>,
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
            origin: Arc::new(()),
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
        next.record_edits_from(&self.state.project, None)?;
        self.commit_edit(label, group, next);
        Ok(value)
    }

    /// Keep a bulk operation as one undo step. An empty change must preserve
    /// the saved revision and the redo stack, including after an undo.
    pub fn edit_counted(
        &mut self,
        label: &'static str,
        f: impl FnOnce(&mut Project) -> Result<usize>,
    ) -> Result<usize> {
        let mut next = self.state.project.clone();
        let count = f(&mut next)?;
        if count > 0 {
            next.record_edits_from(&self.state.project, None)?;
            self.commit_edit(label, None, next);
        }
        Ok(count)
    }

    /// Replace the document as one undoable step. A stored version already
    /// contains its own table history. Recording the difference as new user
    /// edits would duplicate events on download and on version restoration.
    pub fn replace_snapshot(&mut self, label: &'static str, project: Project) {
        self.commit_edit(label, None, project);
        self.select(None);
    }

    fn commit_edit(&mut self, label: &'static str, group: Option<u64>, mut next: Project) {
        next.refresh_display();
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
