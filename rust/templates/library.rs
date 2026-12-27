//! Keep the personal library outside projects. Serialize changes between
//! windows and compare the on-disk revision before an atomic replacement.
use super::Sheet;
use crate::{Notation, storage};
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    sync::Arc,
};
use unicode_normalization::UnicodeNormalization;

const FILE: &str = "sheet-templates.json";
const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub name: String,
    pub notation: Notation,
    rsf: Arc<str>,
}
impl Entry {
    pub fn sheet(&self) -> Result<Sheet> {
        let sheet = Sheet::restore(&STANDARD.decode(self.rsf.as_bytes())?, &self.name)?;
        ensure!(
            sheet.page().notation == self.notation,
            "Тип листа шаблона изменился"
        );
        Ok(sheet)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Data {
    version: u8,
    entries: Vec<Entry>,
}

#[derive(Debug)]
pub struct Library {
    folder: PathBuf,
    entries: Vec<Entry>,
    revision: Option<[u8; 32]>,
}

fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(
        meta.is_file(),
        "Путь к библиотеке должен вести к обычному файлу"
    );
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_BYTES, "Библиотека больше 64 МиБ");
    Ok(Some(bytes))
}
fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn validate(entries: &[Entry]) -> Result<()> {
    let mut seen = BTreeSet::new();
    for entry in entries {
        let name = entry.name.trim();
        ensure!(
            !name.is_empty() && !name.chars().any(char::is_control),
            "Укажите название шаблона в одну строку"
        );
        ensure!(
            seen.insert(name.to_lowercase().nfc().collect::<String>()),
            "Шаблон «{name}» уже есть"
        );
    }
    Ok(())
}

impl Library {
    pub fn open(app_data: &Path) -> Result<Self> {
        let bytes = read(&app_data.join(FILE))?;
        let entries = if let Some(raw) = &bytes {
            let data: Data =
                serde_json::from_slice(raw).context("Не удалось прочитать личные шаблоны")?;
            ensure!(
                data.version == 1,
                "Для библиотеки нужен другой выпуск Tamus"
            );
            validate(&data.entries)?;
            data.entries
        } else {
            Vec::new()
        };
        Ok(Self {
            entries,
            folder: app_data.to_owned(),
            revision: bytes.as_deref().map(digest),
        })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn add(&mut self, sheet: &Sheet) -> Result<()> {
        let mut next = self.entries.clone();
        let project = sheet.project();
        next.push(Entry {
            name: project.models[0].name.clone(),
            notation: sheet.page().notation,
            rsf: STANDARD.encode(project.rsf()?).into(),
        });
        self.commit(next)
    }
    pub fn rename(&mut self, index: usize, name: &str) -> Result<()> {
        let mut next = self.entries.clone();
        let entry = next.get_mut(index).context("Выберите шаблон")?;
        entry.name = name.trim().into();
        validate(&next)?;
        // Also update the embedded model name. The previous name must not
        // linger in the saved project or surface when applying the template.
        let renamed = next[index].sheet()?;
        next[index].rsf = STANDARD.encode(renamed.project().rsf()?).into();
        self.commit(next)
    }
    pub fn remove(&mut self, index: usize) -> Result<()> {
        ensure!(index < self.entries.len(), "Выберите шаблон");
        let mut next = self.entries.clone();
        next.remove(index);
        self.commit(next)
    }

    fn commit(&mut self, entries: Vec<Entry>) -> Result<()> {
        validate(&entries)?;
        let data = Data {
            version: 1,
            entries,
        };
        let bytes = serde_json::to_vec(&data)?;
        ensure!(
            bytes.len() as u64 <= MAX_BYTES,
            "В библиотеке недостаточно места. Предел 64 МиБ"
        );
        storage::private_directory_builder()
            .recursive(true)
            .create(&self.folder)?;
        let lock_path = self.folder.join("sheet-templates.lock");
        if let Ok(meta) = fs::symlink_metadata(&lock_path) {
            ensure!(meta.is_file(), "Недопустимый файл блокировки");
        }
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock_path)?;
        lock.try_lock().context("Библиотека занята другим окном")?;
        let path = self.folder.join(FILE);
        let disk = read(&path)?;
        ensure!(
            disk.as_deref().map(digest) == self.revision,
            "Библиотека изменилась в другом окне. Откройте её заново"
        );
        if disk.is_none() {
            storage::write_new(&path, &bytes)?;
        } else {
            storage::write_file(&path, &bytes)?;
        }
        self.revision = Some(digest(&bytes));
        self.entries = data.entries;
        Ok(())
    }
}
