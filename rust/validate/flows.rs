//! Only explicit joints transmit a shared label or connect an upstream
//! source to a downstream recipient. Do not turn around at a fork and
//! borrow a sibling's label. Stop at blocks, even when stream IDs match.
use crate::{Arrow, End, Id, Notation, Page};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Ports<'a> {
    pub inputs: Vec<&'a Arrow>,
    pub outputs: Vec<&'a Arrow>,
}

#[derive(Default)]
pub(super) struct Flows<'a> {
    pub ports: BTreeMap<Id, Ports<'a>>,
    pub labelled: BTreeSet<Id>,
    pub visible: BTreeSet<Id>,
    pub bypass: BTreeSet<Id>,
    pub returns: BTreeSet<Id>,
}

impl<'a> Flows<'a> {
    pub(super) fn new(page: &'a Page) -> Self {
        let mut flows = Self::default();
        for a in &page.arrows {
            if let Some(id) = a.a.block() {
                flows.ports.entry(id).or_default().outputs.push(a);
            }
            if let Some(id) = a.b.block() {
                flows.ports.entry(id).or_default().inputs.push(a);
            }
        }
        for direction in [0, 1] {
            let mut next = BTreeMap::<Id, Vec<&'a Arrow>>::new();
            for a in &page.arrows {
                if let End::Joint(id, _) = a.ends()[direction] {
                    next.entry(id).or_default().push(a);
                }
            }
            // A joint may be reached via several branches, or be cyclic
            // in a damaged project. Expand it once per search, without recursion.
            let trace = |mut queue: Vec<&'a Arrow>| {
                let mut expanded = BTreeSet::new();
                let mut visited = BTreeSet::new();
                while let Some(a) = queue.pop() {
                    if visited.insert(a.id)
                        && let End::Joint(id, _) = a.ends()[1 - direction]
                        && expanded.insert(id)
                        && let Some(more) = next.get(&id)
                    {
                        queue.extend(more);
                    }
                }
                visited
            };
            let labels = page.arrows.iter().filter(|a| !a.name.trim().is_empty());
            flows.labelled.extend(trace(labels.clone().collect()));
            flows
                .visible
                .extend(trace(labels.filter(|a| !a.hidden).collect()));

            if direction == 1 || page.notation != Notation::Dfd {
                continue;
            }
            let mut objects = vec![];
            for b in &page.blocks {
                let Some(ports) = flows.ports.get(&b.id) else {
                    continue;
                };
                if !b.process() {
                    objects.extend(ports.outputs.iter().copied());
                } else if !ports.inputs.is_empty() && !ports.outputs.is_empty() {
                    let through = trace(ports.outputs.clone());
                    for a in &ports.inputs {
                        if through.contains(&a.id) {
                            flows.returns.insert(a.id);
                        }
                    }
                }
            }
            let from_object = trace(objects);
            for b in page.blocks.iter().filter(|b| !b.process()) {
                if let Some(ports) = flows.ports.get(&b.id) {
                    for a in &ports.inputs {
                        if from_object.contains(&a.id) {
                            flows.bypass.insert(a.id);
                        }
                    }
                }
            }
        }
        flows
    }
}
