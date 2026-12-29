//! Both the stdio MCP service and the editor build a fresh model using
//! the same small, declarative language. No tool accepts a file path,
//! reads an existing model or has access to the editor's API key.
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
    fn report(&self) -> Value {
        let model = &self.project.models[0];
        let pages = printing::sheets(model).into_iter().map(|n| {
            let page = &model.pages[&n.id];
            json!({"page":n.id,"code":n.code,"blocks":page.blocks.len(),"flows":page.arrows.len()})
        }).collect::<Vec<_>>();
        json!({
            "title":model.name, "notation":self.plan["notation"], "pages":pages,
            "errors":self.errors(), "hints":self.issues.len()-self.errors(), "issues": self.issues,
            "review":"Смысловую корректность проверьте вручную."
        })
    }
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

fn tools() -> Value {
    let schema = plan::schema();
    let mut list = Vec::new();
    for (name, title, description) in [
        (
            "preview_diagram",
            "Проверить схему",
            "Build an editable IDEF0 or Gane–Sarson DFD model in memory. Get validation issues and page counts. No writes. Fix errors before submitting.",
        ),
        (
            "propose_diagram",
            "Предложить модель в Tamus",
            "Send a draft to the Tamus desktop inbox. The user can preview it and add it as one undoable operation. Does not change the open project.",
        ),
        (
            "create_diagram",
            "Создать проект RSF",
            "Save a new standalone editable Tamus .rsf in the host-selected directory. Never overwrites. Resolve structural errors with preview_diagram first.",
        ),
    ] {
        list.push(json!({"name":name, "title":title,"description":description, "inputSchema":schema,
          "annotations":{"readOnlyHint": name=="preview_diagram","destructiveHint":false,"idempotentHint":name=="preview_diagram","openWorldHint":false}
        }));
    }
    Value::Array(list)
}

fn call_tool(directory: &Path, name: &str, arguments: &Value) -> Result<Value> {
    let draft = Draft::preview(arguments.clone())?;
    let mut report = draft.report();
    let (ext, bytes) = match name {
        "preview_diagram" => return Ok(report),
        "create_diagram" => {
            if draft.errors() != 0 {
                anyhow::bail!("Исправьте схему перед записью RSF. {}", report["issues"]);
            }
            ("rsf", draft.project.rsf()?)
        }
        "propose_diagram" => ("json", serde_json::to_vec(arguments)?),
        _ => anyhow::bail!("Инструмент не поддерживается"),
    };
    storage::private_directory_builder()
        .recursive(true)
        .create(directory)
        .context("Не удалось создать папку для схем")?;
    let file = format!("{PREFIX}{:016x}.{ext}", fastrand::u64(..));
    storage::write_new(&directory.join(&file), &bytes).context("Не удалось записать схему")?;
    report["file"] = json!(file);
    Ok(report)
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

    pub fn preview(&self, dir: &Path) -> Result<Draft> {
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
        Draft::preview(serde_json::from_slice(&bytes)?)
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
            let saved = Project::from_rsf(&fs::read(&path).unwrap()).unwrap();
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
        let draft = proposals[0].preview(dir).unwrap();
        fs::write(path, vec![b' '; LIMIT as usize + 1]).unwrap();
        assert!(proposals[0].preview(dir).is_err());
        let mut project = Project::demo();
        let root = draft.insert(&mut project).unwrap();
        assert_eq!(project.model(root).unwrap().name, "Обслуживание");
    }
}
