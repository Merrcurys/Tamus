use super::*;
use crate::{
    Rect, Side,
    hierarchy::{Interface, Interfaces, Port},
};

/// A copied process becomes the single function on a fresh context page.
/// Retain both local and linked ports. A wire to a sibling stops at the new
/// frame. Notes, shapes and flows belonging to siblings never enter the copy.
pub(super) fn branch(p: &Project, id: Id) -> Result<Model> {
    if let Some(m) = p.models.iter().find(|m| m.root == id) {
        return Ok(m.clone());
    }
    let (src, parent, mut block) = p
        .models
        .iter()
        .find_map(|m| {
            m.pages
                .values()
                .find_map(|d| d.block(id).map(|b| (m, d, b.clone())))
        })
        .context("Выберите процесс для копирования")?;
    ensure!(block.process(), "Скопировать ветку можно только у процесса");
    let title = if block.name.trim().is_empty() {
        format!("Процесс №{id}")
    } else {
        block.name.clone()
    };
    let mut m = Model::new(src.root, src.qualifier, title, parent.notation);
    m.letter.clone_from(&src.letter);
    m.default_size.clone_from(&src.default_size);
    m.term_attribute = src.term_attribute;
    m.author.clone_from(&src.author);
    let root = m.pages.get_mut(&m.root).unwrap();
    root.size.clone_from(&parent.size);
    root.author.clone_from(&parent.author);
    let area = root.area();
    block.rect = Rect::at(area.center(), block.rect.w, block.rect.h).inside(area.expand(-8.));
    root.blocks.push(block);
    for arrow in &parent.arrows {
        let here = arrow.ends().map(|end| end.block() == Some(id));
        if !here[0] && !here[1] {
            continue;
        }
        let mut a = arrow.clone();
        a.points.clear();
        a.reset_caption();
        if here[0] != here[1] {
            let end = usize::from(here[0]);
            let side = a.ends()[1 - end].side().unwrap();
            let border = End::Border(side, 0.5);
            if end == 0 {
                a.a = border;
            } else {
                a.b = border;
            }
            a.cross[end] = -1;
            a.tunnel[end] = 0;
        }
        root.arrows.push(a);
    }
    balance_context(root, id)?;
    let mut pending = vec![id];
    while let Some(node) = pending.pop() {
        if let Some(d) = src.pages.get(&node) {
            ensure!(!m.pages.contains_key(&node), "Обнаружен цикл в дереве");
            pending.extend(d.blocks.iter().filter(|b| b.process()).map(|b| b.id));
            m.pages.insert(node, d.clone());
        }
    }
    let links = Interfaces::new(src);
    let pages = m.pages.keys().copied().collect::<BTreeSet<_>>();
    for d in m.pages.values_mut().filter(|d| d.id != m.root) {
        for a in &mut d.arrows {
            for i in 0..2 {
                // A through connection leading outside the exported branch
                // becomes an explicit local tunnel, never a dangling ID.
                if let Interface::Through(other) = links.state(Port::new(d.id, a.id, i))
                    && !pages.contains(&other.page)
                {
                    a.cross[i] = -1;
                    a.tunnel[i] = 3;
                }
            }
        }
    }
    m.ensure_consistent()?;
    Ok(m)
}

fn balance_context(d: &mut Page, block: Id) -> Result<()> {
    d.center_ports(block)?;
    // Increase pitch on dense context sheets. A classifier name must
    // fit between two horizontal lines without sitting on either line.
    let area = d.area();
    let mut count = [0_usize; 4];
    let mut pitch = [0.0_f64; 4];
    for a in &d.arrows {
        for end in a.ends() {
            if let End::Block(id, s, _) = end
                && id == block
            {
                let font = a.font.size.clamp(6, 28) as f64;
                let step = if s.vertical() {
                    font * 6.
                } else {
                    font * 1.35 + 6. + a.width
                };
                count[s as usize] += 1;
                pitch[s as usize] = pitch[s as usize].max(step);
            }
        }
    }
    let b = d
        .blocks
        .iter_mut()
        .find(|b| b.id == block)
        .context("Нет контекстного блока")?;
    let (mut width, mut height) = (b.rect.w.max(153.), b.rect.h.max(92.));
    for s in Side::ALL {
        let space = (count[s as usize] + 1) as f64 * pitch[s as usize];
        if s.vertical() {
            width = width.max(space.min(area.w * 0.47));
        } else {
            height = height.max(space.min(area.h * 0.62));
        }
    }
    width = width.max((height * 1.05).min(area.w * 0.39));
    let rect = Rect::at(area.center(), width, height).inside(area.expand(-8.));
    b.rect = rect;
    for a in &mut d.arrows {
        let edge = |side: Side, t: f64| {
            let p = rect.at_side(side, t);
            End::Border(side, side.fraction(area, p))
        };
        match (a.a, a.b) {
            (End::Block(id, s, t), End::Border(..) | End::Free(_)) if id == block => {
                a.b = edge(s, t)
            }
            (End::Border(..) | End::Free(_), End::Block(id, s, t)) if id == block => {
                a.a = edge(s, t)
            }
            _ => {}
        }
        a.reroute();
    }
    Ok(())
}

