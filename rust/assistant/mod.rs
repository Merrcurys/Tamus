//! Local, validated diagram edits shared by model APIs and the stdio MCP service.
//! The host selects any input project and output directory. Tools never take
//! paths, read provider keys or overwrite documents.
mod actions;
pub mod channel;
mod session;
mod workspace;
pub use actions::{Function, functions};
pub use workspace::{Snapshot, Workspace};
pub mod mcp;
pub mod plan;
#[cfg(feature = "desktop")]
pub mod provider;

use crate::{
    Id, Project, printing, storage,
    validate::{Issue, Severity},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const LIMIT: u64 = 128 * 1024;
const PREFIX: &str = "tamus-";

/// Nothing is committed until the user accepts this exact plan.
pub struct Draft {
    pub project: Project,
    pub issues: Vec<Issue>,
    plan: Value,
}

impl Draft {
    pub fn preview(plan: Value) -> Result<Self> {
        ensure!(
            serde_json::to_vec(&plan)?.len() <= LIMIT as usize,
            "План превышает 128 КиБ"
        );
        let mut project = Project::empty();
        let root = plan::apply(&mut project, &plan)?;
        let issues = project
            .model(root)
            .context("Не удалось построить модель")?
            .issues();
        Ok(Self {
            project,
            issues,
            plan,
        })
    }
    pub fn insert(&self, project: &mut Project) -> Result<Id> {
        plan::apply(project, &self.plan)
    }
    pub fn errors(&self) -> usize {
        self.issues
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .count()
    }
}

fn report(project: &Project, issues: &[Issue], notation: &Value) -> Value {
    let model = &project.models[0];
    let errors = issues
        .iter()
        .filter(|i| i.severity == Severity::Error)
        .count();
    let pages = printing::sheets(model)
        .into_iter()
        .map(|n| {
            let page = &model.pages[&n.id];
            json!({"page":n.id,"code":n.code,"blocks":page.blocks.len(),"flows":page.arrows.len()})
        })
        .collect::<Vec<_>>();
    json!({
        "title":model.name, "notation":notation, "pages":pages,
        "errors":errors,"hints":issues.len()-errors,"issues":issues,
        "review":"Смысловую корректность проверьте вручную."
    })
}

/// A host can override the output directory on its command line. The agent
/// only supplies diagram content. Preview is side-effect-free.
pub fn output_directory(dir: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(dir) = dir {
        ensure!(!dir.as_os_str().is_empty(), "Укажите папку для результатов");
        return Ok(dir);
    }
    #[cfg(feature = "desktop")]
    if let Some(dirs) = directories::ProjectDirs::from("org", "Tamus", "Tamus") {
        return Ok(dirs.data_local_dir().join("mcp"));
    }
    Ok(std::env::current_dir()?.join("tamus-diagrams"))
}

fn preview(directory: &Path, arguments: &Value, send: bool) -> Result<Value> {
    let draft = Draft::preview(arguments.clone())?;
    let mut report = report(&draft.project, &draft.issues, &arguments["notation"]);
    if send {
        report["file"] = json!(output(directory, "json", &serde_json::to_vec(arguments)?)?);
    }
    Ok(report)
}

fn output(directory: &Path, ext: &str, bytes: &[u8]) -> Result<String> {
    storage::private_directory_builder()
        .recursive(true)
        .create(directory)
        .context("Не удалось создать папку для схем")?;
    let file = format!("{PREFIX}{:016x}.{ext}", fastrand::u64(..));
    storage::write_new(&directory.join(&file), bytes).context("Не удалось записать схему")?;
    Ok(file)
}

pub struct Proposal {
    pub file: String,
    pub modified: std::time::SystemTime,
}

impl Proposal {
    pub fn list(dir: &Path) -> Result<Vec<Self>> {
        let entries = match dir.read_dir() {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(e.into()),
        };
        let mut results = vec![];
        for entry in entries {
            let entry = entry?;
            let file = entry.file_name().to_string_lossy().into_owned();
            if !proposal_file(&file) || !entry.file_type()?.is_file() {
                continue;
            }
            if let Ok(modified) = entry.metadata().and_then(|m| m.modified()) {
                results.push(Self { file, modified });
            }
        }
        results.sort_by_key(|item| std::cmp::Reverse(item.modified));
        results.truncate(50);
        Ok(results)
    }

    /// Read a bounded summary for the inbox. Listing a proposal never
    /// executes its commands or materializes a copy of the active project.
    pub fn caption(&self, dir: &Path) -> Result<String> {
        let input = self.read(dir)?;
        let plan = if let Some(commands) = input.get("commands").and_then(Value::as_array) {
            if !input["base"].is_null() {
                return Ok(format!("Правки проекта · операций {}", commands.len()));
            }
            commands
                .iter()
                .find(|c| c["name"] == "create_diagram")
                .map(|c| &c["arguments"])
                .context("Нет команды создания модели")?
        } else {
            &input
        };
        let title = plan["title"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .context("Не указано название модели")?;
        let notation = match plan["notation"].as_str() {
            Some("idef0") => "IDEF0",
            Some("dfd") => "DFD",
            _ => anyhow::bail!("Неизвестная нотация модели"),
        };
        let title: String = title
            .trim()
            .chars()
            .take(240)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        Ok(format!("{notation} · {title}"))
    }

    pub fn preview(&self, dir: &Path) -> Result<Draft> {
        Draft::preview(self.read(dir)?)
    }

    pub fn workspace(&self, dir: &Path, current: &Project) -> Result<Workspace> {
        Workspace::read(self.read(dir)?, current)
    }

    fn read(&self, dir: &Path) -> Result<Value> {
        use std::io::Read;
        ensure!(proposal_file(&self.file), "Неверное имя черновика");
        let path = dir.join(&self.file);
        let meta = path.symlink_metadata()?;
        ensure!(
            meta.is_file() && meta.len() <= LIMIT,
            "Ожидался файл плана до 128 КиБ"
        );
        let mut bytes = vec![];
        std::fs::File::open(path)?
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= LIMIT as usize, "Слишком большой черновик");
        serde_json::from_slice(&bytes).map_err(|e| {
            anyhow::anyhow!("Ошибка JSON, строка {}, столбец {}.", e.line(), e.column())
        })
    }
}

fn proposal_file(file: &str) -> bool {
    file.strip_prefix(PREFIX)
        .and_then(|s| s.strip_suffix(".json"))
        .is_some_and(|s| s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn call_tool(dir: &Path, name: &str, args: &Value) -> Result<Value> {
        session::Session::new(dir, None, None)?.call(name, args)
    }

    fn order() -> Value {
        json!({"notation":"idef0","title":"Обслуживание",
            "blocks":[{"id":"p","name":"Принять заказ"}],
            "flows":[{"from":"@control","to":"p","name":"Регламент"},
                     {"from":"p","to":"@output","name":"Заказ"}]})
    }

    #[test]
    fn only_new_files_in_the_host_directory_and_no_implicit_overwrites() {
        let temp = tempfile::tempdir().unwrap();
        let dir = &temp.path().join("results");
        let preview = call_tool(dir, "preview_diagram", &order()).unwrap();
        assert_eq!(preview["errors"], 0);
        assert!(!dir.exists());
        let mut bad = order();
        bad["path"] = json!("../another.rsf");
        assert!(call_tool(dir, "create_diagram", &bad).is_err());
        bad = order();
        bad["flows"] = json!([]);
        assert!(call_tool(dir, "create_diagram", &bad).is_err());
        assert!(!dir.exists());
        let mut files = vec![];
        for _ in 0..2 {
            let item = call_tool(dir, "create_diagram", &order()).unwrap();
            let path = dir.join(item["file"].as_str().unwrap());
            assert_eq!(path.parent(), Some(dir.as_path()));
            let saved = Project::from_tamus(&fs::read(&path).unwrap()).unwrap();
            assert_eq!(saved.models[0].name, "Обслуживание");
            // A missing separate input calls for review, but permits saving.
            assert_eq!(preview["hints"], 1);
            assert_eq!(json!(saved.models[0].issues()), preview["issues"]);
            files.push(path);
        }
        assert_ne!(files[0], files[1]);
        assert!(Proposal::list(dir).unwrap().is_empty());
    }

    #[test]
    fn inbox_ignores_foreign_files_and_inserts_only_the_reviewed_snapshot() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let item = call_tool(dir, "propose_diagram", &order()).unwrap();
        fs::write(dir.join("prefs.json"), b"{}").unwrap();
        fs::write(dir.join("tamus-1111111111111111.json.bak"), b"{}").unwrap();
        let path = dir.join(item["file"].as_str().unwrap());
        #[cfg(unix)]
        std::os::unix::fs::symlink(&path, dir.join("tamus-1234567890abcdef.json")).unwrap();
        let proposals = Proposal::list(dir).unwrap();
        assert_eq!(proposals.len(), 1);
        assert_eq!(proposals[0].caption(dir).unwrap(), "IDEF0 · Обслуживание");
        let draft = proposals[0].preview(dir).unwrap();
        fs::write(path, vec![b' '; LIMIT as usize + 1]).unwrap();
        assert!(proposals[0].preview(dir).is_err());
        assert!(proposals[0].caption(dir).is_err());
        let mut project = Project::demo();
        let root = draft.insert(&mut project).unwrap();
        assert_eq!(project.model(root).unwrap().name, "Обслуживание");
    }
}
