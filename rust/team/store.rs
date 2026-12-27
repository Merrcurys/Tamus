//! Only the server process and its administrator touch these files.
//! Immutable RSF objects land before the atomic index update. One OS lock
//! serializes grants, revocations and the final compare-and-swap.
use super::*;
mod admin;
mod compact;
mod tracks;
pub use admin::{AccessEdit, AccessScope, Administration};
use tracks::Track;
mod groups;
use crate::{
    Project,
    storage::{read_file, write_file},
};
use compact::Delta;
use std::{fs, path::PathBuf};
use subtle::ConstantTimeEq;

const INDEX: &str = "team.json";
const OBJECTS: &str = "revisions";
const LOCK: &str = "team.lock";
const VERSION: u32 = 1;
const GROUP_VERSION: u32 = 2;
const COMPACT_VERSION: u32 = 3;
const CATALOG_VERSION: u32 = 4;
// Introduced only after the first group removal. Older servers assume
// dense group numbers and must not interpret a different group's rights.
const SPARSE_VERSION: u32 = 5;
const BRANCH_VERSION: u32 = 6;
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
    /// Storage occupied by distinct RSFs and deltas, excluding journal metadata.
    pub bytes: u64,
    pub deltas: usize,
    /// Total size of the same distinct RSFs in standalone form.
    pub original_bytes: u64,
}
#[derive(Clone, Serialize, Deserialize)]
struct Account {
    member: Member,
    digest: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Index {
    format: u32,
    // v4 records the storage mode independently of permission extensions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    compact: Option<bool>,
    project: String,
    title: String,
    quota: u64,
    users: Vec<Account>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<Group>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_group: Option<u64>,
    revisions: Vec<Revision>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tracks: Vec<Track>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    packed: std::collections::BTreeMap<String, Delta>,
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
    fn compact(&self) -> bool {
        self.compact.unwrap_or(self.format == COMPACT_VERSION)
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            matches!(
                self.format,
                VERSION
                    | GROUP_VERSION
                    | COMPACT_VERSION
                    | CATALOG_VERSION
                    | SPARSE_VERSION
                    | BRANCH_VERSION
            ) && (self.format >= CATALOG_VERSION) == self.compact.is_some()
                && (self.format >= SPARSE_VERSION) == self.last_group.is_some(),
            "Неизвестный формат сервера Tamus"
        );
        self.validate_tracks()?;
        self.validate_groups()?;
        self.validate_deltas()?;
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
        self.at(0, self.latest(0).expect("checked main branch"))
            .expect("checked main branch history")
    }
    fn used(&self) -> u64 {
        let mut seen = std::collections::BTreeSet::new();
        self.revisions
            .iter()
            .filter(|v| seen.insert(&v.sha256))
            .map(|v| self.size(v))
            .sum()
    }
}
impl Repository {
    /// Initialize from exactly these bytes to preserve original Ramus extensions.
    pub fn init(root: &Path, title: &str, data: &[u8]) -> Result<Self> {
        Self::create(root, title, data, VERSION)
    }
    /// Opt in to server journal v3. Wire protocol and project files stay the same.
    pub fn init_compact(root: &Path, title: &str, data: &[u8]) -> Result<Self> {
        Self::create(root, title, data, COMPACT_VERSION)
    }
    fn create(root: &Path, title: &str, data: &[u8], format: u32) -> Result<Self> {
        Self::new_folder(root, title, data, format, vec![], vec![])
    }
    /// Only for a local owner preparing a new project from an offline
    /// export. The index initially contains no credential digests.
    pub(crate) fn for_migration(
        root: &Path,
        title: &str,
        data: &[u8],
        groups: Vec<Group>,
        members: Vec<Member>,
    ) -> Result<Self> {
        ensure!(
            members
                .iter()
                .all(|m| !m.active && (m.role == Role::Viewer || !m.groups.is_empty())),
            "Проверьте права участников перед переносом"
        );
        Self::new_folder(root, title, data, CATALOG_VERSION, groups, members)
    }
    fn new_folder(
        root: &Path,
        title: &str,
        data: &[u8],
        format: u32,
        groups: Vec<Group>,
        members: Vec<Member>,
    ) -> Result<Self> {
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
            format,
            compact: (format >= CATALOG_VERSION).then_some(true),
            project: fresh::<16>()?,
            title: title.trim().into(),
            quota: DEFAULT_QUOTA,
            users: members
                .into_iter()
                .map(|member| Account {
                    member,
                    digest: None,
                })
                .collect(),
            groups,
            last_group: None,
            revisions: vec![initial],
            tracks: vec![],
            packed: Default::default(),
        };
        index.validate()?;
        ensure!(
            serde_json::to_vec(&index)?.len() as u64 <= MAX_META,
            Problem::Quota
        );
        make_directory(root)?;
        make_directory(&root.join(OBJECTS))?;
        fs::File::create_new(root.join(LOCK))?;
        let repo = Self {
            root: root.canonicalize()?,
        };
        repo.put(&index, index.head(), data)?;
        repo.write(&index)?;
        Ok(repo)
    }
    pub fn open(root: &Path) -> Result<Self> {
        ordinary(root, true)?;
        let repo = Self {
            root: root.canonicalize()?,
        };
        let (_guard, idx) = repo.acquire()?;
        repo.contents(&idx, idx.head())?;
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
    fn object(&self, index: &Index, r: &Revision) -> Result<PathBuf> {
        ensure!(r.valid(), Problem::Corrupt);
        let folder = self.root.join(OBJECTS);
        ordinary(&folder, true)?;
        Ok(folder.join(match index.packed.get(&r.sha256) {
            Some(delta) => format!("{}.{}.tmd", r.sha256, delta.base),
            None => format!("{}.rsf", r.sha256),
        }))
    }
    fn raw(&self, index: &Index, r: &Revision) -> Result<Vec<u8>> {
        let path = self.object(index, r)?;
        ordinary(&path, false)?;
        ensure!(
            fs::metadata(&path)?.len() == index.size(r),
            Problem::Corrupt
        );
        read_file(&path)
    }
    fn contents(&self, index: &Index, r: &Revision) -> Result<Vec<u8>> {
        let raw = self.raw(index, r)?;
        let data = if let Some(delta) = index.packed.get(&r.sha256) {
            let full = index
                .revisions
                .get(slot(delta.base)?)
                .context(Problem::Corrupt)?;
            ensure!(!index.packed.contains_key(&full.sha256), Problem::Corrupt);
            let base = self.raw(index, full)?;
            full.verify(&base)?;
            compact::decode(&base, &raw, r.bytes)?
        } else {
            raw
        };
        r.verify(&data)?;
        Ok(data)
    }

    fn prepare(&self, index: &Index, n: u64, data: &[u8]) -> Result<Option<(Delta, Vec<u8>)>> {
        let Some(reference) = index.checkpoint(n) else {
            return Ok(None);
        };
        let base = self.contents(index, reference)?;
        let Some(encoded) = compact::encode(&base, data) else {
            return Ok(None);
        };
        // Check the lossless round trip before the journal can reference it.
        ensure!(
            compact::decode(&base, &encoded, data.len() as u64)? == data,
            Problem::Corrupt
        );
        Ok(Some((
            Delta {
                base: reference.number,
                bytes: encoded.len() as u64,
            },
            encoded,
        )))
    }
    fn put(&self, index: &Index, r: &Revision, stored: &[u8]) -> Result<()> {
        let path = self.object(index, r)?;
        if path.try_exists()? {
            self.contents(index, r)?;
        } else {
            write_file(&path, stored)?;
            sync_directory(&self.root.join(OBJECTS))?;
        }
        Ok(())
    }
    // Read a consistent journal under the lock and release it before the
    // potentially long scan. Objects referenced by a snapshot are immutable.
    fn scan(&self, index: &Index, mut copy: Option<(&Repository, &mut Index)>) -> Result<Audit> {
        let mut objects = std::collections::BTreeMap::new();
        let mut bytes = 0u64;
        for revision in &index.revisions {
            if let Some(size) = objects.insert(&revision.sha256, revision.bytes) {
                ensure!(size == revision.bytes, Problem::Corrupt);
                continue;
            }
            let data = self
                .contents(index, revision)
                .with_context(|| format!("Нарушена целостность версии №{}", revision.number))?;
            Project::from_rsf(&data)
                .with_context(|| format!("Не удалось прочитать версию №{}", revision.number))?;
            if let Some((dest, target)) = &mut copy {
                let storage = dest.prepare(target, revision.number, &data)?;
                let payload = match storage {
                    Some((info, bytes)) => {
                        target.packed.insert(revision.sha256.clone(), info);
                        bytes
                    }
                    None => data,
                };
                bytes = bytes
                    .checked_add(payload.len() as u64)
                    .context(Problem::TooLarge)?;
                ensure!(
                    bytes <= target.quota,
                    "Копия превышает квоту проекта. Выберите компактный формат или увеличьте квоту."
                );
                dest.put(target, revision, &payload)?;
                dest.contents(target, revision)?;
            } else {
                bytes = bytes
                    .checked_add(index.size(revision))
                    .context(Problem::TooLarge)?;
            }
        }
        ensure!(bytes <= index.quota, Problem::Quota);
        Ok(Audit {
            versions: index.revisions.len(),
            objects: objects.len(),
            bytes,
            deltas: copy.map_or(index.packed.len(), |(_, target)| target.packed.len()),
            original_bytes: objects.values().sum(),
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
        self.copy_to(destination, None)
    }
    /// Repack in a new directory without mutating the live data or returning
    /// active credentials. A full v3 copy can target older servers. Version 4
    /// preserves catalog permissions in both storage modes.
    pub fn backup_as(&self, destination: &Path, compact: bool) -> Result<Audit> {
        self.copy_to(destination, Some(compact))
    }
    fn copy_to(&self, destination: &Path, compact: Option<bool>) -> Result<Audit> {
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
        let (guard, original) = self.acquire()?;
        drop(guard);
        let mut index = original.clone();
        index.packed.clear();
        if let Some(compact) = compact {
            index.format = if index.format >= CATALOG_VERSION {
                index.compact = Some(compact);
                index.format
            } else if compact {
                COMPACT_VERSION
            } else if index.groups.is_empty() {
                VERSION
            } else {
                GROUP_VERSION
            };
        }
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
        let verified = self.scan(&original, Some((&dest, &mut index)))?;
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
        let (_guard, mut idx) = self.acquire()?;
        let result = Self::prepare_grant(&mut idx, name, role, groups)?;
        self.write(&idx)?;
        Ok(result)
    }
    fn prepare_grant(
        idx: &mut Index,
        name: &str,
        role: Role,
        groups: &[u64],
    ) -> Result<(Member, Key)> {
        ensure!(line(name, 96), "Введите имя участника до 96 символов");
        let name = name.trim();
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
    // The owner of a valid key can only replace that same credential.
    // The final authorization is serialized with revocation, granting,
    // publication and other key changes.
    pub(super) fn replace_personal_key(&self, key: &Key, replacement: &str) -> Result<()> {
        let (_guard, mut index) = self.acquire()?;
        let id = index.authorize(key, false)?.id;
        ensure!(
            is_hash(replacement) && !replacement.bytes().any(|b| b.is_ascii_uppercase()),
            Problem::Invalid
        );
        let account = &mut index.users[slot(id)?];
        ensure!(
            account.digest.as_deref() != Some(replacement),
            Problem::Invalid
        );
        account.digest = Some(replacement.to_owned());
        self.write(&index)
    }
    pub fn info(&self, key: &Key) -> Result<Info> {
        self.branch_info(key, 0)
    }
    pub fn branch_info(&self, key: &Key, branch: u64) -> Result<Info> {
        let (_guard, idx) = self.acquire()?;
        let member = idx.authorize(key, false)?.clone();
        Ok(Info {
            branch,
            groups: idx.for_member(&member),
            head: idx.public(branch, idx.latest(branch)?)?,
            project: idx.project,
            title: idx.title,
            member,
        })
    }
    pub fn history(&self, key: &Key, before: Option<u64>) -> Result<Vec<Revision>> {
        self.branch_history(key, 0, before)
    }
    pub fn branch_history(
        &self,
        key: &Key,
        branch: u64,
        before: Option<u64>,
    ) -> Result<Vec<Revision>> {
        let (_guard, idx) = self.acquire()?;
        idx.authorize(key, false)?;
        let last = idx
            .latest(branch)?
            .min(before.unwrap_or(u64::MAX).saturating_sub(1));
        (1..=last)
            .rev()
            .take(MAX_HISTORY)
            .map(|local| idx.public(branch, local))
            .collect()
    }
    pub fn read(&self, key: &Key, number: u64) -> Result<Vec<u8>> {
        self.read_branch(key, 0, number)
    }
    pub fn read_branch(&self, key: &Key, branch: u64, number: u64) -> Result<Vec<u8>> {
        let (guard, idx) = self.acquire()?;
        idx.authorize(key, false)?;
        let r = idx.at(branch, number)?;
        drop(guard);
        self.contents(&idx, r)
    }
    pub(super) fn preflight(&self, key: &Key, branch: u64, base: u64) -> Result<()> {
        let (_guard, idx) = self.acquire()?;
        idx.writer(key, branch, base)?;
        Ok(())
    }
    pub fn publish(&self, key: &Key, base: u64, message: &str, data: &[u8]) -> Result<Revision> {
        self.publish_branch(key, 0, base, message, data)
    }
    pub fn publish_branch(
        &self,
        key: &Key,
        branch: u64,
        base: u64,
        message: &str,
        data: &[u8],
    ) -> Result<Revision> {
        self.preflight(key, branch, base)?;
        self.accept(key, branch, base, message, data)
    }
    // Validation outside of the critical section. Revocation and concurrent
    // writes are checked a second time under the same lock as publication.
    pub(super) fn accept(
        &self,
        key: &Key,
        branch: u64,
        base: u64,
        message: &str,
        data: &[u8],
    ) -> Result<Revision> {
        let message = comment(message).map_err(|_| Problem::Invalid)?;
        ensure!(data.len() as u64 <= MAX_BYTES, Problem::TooLarge);
        let incoming = Project::from_rsf(data).map_err(|_| Problem::Invalid)?;
        let digest = hash(data);
        let (guard, snapshot) = self.acquire()?;
        let member = snapshot.writer(key, branch, base)?;
        let groups = snapshot.for_member(member);
        drop(guard);
        if !groups.is_empty() && digest != snapshot.head().sha256 {
            let original = Project::from_rsf(&self.contents(&snapshot, snapshot.head())?)
                .map_err(|_| Problem::Corrupt)?;
            access::verify(&groups, &original, &incoming, data)?;
        }
        let existing = snapshot.revisions.iter().find(|r| r.sha256 == digest);
        let storage = if let Some(r) = existing {
            self.contents(&snapshot, r)?;
            None
        } else {
            self.prepare(&snapshot, snapshot.revisions.len() as u64 + 1, data)?
        };
        let duplicate = existing.is_some();
        drop(snapshot);
        let (_guard, mut idx) = self.acquire()?;
        let member = idx.writer(key, branch, base)?;
        ensure!(idx.for_member(member) == groups, Problem::Scope);
        let author = member.name.clone();
        if digest == idx.at(branch, base)?.sha256 {
            return idx.public(branch, base);
        }
        // Another branch may have committed the same content between locks.
        // Reuse its representation, never supersede its delta reference.
        let duplicate = if duplicate {
            true
        } else if let Some(other) = idx.revisions.iter().find(|r| r.sha256 == digest) {
            self.contents(&idx, other)?;
            true
        } else {
            false
        };
        let required = storage
            .as_ref()
            .map_or(data.len() as u64, |(info, _)| info.bytes);
        if !duplicate {
            ensure!(
                idx.used().saturating_add(required) <= idx.quota,
                Problem::Quota
            );
        }
        let r = Revision {
            number: idx.revisions.len() as u64 + 1,
            sha256: digest,
            bytes: data.len() as u64,
            time: chrono::Utc::now(),
            author,
            member: key.id,
            message: message.into(),
        };
        if !duplicate {
            let encoded = storage.map(|(delta, bytes)| {
                idx.packed.insert(r.sha256.clone(), delta);
                bytes
            });
            self.put(&idx, &r, encoded.as_deref().unwrap_or(data))?;
        }
        let r = idx.append(branch, r)?;
        // Retiring a model withdraws its assignment atomically. An older
        // snapshot restored later must not revive obsolete permissions.
        // Leave an empty group in place: deleting it could widen privileges.
        if branch == 0 && !idx.groups.is_empty() {
            let current = incoming
                .models
                .iter()
                .map(ModelAccess::from)
                .collect::<std::collections::BTreeSet<_>>();
            let catalogs = incoming
                .catalogs()
                .into_iter()
                .map(|r| r.qualifier())
                .collect::<std::collections::BTreeSet<_>>();
            for group in &mut idx.groups {
                group.models.retain(|m| current.contains(m));
                group.catalogs.retain(|q| catalogs.contains(q));
            }
        }
        self.write(&idx)?;
        Ok(r)
    }
}