impl Copy<'_> {
    pub(super) fn allocate_diagram(&mut self, model: &Model, root: Id) {
        self.ids.insert(model.root, root);
        for page in model.pages.values() {
            for id in page
                .blocks
                .iter()
                .map(|b| b.id)
                .chain(page.arrows.iter().map(|a| a.id))
            {
                self.ids.insert(id, self.dst.allocate());
            }
        }
        for &stream in &self.plan.streams {
            self.ids.insert(stream, self.dst.allocate());
        }
    }
    pub(super) fn diagrams(&mut self, mut model: Model, root: Id, new_model: bool) -> Result<()> {
        let ids = &self.ids;
        let mut joints = BTreeMap::new();
        let mut cross = |id: Id| {
            if id < 0 {
                id
            } else {
                *joints.entry(id).or_insert_with(|| self.dst.new_joint())
            }
        };
        let mut mapped = BTreeMap::new();
        for (id, mut d) in std::mem::take(&mut model.pages) {
            d.id = *ids.get(&id).context("Нет номера диаграммы")?;
            self.stats.sheets += usize::from(d.has_content() || d.id == root);
            for b in &mut d.blocks {
                b.id = ids[&b.id];
                for v in [&mut b.link, &mut b.owner] {
                    if *v >= 0 {
                        if let Some(&next) = ids.get(v) {
                            *v = next;
                        } else {
                            self.stats.external += 1;
                            *v = -1;
                        }
                    }
                }
                self.stats.blocks += 1;
            }
            for a in &mut d.arrows {
                a.id = ids[&a.id];
                if a.stream >= 0 {
                    a.stream = *ids.get(&a.stream).context("Нет потока в копии")?;
                }
                for end in [&mut a.a, &mut a.b] {
                    match end {
                        End::Block(b, ..) => *b = *ids.get(b).context("Нет блока для стрелки")?,
                        End::Joint(j, _) => *j = cross(*j),
                        _ => {}
                    }
                }
                a.cross = a.cross.map(&mut cross);
                self.stats.arrows += 1;
            }
            mapped.insert(d.id, d);
        }
        let m = self
            .dst
            .models
            .iter_mut()
            .find(|m| m.qualifier == self.groups[&model.qualifier])
            .context("Нет модели назначения")?;
        let term = self.attrs.get(&model.term_attribute).copied().unwrap_or(-1);
        if new_model {
            model.term_attribute = term;
            model.display = Default::default();
            model.name.clone_from(&m.name);
            model.root = root;
            model.qualifier = m.qualifier;
            model.pages = mapped;
            *m = model;
        } else {
            if m.term_attribute < 0 {
                m.term_attribute = term;
            }
            m.pages.extend(mapped);
        }
        m.ensure_consistent()?;
        Ok(())
    }
}

/// A paste is an explicit new connection, unlike moving an existing port.
/// Match only an unambiguous pair on the same side with the same title.
/// Preserve all remaining segments, creating free ends for manual wiring.
pub(super) fn join(p: &mut Project, parent: Id, id: Id, stats: &mut Summary) -> Result<()> {
    let m = p.model(parent).context("Нет листа для вставки")?;
    if m.pages.get(&id).is_none_or(|d| !d.has_content()) {
        return Ok(());
    }
    let index = Interfaces::new(m);
    let matching = |a: Port, b: Port| {
        let first = m.pages[&a.page].arrow(a.arrow).unwrap();
        let second = m.pages[&b.page].arrow(b.arrow).unwrap();
        !first.name.trim().is_empty() && first.name.trim() == second.name.trim()
    };
    let mut pairs = vec![];
    for a in index
        .missing(parent, id)
        .into_iter()
        .filter(|a| a.page == parent)
    {
        let candidates = index
            .candidates(a)
            .into_iter()
            .filter(|b| matching(a, *b))
            .collect::<Vec<_>>();
        if let [b] = candidates.as_slice()
            && index
                .candidates(*b)
                .into_iter()
                .filter(|v| matching(*v, *b))
                .count()
                == 1
        {
            pairs.push((a, *b));
        }
    }
    for (a, b) in pairs {
        p.link_ports(a, b)?;
        stats.pairs += 1;
    }
    stats.stubs += p.sync_interfaces(parent, id)?;
    Ok(())
}
pub(super) fn complete_branch(p: &mut Project, root: Id, stats: &mut Summary) -> Result<()> {
    let Some(block) = p.page(root).and_then(|d| d.blocks.first()).map(|v| v.id) else {
        return Ok(());
    };
    if !p.page(block).is_some_and(Page::has_content) {
        return Ok(());
    }
    let m = p.model(root).unwrap();
    let missing = Interfaces::new(m).missing(root, block);
    for port in missing.into_iter().filter(|v| v.page == block) {
        p.continue_arrow(port)?;
        stats.arrows += 1;
    }
    balance_context(p.page_mut(root).unwrap(), block)?;
    Ok(())
}
