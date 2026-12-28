//! Three-way merge for Ramus' singly linked lists of siblings. Picking
//! individual predecessor pointers can create a cycle even when BOTH input
//! lists are valid. Decide the sequence first, then write one chain.
pub(super) mod streams;
use super::{Conflict, Database, Id, Map, Pick, Resolver, Row, Set, automatic, ids, short};
use anyhow::{Context, Result, ensure};

const PREV: &str = "PREVIOUS_ELEMENT_ID";
type Group = (Id, Id); // qualifier and parent
#[derive(Default, Eq, PartialEq)]
struct Members {
    previous: Map<Id, Id>,
    repeated: bool,
}

fn children(db: &Database) -> Map<Group, Members> {
    let hierarchy = db.attr("HierarchicalAttribute");
    let ignored = [db.system("F_SECTORS"), db.system("F_STREAMS")];
    let mut groups = Map::<Group, Members>::new();
    for row in db
        .rows("hierarchicals")
        .iter()
        .filter(|r| r.attr() == hierarchy && r.live())
    {
        let Some(e) = db.element(row.element()).filter(|e| e.live()) else {
            continue;
        };
        if ignored.contains(&e.qualifier()) {
            continue;
        }
        let normalize = |v: Id| if v <= 0 { -1 } else { v };
        let group = (e.qualifier(), normalize(row.id("PARENT_ELEMENT_ID")));
        let members = groups.entry(group).or_default();
        members.repeated |= members
            .previous
            .insert(row.element(), normalize(row.id(PREV)))
            .is_some();
    }
    groups
}

impl Members {
    fn sequence(&self) -> Result<Vec<Id>> {
        ensure!(
            !self.repeated,
            "У объекта несколько позиций в группе. Сравните версии вручную."
        );
        let mut next = Map::new();
        for (&id, &prev) in &self.previous {
            ensure!(
                next.insert(prev, id).is_none(),
                "Неоднозначный порядок объектов после #{prev}. Сравните версии вручную."
            );
        }
        let mut items = Vec::with_capacity(next.len());
        let mut last = -1;
        while let Some(id) = next.remove(&last) {
            items.push(id);
            last = id;
        }
        ensure!(
            next.is_empty(),
            "В группе обнаружен цикл или пропущен предыдущий объект. Проверьте порядок вручную."
        );
        Ok(items)
    }
}

// Existing members must still belong to this parent on both sides. Insertions
// retain their order after the same anchor, with appends staying at the end.
#[derive(Default, Eq, PartialEq)]
struct Insertions {
    after: Map<Id, Vec<Id>>,
    tail: Vec<Id>,
}
impl Insertions {
    fn take(&mut self, sequence: &[Id], original: &Members, existing: &Set<Id>) -> Result<Vec<Id>> {
        let old = self.separate(sequence, existing);
        ensure!(
            old.len() == original.previous.len()
                && old.iter().all(|id| original.previous.contains_key(id)),
            "Изменились порядок и состав группы. Сравните переносы между родителями вручную."
        );
        Ok(old)
    }
    fn separate(&mut self, sequence: &[Id], existing: &Set<Id>) -> Vec<Id> {
        let mut old = Vec::new();
        let mut anchor = -1;
        let mut pending = Vec::new();
        for &id in sequence {
            if existing.contains(&id) {
                if !pending.is_empty() {
                    self.after.entry(anchor).or_default().append(&mut pending);
                }
                old.push(id);
                anchor = id;
            } else {
                pending.push(id);
            }
        }
        self.tail.append(&mut pending);
        old
    }

    fn link(self, order: Vec<Id>, links: &mut Map<Id, Id>) -> Result<()> {
        let mut last = -1;
        for id in self.expand(order)? {
            ensure!(
                links.insert(id, last).is_none(),
                "У объекта #{id} несколько мест в дереве"
            );
            last = id;
        }
        Ok(())
    }

    fn expand(mut self, order: Vec<Id>) -> Result<Vec<Id>> {
        let mut result = Vec::new();
        for anchor in std::iter::once(-1).chain(order) {
            if anchor >= 0 {
                result.push(anchor);
            }
            if let Some(items) = self.after.remove(&anchor) {
                result.extend(items);
            }
        }
        ensure!(
            self.after.is_empty(),
            "Не удалось найти место для новых объектов"
        );
        result.extend(self.tail);
        Ok(result)
    }
}

enum Target {
    Siblings(Group),
    Stream(Id),
}
impl Target {
    fn description(&self, db: &Database, start: usize, end: usize) -> (String, String) {
        let (key, title) = match *self {
            Self::Siblings((qualifier, parent)) => {
                let name = if parent > 0 {
                    db.label(parent)
                } else {
                    db.qualifier(qualifier)
                        .map_or("", |q| q.get("QUALIFIER_NAME"))
                };
                (
                    format!("order/{qualifier}/{parent}"),
                    format!("Порядок · {}", short(name)),
                )
            }
            Self::Stream(id) => (format!("stream-order/{id}"), format!("Состав потока #{id}")),
        };
        (
            format!("{key}/{start}-{end}"),
            format!("{title} · позиции {}–{}", start + 1, end + 1),
        )
    }
}

fn describe(db: &Database, ids: &[Id], focus: usize) -> String {
    // Keep the first different position visible even for very long lists.
    let start = focus.saturating_sub(1);
    let shown = ids[start..].iter().take(6);
    let mut items = shown
        .map(|&id| {
            let mut name = short(db.label(id));
            if name.chars().count() > 36 {
                name = name.chars().take(35).collect::<String>() + "…";
            }
            format!("{name} (#{id})")
        })
        .collect::<Vec<_>>();
    if start != 0 {
        items.insert(0, "…".into());
    }
    if ids.len() > start + 6 {
        items.push("…".into());
    }
    items.join(" → ")
}

