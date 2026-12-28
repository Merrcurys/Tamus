//! Automatic hierarchies are a projection. Virtual headings never become
//! selectable IDs. Cards and keyboard navigation see each visible record once.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use tamus::{
    Database,
    catalog::{GroupRow, Grouped, Hierarchies, Hierarchy},
};
mod dialog;
pub(in crate::desktop) use dialog::Draft;
mod render;

type Items = Arc<Vec<(Id, usize)>>;

#[derive(Clone, Copy)]
pub(super) enum Slot {
    Section {
        index: usize,
        closed: bool,
    },
    Item {
        element: Id,
        depth: usize,
        number: usize,
    },
}
pub(super) struct Display {
    slots: Vec<Slot>,
    model: Arc<Grouped>,
    unique: Items,
    positions: BTreeMap<Id, usize>,
}
impl Display {
    fn new(model: Arc<Grouped>, closed: &BTreeSet<usize>) -> Self {
        let mut slots = Vec::new();
        let mut unique = Vec::new();
        let mut positions = BTreeMap::new();
        let mut numbers = BTreeMap::new();
        let mut index = 0;
        while index < model.rows.len() {
            match &model.rows[index] {
                GroupRow::Header { end, .. } => {
                    let collapsed = closed.contains(&index);
                    slots.push(Slot::Section {
                        index,
                        closed: collapsed,
                    });
                    index = if collapsed { *end } else { index + 1 };
                }
                GroupRow::Record { element, depth } => {
                    let number = *numbers.entry(*element).or_insert_with(|| {
                        positions.insert(*element, slots.len());
                        unique.push((*element, 0));
                        unique.len()
                    });
                    slots.push(Slot::Item {
                        element: *element,
                        depth: *depth,
                        number,
                    });
                    index += 1;
                }
            }
        }
        Self {
            slots,
            model,
            unique: Arc::new(unique),
            positions,
        }
    }
    pub(super) fn len(&self) -> usize {
        self.slots.len()
    }
    pub(super) fn position(&self, id: Id) -> Option<usize> {
        self.positions.get(&id).copied()
    }
    pub(super) fn slot(&self, n: usize) -> Slot {
        self.slots[n]
    }
}
struct Cache {
    q: Id,
    source: Items,
    scheme: Hierarchy,
    closed: BTreeSet<usize>,
    display: Option<Arc<Display>>,
    model: Result<Arc<Grouped>, String>,
}
impl Cache {
    fn show(&mut self, focus: Option<Id>) -> Option<Arc<Display>> {
        let model = self.model.as_ref().ok()?;
        if let Some(id) = focus.filter(|v| *v >= 0)
            && !self.closed.is_empty()
            && self
                .display
                .as_ref()
                .is_none_or(|d| d.position(id).is_none())
            && let Some(i) = model
                .rows
                .iter()
                .position(|r| matches!(r,GroupRow::Record{element,..} if *element==id))
        {
            let old = self.closed.len();
            self.closed
                .retain(|n| !matches!(model.rows[*n],GroupRow::Header{end,..} if *n<i && end>i));
            if old != self.closed.len() {
                self.display = None;
            }
        }
        Some(
            self.display
                .get_or_insert_with(|| Arc::new(Display::new(model.clone(), &self.closed)))
                .clone(),
        )
    }
}
struct Settings {
    revision: u64,
    disk: Result<Hierarchies, String>,
    current: Hierarchies,
}
#[derive(Default)]
pub(super) struct Panel {
    entries: BTreeMap<Id, Settings>,
    cache: Option<Cache>,
}
impl Panel {
    fn settings(&mut self, db: &Database, revision: u64, q: Id) -> &mut Settings {
        let entry = self.entries.entry(q).or_insert_with(|| Settings {
            revision: revision.wrapping_sub(1),
            disk: Ok(Hierarchies::default()),
            current: Hierarchies::default(),
        });
        if entry.revision != revision {
            let value = db.table_hierarchies(q).map_err(|e| format!("{e:#}"));
            // Do not discard a temporary choice after editing a cell. Undo
            // and redo of a saved view must pick up the new persisted value.
            if entry.disk != value {
                entry.current = value.as_ref().cloned().unwrap_or_default();
                entry.disk = value;
            }
            entry.revision = revision;
        }
        entry
    }
    pub(super) fn active(&self, q: Id) -> bool {
        self.entries
            .get(&q)
            .is_some_and(|s| s.current.current().is_some())
    }
    pub(super) fn visible(
        &mut self,
        db: &Database,
        revision: u64,
        q: Id,
        rows: &Items,
        reveal: Option<Id>,
    ) -> Option<Items> {
        let scheme = self.settings(db, revision, q).current.current().cloned()?;
        if self
            .cache
            .as_ref()
            .is_none_or(|c| c.q != q || c.scheme != scheme || !Arc::ptr_eq(&c.source, rows))
        {
            self.cache = Some(Cache {
                q,
                source: rows.clone(),
                model: db
                    .group_items(q, &scheme, rows)
                    .map(Arc::new)
                    .map_err(|e| format!("{e:#}")),
                scheme,
                closed: BTreeSet::new(),
                display: None,
            });
        }
        self.cache.as_mut()?.show(reveal).map(|d| d.unique.clone())
    }
    pub(super) fn display(&self, q: Id, rows: &Items) -> Option<Arc<Display>> {
        let cached = self.cache.as_ref().filter(|c| c.q == q)?;
        let shown = cached.display.as_ref()?;
        Arc::ptr_eq(rows, &shown.unique).then(|| shown.clone())
    }
    pub(super) fn accepts(&self, q: Id, id: Id) -> bool {
        if !self.active(q) {
            return true;
        }
        self.cache
            .as_ref()
            .filter(|c| c.q == q)
            .and_then(|c| c.display.as_deref())
            .is_none_or(|d| d.position(id).is_some())
    }
    pub(super) fn toggle(&mut self, index: usize) {
        let Some(c) = self.cache.as_mut() else { return };
        if !c.closed.remove(&index) {
            c.closed.insert(index);
        }
        c.display = None;
        c.show(None);
    }
    pub(super) fn fold(&mut self, q: Id, closed: bool) {
        if let Some(c) = self.cache.as_mut().filter(|c| c.q == q)
            && let Ok(model) = &c.model
        {
            c.closed.clear();
            if closed {
                c.closed.extend(
                    model
                        .rows
                        .iter()
                        .enumerate()
                        .filter_map(|(i, r)| matches!(r, GroupRow::Header { .. }).then_some(i)),
                );
            }
            c.display = None;
            c.show(None);
        }
    }
}
