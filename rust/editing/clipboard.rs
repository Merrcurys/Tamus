//! Copy directed paths between selected blocks, including every intervening
//! fork and join. A foreign session cannot resolve local catalog identifiers.
use super::{Selection, Session};
use crate::{Arrow, Block, End, Id, Notation, Page, Point, Project, Rect, model::Note};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Weak},
};

mod relocation;
pub use relocation::{MoveReport, PendingMove};
mod placement;

#[derive(Clone, Default)]
pub struct Fragment {
    origin: Weak<()>,
    blocks: Vec<Block>,
    arrows: Vec<Arrow>,
    notes: Vec<Note>,
    terms: BTreeMap<Id, Term>,
    items: BTreeMap<Id, Vec<(Id, String)>>,
    role_streams: BTreeMap<Id, String>,
}

#[derive(Clone)]
struct Term {
    kind: String,
    value: String,
}

fn reach(page: &Page, blocks: &BTreeSet<Id>, reverse: bool) -> BTreeSet<Id> {
    let mut edges = BTreeMap::<Id, Vec<Id>>::new();
    let mut pending = Vec::new();
    for a in &page.arrows {
        let (from, to) = if reverse { (a.b, a.a) } else { (a.a, a.b) };
        let End::Joint(next, _) = to else { continue };
        match from {
            End::Joint(n, _) => edges.entry(n).or_default().push(next),
            End::Block(n, ..) if blocks.contains(&n) => pending.push(next),
            _ => {}
        }
    }
    let mut found = BTreeSet::new();
    while let Some(n) = pending.pop() {
        if found.insert(n)
            && let Some(next) = edges.get(&n)
        {
            pending.extend(next);
        }
    }
    found
}

impl Session {
    pub fn copy(&self) -> Option<Fragment> {
        let page = self.page()?;
        let selection = self.selection();
        let mut f = Fragment {
            origin: Arc::downgrade(&self.origin),
            ..Fragment::default()
        };
        let mut blocks = BTreeSet::new();
        for b in &page.blocks {
            if selection.contains(&Selection::Block(b.id)) {
                blocks.insert(b.id);
                f.blocks.push(b.clone());
                let db = &self.project().db;
                if b.dfds_role()
                    && b.link >= 0
                    && db
                        .element(b.link)
                        .is_some_and(|r| r.live() && r.qualifier() == db.system("F_STREAMS"))
                {
                    f.role_streams
                        .entry(b.link)
                        .or_insert_with(|| db.label(b.link).to_owned());
                    f.items
                        .entry(b.link)
                        .or_insert_with(|| db.stream_items(b.link));
                }
                if let Some(model) = self.model()
                    && model.term_attribute >= 0
                {
                    let db = &self.project().db;
                    let kind = db.kind(model.term_attribute);
                    if matches!(kind, "Text" | "Date" | "Double" | "Long") {
                        let value = db.cell(b.id, model.term_attribute);
                        if !value.is_empty() {
                            f.terms.insert(
                                b.id,
                                Term {
                                    kind: kind.into(),
                                    value,
                                },
                            );
                        }
                    }
                }
            }
        }
        for (i, n) in page.notes.iter().enumerate() {
            if selection.contains(&Selection::Note(i)) {
                f.notes.push(n.clone());
            }
        }
        let start = reach(page, &blocks, false);
        let end = reach(page, &blocks, true);
        let included = |e: End, nodes: &BTreeSet<Id>| match e {
            End::Block(b, ..) => blocks.contains(&b),
            End::Joint(id, ..) => nodes.contains(&id),
            _ => false,
        };
        for a in &page.arrows {
            if !selection.contains(&Selection::Arrow(a.id))
                && !(included(a.a, &start) && included(a.b, &end))
            {
                continue;
            }
            let mut arrow = a.clone();
            for e in [&mut arrow.a, &mut arrow.b] {
                if e.block().is_some_and(|id| !blocks.contains(&id)) || matches!(e, End::Border(..))
                {
                    *e = End::Free(page.pos(*e));
                }
            }
            if a.stream >= 0 {
                f.items
                    .entry(a.stream)
                    .or_insert_with(|| self.project().db.stream_items(a.stream));
            }
            f.arrows.push(arrow);
        }
        (!f.blocks.is_empty() || !f.notes.is_empty() || !f.arrows.is_empty()).then_some(f)
    }

