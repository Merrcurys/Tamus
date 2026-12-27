//! Ordering uses Ramus' links between siblings. Moving an entry never
//! replaces a template or changes the identifiers of its children.
use super::{Context, Database, GROUP, Id, Project, Result, ensure};
use crate::catalog::check_branch;
use std::collections::{BTreeMap, BTreeSet};

/// A destination stays meaningful even if the source precedes the target.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReportDrop {
    /// Append to a parent. The root is -1.
    Into(Id),
    Before(Id),
    After(Id),
}

type Groups = BTreeMap<Id, Vec<Id>>;

impl Database {
    pub fn report_group(&self) -> Id {
        self.system(GROUP)
    }

    fn sorted_reports(&self) -> Groups {
        let mut groups = Groups::new();
        for row in self.reports() {
            groups.entry(row.parent).or_default().push(row.id);
        }
        groups.retain(|_, items| {
            let old = items.clone();
            items.sort_by_cached_key(|&id| self.label(id).to_lowercase());
            *items != old
        });
        groups
    }

    pub fn reports_need_sort(&self) -> bool {
        !self.sorted_reports().is_empty()
    }

    fn report_move(&self, id: Id, to: ReportDrop) -> Result<Groups> {
        self.check_report(id)?;
        let q = self.report_group();
        let old = self.parent(id);
        let parent = match to {
            ReportDrop::Into(parent) => parent,
            ReportDrop::Before(target) | ReportDrop::After(target) => {
                self.check_report(target)?;
                ensure!(target != id, "Выберите другое место для отчёта");
                self.parent(target)
            }
        };
        let mut ancestor = parent;
        let mut seen = BTreeSet::from([id]);
        while ancestor != -1 {
            ensure!(
                seen.insert(ancestor),
                "Нельзя поместить отчёт внутрь самого себя или его потомка"
            );
            self.check_report(ancestor)?;
            ancestor = self.parent(ancestor);
        }
        let mut from = self.children(q, old);
        ensure!(
            from.contains(&id),
            "Сначала проверьте родителя отчёта #{id}"
        );
        let mut into = if old == parent {
            from.clone()
        } else {
            self.children(q, parent)
        };
        into.retain(|&child| child != id);
        let position = match to {
            ReportDrop::Into(_) => into.len(),
            ReportDrop::Before(target) | ReportDrop::After(target) => {
                into.iter()
                    .position(|&i| i == target)
                    .context("Не найден соседний отчёт")?
                    + usize::from(matches!(to, ReportDrop::After(_)))
            }
        };
        into.insert(position, id);
        if old == parent && from == into {
            return Ok(Groups::new());
        }
        let mut changed = Groups::from([(parent, into)]);
        if old != parent {
            from.retain(|&child| child != id);
            changed.insert(old, from);
        }
        Ok(changed)
    }

    pub fn report_move_changes_order(&self, id: Id, to: ReportDrop) -> Result<bool> {
        Ok(!self.report_move(id, to)?.is_empty())
    }

    fn write_report_order(&mut self, changed: Groups) -> Result<bool> {
        if changed.is_empty() {
            return Ok(false);
        }
        let a = self.attr("HierarchicalAttribute");
        ensure!(a >= 0, "Нет поля иерархии отчётов");
        // Validate every affected branch before mutating either one. Old
        // archives may contain multiple historical rows for a single link.
        for (&parent, items) in &changed {
            if parent != -1 {
                self.check_report(parent)?;
            }
            for &id in items {
                check_branch(self.element(id).context("Нет отчёта")?, "elements")?;
                let rows = self.cell_rows("hierarchicals", id, a);
                ensure!(
                    rows.len() <= 1,
                    "Есть несколько положений для отчёта #{id}. Проверьте историю веток."
                );
                for r in rows {
                    check_branch(r, "hierarchicals")?;
                }
            }
        }
        for (parent, items) in changed {
            self.reorder(parent, &items);
        }
        Ok(true)
    }
}

impl Project {
    /// Stable order within each branch, including the root.
    pub fn sort_reports(&mut self) -> Result<bool> {
        self.db.write_report_order(self.db.sorted_reports())
    }

    pub fn move_report(&mut self, id: Id, to: ReportDrop) -> Result<bool> {
        self.db.write_report_order(self.db.report_move(id, to)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::Template;

    #[test]
    fn history_or_duplicate_link_in_destination_rolls_back_both_branches() {
        let p = &mut Project::demo();
        let t = Template::default();
        let root = p.add_report(-1, "Январь", &t).unwrap();
        let other = p.add_report(-1, "Май", &t).unwrap();
        let nested = p.add_report(other, "Факт", &t).unwrap();
        p.add_report(other, "План", &t).unwrap();
        for duplicate in [false, true] {
            let mut p = p.clone();
            let link =
                p.db.edit("hierarchicals")
                    .iter_mut()
                    .find(|r| r.element() == nested)
                    .unwrap();
            if duplicate {
                let copy = link.clone();
                p.db.push("hierarchicals", copy);
            } else {
                link.set("VALUE_BRANCH_ID", 3);
            }
            let bytes = p.rsf().unwrap();
            assert!(p.move_report(root, ReportDrop::Into(other)).is_err());
            assert!(p.sort_reports().is_err());
            assert_eq!(p.rsf().unwrap(), bytes);
        }
    }
}
