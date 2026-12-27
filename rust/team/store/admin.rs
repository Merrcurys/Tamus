//! Host-only operations for the desktop administrator. Use the same file
//! lock and checks as the server, including when a second owner has the UI
//! open. No administrative endpoint or secret is exposed to participants.
use super::*;

pub struct Administration {
    stamp: String,
    pub title: String,
    pub revision: u64,
    pub members: Vec<Member>,
    pub groups: Vec<Group>,
    pub models: Vec<(ModelAccess, String)>,
    pub catalogs: Vec<(crate::Id, String)>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccessScope {
    WholeProject,
    Groups(Vec<u64>),
}
impl AccessScope {
    fn ids(&self) -> Result<&[u64]> {
        match self {
            Self::WholeProject => Ok(&[]),
            Self::Groups(ids) => {
                ensure!(
                    !ids.is_empty(),
                    "Отметьте хотя бы одну группу. Для доступа ко всему проекту нужен отдельный выбор."
                );
                Ok(ids)
            }
        }
    }
}
pub enum AccessEdit {
    Add {
        name: String,
        role: Role,
        scope: AccessScope,
        output: PathBuf,
    },
    Update {
        member: u64,
        name: String,
        role: Role,
        scope: AccessScope,
    },
    Reissue {
        member: u64,
        output: PathBuf,
    },
    Revoke(u64),
    RemoveGroup(u64),
    Group {
        id: Option<u64>,
        name: String,
        models: Vec<crate::Id>,
        catalogs: Vec<crate::Id>,
    },
}
impl Index {
    fn stamp(&self) -> Result<String> {
        Ok(hash(&serde_json::to_vec(self)?))
    }
    fn active_user(&mut self, member: u64) -> Result<&mut Account> {
        self.users
            .get_mut(slot(member)?)
            .filter(|a| a.member.active)
            .context("Нет активного участника")
    }
}

impl Repository {
    pub fn administration(&self) -> Result<Administration> {
        let (guard, idx) = self.acquire()?;
        drop(guard);
        let doc = Project::from_rsf(&self.contents(&idx, idx.head())?)?;
        Ok(Administration {
            stamp: idx.stamp()?,
            revision: idx.head().number,
            title: idx.title,
            members: idx.users.into_iter().map(|u| u.member).collect(),
            groups: idx.groups,
            models: doc
                .models
                .iter()
                .map(|m| (ModelAccess::from(m), m.name.clone()))
                .collect(),
            catalogs: doc
                .catalogs()
                .into_iter()
                .map(|r| (r.qualifier(), r.get("QUALIFIER_NAME").to_owned()))
                .collect(),
        })
    }

    fn key_destination(&self, path: &Path) -> Result<PathBuf> {
        let folder = path
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
            .canonicalize()?;
        ensure!(
            !folder.starts_with(&self.root),
            "Сохраните личный ключ вне каталога общего проекта"
        );
        ensure!(
            path.extension().is_some_and(|s| s == "tamus-key"),
            "Нужен новый файл с расширением .tamus-key"
        );
        Ok(folder.join(path.file_name().context("Укажите новый файл")?))
    }

    // Create the private file without overwriting another credential before
    // activating the new grant. An occupied path must leave the old key valid.
    fn commit_key(&self, idx: &Index, key: Key, output: &Path) -> Result<()> {
        let path = self.key_destination(output)?;
        idx.validate()?;
        ensure!(
            serde_json::to_vec(idx)?.len() as u64 <= MAX_META,
            Problem::Quota
        );
        key.save(&path)?;
        sync_directory(path.parent().context("Нет каталога ключа")?)?;
        self.write(idx).context("Ключ записан, но права не подтверждены. Обновите список и проверьте доступ перед передачей файла.")
    }

    pub fn grant_to_file(
        &self,
        name: &str,
        role: Role,
        groups: &[u64],
        output: &Path,
    ) -> Result<Member> {
        let (_guard, mut index) = self.acquire()?;
        let (member, key) = Self::prepare_grant(&mut index, name, role, groups)?;
        self.commit_key(&index, key, output)?;
        Ok(member)
    }

    /// Optimistic concurrency is checked while holding the repository lock.
    /// Permissions and group membership change together, never via a temporary
    /// unrestricted account. Existing history retains the author's old name.
    pub fn manage_access(&self, original: &Administration, edit: AccessEdit) -> Result<()> {
        let (_guard, mut idx) = self.acquire()?;
        ensure!(
            original.stamp == idx.stamp()?,
            "Данные на сервере изменились. Обновите список и проверьте права заново."
        );
        match edit {
            AccessEdit::Add {
                name,
                role,
                scope,
                output,
            } => {
                let (_, key) = Self::prepare_grant(&mut idx, &name, role, scope.ids()?)?;
                return self.commit_key(&idx, key, &output);
            }
            AccessEdit::Update {
                member,
                name,
                role,
                scope,
            } => {
                let name = name.trim();
                ensure!(line(name, 96), "Введите имя участника до 96 символов");
                ensure!(
                    !idx.users.iter().any(|a| a.member.id != member
                        && a.member.active
                        && a.member.name.to_lowercase() == name.to_lowercase()),
                    "Участник с таким именем уже есть"
                );
                let groups = idx.checked_groups(scope.ids()?)?;
                let user = &mut idx.active_user(member)?.member;
                user.name = name.to_owned();
                user.role = role;
                user.groups = groups;
            }
            AccessEdit::Reissue { member, output } => {
                let key = Key::generate(member, &idx.project)?;
                idx.active_user(member)?.digest = Some(hash(key.text.as_bytes()));
                return self.commit_key(&idx, key, &output);
            }
            AccessEdit::RemoveGroup(id) => idx.remove_group(id)?,
            AccessEdit::Revoke(member) => {
                let user = idx.active_user(member)?;
                user.digest = None;
                user.member.active = false;
            }
            AccessEdit::Group {
                id,
                name,
                models,
                catalogs,
            } => {
                self.prepare_group(&mut idx, id, &name, &models, &catalogs)?;
            }
        }
        self.write(&idx)
    }
}
