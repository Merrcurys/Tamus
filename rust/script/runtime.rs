//! Interpreter for the validated operations. The two budgets cover work per
//! call and work across a full recalculation. Reference-counted immutable
//! values make copying a local variable independent of the string size.
use super::syntax::{Function, Module, Op};
use crate::formula::Value;
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Utc};
use std::{cell::Cell, sync::Arc};

const MAX_STRING: usize = 1024 * 1024;
#[derive(Clone, Debug)]
pub(crate) enum Val {
    Null,
    Bool(bool),
    Number(f64),
    // Java exposes row.getElementId() as long. Keep its identity through
    // local variables and list access so getRow(long) is not an index.
    ElementId(crate::Id),
    Text(Arc<str>),
    Date(DateTime<Utc>),
    List(Arc<[Val]>),
    Math,
    Host(usize),
}
impl Val {
    pub(crate) fn from_value(v: &Value) -> Self {
        match v {
            Value::Null => Self::Null,
            Value::Number(n) => Self::Number(*n),
            Value::Text(s) => Self::Text(s.as_str().into()),
            Value::Date(t) => Self::Date(*t),
        }
    }
    pub(super) fn into_value(self) -> Result<Value> {
        Ok(match self {
            Self::Number(n) => Value::number(n)?,
            Self::ElementId(_) => Value::number(self.number()?)?,
            Self::Bool(b) => Value::Number(if b { 1. } else { 0. }),
            Self::Text(s) => Value::text(s.to_string())?,
            Self::Date(t) => Value::Date(t),
            Self::Null => Value::Null,
            _ => bail!("Функция должна вернуть число, текст, дату или логическое значение"),
        })
    }
    pub(crate) fn string(&self) -> Result<String> {
        Ok(match self {
            Self::Null => String::new(),
            Self::Bool(v) => v.to_string(),
            Self::Number(n) if *n == 0. => "0".into(),
            Self::Number(n) => n.to_string(),
            Self::ElementId(id) => id.to_string(),
            Self::Text(s) => s.to_string(),
            Self::Date(t) => Value::Date(*t).as_text(),
            _ => bail!("Ожидается простое значение"),
        })
    }
    pub(crate) fn number(&self) -> Result<f64> {
        let n = match self {
            Self::Bool(b) => f64::from(u8::from(*b)),
            Self::Null => 0.,
            Self::Number(n) => *n,
            Self::ElementId(id) => {
                ensure!(
                    id.unsigned_abs() <= 9_007_199_254_740_991,
                    "Идентификатор нельзя представить точно в вычислениях"
                );
                *id as f64
            }
            Self::Text(s) if s.trim().is_empty() => 0.,
            Self::Text(s) => s
                .trim()
                .replace(',', ".")
                .parse::<f64>()
                .context("Ожидается число")?,
            Self::Date(d) => d.timestamp_millis() as f64,
            _ => bail!("Ожидается число"),
        };
        ensure!(n.is_finite(), "Ожидается конечное число");
        Ok(n)
    }
    pub(crate) fn text(s: impl AsRef<str>) -> Result<Self> {
        let s = s.as_ref();
        ensure!(s.len() <= MAX_STRING, "Слишком длинная строка в функции");
        Ok(Self::Text(s.into()))
    }
    pub(super) fn truth(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(b) => *b,
            Self::Number(n) => *n != 0.,
            Self::ElementId(n) => *n != 0,
            Self::Text(s) => !s.is_empty(),
            _ => true,
        }
    }
    fn cost(&self) -> usize {
        match self {
            Self::Text(t) => t.len() / 32 + 1,
            Self::List(list) => list.len(),
            _ => 0,
        }
    }
    fn kind(&self) -> &'static str {
        match self {
            Self::Text(_) => "string",
            Self::Number(_) | Self::ElementId(_) => "number",
            Self::Bool(_) => "boolean",
            _ => "object",
        }
    }
    pub(super) fn same(&self, b: &Self, strict: bool) -> bool {
        match (self, b) {
            (Self::Null, Self::Null) => true,
            (Self::Text(a), Self::Text(b)) => a == b,
            (Self::Number(a), Self::Number(b)) => a == b,
            (Self::ElementId(a), Self::ElementId(b)) => a == b,
            (Self::ElementId(id), Self::Number(n)) | (Self::Number(n), Self::ElementId(id)) => {
                id.unsigned_abs() <= 9_007_199_254_740_991 && (*id as f64) == *n
            }
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Date(a), Self::Date(b)) => a == b,
            (Self::Host(a), Self::Host(b)) => a == b,
            (Self::List(a), Self::List(b)) => Arc::ptr_eq(a, b),
            (Self::Null, _) | (_, Self::Null) => false,
            _ if !strict => matches!((self.number(),b.number()),(Ok(x),Ok(y)) if x==y),
            _ => false,
        }
    }
    fn binary(&self, op: &str, b: &Self) -> Result<Self> {
        if matches!(op, "==" | "===" | "!=" | "!==") {
            return Ok(Self::Bool(
                self.same(b, op.len() == 3) ^ op.starts_with('!'),
            ));
        }
        if matches!(op, "<" | ">" | "<=" | ">=") {
            let cmp = match (self, b) {
                (Self::Text(a), Self::Text(b)) => a.encode_utf16().cmp(b.encode_utf16()),
                (Self::ElementId(a), Self::ElementId(b)) => a.cmp(b),
                _ => self
                    .number()?
                    .partial_cmp(&b.number()?)
                    .context("Сравнение невозможно")?,
            };
            return Ok(Self::Bool(match op {
                "<" => cmp.is_lt(),
                ">" => cmp.is_gt(),
                "<=" => cmp.is_le(),
                _ => cmp.is_ge(),
            }));
        }
        if op == "+" && (matches!(self, Self::Text(_)) || matches!(b, Self::Text(_))) {
            let mut s = self.string()?;
            Value::append(&mut s, &b.string()?)?;
            return Self::text(s);
        }
        let (x, y) = (self.number()?, b.number()?);
        numeric(match op {
            "+" => x + y,
            "-" => x - y,
            "*" => x * y,
            "/" => x / y,
            "%" => x % y,
            "**" => x.powf(y),
            _ => bail!("Оператор {op} не поддерживается"),
        })
    }
}
pub(super) fn numeric(n: f64) -> Result<Val> {
    ensure!(n.is_finite(), "Недопустимый результат вычисления");
    Ok(Val::Number(n))
}

