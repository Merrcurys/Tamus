//! Local, validated diagram edits shared by model APIs and the stdio MCP service.
//! The host selects any input project and output directory. Tools never take
//! paths, read provider keys or overwrite documents.
mod actions;
pub mod channel;
mod session;
mod workspace;
pub use actions::{Function, functions};
pub use workspace::{Workspace, edit_open};
pub fn inspect_open(project: &Project, page: Id, args: &Value) -> Result<Value> {
    actions::inspect(project, Some(page), args)
}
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

/// Shared by API conversations and MCP clients before the first tool call.
const MODELLING_RULES: &str = "Правила построения Tamus:
IDEF0 — Р 50.1.028-2001 и ISO/IEC/IEEE 31320-1:2012. На A-0 ровно одна функция. Для декомпозиции выбирайте 3–6 работ (справочная модель ISO допускает 2–9). Вход слева, управление сверху, выход справа, механизм снизу. Проверяйте управление и выход каждой функции. На дочернем листе сохраняйте ровно по одной граничной стрелке управления на каждое управление родительского блока. Используйте interfaces в decompose_block и проверяйте controls через inspect_diagram. При замечании «Нет управления» используйте branch_control для общего регламента внутри листа. Если есть suggested_branch, проверьте применимость и передайте его arguments. Сохраните исходное подключение. Не двигайте блоки, не создавайте потоки между работами и не переназначайте управление ради устранения этого замечания. Не придумывайте новые регламенты и не добавляйте управления ради устранения замечаний. Если данных недостаточно, спросите пользователя. Линии сплошные, ортогональные, подключайте их вдали от углов.
DFD — нотация Гейна — Сарсона. У процесса должны быть входные и выходные потоки данных. Связывайте хранилища и внешние сущности через процессы. Пересечение линий само по себе не соединяет потоки (ГОСТ 19.701-90). Проверяйте преобразование данных (ГОСТ 34332.5-2021, В.2.2, ранее ГОСТ Р 53195.5-2010).
Называйте процессы инфинитивом с дополнением («Проверить заявку»), стрелки, сущности и хранилища — именной группой («Заявка клиента»). Избегайте пересечений блоков и наложений подписей.
После каждой команды читайте issues и advice. В конце проверьте затронутые листы через inspect_diagram. Исправляйте ошибки в рамках задачи, не повторяйте безуспешную команду без изменений. Если требуется решение пользователя, завершите ответ вопросом. Сообщите об оставшихся замечаниях. Не утверждайте, что автоматически проверен весь стандарт или смысл диаграммы.";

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
        Ok(serde_json::from_slice(&bytes)?)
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
        let draft = proposals[0].preview(dir).unwrap();
        fs::write(path, vec![b' '; LIMIT as usize + 1]).unwrap();
        assert!(proposals[0].preview(dir).is_err());
        let mut project = Project::demo();
        let root = draft.insert(&mut project).unwrap();
        assert_eq!(project.model(root).unwrap().name, "Обслуживание");
    }
}
