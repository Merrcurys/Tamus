//! Pair two sectors outside a direct parent/child relation. Compute both
//! visible segments before allocating anything, including for tab previews.
use super::{Interfaces, Port, free_slot, segment};
use crate::{End, Id, Notation, Page, Project, Side};
use anyhow::{Context, Result, bail, ensure};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ThroughStart {
    Existing(Port),
    New { page: Id, anchor: End },
}
impl ThroughStart {
    pub fn page(self) -> Id {
        match self {
            Self::Existing(p) => p.page,
            Self::New { page, .. } => page,
        }
    }
}
struct Plan {
    first: [End; 2],
    second: [End; 2],
    /// Index of the border on the first diagram.
    end: usize,
}

fn block_to_border(page: &Page, anchor: End) -> Result<(End, End)> {
    let End::Block(id, side, at) = anchor else {
        bail!("Укажите сторону блока")
    };
    ensure!(
        at.is_finite() && (0. ..=1.).contains(&at),
        "Проверьте точку подключения"
    );
    let block = page.block(id).context("Блок не найден")?;
    let t = free_slot(page, Some(id), side, at);
    let attach = End::Block(id, side, t);
    let border = End::Border(
        side,
        free_slot(
            page,
            None,
            side,
            side.fraction(page.area(), block.rect.at_side(side, t)),
        ),
    );
    ensure!(
        page.pos(attach).distance(page.pos(border)) > 0.1,
        "Блок касается края листа"
    );
    Ok((attach, border))
}

impl Project {
    fn plan_through(&self, start: ThroughStart, sheet: Id, target: End) -> Result<Plan> {
        let origin = start.page();
        let m = self.model(origin).context("Нет модели")?;
        let from = &m.pages[&origin];
        let to = m
            .pages
            .get(&sheet)
            .context("Выберите лист этой же модели")?;
        ensure!(
            origin != sheet && from.block(sheet).is_none() && to.block(origin).is_none(),
            "Сквозная стрелка нужна для несмежных листов"
        );
        ensure!(
            m.root != sheet && m.root != origin,
            "Выберите два неконтекстных листа"
        );
        let (attach, edge) = block_to_border(to, target)?;
        let (first, end) = match start {
            ThroughStart::Existing(port) => {
                let source = port.in_project(self)?;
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
                if source.cross[port.end] >= 0 {
                    ensure!(
                        Interfaces::new(m).state(port).paired().is_none(),
                        "Уже есть продолжение"
                    );
                }
                if from.notation == Notation::Idef0 {
                    ensure!(
                        border.source() == Some(port.end == 0),
                        "Проверьте направление на границе листа"
                    );
                }
                ensure!(
                    from.pos(border)
                        .distance(from.pos(source.ends()[1 - port.end]))
                        > 0.1,
                    "Концы стрелки совпадают"
                );
                let mut first = source.ends();
                first[port.end] = border;
                (first, port.end)
            }
            ThroughStart::New { anchor, .. } => {
                let (block, border) = block_to_border(from, anchor)?;
                // IDEF0 always starts at an output. DFD to DFD uses click order.
                let outward = if from.notation == Notation::Idef0 {
                    block.source() == Some(true)
                } else {
                    to.notation != Notation::Idef0 || attach.source() != Some(true)
                };
                if outward {
                    ([block, border], 1)
                } else {
                    ([border, block], 0)
                }
            }
        };
        if to.notation == Notation::Idef0 {
            ensure!(
                attach.source() == Some(end == 0),
                "Стрелка должна выходить справа и входить слева, сверху или снизу"
            );
        }
        let second = if end == 1 {
            [edge, attach]
        } else {
            [attach, edge]
        };
        Ok(Plan { first, second, end })
    }

    /// The line visible on the destination tab, in arrow direction.
    pub fn through_preview(&self, start: ThroughStart, sheet: Id, target: End) -> Result<[End; 2]> {
        Ok(self.plan_through(start, sheet, target)?.second)
    }

    /// Form a new pair or continue an existing flow. No provisional sector
    /// is installed while the user is still choosing the destination.
    pub fn through_connect(
        &mut self,
        start: ThroughStart,
        sheet: Id,
        target: End,
        name: &str,
    ) -> Result<(Port, Port)> {
        let Plan { first, second, end } = self.plan_through(start, sheet, target)?;
        let port = match start {
            ThroughStart::Existing(port) => port,
            ThroughStart::New { page, .. } => {
                Port::new(page, self.connect(page, first[0], first[1], name)?, end)
            }
        };
        let other = Port::new(sheet, self.allocate(), 1 - end);
        let mut copy = segment(port.in_project(self)?, other.arrow, second[0], second[1]);
        let cross = self.new_joint();
        copy.cross[other.end] = cross;
        let old = port.change(self)?;
        if old.ends() != first {
            [old.a, old.b] = first;
            old.reroute();
        }
        port.assign(self, cross)?;
        self.page_mut(sheet).unwrap().arrows.push(copy);
        Ok((port, other))
    }

    /// Dialog variant with a preferred attachment at the centre.
    pub fn through_arrow(&mut self, port: Port, sheet: Id, block: Id, side: Side) -> Result<Port> {
        self.through_connect(
            ThroughStart::Existing(port),
            sheet,
            End::Block(block, side, 0.5),
            "",
        )
        .map(|(_, other)| other)
    }
}