// Split at each position where both permutations have exhausted the same
// set of old siblings. Independent moves can then be applied together.
// A disagreement in one interval never discards changes in another.
fn combine(
    db: &Database,
    target: Target,
    original: &[Id],
    local: &[Id],
    remote: &[Id],
    resolver: &mut Resolver<'_>,
) -> Vec<Id> {
    let positions = original
        .iter()
        .enumerate()
        .map(|(i, &id)| (id, i))
        .collect::<Map<_, _>>();
    let mut result = Vec::with_capacity(original.len());
    let mut start = 0;
    let mut furthest = 0;
    for i in 0..original.len() {
        furthest = furthest
            .max(positions[&local[i]])
            .max(positions[&remote[i]]);
        if furthest != i {
            continue;
        }
        let old = &original[start..=i];
        let mine = &local[start..=i];
        let theirs = &remote[start..=i];
        let side = automatic(old, mine, theirs).unwrap_or_else(|| {
            let first = mine
                .iter()
                .zip(theirs)
                .position(|(a, b)| a != b)
                .unwrap_or(0);
            let (key, title) = target.description(db, start, i);
            resolver.choose(Conflict {
                key,
                title,
                original: describe(db, old, first),
                local: describe(db, mine, first),
                remote: describe(db, theirs, first),
                order: Some(super::OrderReview {
                    first: start + 1,
                    rows: (0..old.len())
                        .map(|n| [old[n], mine[n], theirs[n]])
                        .collect(),
                }),
            })
        });
        result.extend_from_slice(if side == Pick::Local { mine } else { theirs });
        start = i + 1;
    }
    result
}

/// Supply normalized hierarchy rows solely to the ordinary cell merger.
/// Its comparisons of names, icons and other attributes remain unchanged.
/// The authors' snapshots are preserved for review, undo and publication.
pub(super) fn views(
    base: &Database,
    local: &Database,
    remote: &Database,
    resolver: &mut Resolver<'_>,
) -> Result<Option<[Vec<Row>; 3]>> {
    let existing = ids(base, "elements", "ELEMENT_ID");
    let [old, mine, theirs] = [base, local, remote].map(children);
    let keys = old
        .keys()
        .chain(mine.keys())
        .chain(theirs.keys())
        .collect::<Set<_>>();
    let empty = Members::default();
    let mut links = Map::new();
    for &group in keys {
        let b = old.get(&group).unwrap_or(&empty);
        let l = mine.get(&group).unwrap_or(&empty);
        let r = theirs.get(&group).unwrap_or(&empty);
        if l == b || r == b || l == r {
            continue;
        }
        let mut added = Insertions::default();
        let previous = b.sequence()?;
        // Objects already on the server precede local additions at the same gap.
        let right = added.take(&r.sequence()?, b, &existing)?;
        let left = added.take(&l.sequence()?, b, &existing)?;
        let ordered = combine(
            base,
            Target::Siblings(group),
            &previous,
            &left,
            &right,
            resolver,
        );
        added
            .link(ordered, &mut links)
            .context("Не удалось задать порядок объектов")?;
    }
    if links.is_empty() {
        return Ok(None);
    }
    Ok(Some([base, local, remote].map(|db| {
        let mut rows = db.rows("hierarchicals").to_vec();
        let attr = db.attr("HierarchicalAttribute");
        for row in &mut rows {
            if row.attr() == attr
                && row.live()
                && let Some(&prev) = links.get(&row.element())
            {
                row.set(PREV, prev);
            }
        }
        rows
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Project, merge::Choices};
    #[test]
    fn all_pairs_of_five_sibling_orders_keep_each_id_once_and_choices_stay_stable() {
        fn permutations(ids: &mut [Id; 5], start: usize, out: &mut Vec<[Id; 5]>) {
            if start == ids.len() {
                out.push(*ids);
                return;
            }
            for i in start..ids.len() {
                ids.swap(start, i);
                permutations(ids, start + 1, out);
                ids.swap(start, i);
            }
        }
        let base = [3, 4, 5, 6, 7];
        let db = Project::empty().db;
        let mut list = Vec::new();
        permutations(&mut base.clone(), 0, &mut list);
        assert_eq!(list.len(), 120);
        let merge = |local: &[Id], remote: &[Id], choices: &Choices| {
            let mut resolver = Resolver {
                choices,
                attachments: Map::new(),
                pending: Map::new(),
            };
            let result = combine(
                &db,
                Target::Siblings((14, -1)),
                &base,
                local,
                remote,
                &mut resolver,
            );
            let mut ids = result.clone();
            ids.sort_unstable();
            assert_eq!(ids, base);
            if local == remote || remote == base {
                assert_eq!(result, local);
            }
            if local == base {
                assert_eq!(result, remote);
            }
            (result, resolver.pending.into_keys().collect::<Vec<_>>())
        };
        for l in &list {
            for r in &list {
                let (_, conflicts) = merge(l, r, &Choices::new());
                let left = conflicts
                    .iter()
                    .cloned()
                    .map(|k| (k, Pick::Local))
                    .collect();
                let right = conflicts
                    .iter()
                    .cloned()
                    .map(|k| (k, Pick::Remote))
                    .collect();
                let (resolved, pending) = merge(l, r, &left);
                assert!(pending.is_empty());
                let (mirrored, pending) = merge(r, l, &right);
                assert!(pending.is_empty());
                assert_eq!(resolved, mirrored);
            }
        }
    }
}
