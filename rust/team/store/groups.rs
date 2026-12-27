//! Local-only administration. Existing whole-project keys keep their role.
//! Enabling a group upgrades the journal so a v1 server cannot ignore it.
use super::*;
use std::collections::BTreeSet;

impl Index {
    pub(super) fn group_position(&self, id: u64) -> Result<usize> {
        self.groups
            .binary_search_by_key(&id, |g| g.id)
            .ok()
            .context("Нет такой группы")
    }
    pub(super) fn remove_group(&mut self, id: u64) -> Result<()> {
        let i = self.group_position(id)?;
        ensure!(
            !self
                .users
                .iter()
                .any(|u| u.member.active && u.member.groups.contains(&id)),
            "Сначала измените права всех активных участников этой группы"
        );
        self.last_group.get_or_insert(self.groups.len() as u64);
        self.compact = Some(self.compact());
        self.format = self.format.max(SPARSE_VERSION);
        self.groups.remove(i);
        for u in &mut self.users {
            u.member.groups.retain(|&other| other != id);
        }
        Ok(())
    }
    pub(super) fn validate_groups(&self) -> Result<()> {
        ensure!(
            self.format >= GROUP_VERSION || self.groups.is_empty(),
            "Группы требуют журнала Tamus 2"
        );
        ensure!(
            self.groups.windows(2).all(|p| p[0].id < p[1].id),
            "Нарушена нумерация групп"
        );
        let mut names = BTreeSet::new();
        for (i, g) in self.groups.iter().enumerate() {
            ensure!(
                self.last_group
                    .map_or(g.id == (i + 1) as u64, |last| g.id <= last)
                    && g.valid()
                    && names.insert(g.name.to_lowercase())
                    && (g.catalogs.is_empty() || self.format >= CATALOG_VERSION),
                "Некорректная группа в журнале"
            );
        }
        for u in &self.users {
            let ids = &u.member.groups;
            ensure!(
                ids.windows(2).all(|a| a[0] < a[1])
                    && ids.iter().all(|&id| self.group_position(id).is_ok()),
                "Не удалось проверить группы участника"
            );
        }
        Ok(())
    }
    pub(super) fn checked_groups(&self, ids: &[u64]) -> Result<Vec<u64>> {
        ensure!(
            ids.iter().all(|&id| self.group_position(id).is_ok()),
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
            .map(|&id| self.groups[self.group_position(id).expect("validated group")].clone())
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
        let (_guard, mut index) = self.acquire()?;
        let group = self.prepare_group(&mut index, id, name, roots, catalogs)?;
        self.write(&index)?;
        Ok(group)
    }
    pub(super) fn prepare_group(
        &self,
        index: &mut Index,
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
        let key = if let Some(id) = id {
            index.group_position(id)?;
            id
        } else {
            index
                .last_group
                .unwrap_or(index.groups.len() as u64)
                .checked_add(1)
                .context("Закончились номера групп")?
        };
        ensure!(
            !index
                .groups
                .iter()
                .any(|g| g.id != key && g.name.to_lowercase() == name.to_lowercase()),
            "Группа с этим названием уже существует"
        );
        let project = Project::from_rsf(&self.contents(index, index.head())?)?;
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
            index.format = index.format.max(CATALOG_VERSION);
        }
        let group = Group {
            id: key,
            name: name.into(),
            models,
            catalogs,
        };
        if id.is_none() {
            if let Some(last) = &mut index.last_group {
                *last = key;
            }
            index.groups.push(group.clone());
        } else {
            let i = index.group_position(key)?;
            index.groups[i] = group.clone();
        }
        index.format = index.format.max(GROUP_VERSION);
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
