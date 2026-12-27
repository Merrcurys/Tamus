//! Ramus can assign a person explicitly or infer responsible roles from
//! classified documents on incoming mechanism arrows. Inferred roles are
//! derived on demand, never written back as an explicit assignment.
use crate::{Block, End, Id, Notation, Project, Side, storage};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap as Map, BTreeSet as Set};

const PATH: &str = "properties/idef0.xml";
const KEY: &str = "OUNERS_IDS"; // spelling in existing RSF files

#[derive(Default)]
pub struct Responsibilities {
    assigned: Map<Id, Vec<Id>>,
    from_roles: Set<Id>,
}
impl Responsibilities {
    /// Classifier members carried by bottom inputs or attached DFDS roles.
    /// Use get() for the effective owner, including a manual assignment.
    pub fn mechanisms(&self, block: Id) -> &[Id] {
        self.assigned.get(&block).map_or(&[], Vec::as_slice)
    }
    pub fn from_roles(&self, block: Id) -> bool {
        self.from_roles.contains(&block)
    }
    /// Ramus XML reports read staff from mechanisms. A manually selected
    /// classifier entry alone may yield an empty (or different) owner list.
    /// References to functions and DFD objects use separate Java rules.
    pub fn review_manual_owner(&self, p: &Project, block: &Block) -> bool {
        if block.owner < 0 || !block.process() || self.mechanisms(block.id) == [block.owner] {
            return false;
        }
        let Some(item) = p.db.element(block.owner).filter(|r| r.live()) else {
            return false;
        };
        let group = item.qualifier();
        p.db.qualifier(group)
            .is_some_and(|q| q.live() && !q.flag("QUALIFIER_SYSTEM"))
            && !p.models.iter().any(|m| m.qualifier == group)
    }
    pub fn get<'b>(&'b self, block: &'b Block) -> &'b [Id] {
        if block.dfds_role() {
            &[]
        } else if block.owner >= 0 {
            std::slice::from_ref(&block.owner)
        } else {
            self.mechanisms(block.id)
        }
    }
}

impl Project {
    fn diagram_properties(&self) -> Result<Map<String, String>> {
        let Some(file) = self.db.file(PATH) else {
            return Ok(Map::new());
        };
        ensure!(
            file.len() <= 4 * 1024 * 1024,
            "Настройки IDEF0 превышают 4 МиБ"
        );
        storage::properties(std::str::from_utf8(file)?)
            .context("Не удалось прочитать настройки IDEF0")
    }
    pub fn owner_catalogs(&self) -> Result<Set<Id>> {
        let properties = self.diagram_properties()?;
        let Some(value) = properties.get(KEY) else {
            return Ok(Set::new());
        };
        value
            .split_whitespace()
            .map(|n| {
                n.parse::<Id>()
                    .context("Неверный номер классификатора ответственных")
            })
            .collect()
    }
    pub fn set_owner_catalogs(&mut self, groups: &Set<Id>) -> Result<()> {
        let known = self
            .catalogs()
            .into_iter()
            .map(|r| r.qualifier())
            .collect::<Set<_>>();
        let old = self.owner_catalogs()?;
        if *groups == old {
            return Ok(());
        }
        ensure!(
            groups.difference(&old).all(|key| known.contains(key)),
            "Выберите существующие классификаторы ответственных"
        );
        let mut properties = self.diagram_properties()?;
        if groups.is_empty() {
            if properties.remove(KEY).is_none() {
                return Ok(());
            }
        } else {
            properties.insert(
                KEY.to_owned(),
                groups
                    .iter()
                    .map(Id::to_string)
                    .collect::<Vec<_>>()
                    .join(" "),
            );
        }
        if properties.is_empty() {
            self.db.remove_file(PATH)?;
        } else {
            self.db
                .put_file(PATH, storage::properties_xml(&properties))?;
        }
        Ok(())
    }
    pub fn responsibilities(&self) -> Result<Responsibilities> {
        self.responsibilities_for(&self.owner_catalogs()?)
    }

    pub fn responsibilities_for(&self, groups: &Set<Id>) -> Result<Responsibilities> {
        let role_streams = self
            .models
            .iter()
            .flat_map(|m| m.pages.values())
            .filter(|p| p.notation == Notation::Dfds)
            .flat_map(|p| &p.blocks)
            .filter(|b| b.dfds_role() && b.owner >= 0 && b.link >= 0)
            .map(|b| b.link)
            .collect::<Set<_>>();
        if groups.is_empty() && role_streams.is_empty() {
            return Ok(Responsibilities::default());
        }
        let ids = self
            .db
            .rows("elements")
            .iter()
            .filter(|r| r.live() && groups.contains(&r.qualifier()))
            .map(|r| r.element())
            .collect::<Set<_>>();
        let mut streams = Map::<Id, Set<Id>>::new();
        let mut roles = Map::<Id, Set<Id>>::new();
        let attr = self.db.attr("F_STREAM_ADDED");
        for r in self
            .db
            .rows("any_to_any_elements")
            .iter()
            .filter(|r| r.live() && r.attr() == attr)
        {
            let item = r.id("OTHER_ELEMENT");
            if role_streams.contains(&r.element())
                && self.db.element(item).is_some_and(|e| e.live())
            {
                roles.entry(r.element()).or_default().insert(item);
            }
            if ids.contains(&item) {
                streams.entry(r.element()).or_default().insert(item);
            }
        }
        let mut found = Map::<Id, Set<Id>>::new();
        let mut work = 0usize;
        let mut from_roles = Set::new();
        for d in self.models.iter().flat_map(|m| m.pages.values()) {
            if d.notation == Notation::Dfds {
                let processes = d
                    .blocks
                    .iter()
                    .filter(|b| b.process())
                    .map(|b| b.id)
                    .collect::<Set<_>>();
                for b in d
                    .blocks
                    .iter()
                    .filter(|b| b.dfds_role() && processes.contains(&b.owner))
                {
                    if let Some(items) = roles.get(&b.link) {
                        work += items.len();
                        ensure!(work <= 2_000_000, "Слишком много назначений по ролям");
                        from_roles.insert(b.owner);
                        found.entry(b.owner).or_default().extend(items);
                    }
                }
                continue;
            }
            for arrow in &d.arrows {
                if let End::Block(id, Side::Bottom, _) = arrow.b
                    && let Some(items) = streams.get(&arrow.stream)
                {
                    work += items.len();
                    ensure!(work <= 2_000_000, "Слишком много назначений по механизмам");
                    found.entry(id).or_default().extend(items);
                }
            }
        }
        let mut order = Map::new();
        for group in self
            .catalogs()
            .into_iter()
            .map(|r| r.qualifier())
            .filter(|q| groups.contains(q))
        {
            for (id, _) in self.db.item_tree(group) {
                order.insert(id, order.len());
            }
        }
        let assigned = found
            .into_iter()
            .map(|(block, items)| {
                let mut rows = items.into_iter().collect::<Vec<_>>();
                if from_roles.contains(&block) {
                    rows.sort_by_cached_key(|&id| self.db.label(id).to_lowercase());
                } else {
                    rows.sort_by_key(|id| order.get(id).copied().unwrap_or(usize::MAX));
                }
                (block, rows)
            })
            .collect();
        Ok(Responsibilities {
            assigned,
            from_roles,
        })
    }
}
