//! Model interfaces. A connection across sheets is a CROSSPOINT, not a stream
//! ID. Ramus often clones the stream when the child diagram is created.
use crate::{Arrow, End, Id, Model, Page, Point, Project, Rect, Side};
use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeMap, BTreeSet};

/// Physical end of a sector. End 0 is its tail and 1 is its head.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Port {
    pub page: Id,
    pub arrow: Id,
    pub end: usize,
}
impl Port {
    pub fn new(page: Id, arrow: Id, end: usize) -> Self {
        Self { page, arrow, end }
    }
    fn in_project(self, p: &Project) -> Result<&Arrow> {
        ensure!(self.end < 2, "Нет такого конца стрелки");
        p.page(self.page)
            .and_then(|d| d.arrow(self.arrow))
            .context("Нет стрелки")
    }
    fn change(self, p: &mut Project) -> Result<&mut Arrow> {
        ensure!(self.end < 2, "Нет такого конца стрелки");
        p.page_mut(self.page)
            .and_then(|d| d.arrows.iter_mut().find(|e| e.id == self.arrow))
            .context("Нет стрелки")
    }
    fn assign(self, p: &mut Project, cross: Id) -> Result<()> {
        let e = self.change(p)?;
        e.cross[self.end] = cross;
        e.tunnel[self.end] = 0;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interface {
    /// An end on the context border, a leaf, a fork or a free end.
    Local,
    /// Expected continuation is missing. Shown as square brackets.
    Missing,
    /// Normal local tunnel, not inherited by the child report.
    Hidden,
    /// Ramus TUNNEL_SOFT. Input, control or resource inherited in reports.
    Inherited,
    /// Parent/child connection.
    Linked(Port),
    /// A continued flow between different sheets outside the hierarchy.
    Through(Port),
}
impl Interface {
    pub fn paired(self) -> Option<Port> {
        match self {
            Self::Linked(p) | Self::Through(p) => Some(p),
            _ => None,
        }
    }
}

/// Index once for a drawing or validation pass. Only actual interface ports
/// participate. In particular all -1 values are sentinels, never a shared node.
pub struct Interfaces<'a> {
    model: &'a Model,
    parents: BTreeMap<Id, Id>,
    ends: BTreeMap<Id, Vec<Port>>,
    arrows: BTreeMap<(Id, Id), &'a Arrow>,
}
impl<'a> Interfaces<'a> {
    pub fn new(model: &'a Model) -> Self {
        let mut result = Self {
            model,
            parents: BTreeMap::new(),
            ends: BTreeMap::new(),
            arrows: BTreeMap::new(),
        };
        for (&page, d) in &model.pages {
            for b in &d.blocks {
                result.parents.insert(b.id, page);
            }
            for a in &d.arrows {
                result.arrows.insert((page, a.id), a);
                for (i, e) in a.ends().into_iter().enumerate() {
                    if a.cross[i] >= 0 && e.side().is_some() {
                        result
                            .ends
                            .entry(a.cross[i])
                            .or_default()
                            .push(Port::new(page, a.id, i));
                    }
                }
            }
        }
        result
    }
    fn arrow(&self, p: Port) -> Option<&'a Arrow> {
        self.arrows.get(&(p.page, p.arrow)).copied()
    }
    fn anchor(&self, p: Port) -> Option<End> {
        self.arrow(p)?.ends().get(p.end).copied()
    }
    fn destination(&self, p: Port) -> Option<(Id, Option<Id>, Side)> {
        match self.anchor(p)? {
            End::Block(id, s, _) if self.model.pages.get(&id).is_some_and(Page::has_content) => {
                Some((id, None, s))
            }
            End::Border(s, _) if p.page != self.model.root => {
                Some((*self.parents.get(&p.page)?, Some(p.page), s))
            }
            _ => None,
        }
    }
    /// Where a missing continuation on this port can be drawn.
    pub fn neighbour(&self, p: Port) -> Option<Id> {
        self.destination(p).map(|d| d.0)
    }

    /// The one unpaired end that continue_arrow would reuse. Equal names
    /// alone are not sufficient to infer a cross-sheet connection.
    pub fn same_stream(&self, p: Port) -> Option<Port> {
        let source = self.arrow(p)?;
        if source.stream < 0 {
            return None;
        }
        let mut same = self
            .candidates(p)
            .into_iter()
            .filter(|&q| self.arrow(q).is_some_and(|e| e.stream == source.stream));
        let q = same.next()?;
        same.next().is_none().then_some(q)
    }

