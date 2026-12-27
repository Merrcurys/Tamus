//! ServerAccessRules and UserFactoryImpl grant changes to qualifiers by
//! group. Stage disabled profiles only. A Ramus administrator is not a
//! local Tamus host owner. No password, secret or session is imported here.
use super::*;
use crate::{
    Id,
    team::{Group, Member, ModelAccess, Repository, Role},
};

#[derive(serde::Serialize, Debug)]
pub struct AccessReview {
    pub profiles: usize,
    pub groups: usize,
    pub without_scope: usize,
    pub administrators: usize,
    pub skipped_grants: usize,
}

#[derive(Default)]
pub(super) struct Plan {
    groups: Vec<Group>,
    profiles: Vec<Member>,
}
pub(super) struct Source {
    users: Table,
    groups: Table,
    membership: Table,
    access: Table,
}

impl Source {
    pub(super) fn take(dump: &mut Dump) -> Result<Option<Self>> {
        let keys = ["users", "groups", "users_groups", "group_qualifier_access"];
        if !keys.iter().any(|key| dump.tables.contains_key(*key)) {
            return Ok(None);
        }
        let mut take = |key: &str| {
            dump.tables
                .remove(key)
                .context("Не хватает таблиц групп и участников сервера Ramus")
        };
        Ok(Some(Self {
            users: take(keys[0])?,
            groups: take(keys[1])?,
            membership: take(keys[2])?,
            access: take(keys[3])?,
        }))
    }

    pub(super) fn map(self, project: &Project) -> Result<(Plan, AccessReview)> {
        let login = self.users.index("LOGIN")?;
        let name = self.groups.index("GROUP_NAME")?;
        let member = self.membership.index("LOGIN")?;
        let belongs = self.membership.index("GROUP_NAME")?;
        let owner = self.access.index("GROUP_NAME")?;
        let qualifier = self.access.index("QUALIFIER_ID")?;
        let mut groups = BTreeMap::<&str, BTreeSet<Id>>::new();
        let mut unique = BTreeSet::new();
        ensure!(
            self.groups.rows.len() <= 8192 && self.users.rows.len() <= 32768,
            "Слишком много участников или групп"
        );
        for row in &self.groups.rows {
            let group = identifier(&row[name])?;
            ensure!(
                unique.insert(group.to_lowercase()),
                "Повторяется название группы Ramus"
            );
            groups.insert(group, BTreeSet::new());
        }
        for row in &self.access.rows {
            let group = identifier(&row[owner])?;
            let id = row[qualifier]
                .as_ref()
                .context("Нет номера классификатора")?
                .parse::<Id>()?;
            let scope = groups
                .get_mut(group)
                .context("Право назначено отсутствующей группе")?;
            ensure!(scope.insert(id), "Повторное право группы Ramus");
        }
        let mut profiles = BTreeMap::<&str, BTreeSet<&str>>::new();
        unique.clear();
        for row in &self.users.rows {
            // Login is the stable unique identifier in UserFactoryImpl.
            let user = identifier(&row[login])?;
            ensure!(
                unique.insert(user.to_lowercase()),
                "Совпадающие имена участников Ramus"
            );
            profiles.insert(user, BTreeSet::new());
        }
        for row in &self.membership.rows {
            let user = identifier(&row[member])?;
            let group = identifier(&row[belongs])?;
            ensure!(
                groups.contains_key(group),
                "Участник ссылается на отсутствующую группу"
            );
            let list = profiles
                .get_mut(user)
                .context("В группе есть неизвестный участник")?;
            ensure!(list.insert(group), "Повторное назначение группы участнику");
        }

        // Never translate a missing or system qualifier into global edit.
        // Match diagram models by qualifier, then bind both model IDs.
        let mut plan = Plan::default();
        let mut by_name = BTreeMap::new();
        let models = project
            .models
            .iter()
            .map(|m| (m.qualifier, ModelAccess::from(m)))
            .collect::<BTreeMap<_, _>>();
        ensure!(
            models.len() == project.models.len(),
            "Неоднозначные права на модели Ramus"
        );
        let catalogs = project
            .catalogs()
            .into_iter()
            .map(|q| q.qualifier())
            .collect::<BTreeSet<_>>();
        let mut admins = 0;
        let mut skipped = 0;
        let mut without = 0;
        for (name, original) in groups {
            if name == "admin" {
                continue;
            }
            let mut roots = vec![];
            let mut fields = vec![];
            for id in original {
                if let Some(model) = models.get(&id) {
                    roots.push(*model);
                } else if catalogs.contains(&id) {
                    fields.push(id);
                } else {
                    skipped += 1;
                }
            }
            if roots.is_empty() && fields.is_empty() {
                without += 1;
                continue;
            }
            roots.sort_unstable();
            let id = plan.groups.len() as u64 + 1;
            plan.groups.push(Group {
                id,
                name: name.into(),
                models: roots,
                catalogs: fields,
            });
            by_name.insert(name, id);
        }
        for (user, names) in profiles {
            let admin = names.contains("admin");
            let mut ids = names
                .iter()
                .filter_map(|name| by_name.get(name).copied())
                .collect::<Vec<_>>();
            ids.sort_unstable();
            if admin {
                admins += 1;
            }
            // No implicit whole-project permission, even for an old
            // administrator. The owner chooses any elevation explicitly.
            let role = if ids.is_empty() {
                Role::Viewer
            } else {
                Role::Editor
            };
            plan.profiles.push(Member {
                id: plan.profiles.len() as u64 + 1,
                name: user.to_owned(),
                role,
                active: false,
                groups: ids,
            });
        }
        let info = AccessReview {
            profiles: plan.profiles.len(),
            groups: plan.groups.len(),
            administrators: admins,
            without_scope: without,
            skipped_grants: skipped,
        };
        Ok((plan, info))
    }
}
fn identifier(value: &Option<String>) -> Result<&str> {
    let v = value
        .as_deref()
        .context("Отсутствует имя группы или участника")?
        .trim();
    ensure!(
        !v.is_empty()
            && v.chars().count() <= 96
            && !v
                .chars()
                .any(|c| c.is_control()
                    || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')),
        "Недопустимое имя участника или группы"
    );
    Ok(v)
}

impl Snapshot {
    /// Initialize a new local server folder. Keep personal streams only
    /// in a private RSF, never in the shared initial revision.
    pub fn create_team(&self, folder: &Path, title: &str) -> Result<Repository> {
        let plan = self
            .plan
            .as_ref()
            .context("В выгрузке нет таблиц пользователей Ramus")?;
        let mut db = Database::decode(&self.data)?;
        let paths = db
            .files()
            .filter(|(k, _)| k.starts_with("user/"))
            .map(|(k, _)| k.to_owned())
            .collect::<Vec<_>>();
        for path in paths {
            db.remove_file(&path)?;
        }
        let bytes = db.encode()?;
        Repository::for_migration(
            folder,
            title,
            &bytes,
            plan.groups.clone(),
            plan.profiles.clone(),
        )
    }
}