    pub fn paste(&mut self, f: &Fragment, delta: Point) -> Result<()> {
        self.insert_fragment(f, delta, false).map(|_| ())
    }

    /// Prefer a nearby unoccupied location, returning false if the user
    /// should resolve an overlap. The entire paste is a single undo step.
    pub fn paste_near(&mut self, f: &Fragment, delta: Point) -> Result<bool> {
        self.project()
            .check_block_addition(self.page_id(), f.blocks.len())?;
        self.insert_fragment(f, delta, true)
    }

    fn insert_fragment(&mut self, f: &Fragment, delta: Point, near: bool) -> Result<bool> {
        let sheet = self.page_id();
        let (delta, clear) = f.position(self.page().context("Нет листа")?, delta, near)?;
        let same = f
            .origin
            .upgrade()
            .is_some_and(|o| Arc::ptr_eq(&o, &self.origin));
        let selected = self.edit("Вставка", |p| f.insert(p, sheet, delta, same))?;
        self.select_many(selected);
        Ok(clear)
    }
}

impl Fragment {
    fn insert(
        &self,
        p: &mut Project,
        page: Id,
        delta: Point,
        same: bool,
    ) -> Result<Vec<Selection>> {
        let d = p.page(page).context("Нет листа")?;
        ensure!(
            d.notation != Notation::Idef0 || self.blocks.iter().all(Block::process),
            "Объект не поддерживается IDEF0"
        );
        let area = d.area();
        if self.blocks.iter().any(|b| !b.long_name.is_empty()) {
            p.enable_dfds_names(page)?;
        }
        let mut selected = vec![];
        let remap = self
            .blocks
            .iter()
            .map(|b| (b.id, p.allocate()))
            .collect::<BTreeMap<_, _>>();
        let mut moved = BTreeMap::new();
        let mut streams = BTreeMap::new();
        if same {
            for (&old, title) in &self.role_streams {
                let stream = p.allocate();
                p.db.put_element(stream, p.db.system("F_STREAMS"), title, -1, -1);
                streams.insert(old, stream);
            }
        }
        for original in &self.blocks {
            let mut b = original.clone();
            b.id = remap[&b.id];
            b.rect = b.rect.moved(delta);
            for reference in [&mut b.link, &mut b.owner] {
                if *reference < 0 {
                    continue;
                }
                if let Some(new) = remap.get(reference) {
                    *reference = *new;
                } else if !same
                    || (p.db.element(*reference).is_none()
                        && p.models
                            .iter()
                            .all(|m| m.pages.values().all(|d| d.block(*reference).is_none())))
                {
                    *reference = -1;
                }
            }
            if b.dfds_role() {
                if let Some(&stream) = streams.get(&original.link) {
                    b.link = stream;
                }
                if !remap.contains_key(&original.owner)
                    && !p
                        .page(page)
                        .unwrap()
                        .block(b.owner)
                        .is_some_and(Block::process)
                {
                    b.owner = -1;
                }
            }
            moved.insert(b.id, b.rect);
            selected.push(Selection::Block(b.id));
            p.page_mut(page).unwrap().blocks.push(b);
        }
        let d = p.page_mut(page).unwrap();
        d.place_blocks(moved, None);
        for n in &self.notes {
            selected.push(Selection::Note(d.notes.len()));
            d.notes.push(Note {
                rect: n.rect.moved(delta),
                ..n.clone()
            });
        }

        let mut incidence = BTreeMap::<Id, [bool; 2]>::new();
        let mut named = BTreeSet::new();
        for a in &self.arrows {
            if !a.alternative && a.stream >= 0 {
                named.insert(a.stream);
            }
            for (end, port) in a.ends().into_iter().enumerate() {
                if let End::Joint(j, _) = port {
                    incidence.entry(j).or_default()[end] = true;
                }
            }
        }
        let mut joints = BTreeMap::new();
        let mut bound = BTreeSet::new();
        if same {
            for (&old, items) in &self.items {
                if !items.is_empty() && items.iter().all(|&(key, _)| p.db.element(key).is_some()) {
                    bound.insert(old);
                }
            }
        }
        for original in &self.arrows {
            let mut a = original.clone();
            a.id = p.allocate();
            a.stream = if original.stream < 0 {
                p.allocate()
            } else {
                *streams
                    .entry(original.stream)
                    .or_insert_with(|| p.allocate())
            };
            // A standalone local label becomes the new flow's ordinary name.
            if original.stream < 0 || named.insert(original.stream) {
                a.alternative = false;
            }
            a.derived &= bound.contains(&original.stream);
            a.cross = [-1; 2];
            a.invalidate_caption();
            a.label = a.label.map(|r| r.moved(delta).inside(area));
            for (i, e) in [&mut a.a, &mut a.b].into_iter().enumerate() {
                *e = match *e {
                    End::Block(id, s, t) => End::Block(remap[&id], s, t),
                    End::Joint(id, pt) if incidence[&id] == [true, true] => {
                        let (key, at) = *joints.entry(id).or_insert_with(|| {
                            let key = p.new_joint();
                            let at = p.page(page).unwrap().pasted_junction(pt + delta);
                            (key, at)
                        });
                        a.cross[i] = key;
                        End::Joint(key, at)
                    }
                    End::Joint(_, pt) | End::Free(pt) => {
                        a.tunnel[i] = 0;
                        let q = pt + delta;
                        End::Free(Point::new(q.x.clamp(0., area.w), q.y.clamp(0., area.h)))
                    }
                    End::Border(..) => unreachable!("frame ports are detached on copy"),
                };
            }
            let d = p.page_mut(page).unwrap();
            a.translate_bends(delta, area, &d.blocks);
            if let (Some(first), Some(last)) = (a.points.first(), a.points.last())
                && (first.distance(d.pos(a.a)) > 0.0001 || last.distance(d.pos(a.b)) > 0.0001)
            {
                a.points.clear();
            }
            selected.push(Selection::Arrow(a.id));
            d.arrows.push(a);
        }
        if !bound.is_empty() {
            let attr = p.db.attr("F_STREAM_ADDED");
            ensure!(attr >= 0, "Атрибут потока отсутствует");
            for old in bound {
                for (id, status) in &self.items[&old] {
                    p.db.add_stream_link(streams[&old], attr, *remap.get(id).unwrap_or(id), status);
                }
            }
            p.refresh_titles();
        }
        self.insert_terms(p, page, &remap)?;
        Ok(selected)
    }

    fn insert_terms(&self, p: &mut Project, page: Id, ids: &BTreeMap<Id, Id>) -> Result<()> {
        if self.terms.is_empty() || p.page(page).is_none_or(|d| d.notation != Notation::Dfds) {
            return Ok(());
        }
        let mut a = p.model(page).context("Нет модели")?.term_attribute;
        if a < 0 {
            a = p.create_term_column(page)?;
        }
        let kind = p.db.kind(a);
        ensure!(
            kind == "Text" || self.terms.values().all(|t| t.kind == kind),
            "Сроки в буфере и на листе имеют разные форматы. Выберите текстовый столбец для сроков."
        );
        p.materialize()?;
        for (old, term) in &self.terms {
            p.db.set_cell(ids[old], a, &term.value)?;
        }
        Ok(())
    }
}
