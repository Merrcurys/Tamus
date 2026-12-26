//! Previous saves live under the user's local data directory. No path,
//! account name or project content is added to the shared model or its Git tree.
use crate::{
    Project,
    storage::{MAX_BYTES, read_file, write_file},
};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

pub const MAX_VERSIONS: usize = 20;
const LIMIT: u64 = 192 * 1024 * 1024;
#[derive(Clone, Debug)]
pub struct Version {
    pub millis: i64,
    pub size: u64,
    file: PathBuf,
    fingerprint: String,
}
impl Version {
    fn parse(file: PathBuf) -> Option<Self> {
        let name = file.file_name()?.to_str()?;
        let (time, key) = name.strip_suffix(".rsf")?.split_once('-')?;
        if time.len() != 16
            || !time.bytes().all(|c| c.is_ascii_digit())
            || key.len() != 64
            || !key.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return None;
        }
        let info = fs::symlink_metadata(&file).ok()?;
        if !info.is_file() || info.len() > MAX_BYTES {
            return None;
        }
        Some(Self {
            millis: time.parse().ok()?,
            size: info.len(),
            fingerprint: key.to_owned(),
            file,
        })
    }
    pub fn open(&self) -> Result<Project> {
        ensure!(
            fs::symlink_metadata(&self.file)?.is_file(),
            "Версия недоступна"
        );
        let bytes = read_file(&self.file)?;
        ensure!(
            fingerprint(&bytes) == self.fingerprint,
            "Копия изменилась или повреждена. Выберите другую версию."
        );
        Project::from_rsf(&bytes)
    }
}
fn fingerprint(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub struct Versions {
    root: PathBuf,
    folder: PathBuf,
}

fn private_directory(path: &Path, create: bool) -> Result<bool> {
    let found = match fs::symlink_metadata(path) {
        Ok(meta) => Some(meta),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    if let Some(info) = found {
        ensure!(info.is_dir(), "Не удалось открыть хранилище версий");
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                info.file_attributes() & 0x400 == 0,
                "Ссылка в пути хранилища"
            );
        }
        return Ok(true);
    }
    if !create {
        return Ok(false);
    }
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    if let Err(e) = builder.create(path)
        && e.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(e.into());
    }
    private_directory(path, false)
}

impl Versions {
    /// Use the canonical path of the original project for both manifests
    /// and directories. Projects with identical names in two folders never mix.
    pub fn new(app_data: &Path, document: &Path) -> Self {
        let root = app_data.join("versions");
        let name = fingerprint(document.as_os_str().as_encoded_bytes());
        Self {
            folder: root.join(name),
            root,
        }
    }
    fn ready(&self, create: bool) -> Result<bool> {
        Ok(private_directory(&self.root, create)? && private_directory(&self.folder, create)?)
    }
    fn lock(&self) -> Result<fs::File> {
        let path = self.folder.join("versions.lock");
        if let Ok(meta) = fs::symlink_metadata(&path)
            && !meta.is_file()
        {
            bail!("Недопустимый файл блокировки");
        }
        let f = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)?;
        f.try_lock().context("История занята другим окном")?;
        Ok(f)
    }
    pub fn entries(&self) -> Result<Vec<Version>> {
        if !self.ready(false)? {
            return Ok(vec![]);
        }
        let mut entries = vec![];
        for file in fs::read_dir(&self.folder)? {
            if let Some(v) = Version::parse(file?.path()) {
                entries.push(v);
            }
        }
        entries.sort_by_key(|v| std::cmp::Reverse(v.millis));
        Ok(entries)
    }
    pub fn record(&self, data: &[u8]) -> Result<()> {
        ensure!(
            data.len() as u64 <= MAX_BYTES && data.starts_with(b"PK"),
            "Неверная копия проекта"
        );
        ensure!(self.ready(true)?, "Не удалось создать историю");
        let _lock = self.lock()?;
        let keep = self.entries()?;
        let key = fingerprint(data);
        if let Some(last) = keep.first()
            && last.fingerprint == key
            && read_file(&last.file).is_ok_and(|content| content == data)
        {
            return Ok(());
        }
        let mut time = chrono::Utc::now().timestamp_millis();
        if let Some(last) = keep.first() {
            time = time.max(last.millis.saturating_add(1));
        }
        ensure!(
            (0..10_000_000_000_000_000i64).contains(&time),
            "Некорректная дата версии"
        );
        let path = self.folder.join(format!("{time:016}-{key}.rsf"));
        ensure!(!path.try_exists()?, "Версия уже существует");
        write_file(&path, data)?;
        let mut bytes = data.len() as u64;
        for (i, v) in keep.into_iter().enumerate() {
            bytes = bytes.saturating_add(v.size);
            if i + 1 >= MAX_VERSIONS || bytes > LIMIT {
                fs::remove_file(v.file)?;
            }
        }
        Ok(())
    }
    /// Clear only recognized version entries for this project.
    pub fn clear(&self) -> Result<()> {
        if self.ready(false)? {
            let _lock = self.lock()?;
            for v in self.entries()? {
                fs::remove_file(v.file)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_verified_history_is_local_to_one_path() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let a = Versions::new(data, Path::new("one/Проект.rsf"));
        let b = Versions::new(data, Path::new("two/Проект.rsf"));
        assert!(a.entries().unwrap().is_empty());
        assert!(!a.root.exists());
        let mut p = Project::demo();
        for n in 0..MAX_VERSIONS + 3 {
            p.models[0].author = n.to_string();
            let bytes = p.rsf().unwrap();
            a.record(&bytes).unwrap();
            a.record(&bytes).unwrap();
            if n == 0 {
                b.record(&bytes).unwrap();
            }
        }
        let versions = a.entries().unwrap();
        assert_eq!(versions.len(), MAX_VERSIONS);
        assert!(versions.windows(2).all(|p| p[0].millis > p[1].millis));
        assert_eq!(
            versions.last().unwrap().open().unwrap().models[0].author,
            "3"
        );
        fs::write(&versions[0].file, b"broken").unwrap();
        assert!(versions[0].open().is_err());
        let custom = a.folder.join("test.rsf");
        fs::write(&custom, b"leave").unwrap();
        a.clear().unwrap();
        assert!(a.entries().unwrap().is_empty());
        assert_eq!(fs::read(custom).unwrap(), b"leave");
        assert_eq!(
            b.entries().unwrap()[0].open().unwrap().models[0].author,
            "0"
        );
    }
}
