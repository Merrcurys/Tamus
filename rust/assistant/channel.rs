//! Optional local bridge for an external MCP host. The editor owns the
//! directory and every request ID. The server sees a read-only snapshot only
//! for requests with an explicit project grant, never the source file path.
use super::{LIMIT, Workspace};
use crate::{Id, Project, storage};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};

const REQUEST: &str = "request.json";
const MAX_TEXT: usize = 24_000;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    pub id: String,
    pub message: String,
    pub page: Option<Id>,
    pub attached: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    id: String,
    message: String,
    changes: Option<Value>,
}

fn read<T: DeserializeOwned>(path: &Path, limit: u64) -> Result<T> {
    let meta = path.symlink_metadata()?;
    ensure!(meta.is_file() && meta.len() <= limit, "Неверный файл чата");
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "Превышен размер файла чата");
    Ok(serde_json::from_slice(&bytes)?)
}

fn snapshot(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("snapshot-{id}.tamus"))
}
fn response(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("reply-{id}.json"))
}
fn valid(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= MAX_TEXT && !text.contains('\0')
}

impl Request {
    pub(super) fn latest(dir: &Path) -> Result<Option<Self>> {
        let path = dir.join(REQUEST);
        if !path.try_exists()? {
            return Ok(None);
        }
        let req: Self = read(&path, LIMIT)?;
        ensure!(
            req.id.len() == 32
                && req.id.bytes().all(|c| c.is_ascii_hexdigit())
                && valid(&req.message),
            "Неверное сообщение"
        );
        if response(dir, &req.id).try_exists()? {
            return Ok(None);
        }
        Ok(Some(req))
    }
    pub(super) fn workspace(&self, dir: &Path) -> Result<Workspace> {
        if self.attached {
            let path = snapshot(dir, &self.id);
            ensure!(path.symlink_metadata()?.is_file(), "Нет снимка проекта");
            let project = Project::from_tamus(&storage::read_file(&path)?)?;
            Workspace::attached(project, self.page)
        } else {
            Ok(Workspace::empty())
        }
    }
    pub(super) fn reply(&self, dir: &Path, args: &Value, work: &Workspace) -> Result<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Answer {
            request_id: String,
            message: String,
            include_changes: Option<bool>,
        }
        let answer = Answer::deserialize(args)?;
        ensure!(
            answer.request_id == self.id,
            "Ответ относится к другому запросу"
        );
        ensure!(valid(&answer.message), "Нужно сообщение до 24 000 байт");
        let changes = if answer.include_changes.unwrap_or(work.changed()) {
            Some(serde_json::from_slice(&work.commands()?)?)
        } else {
            None
        };
        let reply = Reply {
            id: self.id.clone(),
            message: answer.message,
            changes,
        };
        storage::write_new(&response(dir, &self.id), &serde_json::to_vec(&reply)?)?;
        Ok(json!({"sent":true,"included_changes":reply.changes.is_some()}))
    }
}

/// A private, temporary mailbox per editor and project. The explicit send
/// action is the only way to publish a snapshot or a user message.
pub struct Channel {
    dir: tempfile::TempDir,
    pending: Option<String>,
}

pub struct Received {
    pub message: String,
    pub draft: Option<Workspace>,
}

impl Channel {
    pub fn new(parent: &Path) -> Result<Self> {
        storage::private_directory_builder()
            .recursive(true)
            .create(parent)?;
        let dir = tempfile::Builder::new()
            .prefix("chat-")
            .tempdir_in(parent)?;
        Ok(Self { dir, pending: None })
    }
    pub fn path(&self) -> &Path {
        self.dir.path()
    }
    pub fn waiting(&self) -> bool {
        self.pending.is_some()
    }
    pub fn send(
        &mut self,
        message: &str,
        project: Option<&Project>,
        page: Option<Id>,
    ) -> Result<()> {
        ensure!(!self.waiting(), "Дождитесь ответа или отмените запрос");
        ensure!(valid(message), "Введите сообщение до 24 000 байт");
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes)
            .map_err(|_| anyhow::anyhow!("Не удалось создать номер запроса"))?;
        let id = format!("{:032x}", u128::from_le_bytes(bytes));
        let req = Request {
            id: id.clone(),
            message: message.to_owned(),
            page: page.filter(|_| project.is_some()),
            attached: project.is_some(),
        };
        if let Some(p) = project {
            storage::write_new(&snapshot(self.path(), &id), &p.native_bytes()?)?;
        }
        self.pending = Some(id);
        if let Err(e) = storage::write_new(&self.path().join(REQUEST), &serde_json::to_vec(&req)?) {
            self.cancel();
            return Err(e);
        }
        Ok(())
    }
    pub fn cancel(&mut self) {
        if let Some(id) = self.pending.take() {
            for path in [
                self.path().join(REQUEST),
                snapshot(self.path(), &id),
                response(self.path(), &id),
            ] {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    pub fn receive(&mut self, current: &Project) -> Result<Option<Received>> {
        let Some(id) = self.pending.clone() else {
            return Ok(None);
        };
        let path = response(self.path(), &id);
        if !path.try_exists()? {
            return Ok(None);
        }
        let reply = read::<Reply>(&path, LIMIT * 2);
        self.cancel();
        let reply = reply.context("Не удалось прочитать ответ агента")?;
        ensure!(
            id == reply.id && valid(&reply.message),
            "Ответ относится к другому запросу или повреждён"
        );
        let draft = reply
            .changes
            .map(|v| Workspace::read(v, current))
            .transpose()?;
        Ok(Some(Received {
            message: reply.message,
            draft,
        }))
    }
}
