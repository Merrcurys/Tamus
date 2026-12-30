//! A cut reserves the selection. Only a successful paste mutates the project.
//! Keep element identities: nested sheets, attributes and catalog references
//! must travel with the original objects, even before a first save.
use super::*;
use crate::{
    Side,
    hierarchy::{Interfaces, Port, free_slot, segment},
};

pub struct PendingMove {
    source: Id,
    revision: u64,
    selection: Vec<Selection>,
    objects: Fragment,
}

#[derive(Default, Debug, Eq, PartialEq)]
pub struct MoveReport {
    pub continued: usize,
    pub joined: usize,
    pub moved: usize,
}

impl Session {
    pub fn prepare_move(&self) -> Option<PendingMove> {
        Some(PendingMove {
            source: self.page_id(),
            revision: self.revision(),
            selection: self.selection().to_vec(),
            objects: self.copy()?,
        })
    }

    pub fn move_here(&mut self, pending: &PendingMove) -> Result<MoveReport> {
        ensure!(
            pending.current(self),
            "Проект изменился. Выберите объекты для переноса ещё раз."
        );
        let dest = self.page_id();
        if pending.source == dest {
            self.select_many(pending.selection.clone());
            return Ok(MoveReport::default());
        }
        let (selection, report) = self.edit("Перенос между листами", |p| {
            p.check_block_addition(dest, pending.objects.blocks.len())?;
            pending.apply(p, dest)
        })?;
        self.select_many(selection);
        Ok(report)
    }
}

impl PendingMove {
    pub fn current(&self, doc: &Session) -> bool {
        self.revision == doc.revision()
            && self
                .objects
                .origin
                .upgrade()
                .is_some_and(|o| Arc::ptr_eq(&o, &doc.origin))
    }
    pub fn source(&self) -> Id {
        self.source
    }
    pub fn selection(&self) -> &[Selection] {
        &self.selection
    }

    fn apply(&self, project: &mut Project, dest: Id) -> Result<(Vec<Selection>, MoveReport)> {
        let model = project.model(self.source).context("Исходный лист закрыт")?;
        let mut from = model.pages[&self.source].clone();
        let mut to = model.pages.get(&dest).context(
            "Перенос доступен внутри одной модели. Для другой модели используйте «Копировать в файл»."
        )?.clone();
        let ids = self
            .objects
            .blocks
            .iter()
            .map(|b| b.id)
            .collect::<BTreeSet<_>>();
        let mut parents = model
            .tree()
            .into_iter()
            .map(|node| (node.id, node.parent))
            .collect::<BTreeMap<_, _>>();
        let mut node = dest;
        while let Some(parent) = parents.remove(&node) {
            ensure!(
                !ids.contains(&node),
                "Процесс нельзя перенести внутрь его собственной декомпозиции"
            );
            node = parent;
        }
        ensure!(
            to.notation != Notation::Idef0 || self.objects.blocks.iter().all(Block::process),
            "На лист IDEF0 можно перенести только процессы, стрелки и надписи"
        );
        for b in from.blocks.iter().filter(|b| b.dfds_role() && b.owner >= 0) {
            ensure!(
                ids.contains(&b.id) == ids.contains(&b.owner),
                "Выделите процесс вместе с ролью «{}» или сначала отвяжите роль",
                b.name
            );
        }
        let way = if from.block(dest).is_some() {
            Way::Down
        } else if to.block(from.id).is_some() {
            Way::Up
        } else {
            Way::Across
        };
        let (delta, clear) = self.objects.position(&to, Point::default(), true)?;
        ensure!(
            clear,
            "Для группы нет свободного места. Увеличьте лист или выберите меньше блоков."
        );
        let mut selected = self.place_objects(&mut from, &mut to, delta);
        let boundary = Boundary::new(&self.objects, &from, &ids);
        let index = Interfaces::new(model);
        let mut joins = BTreeMap::new();
        for edge in &from.arrows {
            for end in 0..2 {
                if let Some(other) = index.state(Port::new(self.source, edge.id, end)).paired()
                    && other.page == dest
                {
                    joins.insert((edge.id, end), other);
                }
            }
        }
        let context = model.root == dest || model.root == from.id;
        let mut report = MoveReport::default();
        let mut bridges = vec![];
        for mut edge in std::mem::take(&mut from.arrows) {
            let travel = boundary.travels(&edge);
            if travel == [false, false] {
                ensure!(
                    !boundary.marked.contains(&edge.id),
                    "Стрелка «{}» остаётся на исходном листе. Выделите связанные с ней блоки или снимите выделение со стрелки.",
                    edge.name
                );
                from.arrows.push(edge);
                continue;
            }
            let anchors = translate(&edge, travel, delta, &to)?;
            let explicit = self.selection.contains(&Selection::Arrow(edge.id));
            if travel == [true, true] {
                [edge.a, edge.b] = anchors;
                edge.invalidate_caption();
                edge.label = edge.label.map(|r| r.moved(delta).inside(to.area()));
                edge.translate_bends(delta, to.area(), &to.blocks);
                if explicit {
                    selected.push(Selection::Arrow(edge.id));
                }
                to.arrows.push(edge);
            } else {
                let i = usize::from(travel[1]);
                if let Some(port) = joins.get(&(edge.id, 1 - i)) {
                    let id = rejoin(&mut to, *port, &edge, i, anchors[i])?;
                    if explicit {
                        selected.push(Selection::Arrow(id));
                    }
                    report.joined += 1;
                } else {
                    ensure!(
                        !context || way != Way::Across,
                        "Для стрелки «{}» на контекстном листе сначала выберите соседний уровень",
                        edge.name
                    );
                    ensure!(
                        anchors[1 - i].block() != Some(dest),
                        "У блока назначения есть прямая связь с переносимым процессом. Согласуйте её с декомпозицией."
                    );
                    bridges.push(Bridge {
                        edge,
                        end: i,
                        anchor: anchors[i],
                        explicit,
                    });
                }
            }
        }
        from.blocks.retain(|b| !ids.contains(&b.id));
        for bridge in bridges {
            let explicit = bridge.explicit;
            let arrow = bridge.connect(project, &mut from, &mut to, way)?;
            if explicit {
                selected.push(Selection::Arrow(arrow));
            }
            report.continued += 1;
        }
        report.moved = selected.len();
        let m = project.model_mut(self.source).unwrap();
        m.pages.insert(self.source, from);
        m.pages.insert(dest, to);
        m.ensure_consistent()?;
        Ok((selected, report))
    }

