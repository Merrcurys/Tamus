//! Only the server process and its administrator touch these files.
//! Immutable RSF objects land before the atomic index update. One OS lock
//! serializes grants, revocations and the final compare-and-swap.
use super::*;
mod groups;
use crate::{
    Project,
    storage::{read_file, write_file},
};
use std::{fs, path::PathBuf};
use subtle::ConstantTimeEq;

const INDEX: &str = "team.json";
const OBJECTS: &str = "revisions";
const LOCK: &str = "team.lock";
const VERSION: u32 = 1;
const GROUP_VERSION: u32 = 2;
const MIB: u64 = 1024 * 1024;
const DEFAULT_QUOTA: u64 = 2 * 1024 * MIB;

#[derive(Clone, Debug)]
pub struct Repository {
    root: PathBuf,
}
/// A verified point in the history. Duplicate snapshots occupy one file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Audit {
    pub versions: usize,
    pub objects: usize,
    pub bytes: u64,
}
#[derive(Serialize, Deserialize)]
struct Account {
    member: Member,
    digest: Option<String>,
}
#[derive(Serialize, Deserialize)]
struct Index {
    format: u32,
    project: String,
    title: String,
    quota: u64,
    users: Vec<Account>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<Group>,
    revisions: Vec<Revision>,
}

fn ordinary(path: &Path, directory: bool) -> Result<()> {
    let m = fs::symlink_metadata(path)?;
    ensure!(
        if directory { m.is_dir() } else { m.is_file() },
        "Неверный тип файла в каталоге сервера"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            m.file_attributes() & 0x400 == 0,
            "Ссылка в каталоге сервера"
        );
    }
    Ok(())
}
fn make_directory(path: &Path) -> Result<()> {
    let builder = crate::storage::private_directory_builder();
    builder
        .create(path)
        .with_context(|| format!("Для хранилища нужен новый каталог {}", path.display()))
}
fn sync_directory(path: &Path) -> Result<()> {
    #[cfg(unix)]
    fs::File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}
