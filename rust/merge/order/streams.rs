//! The order of F_STREAM_ADDED rows is the order of the caption.
//! Status/deletion decisions belong to individual links. Resolve those
//! first, then permute only occupied slots of the same stream.
use super::{
    Conflict, Database, Id, Insertions, Map, Pick, Resolver, Row, Set, Target, combine, describe,
};
use anyhow::{Context, Result, ensure};

const TABLE: &str = "any_to_any_elements";

fn sequences(rows: &[Row], attr: Id) -> Map<Id, Vec<Id>> {
    let mut order = Map::<Id, Vec<Id>>::new();
    for row in rows.iter().filter(|r| r.live() && r.attr() == attr) {
        order
            .entry(row.element())
            .or_default()
            .push(row.id("OTHER_ELEMENT"));
    }
    order
}

fn sequence(
    db: &Database,
    stream: Id,
    sources: [&[Id]; 3],
    surviving: &Set<Id>,
    resolver: &mut Resolver<'_>,
) -> Result<Vec<Id>> {
    let [base, local, remote] = sources.map(|ids| {
        ids.iter()
            .copied()
            .filter(|id| surviving.contains(id))
            .collect::<Vec<_>>()
    });
    let [old, mine, theirs] =
        [&base, &local, &remote].map(|ids| ids.iter().copied().collect::<Set<_>>());
    ensure!(
        base.len() == old.len() && mine.len() == local.len() && theirs.len() == remote.len(),
        "Повторяются ссылки в составе потока #{stream}. Проверьте проект в исходном редакторе."
    );
    if local == remote {
        return Ok(local);
    }
    // Keep private insertions next to their shared neighbor, with the same
    // gap convention as table rows (server before local, appends last).
    let common = mine.intersection(&theirs).copied().collect::<Set<_>>();
    let mut private = Insertions::default();
    let right = private.separate(&remote, &common);
    let left = private.separate(&local, &common);
    let mut original = base;
    original.retain(|id| common.contains(id));
    // Both authors may have selected the same new catalog entry. It has no
    // old position. If the proposed gaps differ, do not add it twice.
    let (mut l, mut r) = (Insertions::default(), Insertions::default());
    let from_l = l.separate(&left, &old);
    let from_r = r.separate(&right, &old);
    let sorted = combine(
        db,
        Target::Stream(stream),
        &original,
        &from_l,
        &from_r,
        resolver,
    );
    let additions = if l == r {
        l
    } else {
        let first = left
            .iter()
            .zip(&right)
            .position(|(a, b)| a != b)
            .unwrap_or_default();
        let choice = resolver.choose(Conflict {
            key: format!("stream-insert/{stream}"),
            title: format!("Новые строки потока #{stream} · порядок вставки"),
            original: if original.is_empty() {
                "Нет общих строк".into()
            } else {
                describe(db, &original, first.min(original.len() - 1))
            },
            local: describe(db, &left, first),
            remote: describe(db, &right, first),
            order: None,
        });
        if choice == Pick::Local { l } else { r }
    };
    private.expand(additions.expand(sorted)?)
}

pub(in crate::merge) fn apply(
    base: &Database,
    local: &Database,
    remote: &Database,
    rows: &mut [Row],
    resolver: &mut Resolver<'_>,
) -> Result<()> {
    let attr = base.attr("F_STREAM_ADDED");
    if attr < 0 {
        return Ok(());
    }
    let [old, left, right] = [base, local, remote].map(|db| sequences(db.rows(TABLE), attr));
    let mut slots = Map::<Id, Vec<usize>>::new();
    for (i, r) in rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.live() && r.attr() == attr)
    {
        slots.entry(r.element()).or_default().push(i);
    }
    for (s, indices) in slots {
        if indices.len() < 2 {
            continue;
        }
        let sources =
            [&old, &left, &right].map(|lists| lists.get(&s).map_or(&[][..], Vec::as_slice));
        let current = indices
            .iter()
            .map(|&i| rows[i].id("OTHER_ELEMENT"))
            .collect::<Vec<_>>();
        let remaining = current.iter().copied().collect::<Set<_>>();
        ensure!(
            remaining.len() == indices.len(),
            "Состав потока #{s} содержит повторные ссылки."
        );
        let ordered = sequence(base, s, sources, &remaining, resolver)?;
        if ordered == current {
            continue;
        }
        let mut values = current
            .into_iter()
            .zip(indices.iter().map(|&i| rows[i].clone()))
            .collect::<Map<_, _>>();
        ensure!(
            ordered.len() == indices.len(),
            "Не удалось сохранить состав потока #{s}."
        );
        for (i, id) in indices.into_iter().zip(ordered) {
            rows[i] = values
                .remove(&id)
                .context("Не удалось определить место ссылки потока")?;
        }
    }
    Ok(())
}

