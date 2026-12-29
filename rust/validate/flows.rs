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

// Splitting an arrow hides the repeated caption on the new segment. An
// imported RSF may give that segment a separate stream ID, or override its
// text locally while keeping the original ID. Compare displayed text.
fn visible_labels(page: &Page) -> BTreeSet<Id> {
    let mut visible = BTreeSet::new();
    if page.notation == Notation::Dfds || !page.arrows.iter().any(|a| a.hidden) {
        return visible;
    }
    let labels = page
        .arrows
        .iter()
        .map(|a| super::names::normalized(&a.name))
        .collect::<Vec<_>>();
    let hidden = page
        .arrows
        .iter()
        .zip(&labels)
        .filter_map(|(a, name)| a.hidden.then_some(name.as_str()))
        .collect::<BTreeSet<_>>();
    for direction in [0, 1] {
        let mut next = BTreeMap::<_, Vec<_>>::new();
        let mut sources = BTreeMap::<_, Vec<_>>::new();
        for (a, label) in page.arrows.iter().zip(&labels) {
            let ends = a.ends();
            if !a.hidden && !label.is_empty() {
                if hidden.contains(label.as_str())
                    && let End::Joint(id, _) = ends[1 - direction]
                {
                    sources.entry(label.as_str()).or_default().push(id);
                }
            } else if let End::Joint(id, _) = ends[direction] {
                next.entry((id, label.as_str())).or_default().push(a);
            }
        }
        // Empty segments transmit a shared caption. A different local name
        // stops it. Never switch direction at a fork to reach a sibling.
        // Forget visited joints between names so even merged flows with a
        // long unnamed trunk need only linear space on large imported sheets.
        for (text, mut pending) in sources {
            let mut seen = BTreeSet::new();
            while let Some(joint) = pending.pop() {
                if !seen.insert(joint) {
                    continue;
                }
                for name in [text, ""] {
                    for a in next.get(&(joint, name)).into_iter().flatten() {
                        visible.insert(a.id);
                        if let End::Joint(id, _) = a.ends()[1 - direction] {
                            pending.push(id);
                        }
                    }
                }
            }
        }
    }
    visible
}

impl<'a> Flows<'a> {
    pub(super) fn new(page: &'a Page) -> Self {
        let mut flows = Self {
            visible: visible_labels(page),
            ..Self::default()
        };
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
            flows.labelled.extend(trace(labels.collect()));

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Point, Project, Side, validate::Rule};

    #[test]
    fn hidden_override_needs_its_own_caption_after_rsf_roundtrip() {
        let mut p = Project::demo();
        let root = p.models[0].root;
        let input = p
            .page(root)
            .unwrap()
            .arrows
            .iter()
            .find(|a| matches!(a.a, End::Border(Side::Left, _)))
            .unwrap()
            .id;
        p.split(root, input, Point::new(120., 222.)).unwrap();
        let tail = p.page(root).unwrap().arrows.last().unwrap().id;
        let hidden = |p: &Project| {
            p.models[0]
                .page_issues(root)
                .iter()
                .any(|i| i.rule == Rule::HiddenLabel && i.object == Some(tail))
        };
        assert!(!hidden(&p));
        let a = p.page_mut(root).unwrap().arrows.last_mut().unwrap();
        assert!(a.hidden);
        a.alternative = true;
        a.name = "Отклонённый заказ".into();
        assert!(hidden(&p));
        assert!(hidden(&Project::from_rsf(&p.rsf().unwrap()).unwrap()));
    }

    #[test]
    fn shared_caption_can_cross_empty_segments_but_not_renamed_segments_or_siblings() {
        let mut d = Page::new(1, Notation::Dfd);
        let edge = |s| End::Border(s, 0.5);
        let first = End::Joint(10, Point::new(260., 210.));
        let second = End::Joint(11, Point::new(460., 210.));
        d.arrows = vec![
            Arrow::new(2, 20, edge(Side::Left), first, "Статус  заказа"),
            Arrow::new(3, 21, first, second, ""),
            Arrow::new(4, 22, second, edge(Side::Right), " статус ЗАКАЗА "),
            Arrow::new(5, 23, second, edge(Side::Bottom), "Статус заказа"),
        ];
        d.arrows[2].hidden = true;
        assert!(visible_labels(&d).contains(&4));
        d.arrows[1].name = "Номер заказа".into();
        assert!(!visible_labels(&d).contains(&4));
        for a in &mut d.arrows {
            a.reversed();
        }
        assert!(!visible_labels(&d).contains(&4));
        d.arrows[1].name.clear();
        assert!(visible_labels(&d).contains(&4));
    }
}
