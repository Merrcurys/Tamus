//! Wrap the contents of the active sheet in a new process. The source
//! sheet keeps its identity, title block and original parent. Its drawing
//! moves intact, including the IDs of all children and their subtrees.
use super::*;

impl Project {
    pub fn wrap_sheet(&mut self, sheet: Id) -> Result<Id> {
        let model = self.model(sheet).context("Нет модели")?;
        let source = model.pages.get(&sheet).context("Нет активного листа")?;
        ensure!(source.has_content(), "На листе пока нечего переносить.");
        model.ensure_consistent()?;
        let mut bridge = source.clone();
        let area = bridge.block_area();
        let mut process = if sheet == model.root {
            Block::new(-1, &model.name, area.center())
        } else {
            let original = model
                .pages
                .values()
                .find_map(|p| p.block(sheet))
                .filter(|b| b.process())
                .context("Не найден родительский процесс")?;
            let mut b = Block::new(-1, &original.name, area.center());
            b.kind = original.kind;
            b.fill = original.fill;
            b.ink = original.ink;
            b.font.clone_from(&original.font);
            b.rect = original.rect;
            b
        };
        // A tunnel without a counterpart should stay a tunnel, even after
        // this sheet acquires a new parent. Preserve true cross-sheet pairs.
        let ports = Interfaces::new(model);
        let mut sides = BTreeMap::<Side, Vec<(f64, usize, usize)>>::new();
        for (i, arrow) in source.arrows.iter().enumerate() {
            for (end, point) in arrow.ends().into_iter().enumerate() {
                if let End::Border(side, t) = point
                    && (arrow.tunnel[end] == 0
                        || ports
                            .state(Port::new(sheet, arrow.id, end))
                            .paired()
                            .is_some())
                {
                    sides.entry(side).or_default().push((t, i, end));
                }
            }
        }
        let count = |a, b| {
            sides
                .get(&a)
                .map_or(0, Vec::len)
                .max(sides.get(&b).map_or(0, Vec::len)) as f64
        };
        let width = process
            .rect
            .w
            .max(180.)
            .max(28. * count(Side::Top, Side::Bottom))
            .min(area.w * 0.55);
        let height = process
            .rect
            .h
            .max(98.)
            .max(25. * count(Side::Left, Side::Right))
            .min(area.h * 0.55);
        process.rect = Rect::at(area.center(), width, height);
        let mut next = self.clone();
        let child = next.allocate();
        process.id = child;
        let mut inner = Page::new(child, source.notation);
        inner.size.clone_from(&source.size);
        inner.author.clone_from(&source.author);
        inner.blocks = std::mem::take(&mut bridge.blocks);
        inner.arrows = std::mem::take(&mut bridge.arrows);
        inner.notes = std::mem::take(&mut bridge.notes);
        bridge.blocks.push(process);
        for (side, mut ports) in sides {
            ports.sort_by(|a, b| a.0.total_cmp(&b.0));
            let size = ports.len() as f64;
            for (i, (position, index, end)) in ports.into_iter().enumerate() {
                let original = &mut inner.arrows[index];
                let block = End::Block(child, side, (i as f64 + 0.5) / size);
                let border = End::Border(side, position);
                let (a, b) = if end == 0 {
                    (border, block)
                } else {
                    (block, border)
                };
                let mut outer = segment(original, next.allocate(), a, b);
                outer.cross[end] = original.cross[end];
                outer.tunnel[end] = original.tunnel[end];
                outer.hidden = original.hidden;
                let joint = next.new_joint();
                outer.cross[1 - end] = joint;
                original.cross[end] = joint;
                original.tunnel[end] = 0;
                bridge.arrows.push(outer);
            }
        }
        if bridge.can_separate_routes() {
            bridge.separate_routes();
        }
        let m = next.model_mut(sheet).context("Нет модели")?;
        m.pages.insert(sheet, bridge);
        m.pages.insert(child, inner);
        m.ensure_consistent()?;
        *self = next;
        Ok(child)
    }
}
