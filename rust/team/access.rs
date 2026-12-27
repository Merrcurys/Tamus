//! Groups restrict publication, never reading. Only the server's own
//! copy of the metadata is authoritative. A submitted RSF must be reproducible
//! from the immutable base by replaying only permitted diagrams and cells.
mod cells;
use super::*;
use crate::{Database, Id, Model, Project};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct ModelAccess {
    pub root: Id,
    pub qualifier: Id,
}
impl From<&Model> for ModelAccess {
    fn from(m: &Model) -> Self {
        Self {
            root: m.root,
            qualifier: m.qualifier,
        }
    }
}
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Group {
    pub id: u64,
    pub name: String,
    pub models: Vec<ModelAccess>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub catalogs: Vec<Id>,
}

impl Group {
    pub(super) fn valid(&self) -> bool {
        self.id > 0
            && line(&self.name, 96)
            && self.models.iter().all(|m| m.root >= 0 && m.qualifier >= 0)
            && self.models.windows(2).all(|m| m[0].root < m[1].root)
            && self.catalogs.iter().all(|q| *q >= 0)
            && self.catalogs.windows(2).all(|q| q[0] < q[1])
    }
    pub fn contains(&self, m: &Model) -> bool {
        self.models.binary_search(&ModelAccess::from(m)).is_ok()
    }
}