    pub fn state(&self, p: Port) -> Interface {
        let Some(a) = self.arrow(p) else {
            return Interface::Local;
        };
        let Some(end) = self.anchor(p) else {
            return Interface::Local;
        };
        if end.side().is_none() {
            return Interface::Local;
        }
        if let Some(pair) = self.ends.get(&a.cross[p.end])
            && let [u, v] = pair.as_slice()
        {
            let other = if *u == p { *v } else { *u };
            if p.page != other.page
                && p.end != other.end
                && let Some(anchor) = self.anchor(other)
            {
                if let Some((sheet, item, _)) = self.destination(p)
                    && sheet == other.page
                    && item == anchor.block()
                {
                    return Interface::Linked(other);
                }
                if matches!((end, anchor), (End::Border(..), End::Border(..))) {
                    return Interface::Through(other);
                }
            }
        }
        if self.destination(p).is_none() {
            return Interface::Local;
        }
        match a.tunnel[p.end] {
            1 => Interface::Inherited,
            3 => Interface::Hidden,
            2 => Interface::Local,
            _ => Interface::Missing,
        }
    }
    /// Candidate matching is used only for the explicit connect command.
    /// Two equal captions on different streams are not evidence of a pair.
    pub fn candidates(&self, p: Port) -> Vec<Port> {
        let Some((sheet, block, side)) = self.destination(p) else {
            return vec![];
        };
        let Some(page) = self.model.pages.get(&sheet) else {
            return vec![];
        };
        let end = 1 - p.end;
        page.arrows
            .iter()
            .filter_map(|e| {
                let q = Port::new(sheet, e.id, end);
                let opposite = e.ends()[end];
                (opposite.block() == block
                    && opposite.side() == Some(side)
                    && self.state(q) == Interface::Missing)
                    .then_some(q)
            })
            .collect()
    }
    pub fn missing(&self, parent: Id, id: Id) -> Vec<Port> {
        let mut ports = Vec::new();
        for sheet in [parent, id] {
            let Some(page) = self.model.pages.get(&sheet) else {
                continue;
            };
            for a in &page.arrows {
                for (end, anchor) in a.ends().into_iter().enumerate() {
                    let take = if sheet == parent {
                        anchor.block() == Some(id)
                    } else {
                        matches!(anchor, End::Border(..))
                    };
                    let p = Port::new(sheet, a.id, end);
                    if take && self.state(p) == Interface::Missing {
                        ports.push(p);
                    }
                }
            }
        }
        ports
    }
}

pub(crate) fn segment(source: &Arrow, id: Id, a: End, b: End) -> Arrow {
    let mut copy = source.clone();
    copy.id = id;
    copy.a = a;
    copy.b = b;
    copy.points.clear();
    copy.reset_caption();
    copy.cross = [-1; 2];
    copy.tunnel = [0; 2];
    copy.hidden = false;
    copy
}
fn free_position(page: &Page, entry: End) -> Point {
    let base = page.pos(entry);
    let area = page.area();
    let dir = entry.normal();
    let next = base + dir * 60.;
    let free = Point::new(next.x.clamp(1., area.w - 1.), next.y.clamp(1., area.h - 1.));
    if free.distance(base) < 6. {
        let tangent = Point::new(dir.y, -dir.x);
        let point = base + tangent * 40.;
        if area.contains(point) {
            point
        } else {
            base - tangent * 40.
        }
    } else {
        free
    }
}
pub(crate) fn free_slot(page: &Page, block: Option<Id>, side: Side, preferred: f64) -> f64 {
    let mut slots = vec![0., 1.];
    for a in &page.arrows {
        for anchor in a.ends() {
            if anchor.block() == block
                && anchor.side() == Some(side)
                && let End::Block(_, _, t) | End::Border(_, t) = anchor
            {
                slots.push(t);
            }
        }
    }
    let preferred = preferred.clamp(0.06, 0.94);
    if slots.iter().all(|t| (preferred - t).abs() >= 0.05) {
        return preferred;
    }
    slots.sort_by(f64::total_cmp);
    slots
        .windows(2)
        .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])))
        .map_or(0.5, |pair| (pair[0] + pair[1]) * 0.5)
}