/// A report can provide read-only handles. Calculation modules always get
/// the empty host. Handles are integers in a session, never pointers or paths.
pub(crate) trait Host {
    fn before(&mut self, _point: super::debug::Point<'_>) -> Result<()> {
        Ok(())
    }
    fn global(&mut self, name: &str) -> Result<Val> {
        bail!("Недоступное имя {name}")
    }
    fn member(&mut self, _id: usize, name: &str, _args: &[Val]) -> Result<Val> {
        bail!("Недоступное свойство {name}")
    }
}
impl Host for () {}

pub(crate) struct Engine<'a> {
    pub host: &'a mut dyn Host,
    pub remaining: usize,
    pub total: &'a Cell<usize>,
}
impl Engine<'_> {
    fn charge(&mut self, n: usize) -> Result<()> {
        ensure!(
            n <= self.remaining,
            "Превышен лимит вычислений для одного вызова"
        );
        self.remaining -= n;
        let left = self
            .total
            .get()
            .checked_sub(n)
            .context("Превышен лимит вычислений проекта")?;
        self.total.set(left);
        Ok(())
    }
    pub(super) fn run(
        &mut self,
        module: &Module,
        f: &Function,
        args: &[Val],
        depth: usize,
    ) -> Result<Val> {
        self.execute(module, f, args, depth, &mut [])
    }
    fn execute(
        &mut self,
        module: &Module,
        f: &Function,
        args: &[Val],
        depth: usize,
        outer: &mut [Val],
    ) -> Result<Val> {
        ensure!(depth <= 16, "Слишком много вложенных вызовов функций");
        ensure!(
            f.params.len() == args.len(),
            "Неверное количество параметров"
        );
        self.charge(f.vars + 1)?;
        let mut locals = vec![Val::Null; f.vars];
        locals[..args.len()].clone_from_slice(args);
        let mut stack = Vec::new();
        let mut i = 0;
        while let Some((line, op)) = f.code.get(i) {
            if let Some(symbols) = &f.symbols
                && let Some(&line) = symbols.lines.get(&i)
            {
                self.host.before(super::debug::Point {
                    line,
                    symbols,
                    depth,
                    locals: &locals,
                    outer,
                    remaining: self.remaining,
                })?;
            }
            self.charge(1)?;
            i += 1;
            let result = self
                .step(
                    module,
                    Frame {
                        locals: &mut locals,
                        stack: &mut stack,
                        ip: &mut i,
                        outer,
                    },
                    op,
                    depth,
                )
                .with_context(|| format!("Строка {line}"))?;
            if let Some(v) = result {
                return Ok(v);
            }
            ensure!(stack.len() <= 512, "Слишком много промежуточных значений");
        }
        Ok(Val::Null)
    }
    fn step(&mut self, m: &Module, frame: Frame<'_>, op: &Op, depth: usize) -> Result<Option<Val>> {
        let Frame {
            locals,
            stack,
            ip,
            outer,
        } = frame;
        let pop = |s: &mut Vec<Val>| s.pop().context("Нет промежуточного значения");
        let value = match op {
            Op::Constant(v) => v.clone(),
            Op::Variable(k) => locals[*k].clone(),
            Op::RootVariable(k) => outer.get(*k).context("Нет переменной отчёта")?.clone(),
            Op::SetRoot(k) => {
                *outer.get_mut(*k).context("Нет переменной отчёта")? = pop(stack)?;
                return Ok(None);
            }
            Op::Set(k) => {
                locals[*k] = pop(stack)?;
                return Ok(None);
            }
            Op::Drop => {
                pop(stack)?;
                return Ok(None);
            }
            Op::Dup => stack.last().context("Нет значения")?.clone(),
            Op::Jump(k) => {
                *ip = *k;
                return Ok(None);
            }
            Op::Conditional(test, k) => {
                if pop(stack)?.truth() == *test {
                    *ip = *k;
                }
                return Ok(None);
            }
            Op::Return => return Ok(Some(pop(stack)?)),
            Op::Unary(op) => {
                let x = pop(stack)?;
                match op.as_str() {
                    "!" => Val::Bool(!x.truth()),
                    "typeof" => Val::Text(x.kind().into()),
                    "-" => numeric(-x.number()?)?,
                    _ => numeric(x.number()?)?,
                }
            }
            Op::Binary(op) => {
                let b = pop(stack)?;
                let a = pop(stack)?;
                a.binary(op, &b)?
            }
            Op::Global(name) if name == "Math" => Val::Math,
            Op::Global(name) => self.host.global(name)?,
            Op::List(n) => {
                let args = tail(stack, *n)?;
                ensure!(
                    !args.iter().any(|a| matches!(a, Val::List(_))),
                    "Вложенные массивы не поддерживаются"
                );
                Val::List(args.into())
            }
            Op::Index => {
                let x = pop(stack)?;
                let v = pop(stack)?;
                if let Val::Host(k) = v {
                    self.host.member(k, "[]", &[x])?
                } else {
                    let n = x.number()?;
                    ensure!(n >= 0. && n.fract() == 0., "Недопустимый индекс");
                    match v {
                        Val::List(list) => list.get(n as usize).cloned().unwrap_or(Val::Null),
                        Val::Text(s) => super::methods::at(&s, n as usize)?,
                        _ => bail!("Значение не поддерживает индексацию"),
                    }
                }
            }
            Op::Call(name, n) => {
                let args = tail(stack, *n)?;
                if let Some(f) = m.functions.get(name) {
                    let globals = if depth == 0 { locals } else { outer };
                    self.execute(m, f, &args, depth + 1, globals)
                        .with_context(|| format!("Функция {name}"))?
                } else {
                    super::methods::builtin(name, &args)?
                }
            }
            Op::Method(name, _) | Op::Member(name) => {
                let args = if let Op::Method(_, n) = op {
                    tail(stack, *n)?
                } else {
                    Vec::new()
                };
                let object = pop(stack)?;
                match object {
                    Val::Host(k) => self.host.member(k, name, &args)?,
                    _ => super::methods::member(&object, name, &args)?,
                }
            }
        };
        self.charge(value.cost())?;
        stack.push(value);
        Ok(None)
    }
}
struct Frame<'a> {
    locals: &'a mut [Val],
    stack: &'a mut Vec<Val>,
    ip: &'a mut usize,
    outer: &'a mut [Val],
}
fn tail(stack: &mut Vec<Val>, n: usize) -> Result<Vec<Val>> {
    let start = stack
        .len()
        .checked_sub(n)
        .context("Не хватает параметров")?;
    Ok(stack.split_off(start))
}

#[cfg(test)]
mod tests {
    use super::Val;

    #[test]
    fn large_row_ids_are_compared_and_printed_without_casting_to_double() {
        let first = Val::ElementId(9_007_199_254_740_992);
        let second = Val::ElementId(9_007_199_254_740_993);
        let rounded = Val::Number(9_007_199_254_740_992.);
        assert_eq!(second.string().unwrap(), "9007199254740993");
        assert!(second.same(&second, true));
        assert!(!first.same(&second, false));
        assert!(!second.same(&rounded, true));
        assert!(matches!(first.binary("<", &second), Ok(Val::Bool(true))));
        assert!(second.binary("+", &Val::Number(1.)).is_err());
        assert_eq!(
            second
                .binary("+", &Val::text(" / акт").unwrap())
                .unwrap()
                .string()
                .unwrap(),
            "9007199254740993 / акт"
        );
    }
}