impl Info {
    pub(super) fn valid_groups(&self) -> bool {
        self.groups.iter().all(Group::valid)
            && self.groups.windows(2).all(|g| g[0].id < g[1].id)
            && self
                .member
                .groups
                .iter()
                .copied()
                .eq(self.groups.iter().map(|g| g.id))
    }
    pub fn can_edit(&self, model: &Model) -> bool {
        self.member.active
            && self.member.role == Role::Editor
            && self.valid_groups()
            && (self.branch == 0 || self.groups.is_empty())
            && (self.groups.is_empty() || self.groups.iter().any(|g| g.contains(model)))
    }
    /// User classifier values only. An unrestricted editor can additionally
    /// change the schema, make new records and change relationships.
    pub fn can_edit_catalog(&self, qualifier: Id) -> bool {
        self.member.active
            && self.member.role == Role::Editor
            && self.valid_groups()
            && (self.branch == 0 || self.groups.is_empty())
            && (self.groups.is_empty()
                || self
                    .groups
                    .iter()
                    .any(|g| g.catalogs.binary_search(&qualifier).is_ok()))
    }
    /// Early feedback before transmission. Server repeats this check with
    /// current groups, even when the editor has not refreshed its metadata.
    pub fn check_publication(&self, base: &Project, data: &[u8]) -> Result<()> {
        ensure!(
            self.member.active && self.member.role == Role::Editor,
            Problem::Permission
        );
        ensure!(self.valid_groups(), Problem::Corrupt);
        if !self.groups.is_empty() {
            ensure!(self.branch == 0, Problem::Scope);
            let incoming = Project::from_rsf(data).map_err(|_| Problem::Invalid)?;
            verify(&self.groups, base, &incoming, data)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Root,
    Block,
    Arrow,
    Stream,
    TreeNode,
}

/// IDs for model-owned rows. Streams may appear in several models. Such a
/// stream remains protected if any participating model is out of scope.
fn owned(db: &Database, m: &Model) -> impl Iterator<Item = (Id, Kind)> {
    let mut ids = vec![(m.root, Kind::Root)];
    if let Some(node) = db.qualifier_node("F_MODEL_TREE", m.qualifier) {
        ids.push((node, Kind::TreeNode));
    }
    for page in m.pages.values() {
        ids.extend(page.blocks.iter().map(|b| (b.id, Kind::Block)));
        for a in &page.arrows {
            ids.push((a.id, Kind::Arrow));
            if a.stream >= 0 {
                ids.push((a.stream, Kind::Stream));
            }
        }
    }
    ids.into_iter()
}

fn preserved(a: &Database, b: &Database, owned: &BTreeSet<Id>) -> bool {
    // Deleting an element can implicitly delete a reference or attachment.
    // No such change may escape the diagrams allowed by the administrator.
    for (name, table) in &a.tables {
        let next = b.rows(name);
        if matches!(
            name.as_str(),
            "element_lists"
                | "any_to_any_elements"
                | "formula_dependences"
                | "chart_links"
                | "table_charts"
                | "attached_files"
                | "streams"
        ) {
            if table.rows() != next {
                return false;
            }
        } else if table.fields.iter().any(|k| k == "ELEMENT_ID") {
            let outside = |row: &&crate::Row| !owned.contains(&row.element());
            if !table
                .rows()
                .iter()
                .filter(outside)
                .eq(next.iter().filter(outside))
            {
                return false;
            }
        }
    }
    a.streams.keys().all(|path| b.streams.contains_key(path))
}

pub(super) fn verify(
    groups: &[Group],
    base: &Project,
    incoming: &Project,
    data: &[u8],
) -> Result<()> {
    ensure!(
        !groups.is_empty() && base.models.len() == incoming.models.len(),
        Problem::Scope
    );
    let mut trusted = base.clone();
    let mut allowed = BTreeSet::new();
    let mut protected = BTreeSet::new();
    let mut previous = BTreeMap::new();
    for (old, new) in base.models.iter().zip(&incoming.models) {
        ensure!(
            ModelAccess::from(old) == ModelAccess::from(new),
            Problem::Scope
        );
        let editable = groups.iter().any(|g| g.contains(old));
        if !editable {
            ensure!(old == new, Problem::Scope);
        }
        for (id, kind) in owned(&base.db, old) {
            if let Some((old_root, old_kind)) = previous.insert(id, (old.root, kind)) {
                ensure!(
                    kind == Kind::Stream && old_kind == kind
                        || (old_root, old_kind) == (old.root, kind),
                    Problem::Scope
                );
            }
            if editable {
                allowed.insert(id);
            } else {
                protected.insert(id);
            }
        }
    }
    let mut added = BTreeMap::new();
    for (slot, new) in trusted.models.iter_mut().zip(&incoming.models) {
        if slot == new {
            continue;
        }
        for (id, kind) in owned(&base.db, new) {
            if let Some(&(parent, k)) = previous.get(&id) {
                ensure!(
                    k == kind && (parent == new.root || kind == Kind::Stream),
                    Problem::Scope
                );
            } else {
                // In particular a new block must never be able to take the
                // number of a catalog entry, a report or an abandoned file.
                ensure!(id >= base.next_id, Problem::Scope);
                if let Some(prior) = added.insert(id, kind) {
                    ensure!(kind == Kind::Stream && prior == kind, Problem::Scope);
                }
                allowed.insert(id);
            }
        }
        *slot = new.clone();
    }
    let catalogs = groups
        .iter()
        .flat_map(|g| g.catalogs.iter().copied())
        .collect::<BTreeSet<_>>();
    ensure!(!allowed.is_empty() || !catalogs.is_empty(), Problem::Scope);
    if !catalogs.is_empty() {
        cells::replay(base, &incoming.db, &catalogs, &mut trusted.db)
            .map_err(|_| Problem::Scope)?;
    }
    allowed.retain(|id| !protected.contains(id));
    // On the first structural edit in a legacy RSF the writer allocates
    // missing model tree nodes after the last newly added diagram element.
    if let Some((&last, _)) = added.last_key_value() {
        trusted.next_id = last.checked_add(1).ok_or(Problem::Scope)?;
    }
    if !catalogs.is_empty() {
        trusted
            .record_edits_from(base, Some(&incoming.db))
            .map_err(|_| Problem::Scope)?;
    }
    // Do not trust table names or a client-supplied list of changed IDs.
    // Re-serialize against the original base, including unrecognized files.
    let replay = trusted.to_database().map_err(|_| Problem::Scope)?;
    if !preserved(&trusted.db, &replay, &allowed) {
        // Old RSFs lack system columns and some or all of the model tree.
        // Generate the upgrade locally, independently of any client tables.
        // All pre-existing links and attachments still have to match.
        let mut reference = trusted.db.clone();
        let mut id = trusted.next_id;
        reference.expand_schema().map_err(|_| Problem::Scope)?;
        reference
            .fill_model_tree(&trusted.models, &mut id)
            .map_err(|_| Problem::Scope)?;
        ensure!(preserved(&reference, &replay, &allowed), Problem::Scope);
    }
    let canonical = replay.encode().map_err(|_| Problem::Scope)?;
    ensure!(canonical == data, Problem::Scope);
    Ok(())
}