impl Project {
    /// Pair two specific ends chosen by the user. Local stream IDs and labels
    /// may differ and are preserved exactly.
    pub fn link_ports(&mut self, p: Port, other: Port) -> Result<()> {
        let index = Interfaces::new(self.model(p.page).context("Нет модели")?);
        ensure!(
            index.state(p).paired().is_none() && index.candidates(p).contains(&other),
            "Эти концы нельзя соединить между листами"
        );
        let joint = self.new_joint();
        p.assign(self, joint)?;
        other.assign(self, joint)
    }
    /// Continue a border onto its parent or an attached arrow onto its child.
    /// If there is a unique matching orphan of this exact stream, reuse it.
    pub fn continue_arrow(&mut self, p: Port) -> Result<Port> {
        let source = p.in_project(self)?.clone();
        let index = Interfaces::new(self.model(p.page).context("Нет модели")?);
        if let Some(other) = index.state(p).paired() {
            return Ok(other);
        }
        let (sheet, block, side) = index
            .destination(p)
            .context("У этого конца нет соседней диаграммы")?;
        if let Some(other) = index.same_stream(p) {
            self.link_ports(p, other)?;
            return Ok(other);
        }
        let page = self.page(sheet).context("Нет соседнего листа")?;
        let t = match source.ends()[p.end] {
            End::Block(_, _, t) | End::Border(_, t) => t,
            _ => bail!("Нет границы"),
        };
        let t = free_slot(page, block, side, t);
        let port = if let Some(id) = block {
            End::Block(id, side, t)
        } else {
            End::Border(side, t)
        };
        let free = End::Free(free_position(page, port));
        let (a, b) = if p.end == 1 {
            (port, free)
        } else {
            (free, port)
        };
        let cross = self.new_joint();
        let target = Port::new(sheet, self.allocate(), 1 - p.end);
        let mut copy = segment(&source, target.arrow, a, b);
        copy.cross[target.end] = cross;
        p.assign(self, cross)?;
        self.page_mut(sheet).unwrap().arrows.push(copy);
        Ok(target)
    }
    /// Complete missing pairs without deleting existing user geometry or
    /// converting intentional tunnels. A second run is a no-op.
    pub fn sync_interfaces(&mut self, parent: Id, id: Id) -> Result<usize> {
        let m = self.model(parent).context("Нет родительской диаграммы")?;
        ensure!(
            m.pages[&parent].block(id).is_some_and(|b| b.process()),
            "Нет процесса"
        );
        ensure!(
            m.pages.get(&id).is_some_and(Page::has_content),
            "Нет декомпозиции"
        );
        let missing = Interfaces::new(m).missing(parent, id);
        let mut added = 0;
        for p in missing {
            if Interfaces::new(self.model(parent).unwrap()).state(p) == Interface::Missing {
                self.continue_arrow(p)?;
                added += 1;
            }
        }
        Ok(added)
    }
    /// Apply block fill, text colour and typography down a subtree.
    pub fn apply_style(&mut self, parent: Id, id: Id) -> Result<usize> {
        let m = self.model_mut(parent).context("Нет модели")?;
        let source = m.pages[&parent].block(id).context("Нет блока")?.clone();
        let mut pending = vec![id];
        let mut seen = BTreeSet::new();
        let mut count = 0;
        while let Some(node) = pending.pop() {
            if !seen.insert(node) {
                continue;
            }
            if let Some(d) = m.pages.get_mut(&node) {
                for b in &mut d.blocks {
                    b.fill = source.fill;
                    b.ink = source.ink;
                    b.font.clone_from(&source.font);
                    pending.push(b.id);
                    count += 1;
                }
            }
        }
        Ok(count)
    }

