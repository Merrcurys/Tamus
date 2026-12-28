//! Store sheet-independent order by parent and predecessor, even in a filtered view.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ItemPosition {
    Before(Id),
    After(Id),
}

impl Database {
    fn check_order(&self, ids: &[Id]) -> Result<()> {
        let attr = self.attr("HierarchicalAttribute");
        let ids = ids.iter().copied().collect::<BTreeSet<_>>();
        let mut seen = BTreeSet::new();
        for r in self
            .rows("hierarchicals")
            .iter()
            .filter(|r| r.attr() == attr && ids.contains(&r.element()))
        {
            check_branch(r, "hierarchicals")?;
            ensure!(
                seen.insert(r.element()),
                "Повторяется порядок для элемента #{}.",
                r.element()
            );
        }
        Ok(())
    }

    /// The new children of the old parent are consecutive siblings. Going up
    /// places a branch directly after its former parent. Going down appends
    /// it to the previous sibling. Descendant identities do not change.
    pub fn change_item_depth(&mut self, id: Id, deeper: bool) -> Result<()> {
        let q = self.element(id).context("Нет элемента")?.qualifier();
        let parent = self.parent(id);
        let old = self.children(q, parent);
        self.check_order(&old)?;
        let (target, index) = if deeper {
            let at = old
                .iter()
                .position(|&n| n == id)
                .context("Нет элемента на этом уровне")?;
            let prev = at
                .checked_sub(1)
                .context("Нет предыдущего элемента на этом уровне")?;
            (old[prev], usize::MAX)
        } else {
            ensure!(parent >= 0, "Элемент уже в корне");
            let grand = self.parent(parent);
            let at = self
                .children(q, grand)
                .iter()
                .position(|&n| n == parent)
                .context("Нет родителя в дереве")?;
            (grand, at + 1)
        };
        self.check_order(&self.children(q, target))?;
        self.move_item(id, target, index)
    }
}

impl Project {
    /// Resolve the anchor again at commit time, never reuse the index of a
    /// filtered display row or insert somewhere else if the anchor is gone.
    pub fn insert_item(&mut self, q: Id, parent: Id, pos: ItemPosition, name: &str) -> Result<Id> {
        let siblings = self.db.children(q, parent);
        let (anchor, after) = match pos {
            ItemPosition::Before(i) => (i, false),
            ItemPosition::After(i) => (i, true),
        };
        let index = siblings
            .iter()
            .position(|&id| id == anchor)
            .context("Соседний элемент уже перемещён или удалён.")?;
        self.db.check_order(&siblings)?;
        let mut next = self.clone();
        let id = next.add_item(q, parent, name)?;
        next.db.move_item(id, parent, index + usize::from(after))?;
        *self = next;
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Notation, editing::Session};
    #[test]
    fn insert_on_either_side_then_change_depth_without_splitting_a_branch() {
        let mut p = Project::new("Склад", Notation::Idef0);
        let q = p.add_catalog("Регионы").unwrap();
        let root = p.add_item(q, -1, "Центр").unwrap();
        let a = p.add_item(q, root, "Пункт").unwrap();
        let city = p.add_item(q, a, "Калуга").unwrap();
        let b = p
            .insert_item(q, root, ItemPosition::After(a), "Пункт")
            .unwrap();
        let c = p
            .insert_item(q, root, ItemPosition::Before(a), "Пункт")
            .unwrap();
        let mut doc = Session::new(p, true);
        let tree = |d: &Session| d.project().db.item_tree(q);
        let first = vec![(root, 0), (c, 1), (a, 1), (city, 2), (b, 1)];
        assert_eq!(tree(&doc), first);
        doc.edit("Вложить", |p| p.db.change_item_depth(a, true))
            .unwrap();
        assert_eq!(tree(&doc), [(root, 0), (c, 1), (a, 2), (city, 3), (b, 1)]);
        assert!(doc.undo() && !doc.dirty());
        assert_eq!(tree(&doc), first);
        assert!(doc.redo());
        doc.edit("Поднять", |p| p.db.change_item_depth(a, false))
            .unwrap();
        assert_eq!(tree(&doc), first);
        doc.edit("Порядок", |p| p.db.move_item(b, root, 0)).unwrap();
        assert_eq!(tree(&doc), [(root, 0), (b, 1), (c, 1), (a, 1), (city, 2)]);
        doc.edit("Порядок", |p| p.db.move_item(b, root, 2)).unwrap();
        let reopened = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
        assert_eq!(reopened.db.item_tree(q), first);
    }
    #[test]
    fn stale_position_history_and_tree_edges_never_commit_a_change() {
        let mut p = Project::new("Реестр", Notation::Dfd);
        let q = p.add_catalog("Партнёры").unwrap();
        let org = p.add_item(q, -1, "Завод").unwrap();
        let place = p.add_item(q, org, "Отдел").unwrap();
        let saved = p.next_id;
        assert!(
            p.insert_item(q, -1, ItemPosition::Before(place), "Банк")
                .is_err()
        );
        assert!(
            p.insert_item(q, org, ItemPosition::After(place), "  ")
                .is_err()
        );
        assert!(p.db.change_item_depth(org, false).is_err());
        assert!(p.db.change_item_depth(place, true).is_err());
        let r =
            p.db.edit("hierarchicals")
                .iter_mut()
                .find(|r| r.element() == place)
                .unwrap();
        r.set("BRANCH_ID", 3);
        assert!(
            p.insert_item(q, org, ItemPosition::Before(place), "Склад")
                .is_err()
        );
        assert_eq!(p.next_id, saved);
        assert_eq!(p.db.children(q, org), [place]);
    }
}
