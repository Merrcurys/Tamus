//! Shared Tamus repositories. A client edits a local copy. Publication
//! requires the exact project and revision the copy was based on.
//! No shared SQL credentials, Java objects, code or remote filesystem paths.
mod access;
mod branches;
pub use access::{Group, ModelAccess};
pub use branches::Branch;
use branches::{EditBranch, MAX_BRANCHES};
mod client;
pub use client::Client;
mod http;
mod review;
mod store;
pub use http::Server;
pub use store::{AccessEdit, AccessScope, Administration, Audit, Repository};

use crate::storage::MAX_BYTES;
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as BASE64};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;
use zeroize::Zeroizing;

const MAX_META: u64 = 16 * 1024 * 1024;
const MAX_MESSAGE: usize = 320;
const MAX_HISTORY: usize = 100;
pub const DEFAULT_ADDRESS: &str = "127.0.0.1:7492";

/// Access is scoped to one repository. Administrative operations need
/// write access to the repository directory on the host.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Viewer,
    Editor,
}
impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Self::Viewer => "Чтение",
            Self::Editor => "Редактирование",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub id: u64,
    pub name: String,
    pub role: Role,
    pub active: bool,
    /// Empty for whole-project keys issued before model groups were added.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revision {
    pub number: u64,
    pub sha256: String,
    pub bytes: u64,
    pub time: chrono::DateTime<chrono::Utc>,
    pub author: String,
    pub member: u64,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Info {
    #[serde(default)]
    pub branch: u64,
    pub project: String,
    pub title: String,
    pub member: Member,
    pub head: Revision,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Group>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    Authentication,
    Permission,
    Scope,
    NotFound,
    Conflict,
    Quota,
    Invalid,
    TooLarge,
    Busy,
    Corrupt,
}
impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Authentication => "Ключ недействителен или доступ отозван",
            Self::Permission => "Доступно только чтение проекта",
            Self::Scope => "Изменения выходят за пределы разрешённых моделей и полей либо не удалось проверить их состав. Сохраните локальную копию и сверьте права и изменения.",
            Self::NotFound => "Версия не найдена",
            Self::Conflict => {
                "Вышла новая версия. Сравните её со своими правками перед публикацией."
            }
            Self::Quota => "Нет места для новой версии. Обратитесь к владельцу проекта.",
            Self::Invalid => "Сервер отклонил данные. Проверьте проект и описание версии.",
            Self::TooLarge => "Размер проекта превышает 128 МиБ",
            Self::Busy => "Сервер занят. Повторите попытку позже.",
            Self::Corrupt => "Не удалось проверить целостность версии",
        })
    }
}
impl std::error::Error for Problem {}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn fresh<const N: usize>() -> Result<String> {
    let mut random = Zeroizing::new([0u8; N]);
    getrandom::fill(random.as_mut_slice())
        .map_err(|_| anyhow::anyhow!("Нет источника случайных данных ОС"))?;
    Ok(BASE64.encode(random.as_slice()))
}
fn line(s: &str, max: usize) -> bool {
    !s.trim().is_empty()
        && s.len() <= max * 4
        && s.chars().count() <= max
        && !s.chars().any(char::is_control)
}
fn comment(s: &str) -> Result<&str> {
    ensure!(
        line(s, MAX_MESSAGE),
        "Введите описание до {MAX_MESSAGE} символов в одну строку"
    );
    Ok(s.trim())
}

/// Deliberately no Debug, Display, serde or command-line argument impl.
/// Never include a key in a URL, a saved project, logs or preferences.
#[derive(Clone)]
pub struct Key {
    id: u64,
    project: String,
    text: Zeroizing<String>,
}
impl Key {
    fn generate(id: u64, project: &str) -> Result<Self> {
        let random = Zeroizing::new(fresh::<32>()?);
        Ok(Self {
            id,
            project: project.to_string(),
            text: Zeroizing::new(format!("tamus1.{project}.{id}.{}", random.as_str())),
        })
    }
    pub fn parse(token: &str) -> Result<Self> {
        let token = token.trim();
        ensure!(token.len() <= 128, Problem::Authentication);
        let mut parts = token.split('.');
        let (Some("tamus1"), Some(project), Some(id), Some(secret), None) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            bail!(Problem::Authentication);
        };
        let valid = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
        ensure!(
            project.len() == 22
                && secret.len() == 43
                && project.bytes().all(valid)
                && secret.bytes().all(valid),
            Problem::Authentication
        );
        let id = id.parse::<u64>().map_err(|_| Problem::Authentication)?;
        ensure!(id > 0, Problem::Authentication);
        Ok(Self {
            id,
            project: project.into(),
            text: Zeroizing::new(token.to_owned()),
        })
    }
    pub fn read(path: &Path) -> Result<Self> {
        let mut file = std::fs::File::open(path)
            .context("Не удалось открыть ключ")?
            .take(256);
        let mut text = Zeroizing::new(String::new());
        file.read_to_string(&mut text)
            .context("Не удалось прочитать ключ")?;
        ensure!(text.len() < 256, Problem::Authentication);
        Self::parse(&text)
    }
    /// Never replace an existing key. Newly created files are private on Unix.
    pub fn save(&self, path: &Path) -> Result<()> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        writeln!(tmp, "{}", self.text.as_str())?;
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(path)
            .context("Для нового ключа нужен свободный путь к файлу")?;
        Ok(())
    }
}

impl Revision {
    pub fn verify(&self, data: &[u8]) -> Result<()> {
        ensure!(
            self.bytes <= MAX_BYTES && self.bytes == data.len() as u64 && self.sha256 == hash(data),
            Problem::Corrupt
        );
        Ok(())
    }
    fn valid(&self) -> bool {
        self.number != 0
            && self.bytes > 0
            && self.bytes <= MAX_BYTES
            && is_hash(&self.sha256)
            && line(&self.author, 96)
            && line(&self.message, MAX_MESSAGE)
    }
}