    /// Insert a one-block context sheet. The original decomposition, including
    /// all element IDs, notes, manual routes and page details, is moved intact.
    pub fn insert_level(&mut self, parent: Id, id: Id) -> Result<Id> {
        let m = self.model(parent).context("Нет родительского листа")?;
        let outer = &m.pages[&parent];
        let b = outer.block(id).context("Нет блока")?;
        ensure!(
            b.process(),
            "Дополнительный уровень возможен только для процесса"
        );
        let old = m.pages.get(&id);
        let notation = old.map_or(outer.notation, |d| d.notation);
        let bounds = b.rect;
        let mut inner = b.clone();
        let mut bridge = Page::new(id, notation);
        bridge.size = outer.size.clone();
        bridge.author = outer.author.clone();
        let mut ends = BTreeMap::<Side, Vec<(f64, usize, Arrow)>>::new();
        for edge in &outer.arrows {
            for (end, anchor) in edge.ends().into_iter().enumerate() {
                if let End::Block(n, s, t) = anchor
                    && n == id
                    && edge.tunnel[end] == 0
                {
                    ends.entry(s).or_default().push((t, end, edge.clone()));
                }
            }
        }
        let child = self.allocate();
        inner.id = child;
        inner.rect =
            Rect::at(bridge.area().center(), bounds.w, bounds.h).inside(bridge.area().expand(-5.));
        let rect = inner.rect;
        bridge.blocks.push(inner);
        for (s, mut connections) in ends {
            connections.sort_by(|a, b| a.0.total_cmp(&b.0));
            let count = connections.len();
            for (i, (_, end, original)) in connections.into_iter().enumerate() {
                let t = (i as f64 + 0.5) / count as f64;
                let port = End::Block(child, s, t);
                let border = End::Border(s, s.fraction(bridge.area(), rect.at_side(s, t)));
                let (a, b) = if end == 1 {
                    (border, port)
                } else {
                    (port, border)
                };
                let mut arrow = segment(&original, self.allocate(), a, b);
                arrow.cross[end] = original.cross[end];
                let joint = self.new_joint();
                Port::new(parent, original.id, end).assign(self, joint)?;
                arrow.cross[1 - end] = joint;
                bridge.arrows.push(arrow);
            }
        }
        let m = self.model_mut(parent).unwrap();
        m.pages
            .get_mut(&parent)
            .unwrap()
            .blocks
            .iter_mut()
            .find(|b| b.id == id)
            .unwrap()
            .name
            .push_str(" (контекст)");
        if let Some(mut page) = m.pages.insert(id, bridge) {
            page.id = child;
            m.pages.insert(child, page);
        }
        Ok(child)
    }

    /// Collapse only a transparent pass-through layer. Joins, feedback loops,
    /// attached notes or several processes require a manual edit first.
    pub fn remove_level(&mut self, parent: Id, id: Id) -> Result<()> {
        let m = self.model(parent).context("Нет родительского листа")?;
        let outer = m.pages[&parent].block(id).context("Нет блока")?;
        let bridge = m.pages.get(&id).context("Нет промежуточного листа")?;
        let [inner] = bridge.blocks.as_slice() else {
            bail!("На удаляемом уровне должен быть ровно один процесс")
        };
        ensure!(
            inner.process() && bridge.notes.is_empty(),
            "На уровне есть отдельные объекты или надписи"
        );
        let child = inner.id;
        let new_name =
            (outer.name == format!("{} (контекст)", inner.name)).then(|| inner.name.clone());
        let index = Interfaces::new(m);
        let mut connections = vec![];
        for e in &bridge.arrows {
            let direction = match (e.a, e.b) {
                (End::Block(n, s, _), End::Border(t, _)) if n == child && s == t => 0,
                (End::Border(t, _), End::Block(n, s, _)) if n == child && s == t => 1,
                _ => bail!(
                    "На уровне есть разветвление или отдельный поток «{}»",
                    e.name
                ),
            };
            let high = Port::new(id, e.id, 1 - direction);
            let low = Port::new(id, e.id, direction);
            let Interface::Linked(up) = index.state(high) else {
                bail!("У стрелки «{}» нет связи с родительским листом", e.name)
            };
            let down = match index.state(low) {
                Interface::Linked(down) => Some(down),
                Interface::Local => None,
                _ => bail!("Проверьте продолжение стрелки «{}» на нижнем листе", e.name),
            };
            connections.push((up, down));
        }
        let notation = bridge.notation;
        for (up, down) in connections {
            if let Some(port) = down {
                let joint = port.in_project(self)?.cross[port.end];
                up.assign(self, joint)?;
            } else {
                up.assign(self, -1)?;
            }
        }
        let m = self.model_mut(parent).unwrap();
        let mut page = m
            .pages
            .remove(&child)
            .unwrap_or_else(|| Page::new(id, notation));
        page.id = id;
        m.pages.insert(id, page);
        if let Some(name) = new_name {
            m.pages
                .get_mut(&parent)
                .unwrap()
                .blocks
                .iter_mut()
                .find(|b| b.id == id)
                .unwrap()
                .name = name;
        }
        Ok(())
    }
}

impl Page {
    /// Redistribute connected points in their existing order on each side.
    pub fn center_ports(&mut self, block: Id) -> Result<usize> {
        self.block(block).context("Нет блока")?;
        Ok(self.redistribute(Some(block)))
    }

    /// Equivalent to Ramus' "Center All Arrows". Only ports on this sheet
    /// take part. Each side is sorted independently in diagram coordinates.
    pub fn center_all_ports(&mut self) -> usize {
        self.redistribute(None)
    }

