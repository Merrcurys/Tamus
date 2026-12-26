//! Follow a flow in either direction, without treating a stream name or ID
//! as a connection. Different branches at a fork may change their names.
//! A joint is local to a sheet. Only a paired port can cross a sheet boundary.
use crate::{
    Arrow, End, Id, Model, Notation,
    hierarchy::{Interface, Interfaces, Port},
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Segment {
    pub page: Id,
    pub arrow: Id,
}
impl Segment {
    pub fn new(page: Id, arrow: Id) -> Self {
        Self { page, arrow }
    }
    fn port(self, end: usize) -> Port {
        Port::new(self.page, self.arrow, end)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Upstream,
    Selected,
    Downstream,
    Both,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Step {
    #[serde(flatten)]
    pub segment: Segment,
    pub code: String,
    pub name: String,
    pub direction: Direction,
    pub distance: usize,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stop {
    Block,
    Boundary,
    Free,
    OpenJoint,
    Tunnel,
    Inherited,
    Missing,
}
impl Stop {
    pub fn title(self) -> &'static str {
        match self {
            Self::Block => "Блок",
            Self::Boundary => "Граница",
            Self::Free => "Свободный конец",
            Self::OpenJoint => "Разрыв в узле",
            Self::Tunnel => "Тоннель",
            Self::Inherited => "Наследование в отчётах",
            Self::Missing => "Нет продолжения",
        }
    }
    pub fn unfinished(self) -> bool {
        matches!(self, Self::Missing | Self::Free | Self::OpenJoint)
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Terminal {
    #[serde(flatten)]
    pub segment: Segment,
    pub code: String,
    pub block: Option<Id>,
    pub block_code: String,
    pub name: String,
    pub role: String,
    pub stop: Stop,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Trace {
    pub selected: Segment,
    pub name: String,
    pub sources: Vec<Terminal>,
    pub destinations: Vec<Terminal>,
    pub steps: Vec<Step>,
    pub cycle: bool,
    #[serde(skip)]
    previous: BTreeMap<Segment, Segment>,
}
impl Trace {
    /// One shortest directed route between the selected segment and a
    /// reachable target. Shared tails are stored only once.
    pub fn path_to(&self, mut target: Segment) -> Option<Vec<Segment>> {
        let mut path = vec![target];
        while target != self.selected {
            target = *self.previous.get(&target)?;
            path.push(target);
        }
        path.reverse();
        Some(path)
    }
    pub fn pages(&self) -> usize {
        self.steps
            .iter()
            .map(|s| s.segment.page)
            .collect::<BTreeSet<_>>()
            .len()
    }
    pub fn unfinished(&self) -> usize {
        self.sources
            .iter()
            .chain(&self.destinations)
            .filter(|x| x.stop.unfinished())
            .count()
    }
}

// One vertex per physical connection. Expanding each vertex once avoids a
// quadratic fan-in × fan-out explosion at large junctions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Node {
    Joint(Id, Id),
    Pair(Port),
    End(Port),
}
struct Edge<'a> {
    arrow: &'a Arrow,
    nodes: [Node; 2],
    stops: [Stop; 2],
}
struct Walk {
    distances: BTreeMap<Segment, usize>,
    previous: BTreeMap<Segment, Segment>,
    terminals: Vec<Terminal>,
}
pub struct Graph<'a> {
    model: &'a Model,
    codes: BTreeMap<Id, String>,
    edges: BTreeMap<Segment, Edge<'a>>,
    nodes: BTreeMap<Node, [Vec<Segment>; 2]>,
}
impl<'a> Graph<'a> {
    pub fn new(model: &'a Model) -> Self {
        let interfaces = Interfaces::new(model);
        let mut graph = Self {
            model,
            codes: model.tree().into_iter().map(|t| (t.id, t.code)).collect(),
            edges: BTreeMap::new(),
            nodes: BTreeMap::new(),
        };
        // A Ramus leaf can have reserved port stubs left by automatic
        // synchronisation. They don't define a decomposition. A pass-through
        // between two borders, even with no blocks, is a real connection.
        let stubs = model
            .pages
            .values()
            .filter(|sheet| {
                sheet.id != model.root
                    && sheet.blocks.is_empty()
                    && sheet.arrows.iter().all(|a| {
                        matches!(
                            (a.a, a.b),
                            (End::Free(_), End::Border(..)) | (End::Border(..), End::Free(_))
                        )
                    })
            })
            .map(|d| d.id)
            .collect::<BTreeSet<_>>();
        for sheet in model.pages.values() {
            for arrow in &sheet.arrows {
                let key = Segment::new(sheet.id, arrow.id);
                let mut edge = Edge {
                    arrow,
                    nodes: [Node::End(key.port(0)), Node::End(key.port(1))],
                    stops: [Stop::Block; 2],
                };
                for (i, end) in arrow.ends().into_iter().enumerate() {
                    let p = key.port(i);
                    let mut stop = match end {
                        End::Block(..) => Stop::Block,
                        End::Border(..) => Stop::Boundary,
                        End::Free(..) => Stop::Free,
                        End::Joint(id, _) => {
                            if id >= 0 {
                                edge.nodes[i] = Node::Joint(sheet.id, id);
                            }
                            Stop::OpenJoint
                        }
                    };
                    match interfaces.state(p) {
                        Interface::Linked(other)
                            if stubs.contains(&other.page) || stubs.contains(&p.page) => {}
                        Interface::Linked(other) | Interface::Through(other) => {
                            edge.nodes[i] = Node::Pair(p.min(other));
                        }
                        Interface::Hidden => stop = Stop::Tunnel,
                        Interface::Inherited => stop = Stop::Inherited,
                        Interface::Missing => stop = Stop::Missing,
                        Interface::Local => (),
                    }
                    edge.stops[i] = stop;
                    graph.nodes.entry(edge.nodes[i]).or_default()[i].push(key);
                }
                graph.edges.insert(key, edge);
            }
        }
        graph
    }
    fn code(&self, id: Id) -> String {
        self.codes
            .get(&id)
            .cloned()
            .unwrap_or_else(|| format!("#{id}"))
    }
    fn terminal(&self, segment: Segment, end: usize) -> Terminal {
        let edge = &self.edges[&segment];
        let anchor = edge.arrow.ends()[end];
        let stop = edge.stops[end];
        let page = &self.model.pages[&segment.page];
        let block = anchor.block();
        let name = block
            .and_then(|id| page.block(id))
            .map(|b| b.name.as_str())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                if block.is_some() {
                    Some("Без названия")
                } else {
                    None
                }
            })
            .unwrap_or_else(|| stop.title())
            .to_owned();
        let role = if page.notation == Notation::Idef0 {
            anchor.side().map(|s| s.role()).unwrap_or_default()
        } else if end == 0 {
            "источник"
        } else {
            "получатель"
        };
        Terminal {
            segment,
            code: self.code(segment.page),
            block,
            block_code: block
                .and_then(|id| self.codes.get(&id).cloned())
                .unwrap_or_default(),
            name,
            role: role.into(),
            stop,
        }
    }
    fn walk(&self, start: Segment, end: usize) -> Walk {
        let mut previous = BTreeMap::new();
        let mut queue = VecDeque::from([start]);
        let mut distances = BTreeMap::from([(start, 0)]);
        let mut expanded = BTreeSet::new();
        let mut terminals = vec![];
        while let Some(key) = queue.pop_front() {
            let node = self.edges[&key].nodes[end];
            let next = &self.nodes[&node][1 - end];
            if next.is_empty() {
                terminals.push(self.terminal(key, end));
                continue;
            }
            if !expanded.insert(node) {
                continue;
            }
            let distance = distances[&key] + 1;
            for &other in next {
                if let std::collections::btree_map::Entry::Vacant(slot) = distances.entry(other) {
                    slot.insert(distance);
                    previous.insert(other, key);
                    queue.push_back(other);
                }
            }
        }
        Walk {
            distances,
            previous,
            terminals,
        }
    }
    // Kahn's algorithm on the visited subgraph only. Two paths which
    // converge after a fork are not a cycle.
    fn has_cycle(&self, keys: &BTreeSet<Segment>) -> bool {
        let mut degree = BTreeMap::<Node, usize>::new();
        for key in keys {
            let [from, to] = self.edges[key].nodes;
            degree.entry(from).or_default();
            *degree.entry(to).or_default() += 1;
        }
        let mut ready = degree
            .iter()
            .filter_map(|(&k, &n)| (n == 0).then_some(k))
            .collect::<Vec<_>>();
        let mut count = 0;
        while let Some(node) = ready.pop() {
            count += 1;
            for edge in &self.nodes[&node][0] {
                if !keys.contains(edge) {
                    continue;
                }
                let to = self.edges[edge].nodes[1];
                let d = degree.get_mut(&to).expect("visited vertex");
                *d -= 1;
                if *d == 0 {
                    ready.push(to);
                }
            }
        }
        count < degree.len()
    }
    pub fn trace(&self, selected: Segment) -> Result<Trace> {
        let edge = self
            .edges
            .get(&selected)
            .context("Стрелка отсутствует на листе")?;
        let Walk {
            distances: up,
            previous: back,
            terminals: sources,
        } = self.walk(selected, 0);
        let Walk {
            distances: down,
            previous: forward,
            terminals: destinations,
        } = self.walk(selected, 1);
        let mut previous = BTreeMap::new();
        let keys = up
            .keys()
            .chain(down.keys())
            .copied()
            .collect::<BTreeSet<_>>();
        let cycle = self.has_cycle(&keys);
        let mut steps = Vec::with_capacity(keys.len());
        for key in keys {
            let (direction, distance) = match (up.get(&key), down.get(&key)) {
                (Some(0), Some(0)) => (Direction::Selected, 0),
                (Some(a), Some(b)) => (Direction::Both, *a.min(b)),
                (Some(a), _) => (Direction::Upstream, *a),
                (_, Some(b)) => (Direction::Downstream, *b),
                _ => unreachable!(),
            };
            let via = match direction {
                Direction::Selected => None,
                Direction::Upstream => back.get(&key),
                Direction::Downstream => forward.get(&key),
                Direction::Both if up[&key] <= down[&key] => back.get(&key),
                Direction::Both => forward.get(&key),
            };
            if let Some(&via) = via {
                previous.insert(key, via);
            }
            steps.push(Step {
                segment: key,
                code: self.code(key.page),
                name: self.edges[&key].arrow.name.clone(),
                direction,
                distance,
            });
        }
        steps.sort_by_key(|s| match s.direction {
            Direction::Upstream => (0, usize::MAX - s.distance),
            Direction::Selected => (1, 0),
            Direction::Both => (2, s.distance),
            Direction::Downstream => (3, s.distance),
        });
        Ok(Trace {
            selected,
            name: edge.arrow.name.clone(),
            sources,
            destinations,
            steps,
            cycle,
            previous,
        })
    }
}
impl Model {
    pub fn trace(&self, page: Id, arrow: Id) -> Result<Trace> {
        ensure!(self.pages.contains_key(&page), "Нет листа в модели");
        Graph::new(self).trace(Segment::new(page, arrow))
    }
}

impl std::fmt::Display for Trace {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        writeln!(
            f,
            "{}  ·  #{}  ·  листов {}  ·  участков {}",
            self.name,
            self.selected.arrow,
            self.pages(),
            self.steps.len()
        )?;
        for (title, items) in [
            ("Источники", &self.sources),
            ("Получатели", &self.destinations),
        ] {
            writeln!(f, "{title}  ·  {}", items.len())?;
            for item in items {
                let code = if item.block_code.is_empty() {
                    &item.code
                } else {
                    &item.block_code
                };
                let reason = if item.block.is_some() && item.stop != Stop::Block {
                    format!("  ·  {}", item.stop.title())
                } else {
                    String::new()
                };
                writeln!(
                    f,
                    "  {code}  {}{}{}  ({} #{})",
                    item.name,
                    if item.role.is_empty() {
                        String::new()
                    } else {
                        format!("  ·  {}", item.role)
                    },
                    reason,
                    item.code,
                    item.segment.arrow
                )?;
            }
        }
        writeln!(f, "Участки потока")?;
        for step in &self.steps {
            let arrow = match step.direction {
                Direction::Selected => "•",
                Direction::Upstream => "←",
                Direction::Downstream => "→",
                Direction::Both => "↔",
            };
            writeln!(
                f,
                "  {arrow}  {} #{}  {}",
                step.code, step.segment.arrow, step.name
            )?;
        }
        if self.cycle {
            writeln!(f, "В потоке есть цикл")?;
        }
        writeln!(f, "Незавершённых концов {}", self.unfinished())?;
        Ok(())
    }
}
