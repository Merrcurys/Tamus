//! Explicit commands print to a bounded text buffer. They use the same
//! project graph as JSSP, without evaluating stored scripts or reports.
use super::*;

const TEXT: usize = 1024 * 1024;
const CONSOLE: usize = usize::MAX;

struct Console<'a> {
    view: View<'a>,
    text: String,
}

impl Console<'_> {
    fn append(&mut self, s: &str) -> Result<()> {
        ensure!(
            s.len() + self.text.len() <= TEXT,
            "Вывод команды превышает 1 МиБ"
        );
        // Console output may be displayed by a terminal as well as egui.
        self.text.extend(
            s.chars()
                .filter(|c| matches!(c, '\n' | '\t') || !c.is_control()),
        );
        Ok(())
    }
    fn value(&mut self, v: &Val) -> Result<()> {
        match v {
            Val::List(values) => {
                self.append("[")?;
                for (i, item) in values.iter().enumerate() {
                    if i > 0 {
                        self.append(", ")?;
                    }
                    self.value(item)?;
                }
                self.append("]")
            }
            Val::Host(id) => {
                let text = self.view.member(*id, "toString", &[])?.string()?;
                self.append(&text)
            }
            Val::Null => self.append("null"),
            v => self.append(&v.string()?),
        }
    }
}

impl Host for Console<'_> {
    fn global(&mut self, name: &str) -> Result<Val> {
        if name == "console" {
            return Ok(Val::Host(CONSOLE));
        }
        self.view.global(name)
    }
    fn member(&mut self, key: usize, name: &str, args: &[Val]) -> Result<Val> {
        if key == CONSOLE || key == OUT {
            let line = match (key, name) {
                (CONSOLE, "log") | (OUT, "println") => true,
                (CONSOLE, "warn") => {
                    self.append("Внимание · ")?;
                    true
                }
                (CONSOLE, "error") => {
                    self.append("Ошибка · ")?;
                    true
                }
                (OUT, "print" | "printText" | "write") => false,
                _ => bail!("Недоступный метод вывода {name}"),
            };
            for (i, arg) in args.iter().enumerate() {
                if i > 0 {
                    self.append(" ")?;
                }
                self.value(arg)?;
            }
            if line {
                self.append("\n")?;
            }
            return Ok(Val::Null);
        }
        ensure!(
            name != "getReport",
            "Из команды нельзя запускать вложенные отчёты"
        );
        self.view.member(key, name, args)
    }
}

impl Project {
    /// Run only a command explicitly supplied by the caller. The data
    /// context includes current unsaved edits but cannot modify them.
    pub fn run_script(
        &self,
        source: &str,
        base: Option<Id>,
        selection: &[Id],
    ) -> Result<script::Output> {
        if let Some(q) = base {
            ensure!(
                self.report_sources()
                    .into_iter()
                    .any(|r| r.qualifier() == q),
                "Нет такого источника данных"
            );
        }
        let db = self.to_database()?;
        let reports = BTreeMap::new();
        let view = View::for_source(self, &db, base, selection, &reports, (1_000_000, 60_000))?;
        let mut console = Console {
            view,
            text: String::new(),
        };
        let (value, steps) = script::command(source, &mut console)?;
        let text = std::mem::take(&mut console.text);
        let result = if matches!(value, Val::Null) {
            None
        } else {
            console.value(&value)?;
            ensure!(
                text.len() + console.text.len() <= TEXT,
                "Вывод команды превышает 1 МиБ"
            );
            Some(console.text)
        };
        Ok(script::Output {
            text,
            result,
            steps,
        })
    }
}
