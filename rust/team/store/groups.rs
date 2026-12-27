//! Local-only administration. Existing whole-project keys keep their role.
//! Enabling a group upgrades the journal so a v1 server cannot ignore it.
use super::*;
use std::collections::BTreeSet;

impl Index {
    pub(super) fn validate_groups(&self) -> Result<()> {
        ensure!(
            self.format >= GROUP_VERSION || self.groups.is_empty(),
            "Группы требуют журнала Tamus 2"
        );
        let mut names = BTreeSet::new();
        for (i, g) in self.groups.iter().enumerate() {
            ensure!(
                g.id == (i + 1) as u64
                    && g.valid()
                    && names.insert(g.name.to_lowercase())
                    && (g.catalogs.is_empty() || self.format == CATALOG_VERSION),
                "Некорректная группа в журнале"
            );
        }
        for u in &self.users {
            let ids = &u.member.groups;
            ensure!(
                ids.windows(2).all(|a| a[0] < a[1])
                    && ids
                        .iter()
                        .all(|&id| id > 0 && id <= self.groups.len() as u64),
                "Не удалось проверить группы участника"
            );
        }
        Ok(())
    }
    pub(super) fn checked_groups(&self, ids: &[u64]) -> Result<Vec<u64>> {
        ensure!(
            ids.iter()
                .all(|&id| id > 0 && id <= self.groups.len() as u64),
            "Укажите существующие группы"
        );
        let mut result = ids.to_vec();
        result.sort_unstable();
        result.dedup();
        Ok(result)
    }
    pub(super) fn for_member(&self, member: &Member) -> Vec<Group> {
        member
            .groups
            .iter()
            .map(|&id| self.groups[(id - 1) as usize].clone())
            .collect()
    }
}

impl Repository {
    pub fn groups(&self) -> Result<Vec<Group>> {
        let (_guard, idx) = self.acquire()?;
        Ok(idx.groups)
    }

    /// All available model roots in the current head. Qualifier/root pairs
    /// are resolved from that same snapshot when saving the group.
    pub fn models(&self) -> Result<Vec<(ModelAccess, String)>> {
        let (guard, idx) = self.acquire()?;
        drop(guard);
        let project = Project::from_rsf(&self.contents(&idx, idx.head())?)?;
        Ok(project
            .models
            .iter()
            .map(|m| (ModelAccess::from(m), m.name.clone()))
            .collect())
    }

    /// Classifier numbers from the current revision, excluding model
    /// qualifiers, internal tables and system data.
    pub fn catalogs(&self) -> Result<Vec<(crate::Id, String)>> {
        let (guard, idx) = self.acquire()?;
        drop(guard);
        let project = Project::from_rsf(&self.contents(&idx, idx.head())?)?;
        Ok(project
            .catalogs()
            .into_iter()
            .map(|q| (q.qualifier(), q.get("QUALIFIER_NAME").to_owned()))
            .collect())
    }

    /// Replace the whole scope with a list of model roots.
    pub fn set_group(&self, id: Option<u64>, name: &str, roots: &[crate::Id]) -> Result<Group> {
        self.set_group_scope(id, name, roots, &[])
    }

    /// Replace both lists atomically. Changes take effect for every current
    /// member. A member can receive permissions from more than one group.
    pub fn set_group_scope(
        &self,
        id: Option<u64>,
        name: &str,
        roots: &[crate::Id],
        catalogs: &[crate::Id],
    ) -> Result<Group> {
        let name = name.trim();
        ensure!(line(name, 96), "Введите название группы до 96 символов");
        ensure!(
            !roots.is_empty() || !catalogs.is_empty(),
            "Укажите хотя бы одну модель или классификатор"
        );
        let names = roots.iter().copied().collect::<BTreeSet<_>>();
        let (_guard, mut index) = self.acquire()?;
        let key = if let Some(id) = id {
            ensure!(
                id > 0 && id <= index.groups.len() as u64,
                "Нет такой группы"
            );
            id
        } else {
            index.groups.len() as u64 + 1
        };
        ensure!(
            !index
                .groups
                .iter()
                .any(|g| g.id != key && g.name.to_lowercase() == name.to_lowercase()),
            "Группа с этим названием уже существует"
        );
        let project = Project::from_rsf(&self.contents(&index, index.head())?)?;
        let mut models = project
            .models
            .iter()
            .filter(|m| names.contains(&m.root))
            .map(ModelAccess::from)
            .collect::<Vec<_>>();
        ensure!(
            models.len() == names.len(),
            "Укажите номера моделей из списка этого проекта"
        );
        models.sort_unstable();
        let chosen = catalogs.iter().copied().collect::<BTreeSet<_>>();
        let mut catalogs = project
            .catalogs()
            .into_iter()
            .map(|q| q.qualifier())
            .filter(|q| chosen.contains(q))
            .collect::<Vec<_>>();
        catalogs.sort_unstable();
        ensure!(
            catalogs.len() == chosen.len(),
            "Укажите номера классификаторов из списка этого проекта"
        );
        if !catalogs.is_empty() {
            index.compact = Some(index.compact());
            index.format = CATALOG_VERSION;
        }
        let group = Group {
            id: key,
            name: name.into(),
            models,
            catalogs,
        };
        if id.is_none() {
            index.groups.push(group.clone());
        } else {
            index.groups[slot(key)?] = group.clone();
        }
        index.format = index.format.max(GROUP_VERSION);
        self.write(&index)?;
        Ok(group)
    }

    /// Use a separate explicit operation to remove all model restrictions.
    pub fn assign(&self, member: u64, groups: &[u64]) -> Result<Member> {
        ensure!(!groups.is_empty(), "Не указаны группы участника");
        self.update_membership(member, groups)
    }
    pub fn allow_all_models(&self, member: u64) -> Result<Member> {
        self.update_membership(member, &[])
    }
    fn update_membership(&self, member: u64, groups: &[u64]) -> Result<Member> {
        let (_guard, mut index) = self.acquire()?;
        let ids = index.checked_groups(groups)?;
        let account = index
            .users
            .get_mut(slot(member)?)
            .filter(|a| a.member.active)
            .context("Нет активного участника")?;
        account.member.groups = ids;
        let result = account.member.clone();
        self.write(&index)?;
        Ok(result)
    }
}