    fn redistribute(&mut self, only: Option<Id>) -> usize {
        let eligible = self
            .blocks
            .iter()
            .map(|b| b.id)
            .filter(|&id| only.is_none_or(|b| b == id))
            .collect::<BTreeSet<_>>();
        let mut groups = BTreeMap::<(Id, Side), Vec<(f64, usize, usize)>>::new();
        for (i, a) in self.arrows.iter().enumerate() {
            for (end, e) in a.ends().into_iter().enumerate() {
                if let End::Block(b, s, t) = e
                    && eligible.contains(&b)
                {
                    groups.entry((b, s)).or_default().push((t, i, end));
                }
            }
        }
        let mut changes = 0;
        for ((block, s), mut group) in groups {
            group.sort_by(|a, b| a.0.total_cmp(&b.0));
            let n = group.len();
            for (i, (old, index, end)) in group.into_iter().enumerate() {
                let t = (i + 1) as f64 / (n + 1) as f64;
                if (old - t).abs() < 1e-8 {
                    continue;
                }
                let arrow = &mut self.arrows[index];
                let value = End::Block(block, s, t);
                if end == 0 {
                    arrow.a = value
                } else {
                    arrow.b = value
                }
                arrow.reroute();
                changes += 1;
            }
        }
        changes
    }
}

impl Project {
    /// Detach the sheets but retain both sectors and their local geometry.
    pub fn unlink_ports(&mut self, port: Port) -> Result<Port> {
        let index = Interfaces::new(self.model(port.page).context("Нет модели")?);
        let other = index.state(port).paired().context("Нет связанного листа")?;
        for p in [port, other] {
            let a = p.change(self)?;
            a.cross[p.end] = -1;
            a.tunnel[p.end] = 3;
        }
        Ok(other)
    }

    /// Connect a free end or an unpaired sheet border to a process on a
    /// non-adjacent sheet. Both sides retain the stream and get a paired
    /// border crosspoint, which Ramus displays as a circle with a node code.
    pub fn through_arrow(&mut self, port: Port, sheet: Id, block: Id, side: Side) -> Result<Port> {
        let source = port.in_project(self)?.clone();
        let m = self.model(port.page).context("Нет модели")?;
        let from = &m.pages[&port.page];
        let to = m
            .pages
            .get(&sheet)
            .context("Выберите лист этой же модели")?;
        let target = to.block(block).context("Нет блока назначения")?;
        ensure!(
            sheet != port.page && from.block(sheet).is_none() && to.block(port.page).is_none(),
            "Сквозная стрелка нужна для несмежных листов"
        );
        ensure!(
            m.root != sheet && m.root != port.page,
            "Выберите два неконтекстных листа"
        );
        ensure!(
            Interfaces::new(m).state(port).paired().is_none(),
            "Уже есть продолжение"
        );
        let anchor = source.ends()[port.end];
        let border = match anchor {
            End::Free(pos) => {
                let side = if port.end == 1 {
                    Side::Right
                } else {
                    Side::Left
                };
                End::Border(
                    side,
                    free_slot(from, None, side, side.fraction(from.area(), pos)),
                )
            }
            End::Border(..) => anchor,
            _ => bail!("Выберите свободный конец или границу листа"),
        };
        if from.notation == crate::Notation::Idef0 {
            ensure!(
                border.source() == Some(port.end == 0),
                "Проверьте направление на границе листа"
            );
        }
        if to.notation == crate::Notation::Idef0 {
            ensure!(
                (side == Side::Right) == (port.end == 0),
                "Стрелка должна выходить справа и входить слева, сверху или снизу"
            );
        }
        ensure!(
            from.pos(border)
                .distance(from.pos(source.ends()[1 - port.end]))
                > 0.1,
            "Концы стрелки совпадают"
        );
        let t = free_slot(to, Some(block), side, 0.5);
        let attach = End::Block(block, side, t);
        let edge = End::Border(
            side,
            free_slot(
                to,
                None,
                side,
                side.fraction(to.area(), target.rect.at_side(side, t)),
            ),
        );
        ensure!(
            to.pos(attach).distance(to.pos(edge)) > 0.1,
            "Блок касается края листа"
        );
        let (a, b) = if port.end == 1 {
            (edge, attach)
        } else {
            (attach, edge)
        };
        let other = Port::new(sheet, self.allocate(), 1 - port.end);
        let mut copy = segment(&source, other.arrow, a, b);
        let cross = self.new_joint();
        copy.cross[other.end] = cross;
        let old = port.change(self)?;
        if anchor != border {
            if port.end == 0 {
                old.a = border
            } else {
                old.b = border
            }
            old.reroute();
        }
        port.assign(self, cross)?;
        self.page_mut(sheet).unwrap().arrows.push(copy);
        Ok(other)
    }
}