/// Two sectors of the same stream may write different numeric sector prefixes
/// for the same status. Compare only the visible value in that case, but copy
/// a complete row from one side so its stored Ramus key is not rewritten.
pub(in crate::merge) fn status_pick(versions: [&[&Row]; 3]) -> Option<Pick> {
    let [base, local, remote] = versions.map(|rows| {
        let [r] = rows else {
            return None;
        };
        let raw = r.get("ELEMENT_STATUS");
        let text = match raw.split_once('|') {
            Some((key, value)) if !key.is_empty() && key.bytes().all(|c| c.is_ascii_digit()) => {
                value
            }
            _ => raw,
        };
        let mut row = (*r).clone();
        if text.is_empty() {
            row.clear("ELEMENT_STATUS");
        } else {
            row.set("ELEMENT_STATUS", text);
        }
        Some(row)
    });
    if versions.iter().any(|rows| rows.len() > 1) {
        return None;
    }
    super::automatic(&base, &local, &remote)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Project, merge::Choices};

    #[test]
    fn short_lists_with_additions_reorders_and_removals_keep_every_chosen_link_once() {
        fn sequences(prefix: &mut Vec<Id>, options: &[Id], dst: &mut Vec<Vec<Id>>) {
            dst.push(prefix.clone());
            for (i, &id) in options.iter().enumerate() {
                prefix.push(id);
                let mut next = options.to_vec();
                next.remove(i);
                sequences(prefix, &next, dst);
                prefix.pop();
            }
        }
        let db = Project::demo().db;
        let old = [11, 12, 13];
        let mut all = Vec::new();
        sequences(&mut Vec::new(), &[11, 12, 13, 14], &mut all);
        let empty = Choices::new();
        for local in &all {
            for remote in &all {
                // Three-way membership for booleans. A new link survives if
                // either side adds it. A base link survives if neither removes it.
                let kept = [11, 12, 13, 14]
                    .into_iter()
                    .filter(|i| {
                        if old.contains(i) {
                            local.contains(i) && remote.contains(i)
                        } else {
                            local.contains(i) || remote.contains(i)
                        }
                    })
                    .collect::<Set<_>>();
                let outcome = |choices: &Choices| {
                    let mut resolver = Resolver {
                        choices,
                        attachments: Map::new(),
                        pending: Map::new(),
                    };
                    let result =
                        sequence(&db, 17, [&old, local, remote], &kept, &mut resolver).unwrap();
                    assert_eq!(result.len(), kept.len(), "{local:?} {remote:?}");
                    assert_eq!(result.iter().copied().collect::<Set<_>>(), kept);
                    (result, resolver.pending.into_keys().collect::<Vec<_>>())
                };
                let (merged, disputes) = outcome(&empty);
                if local == remote || local == &old {
                    assert!(disputes.is_empty());
                    assert_eq!(&merged, remote);
                }
                if remote == &old {
                    assert!(disputes.is_empty());
                    assert_eq!(&merged, local);
                }
                for pick in [Pick::Local, Pick::Remote] {
                    let resolved = disputes
                        .iter()
                        .map(|k| (k.clone(), pick))
                        .collect::<Choices>();
                    assert!(outcome(&resolved).1.is_empty());
                }
            }
        }
    }
}