    fn place_objects(&self, from: &mut Page, to: &mut Page, delta: Point) -> Vec<Selection> {
        let mut selected = vec![];
        let mut moved = BTreeMap::new();
        for mut b in self.objects.blocks.iter().cloned() {
            selected.push(Selection::Block(b.id));
            b.rect = b.rect.moved(delta);
            moved.insert(b.id, b.rect);
            to.blocks.push(b);
        }
        to.place_blocks(moved, None);
        for mut n in self.objects.notes.iter().cloned() {
            n.rect = n.rect.moved(delta);
            selected.push(Selection::Note(to.notes.len()));
            to.notes.push(n);
        }
        let mut idx = 0;
        from.notes.retain(|_| {
            idx += 1;
            !self.selection.contains(&Selection::Note(idx - 1))
        });

        selected
    }
}

// A fork travels with the group when it lies on a complete selected path,
// or every incident sector was selected. Other forks stay on the old sheet.
struct Boundary<'a> {
    blocks: &'a BTreeSet<Id>,
    joints: BTreeSet<Id>,
    marked: BTreeSet<Id>,
}
impl<'a> Boundary<'a> {
    fn new(objects: &Fragment, from: &Page, ids: &'a BTreeSet<Id>) -> Self {
        let inside = reach(from, ids, false);
        let back = reach(from, ids, true);
        let mut joints = inside.intersection(&back).copied().collect::<BTreeSet<_>>();
        let marked = objects.arrows.iter().map(|e| e.id).collect::<BTreeSet<_>>();
        let mut whole = BTreeMap::<Id, bool>::new();
        for edge in &from.arrows {
            for port in edge.ends() {
                if let End::Joint(id, _) = port {
                    *whole.entry(id).or_insert(true) &= marked.contains(&edge.id);
                }
            }
        }
        joints.extend(whole.into_iter().filter_map(|(id, all)| all.then_some(id)));
        Self {
            blocks: ids,
            joints,
            marked,
        }
    }