fn slot(n: u64) -> Result<usize> {
    n.checked_sub(1)
        .and_then(|i| usize::try_from(i).ok())
        .context(Problem::NotFound)
}
impl Index {
    fn validate(&self) -> Result<()> {
        ensure!(
            matches!(self.format, VERSION | GROUP_VERSION),
            "Неизвестный формат сервера Tamus"
        );
        self.validate_groups()?;
        ensure!(
            self.project.len() == 22
                && line(&self.title, 120)
                && !self.revisions.is_empty()
                && self
                    .revisions
                    .iter()
                    .enumerate()
                    .all(|(i, r)| r.number == (i + 1) as u64 && r.valid())
                && self
                    .users
                    .iter()
                    .enumerate()
                    .all(|(i, x)| x.member.id == (i + 1) as u64
                        && line(&x.member.name, 96)
                        && match &x.digest {
                            Some(s) => x.member.active && is_hash(s),
                            None => !x.member.active,
                        }),
            "Повреждён журнал сервера"
        );
        Ok(())
    }
    fn authorize(&self, key: &Key, write: bool) -> Result<&Member> {
        let user = self
            .users
            .get(slot(key.id)?)
            .context(Problem::Authentication)?;
        let digest = user.digest.as_ref().context(Problem::Authentication)?;
        let presented = hash(key.text.as_bytes());
        ensure!(
            self.project == key.project
                && user.member.active
                && bool::from(digest.as_bytes().ct_eq(presented.as_bytes())),
            Problem::Authentication
        );
        ensure!(
            !write || user.member.role == Role::Editor,
            Problem::Permission
        );
        Ok(&user.member)
    }
    fn head(&self) -> &Revision {
        self.revisions.last().expect("checked non-empty history")
    }
    fn used(&self) -> u64 {
        let mut seen = std::collections::BTreeSet::new();
        self.revisions
            .iter()
            .filter(|v| seen.insert(&v.sha256))
            .map(|v| v.bytes)
            .sum()
    }
    fn check_base(&self, base: u64) -> Result<()> {
        ensure!(self.head().number == base, Problem::Conflict);
        Ok(())
    }
}
impl Repository {
    /// Initialize from exactly these bytes to preserve original Ramus extensions.
    pub fn init(root: &Path, title: &str, data: &[u8]) -> Result<Self> {
        ensure!(line(title, 120), "Введите название проекта до 120 символов");
        Project::from_rsf(data).context("Исходный проект не читается")?;
        let initial = Revision {
            number: 1,
            sha256: hash(data),
            bytes: data.len() as u64,
            time: chrono::Utc::now(),
            author: "Владелец".into(),
            member: 0,
            message: "Первая версия".into(),
        };
        let index = Index {
            format: VERSION,
            project: fresh::<16>()?,
            title: title.trim().into(),
            quota: DEFAULT_QUOTA,
            users: vec![],
            groups: vec![],
            revisions: vec![initial],
        };
        make_directory(root)?;
        make_directory(&root.join(OBJECTS))?;
        fs::File::create_new(root.join(LOCK))?;
        let repo = Self {
            root: root.canonicalize()?,
        };
        repo.store(index.head(), data)?;
        repo.write(&index)?;
        Ok(repo)
    }
    pub fn open(root: &Path) -> Result<Self> {
        ordinary(root, true)?;
        let repo = Self {
            root: root.canonicalize()?,
        };
        let (_guard, idx) = repo.acquire()?;
        repo.contents(idx.head())?;
        Ok(repo)
    }
    pub fn path(&self) -> &Path {
        &self.root
    }
    fn acquire(&self) -> Result<(fs::File, Index)> {
        ordinary(&self.root, true)?;
        let path = self.root.join(LOCK);
        ordinary(&path, false)?;
        let lock = fs::OpenOptions::new().read(true).write(true).open(path)?;
        lock.lock()
            .context("Не удалось заблокировать журнал сервера")?;
        let path = self.root.join(INDEX);
        ordinary(&path, false)?;
        let mut data = Vec::new();
        fs::File::open(path)?
            .take(MAX_META + 1)
            .read_to_end(&mut data)?;
        ensure!(data.len() as u64 <= MAX_META, "Слишком большой журнал");
        let index: Index = serde_json::from_slice(&data).context("Журнал сервера не читается")?;
        index.validate()?;
        Ok((lock, index))
    }
    fn write(&self, index: &Index) -> Result<()> {
        index.validate()?;
        let body = serde_json::to_vec(index)?;
        ensure!(body.len() as u64 <= MAX_META, Problem::Quota);
        write_file(&self.root.join(INDEX), &body)?;
        sync_directory(&self.root)
    }
    fn object(&self, r: &Revision) -> Result<PathBuf> {
        ensure!(r.valid(), Problem::Corrupt);
        let folder = self.root.join(OBJECTS);
        ordinary(&folder, true)?;
        Ok(folder.join(format!("{}.rsf", r.sha256)))
    }
    fn contents(&self, r: &Revision) -> Result<Vec<u8>> {
        let path = self.object(r)?;
        ordinary(&path, false)?;
        let data = read_file(&path)?;
        r.verify(&data)?;
        Ok(data)
    }
    fn store(&self, r: &Revision, data: &[u8]) -> Result<()> {
        let path = self.object(r)?;
        if path.try_exists()? {
            self.contents(r)?;
        } else {
            write_file(&path, data)?;
            sync_directory(&self.root.join(OBJECTS))?;
        }
        Ok(())
    }
    // Objects are immutable. Read a consistent journal under the lock and
    // release it before the potentially long scan, so publications can continue.
    fn scan(&self, index: &Index, copy: Option<&Repository>) -> Result<Audit> {
        let mut objects = std::collections::BTreeMap::new();
        let mut bytes = 0u64;
        for revision in &index.revisions {
            if let Some(size) = objects.insert(&revision.sha256, revision.bytes) {
                ensure!(size == revision.bytes, Problem::Corrupt);
                continue;
            }
            let data = self
                .contents(revision)
                .with_context(|| format!("Нарушена целостность версии №{}", revision.number))?;
            Project::from_rsf(&data)
                .with_context(|| format!("Не удалось прочитать версию №{}", revision.number))?;
            bytes = bytes
                .checked_add(revision.bytes)
                .context(Problem::TooLarge)?;
            if let Some(dest) = copy {
                dest.store(revision, &data)?;
                dest.contents(revision)?;
            }
        }
        ensure!(bytes <= index.quota, Problem::Quota);
        Ok(Audit {
            versions: index.revisions.len(),
            objects: objects.len(),
            bytes,
        })
    }
    /// Validate every distinct model, including snapshots older than the head.
    pub fn verify(&self) -> Result<Audit> {
        let (guard, index) = self.acquire()?;
        drop(guard);
        self.scan(&index, None)
    }
    /// Create an independent, directly restorable repository. Never restore
    /// access from a potentially outdated list of grants. Keep historical IDs.
    pub fn backup(&self, destination: &Path) -> Result<Audit> {
        ensure!(
            !destination.try_exists()?,
            "Выберите новый каталог для копии"
        );
        let parent = destination
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let parent = parent.canonicalize()?;
        ensure!(
            !parent.starts_with(&self.root),
            "Сохраните копию вне каталога сервера"
        );
        let target = parent.join(destination.file_name().context("Укажите имя каталога")?);
        let (guard, mut index) = self.acquire()?;
        drop(guard);
        index.project = fresh::<16>()?;
        for account in &mut index.users {
            account.digest = None;
            account.member.active = false;
        }
        let stage = tempfile::Builder::new()
            .prefix(".tamus-backup-")
            .tempdir_in(&parent)?;
        let dest = Repository {
            root: stage.path().join("snapshot"),
        };
        make_directory(&dest.root)?;
        make_directory(&dest.root.join(OBJECTS))?;
        fs::File::create_new(dest.root.join(LOCK))?;
        let verified = self.scan(&index, Some(&dest))?;
        dest.write(&index)?;
        Self::open(&dest.root)?;
        ensure!(!target.try_exists()?, "Каталог уже занят");
        fs::rename(&dest.root, &target).context("Не удалось завершить копирование проекта")?;
        sync_directory(&parent)?;
        Ok(verified)
    }
    pub fn members(&self) -> Result<Vec<Member>> {
        let (_guard, index) = self.acquire()?;
        Ok(index.users.into_iter().map(|x| x.member).collect())
    }
    /// A key is only returned once. The server persists a digest.
    pub fn grant(&self, name: &str, role: Role) -> Result<(Member, Key)> {
        self.grant_in(name, role, &[])
    }
    pub fn grant_in(&self, name: &str, role: Role, groups: &[u64]) -> Result<(Member, Key)> {
        ensure!(line(name, 96), "Введите имя участника до 96 символов");
        let name = name.trim();
        let (_guard, mut idx) = self.acquire()?;
        ensure!(
            !idx.users
                .iter()
                .any(|u| u.member.active && u.member.name.to_lowercase() == name.to_lowercase()),
            "Участник с таким именем уже есть"
        );
        let id = idx.users.len() as u64 + 1;
        let key = Key::generate(id, &idx.project)?;
        let member = Member {
            id,
            name: name.into(),
            role,
            active: true,
            groups: idx.checked_groups(groups)?,
        };
        idx.users.push(Account {
            member: member.clone(),
            digest: Some(hash(key.text.as_bytes())),
        });
        self.write(&idx)?;
        Ok((member, key))
    }
    pub fn change_role(&self, id: u64, role: Role) -> Result<Member> {
        let (_guard, mut idx) = self.acquire()?;
        let account = idx
            .users
            .get_mut(slot(id)?)
            .filter(|x| x.member.active)
            .context("Нет активного участника")?;
        account.member.role = role;
        let result = account.member.clone();
        self.write(&idx)?;
        Ok(result)
    }
    pub fn revoke(&self, id: u64) -> Result<()> {
        let (_guard, mut idx) = self.acquire()?;
        let account = idx.users.get_mut(slot(id)?).context("Участник не найден")?;
        account.member.active = false;
        account.digest = None;
        self.write(&idx)
    }
    /// Returns storage used by unique versions and capacity, in bytes.
    pub fn usage(&self) -> Result<(u64, u64)> {
        let (_guard, idx) = self.acquire()?;
        Ok((idx.used(), idx.quota))
    }
    pub fn set_quota(&self, mib: u64) -> Result<()> {
        let (_guard, mut idx) = self.acquire()?;
        idx.quota = mib.checked_mul(MIB).context("Некорректный объём")?;
        ensure!(
            idx.quota >= idx.used(),
            "Текущие версии занимают больше места"
        );
        self.write(&idx)
    }
    pub fn info(&self, key: &Key) -> Result<Info> {
        let (_guard, idx) = self.acquire()?;
        let member = idx.authorize(key, false)?.clone();
        Ok(Info {
            groups: idx.for_member(&member),
            head: idx.head().clone(),
            project: idx.project,
            title: idx.title,
            member,
        })
    }
    pub fn history(&self, key: &Key, before: Option<u64>) -> Result<Vec<Revision>> {
        let (_guard, idx) = self.acquire()?;
        idx.authorize(key, false)?;
        let end = before
            .map(|n| n.saturating_sub(1).min(idx.revisions.len() as u64) as usize)
            .unwrap_or(idx.revisions.len());
        Ok(idx.revisions[..end]
            .iter()
            .rev()
            .take(MAX_HISTORY)
            .cloned()
            .collect())
    }
    pub fn read(&self, key: &Key, number: u64) -> Result<Vec<u8>> {
        let (guard, idx) = self.acquire()?;
        idx.authorize(key, false)?;
        let r = idx
            .revisions
            .get(slot(number)?)
            .context(Problem::NotFound)?;
        drop(guard);
        self.contents(r)
    }
    pub(super) fn preflight(&self, key: &Key, base: u64) -> Result<()> {
        let (_guard, idx) = self.acquire()?;
        idx.authorize(key, true)?;
        idx.check_base(base)
    }
    pub fn publish(&self, key: &Key, base: u64, message: &str, data: &[u8]) -> Result<Revision> {
        self.preflight(key, base)?;
        self.accept(key, base, message, data)
    }
    // Validation outside of the critical section. Revocation and concurrent
    // writes are checked a second time under the same lock as publication.
    pub(super) fn accept(
        &self,
        key: &Key,
        base: u64,
        message: &str,
        data: &[u8],
    ) -> Result<Revision> {
        let message = comment(message).map_err(|_| Problem::Invalid)?;
        ensure!(data.len() as u64 <= MAX_BYTES, Problem::TooLarge);
        let incoming = Project::from_rsf(data).map_err(|_| Problem::Invalid)?;
        let digest = hash(data);
        let (groups, head) = {
            let (_guard, idx) = self.acquire()?;
            let member = idx.authorize(key, true)?;
            idx.check_base(base)?;
            (idx.for_member(member), idx.head().clone())
        };
        if !groups.is_empty() && digest != head.sha256 {
            let original =
                Project::from_rsf(&self.contents(&head)?).map_err(|_| Problem::Corrupt)?;
            access::verify(&groups, &original, &incoming, data)?;
        }
        let (_guard, mut idx) = self.acquire()?;
        let member = idx.authorize(key, true)?;
        ensure!(idx.for_member(member) == groups, Problem::Scope);
        let author = member.name.clone();
        idx.check_base(base)?;
        if digest == idx.head().sha256 {
            self.contents(idx.head())?;
            return Ok(idx.head().clone());
        }
        if !idx.revisions.iter().any(|r| r.sha256 == digest) {
            ensure!(
                idx.used().saturating_add(data.len() as u64) <= idx.quota,
                Problem::Quota
            );
        }
        let r = Revision {
            number: base + 1,
            sha256: digest,
            bytes: data.len() as u64,
            time: chrono::Utc::now(),
            author,
            member: key.id,
            message: message.into(),
        };
        self.store(&r, data)?;
        idx.revisions.push(r.clone());
        // Retiring a model withdraws its assignment atomically. An older
        // snapshot restored later must not revive obsolete permissions.
        // Leave an empty group in place: deleting it could widen privileges.
        if !idx.groups.is_empty() {
            let current = incoming
                .models
                .iter()
                .map(ModelAccess::from)
                .collect::<std::collections::BTreeSet<_>>();
            for group in &mut idx.groups {
                group.models.retain(|m| current.contains(m));
            }
        }
        self.write(&idx)?;
        Ok(r)
    }
}
