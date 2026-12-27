//! Manage the original UTF-8 module files without touching the input project.
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use std::{
    io::Write,
    path::{Path, PathBuf},
};
use tamus::{
    script,
    storage::{read_file, write_new},
};
#[derive(Subcommand)]
pub(super) enum Task {
    /// Выполнить локальную команду JavaScript только для чтения данных проекта
    Run {
        input: PathBuf,
        source: PathBuf,
        /// Номер базового классификатора или модели из списка источников
        #[arg(long)]
        base: Option<tamus::Id>,
        /// Ограничить базовую выборку номерами строк (--row можно повторить)
        #[arg(long, requires = "base")]
        row: Vec<tamus::Id>,
        #[arg(long)]
        json: bool,
    },
    /// Список модулей проекта и доступных функций
    List { input: PathBuf },
    /// Добавить модуль JavaScript с пользовательскими функциями
    Add {
        input: PathBuf,
        output: PathBuf,
        source: PathBuf,
        /// Имя модуля в проекте. По умолчанию совпадает с именем файла.
        #[arg(long)]
        name: Option<String>,
        /// Разрешить замену существующего модуля в новой копии проекта
        #[arg(long)]
        replace: bool,
    },
    /// Выгрузить исходный текст модуля JavaScript
    Export {
        input: PathBuf,
        output: PathBuf,
        #[arg(long)]
        name: String,
    },
    /// Удалить неиспользуемый модуль в новой копии
    Remove {
        input: PathBuf,
        output: PathBuf,
        #[arg(long)]
        name: String,
    },
    /// Проверить функции в файле без изменения проекта
    Check {
        source: PathBuf,
        #[arg(long)]
        expression: Option<String>,
    },
}
fn source_text(path: &Path) -> Result<String> {
    String::from_utf8(read_file(path)?).context("Нужна кодировка UTF-8")
}
fn name_for(path: &Path) -> Result<&str> {
    path.file_name()
        .and_then(|n| n.to_str())
        .context("Невозможно прочитать имя файла")
}
pub(super) fn run(task: Task, out: &mut impl Write) -> Result<()> {
    match task {
        Task::Run {
            input,
            source,
            base,
            row,
            json,
        } => {
            let p = super::load(&input)?;
            let script = script::read_command(&source)?;
            let result = p.run_script(&script, base, &row)?;
            if json {
                writeln!(out, "{}", serde_json::to_string_pretty(&result)?)?;
            } else {
                write!(out, "{}", result.text)?;
                if let Some(value) = result.result {
                    if !result.text.is_empty() && !result.text.ends_with('\n') {
                        writeln!(out)?;
                    }
                    writeln!(out, "{value}")?;
                }
            }
        }
        Task::List { input } => {
            let p = super::load(&input)?;
            for item in p.db.modules() {
                writeln!(out, "{}", item.name)?;
                if let Some(msg) = item.issue {
                    writeln!(out, "  · {msg}")?;
                }
                for f in item.functions {
                    writeln!(out, "  {}", f.label())?;
                }
            }
        }
        Task::Check { source, expression } => {
            let code = source_text(&source)?;
            let name = name_for(&source)?;
            if let Some(expr) = expression {
                writeln!(
                    out,
                    "{}",
                    script::try_formula(name, &code, &expr)?.as_text()
                )?;
            } else {
                for f in script::inspect(name, &code)? {
                    writeln!(out, "{}", f.label())?;
                }
            }
        }
        Task::Export {
            input,
            output,
            name,
        } => {
            let p = super::load(&input)?;
            write_new(&output, p.db.module_source(&name)?.as_bytes())?;
        }
        Task::Add {
            input,
            output,
            source,
            name,
            replace,
        } => {
            let mut p = super::load(&input)?;
            let name = name.as_deref().unwrap_or(name_for(&source)?);
            let stem = name.trim().strip_suffix(".js").unwrap_or(name.trim());
            ensure!(
                replace || p.db.file(&format!("script/js/eval/{stem}.js")).is_none(),
                "Такой модуль уже есть. Для замены в новой копии укажите --replace"
            );
            let n = p.set_module(name, &source_text(&source)?)?;
            super::save(&p, &output)?;
            writeln!(out, "Пересчитано ячеек · {n}")?;
        }
        Task::Remove {
            input,
            output,
            name,
        } => {
            let mut p = super::load(&input)?;
            p.remove_module(&name)?;
            super::save(&p, &output)?;
        }
    }
    Ok(())
}