    fn travels(&self, edge: &Arrow) -> [bool; 2] {
        let mut travel = edge.ends().map(|anchor| match anchor {
            End::Block(id, ..) => self.blocks.contains(&id),
            End::Joint(id, ..) => self.joints.contains(&id),
            End::Free(_) => self.marked.contains(&edge.id),
            End::Border(..) => false,
        });
        for (end, anchor) in edge.ends().iter().enumerate() {
            if matches!(anchor, End::Free(_)) && travel[1 - end] {
                travel[end] = true;
            }
        }
        travel
    }
}

fn translate(edge: &Arrow, travel: [bool; 2], delta: Point, to: &Page) -> Result<[End; 2]> {
    let mut anchors = edge.ends();
    for (i, anchor) in anchors.iter_mut().enumerate() {
        if !travel[i] {
            continue;
        }
        if let End::Joint(_, p) | End::Free(p) = anchor {
            *p = *p + delta;
            ensure!(
                to.area().contains(*p),
                "Конец стрелки выходит за границы листа"
            );
        }

        ensure!(
            to.notation != Notation::Idef0
                || anchor.source().is_none_or(|source| source == (i == 0)),
            "Проверьте направление стрелки «{}» для IDEF0",
            edge.name
        );
    }
    Ok(anchors)
}

// The stationary endpoint continues onto the chosen destination. Collapse
// the two halves only for an exact pair, never by label or side alone.
fn rejoin(to: &mut Page, port: Port, edge: &Arrow, i: usize, anchor: End) -> Result<Id> {
    let matched = to
        .arrows
        .iter_mut()
        .find(|e| e.id == port.arrow)
        .context("Нет парного отрезка")?;
    ensure!(
        matched.stream == edge.stream && matched.name == edge.name,
        "У соединённых стрелок разные потоки или названия. Согласуйте «{}» на обоих листах перед переносом.",
        edge.name
    );
    if i == 0 {
        matched.a = anchor;
    } else {
        matched.b = anchor;
    }
    matched.cross[i] = edge.cross[i];
    matched.tunnel[i] = edge.tunnel[i];
    matched.reroute();
    Ok(matched.id)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Up,
    Down,
    Across,
}
struct Bridge {
    edge: Arrow,
    end: usize,
    anchor: End,
    explicit: bool,
}

impl Bridge {
    fn connect(self, p: &mut Project, source: &mut Page, dest: &mut Page, way: Way) -> Result<Id> {
        let i = self.end;
        let mut edge = self.edge;
        let stationary = edge.ends()[1 - i];
        let old_pos = source.pos(stationary);
        let new_pos = dest.pos(self.anchor);
        let inlet = |anchor: End| match anchor.side() {
            Some(Side::Top) => Side::Top,
            Some(Side::Bottom) => Side::Bottom,
            _ => Side::Left,
        };
        let entering = if i == 0 {
            Side::Right
        } else {
            inlet(self.anchor)
        };
        let leaving = if i == 1 {
            Side::Right
        } else {
            inlet(stationary)
        };
        let border = |d: &Page, side: Side, position: Point| {
            End::Border(
                side,
                free_slot(d, None, side, side.fraction(d.area(), position)),
            )
        };
        let process =
            |d: &Page, id: Id, side: Side| End::Block(id, side, free_slot(d, Some(id), side, 0.5));
        let (old, new) = match way {
            Way::Down => (
                process(source, dest.id, entering),
                border(dest, entering, new_pos),
            ),
            Way::Up => (
                border(source, leaving, old_pos),
                process(dest, source.id, leaving),
            ),
            Way::Across => (
                border(source, leaving, old_pos),
                border(dest, entering, new_pos),
            ),
        };
        ensure!(
            old_pos.distance(source.pos(old)) > 0.1 && new_pos.distance(dest.pos(new)) > 0.1,
            "При переносе совпадают концы стрелки «{}». Отодвиньте блок от края.",
            edge.name
        );
        let pair = p.new_joint();
        let mut ends = [new; 2];
        ends[i] = self.anchor;
        let id = p.allocate();
        let mut added = segment(&edge, id, ends[0], ends[1]);
        added.cross[i] = edge.cross[i];
        added.tunnel[i] = edge.tunnel[i];
        added.cross[1 - i] = pair;
        added.hidden = edge.hidden;
        if i == 0 {
            edge.a = old;
        } else {
            edge.b = old;
        }
        edge.cross[i] = pair;
        edge.tunnel[i] = 0;
        edge.reroute();
        source.arrows.push(edge);
        dest.arrows.push(added);
        Ok(id)
    }
}
