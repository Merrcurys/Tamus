//! User-defined Ramus calculations are imported as bounded expressions.
//! A module is one UTF-8 stream under script/js/eval/. Parsing a stream
//! never invokes its functions. Unsupported files stay intact in a project.
mod debug;
pub use debug::{DebugAction, DebugControl, Location, Pause, Variable};
pub(crate) use debug::{Monitor, Point};
mod lexer;
mod markup;
pub use markup::format_template;
mod methods;
pub(crate) mod references;
pub use references::{PortableRows, RowAccess, portable_row_indices, row_access};
mod runtime;
mod syntax;

use crate::{
    Database, Project,
    formula::{Expression, Value},
};
use anyhow::{Context, Result, bail, ensure};
use runtime::{Engine, Val};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use syntax::Module;

const PREFIX: &str = "script/js/eval/";
pub(crate) const MAX_SOURCE: usize = 256 * 1024;
const MAX_LIBRARY: usize = 2 * 1024 * 1024;
const MAX_MODULES: usize = 128;
pub(crate) const TOTAL: usize = 8_000_000;
pub(crate) const PER_CALL: usize = 80_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    pub name: String,
    pub arguments: Vec<String>,
}
impl Signature {
    pub fn label(&self) -> String {
        format!("{}({})", self.name, self.arguments.join("; "))
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleInfo {
    pub name: String,
    pub functions: Vec<Signature>,
    pub issue: Option<String>,
}
#[derive(Debug)]
pub(crate) struct Callable {
    module: Arc<Module>,
    name: String,
    pub path: String,
}
impl Callable {
    pub fn invoke(&self, args: &[Value], total: &Cell<usize>) -> Result<Value> {
        ensure!(
            args.iter()
                .all(|v| !matches!(v,Value::Text(t) if t.len()>1024*1024)),
            "Слишком длинный аргумент функции"
        );
        let f = &self.module.functions[&self.name];
        let args = args.iter().map(Val::from_value).collect::<Vec<_>>();
        let mut engine = Engine {
            remaining: PER_CALL,
            host: &mut (),
            total,
        };
        engine
            .run(&self.module, f, &args, 0)
            .and_then(Val::into_value)
            .with_context(|| format!("Функция {} · {}", self.name, self.path))
    }
}
#[derive(Default)]
pub(crate) struct Library {
    modules: Vec<ModuleInfo>,
    functions: BTreeMap<String, Vec<Arc<Callable>>>,
}
pub(crate) fn path(name: &str) -> Result<String> {
    let name = name.trim();
    let stem = name.strip_suffix(".js").unwrap_or(name);
    ensure!(
        !stem.trim().is_empty()
            && stem.len() <= 150
            && !stem.contains(['/', '\\', ':', '?', '*', '"', '<', '>', '|'])
            && !stem.chars().any(char::is_control)
            && !matches!(stem, "." | ".."),
        "Некорректное имя модуля"
    );
    Ok(format!("{PREFIX}{stem}.js"))
}
impl Library {
    pub fn load(db: &Database) -> Self {
        let mut lib = Self::default();
        let mut size = 0usize;
        for (file, bytes) in db
            .files()
            .filter(|(p, _)| p.starts_with(PREFIX) && p.ends_with(".js"))
        {
            let name = &file[PREFIX.len()..];
            size = size.saturating_add(bytes.len());
            let mut info = ModuleInfo {
                name: name.to_string(),
                functions: vec![],
                issue: None,
            };
            let module = (|| -> Result<Module> {
                ensure!(
                    lib.modules.len() < MAX_MODULES && size <= MAX_LIBRARY,
                    "Слишком много функций в проекте"
                );
                ensure!(path(name)? == file, "Недопустимый путь модуля");
                syntax::compile(
                    std::str::from_utf8(bytes).context("Нужна кодировка UTF-8")?,
                    false,
                )
            })();
            match module {
                Ok(module) => {
                    let module = Arc::new(module);
                    for (function, f) in &module.functions {
                        lib.functions
                            .entry(function.clone())
                            .or_default()
                            .push(Arc::new(Callable {
                                module: module.clone(),
                                name: function.clone(),
                                path: file.to_owned(),
                            }));
                        info.functions.push(Signature {
                            name: function.clone(),
                            arguments: f.params.clone(),
                        });
                    }
                }
                Err(e) => info.issue = Some(format!("{e:#}")),
            }
            lib.modules.push(info);
        }
        for item in &mut lib.modules {
            if let Some(f) = item
                .functions
                .iter()
                .find(|f| lib.functions[&f.name].len() != 1)
            {
                item.issue = Some(format!(
                    "Функция {} встречается в нескольких модулях",
                    f.name
                ));
            }
        }
        lib
    }
    pub fn lookup(&self, name: &str) -> Result<Option<Arc<Callable>>> {
        let Some(list) = self.functions.get(name) else {
            return Ok(None);
        };
        ensure!(
            list.len() == 1,
            "Функция {name} объявлена в нескольких модулях"
        );
        Ok(Some(list[0].clone()))
    }
    pub fn parse(&self, source: &str) -> Result<Expression> {
        Expression::compile(source, |name| bail!("Неизвестная ссылка {name}"), self)
    }
}
impl Callable {
    pub fn arity(&self) -> usize {
        self.module.functions[&self.name].params.len()
    }
}
impl Database {
    pub fn modules(&self) -> Vec<ModuleInfo> {
        Library::load(self).modules
    }
    pub fn module_source(&self, name: &str) -> Result<&str> {
        let bytes = self.file(&path(name)?).context("Модуль отсутствует")?;
        std::str::from_utf8(bytes).context("Модуль не в кодировке UTF-8")
    }
    /// Evaluate a formula without references in the scope of project functions.
    pub fn evaluate(&self, source: &str) -> Result<Value> {
        Library::load(self)
            .parse(source)?
            .evaluate(|r| bail!("Для {} нужна ячейка", r.code()))
    }
    pub(crate) fn parse_stored(&self, source: &str) -> Result<Expression> {
        Expression::parse(source).or_else(|_| Library::load(self).parse(source))
    }
}
pub fn inspect(name: &str, source: &str) -> Result<Vec<Signature>> {
    path(name)?;
    let module = syntax::compile(source, false)?;
    Ok(module
        .functions
        .into_iter()
        .map(|(name, f)| Signature {
            name,
            arguments: f.params,
        })
        .collect())
}
pub fn try_formula(name: &str, source: &str, formula: &str) -> Result<Value> {
    let mut db = Database::default();
    ensure!(source.len() <= MAX_SOURCE, "Слишком большой модуль");
    db.put_file(&path(name)?, source.as_bytes().to_vec())?;
    db.evaluate(formula)
}

impl Project {
    /// Changing a used module is atomic, including recalculation. A failed
    /// edit leaves both the stored source and all previous values intact.
    pub fn set_module(&mut self, name: &str, source: &str) -> Result<usize> {
        inspect(name, source)?;
        self.edit_module(name, Some(source))
    }
    pub fn remove_module(&mut self, name: &str) -> Result<()> {
        self.edit_module(name, None).map(|_| ())
    }
    fn edit_module(&mut self, name: &str, code: Option<&str>) -> Result<usize> {
        let file = path(name)?;
        let mut next = self.db.clone();
        let library = Library::load(&next);
        let mut affected = BTreeSet::new();
        for (target, text, _) in next.stored_rules() {
            if let Ok(expr) = library.parse(text)
                && expr.modules().any(|k| k == file)
            {
                ensure!(
                    code.is_some(),
                    "Формула поля #{} использует модуль",
                    target.attribute()
                );
                affected.insert(target);
            }
        }
        if let Some(source) = code {
            next.put_file(&file, source.as_bytes().to_vec())?;
            let lib = Library::load(&next);
            let info = lib
                .modules
                .iter()
                .find(|m| m.name == file[PREFIX.len()..])
                .context("Не удалось добавить модуль")?;
            if let Some(msg) = &info.issue {
                bail!("{msg}")
            }
            for (target, text, _) in next.stored_rules() {
                if affected.contains(&target) {
                    let expr = lib.parse(text).with_context(|| {
                        format!("Формула поля #{} потеряет функцию", target.attribute())
                    })?;
                    ensure!(
                        expr.modules().any(|k| k == file),
                        "Изменится привязка функции у поля #{}",
                        target.attribute()
                    );
                } else if let Ok(expr) = lib.parse(text)
                    && expr.modules().any(|k| k == file)
                {
                    affected.insert(target);
                }
            }
        } else {
            ensure!(next.file(&file).is_some(), "Нет такого модуля");
            next.remove_file(&file)?;
        }
        let count = if affected.is_empty() {
            0
        } else {
            next.update_modules(&affected)?
        };
        self.db = next;
        Ok(count)
    }
}

pub(crate) use runtime::{Host, Val as DataValue};
fn report_member(s: &str) -> bool {
    matches!(
        s,
        "print"
            | "println"
            | "write"
            | "printText"
            | "getRows"
            | "getReport"
            | "getRowsByQuery"
            | "setModelName"
            | "getAttributeNames"
            | "getChildAt"
            | "getChildCount"
            | "isLeaf"
            | "getUniqueRows"
            | "toTable"
            | "asTable"
            | "getCell"
            | "getCellAt"
            | "getColumnCount"
            | "removeDublicates"
            | "removeDuplicates"
            | "sort"
            | "setDefaultAttribute"
            | "getDefaultAttribute"
            | "getBaseRows"
            | "getBaseRowsByQuery"
            | "getRowSet"
            | "getQualifier"
            | "getQualifierName"
            | "getQualifierId"
            | "getId"
            | "getName"
            | "getNumber"
            | "getRowById"
            | "getCurrent"
            | "first"
            | "next"
            | "getConnection"
            | "getAttribute"
            | "getLevel"
            | "getElement"
            | "getElementId"
            | "getElementStatus"
            | "findRow"
            | "get"
            | "size"
            | "getSize"
            | "getRow"
            | "getRowCount"
            | "isEmpty"
            | "iterator"
            | "hasNext"
            | "getParent"
            | "name"
            | "id"
            | "qualifierName"
            | "elementId"
            | "isParent"
            | "getCode"
            | "getNativeCode"
            | "getRoot"
            | "getCurrentAttribute"
    )
}

/// Markup is kept separate from statements, including quotation marks and
/// line breaks. Dynamic insertions are escaped at the output boundary.
fn template_code(source: &str, mut mark: impl FnMut(usize, usize, usize)) -> Result<String> {
    ensure!(source.len() <= MAX_SOURCE, "Шаблон JSSP превышает 256 КиБ");
    let mut program = String::new();
    let mut rest = source;
    while !rest.is_empty() {
        let (html, tag) = if let Some((a, b)) = rest.split_once("<%") {
            (a, Some(b))
        } else {
            (rest, None)
        };
        if !html.is_empty() {
            program.push_str("doc.print(");
            program.push_str(&serde_json::to_string(html)?);
            program.push_str(");");
            program.extend(html.matches('\n').map(|_| '\n'));
        }
        let Some(tag) = tag else { break };
        let (statement, after) = tag.split_once("%>").context("Не закрыт фрагмент <% … %>")?;
        if let Some(code) = statement.strip_prefix('=') {
            program.push_str("doc.printText(");
            mark(program.len(), source.len() - tag.len() + 1, code.len());
            program.push_str(code);
            program.push_str(");");
        } else if statement.starts_with("--") && statement.ends_with("--") {
            program.extend(statement.matches('\n').map(|_| '\n'));
        } else {
            mark(program.len(), source.len() - tag.len(), statement.len());
            program.push_str(statement);
            program.push('\n');
        }
        rest = after;
        ensure!(
            program.len() <= MAX_SOURCE,
            "Слишком много фрагментов в шаблоне"
        );
    }
    Ok(program)
}

fn template_program(source: &str) -> Result<Module> {
    syntax::compile(&template_code(source, |_, _, _| {})?, true)
}
pub(crate) fn validate_template(source: &str) -> Result<()> {
    template_program(source).map(|_| ())
}
pub(crate) fn run_template(source: &str, host: &mut dyn Host, total: &Cell<usize>) -> Result<()> {
    let module = template_program(source)?;
    let mut engine = Engine {
        remaining: total.get(),
        host,
        total,
    };
    engine.run(&module, &module.main, &[], 0)?;
    Ok(())
}

/// A read-only scratch command is never stored in the list of formula
/// modules. Its output is literal text, without HTML or terminal styling.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Output {
    pub text: String,
    pub result: Option<String>,
    pub steps: usize,
}

pub(crate) fn command(
    source: &str,
    host: &mut dyn Host,
    debug: bool,
) -> Result<(DataValue, usize)> {
    ensure!(!source.trim().is_empty(), "Введите команду");
    let program = syntax::command(source.trim_start_matches('\u{feff}'), debug)?;
    const STEPS: usize = debug::BUDGET;
    let total = Cell::new(STEPS);
    let mut engine = Engine {
        remaining: STEPS,
        total: &total,
        host,
    };
    let value = engine.run(&program, &program.main, &[], 0)?;
    Ok((value, STEPS - total.get()))
}
/// A command selected by the user is an ordinary small UTF-8 file. Read
/// only the allowed size, even if the file grows between stat and read.
pub fn read_command(path: &std::path::Path) -> Result<String> {
    use std::{fs::File, io::Read};
    ensure!(
        path.metadata()
            .context("Не удалось открыть файл скрипта")?
            .is_file(),
        "Выберите файл скрипта"
    );
    let file = File::open(path).context("Не удалось открыть файл скрипта")?;
    ensure!(file.metadata()?.is_file(), "Выберите файл скрипта");
    let mut bytes = Vec::new();
    file.take((MAX_SOURCE + 1) as u64).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= MAX_SOURCE, "Скрипт больше 256 КиБ");
    let text = String::from_utf8(bytes).context("Нужен файл в кодировке UTF-8")?;
    ensure!(!text.contains('\0'), "Файл содержит двоичные данные");
    Ok(text)
}
