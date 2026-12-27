//! Pratt parser for the Ramus expression syntax. It records identifier ranges
//! separately, so a rename never substitutes text inside string literals.
use super::{
    Reference, Value,
    value::{call, validate_function},
};
use crate::script::{Callable, Library, TOTAL};
use anyhow::{Context, Result, bail, ensure};
use std::{cell::Cell, ops::Range, sync::Arc};

const MAX_NODES: usize = 512;
const MAX_DEPTH: usize = 48;

#[derive(Debug)]
enum Expr {
    Const(Value),
    Var(Reference),
    Interpolate(Vec<Self>),
    Unary(char, Box<Self>),
    Binary(&'static str, Box<Self>, Box<Self>),
    If(Box<Self>, Box<Self>, Box<Self>),
    Call(String, Vec<Self>),
    Custom(Arc<Callable>, Vec<Self>),
}

impl Expr {
    fn eval(
        &self,
        lookup: &impl Fn(Reference) -> Result<Value>,
        depth: usize,
        fuel: &Cell<usize>,
    ) -> Result<Value> {
        ensure!(depth <= MAX_DEPTH * 2, "Слишком глубокое выражение");
        let run = |e: &Self| e.eval(lookup, depth + 1, fuel);
        Ok(match self {
            Self::Const(v) => v.clone(),
            Self::Var(r) => lookup(*r)?,
            Self::Unary(op, inner) => {
                let v = run(inner)?;
                match op {
                    '!' => Value::flag(!v.truth()),
                    '-' => Value::number(-v.as_number()?)?,
                    _ => Value::number(v.as_number()?)?,
                }
            }
            Self::Binary(op, l, r) => {
                let left = run(l)?;
                match *op {
                    "&" if !left.truth() => Value::flag(false),
                    "|" if left.truth() => Value::flag(true),
                    _ => left.binary(op, run(r)?)?,
                }
            }
            Self::If(cond, yes, no) => run(if run(cond)?.truth() { yes } else { no })?,
            Self::Custom(function, args) => {
                let values = args.iter().map(run).collect::<Result<Vec<_>>>()?;
                function.invoke(&values, fuel)?
            }
            Self::Call(name, args) => {
                let values = args.iter().map(run).collect::<Result<Vec<_>>>()?;
                call(name, &values)?
            }
            Self::Interpolate(parts) => {
                let mut s = String::new();
                for e in parts {
                    Value::append(&mut s, &run(e)?.as_text())?;
                }
                Value::Text(s)
            }
        })
    }
}

#[derive(Debug)]
pub struct Expression {
    root: Expr,
    pub(super) code: String,
    refs: Vec<(Range<usize>, Reference)>,
    paths: std::collections::BTreeSet<String>,
}

impl Expression {
    pub fn parse(source: &str) -> Result<Self> {
        Self::compile(
            source,
            |name| bail!("Неизвестная ссылка {name}"),
            &Library::default(),
        )
    }
    pub(crate) fn compile(
        source: &str,
        resolve: impl Fn(&str) -> Result<Reference>,
        library: &Library,
    ) -> Result<Self> {
        Self::compile_tracking(source, resolve, library, None)
    }
    fn compile_tracking(
        source: &str,
        resolve: impl Fn(&str) -> Result<Reference>,
        library: &Library,
        decimal_spans: Option<&mut Vec<Range<usize>>>,
    ) -> Result<Self> {
        ensure!(source.len() <= 16 * 1024, "Длина формулы превышает 16 КиБ");
        let source = source.trim();
        let mut p = Parser {
            rest: source.strip_prefix('=').unwrap_or(source),
            source,
            code: String::new(),
            refs: vec![],
            library,
            paths: Default::default(),
            resolve: &resolve,
            remaining: MAX_NODES,
            decimal_spans,
        };
        let root = p
            .expr(0, 0)
            .with_context(|| format!("Ошибка формулы около символа {}", p.offset()))?;
        p.skip();
        ensure!(p.rest.is_empty(), "Лишний текст с позиции {}", p.offset());
        Ok(Self {
            root,
            code: p.code,
            refs: p.refs,
            paths: p.paths,
        })
    }
    /// Only numeric atoms in expressions (including interpolation). Offsets
    /// into the input, rather than the canonical spelling used by the editor,
    /// keep references, strings, whitespace and unary operators intact.
    pub(crate) fn protect_decimals(
        source: &str,
        library: &Library,
    ) -> Result<Option<(String, usize)>> {
        let mut spans = Vec::new();
        let original = Self::compile_tracking(
            source,
            |name| bail!("Неизвестная ссылка {name}"),
            library,
            Some(&mut spans),
        )?;
        if spans.is_empty() {
            return Ok(None);
        }
        ensure!(
            library.lookup("N")?.is_none(),
            "Имя N занято функцией проекта"
        );
        let offset = source.len() - source.trim_start().len();
        let mut result = String::with_capacity(source.len() + spans.len() * 9);
        let mut at = 0;
        for span in &spans {
            let start = span.start + offset;
            let end = span.end + offset;
            result.push_str(&source[at..start]);
            // Eval NUMBER(text, separator) uses Double.parseDouble and
            // bypasses the JVM's grouping and decimal separator settings.
            result.push_str("N('");
            result.push_str(&source[start..end].replace(',', "."));
            result.push_str("';'.')");
            at = end;
        }
        result.push_str(&source[at..]);
        let checked = library.parse(&result)?;
        ensure!(
            original.references().eq(checked.references()) && original.paths == checked.paths,
            "При записи дробей изменились ссылки формулы"
        );
        Ok(Some((result, spans.len())))
    }
    pub fn evaluate(&self, lookup: impl Fn(Reference) -> Result<Value>) -> Result<Value> {
        self.limited(lookup, &Cell::new(TOTAL))
    }
    pub(crate) fn modules(&self) -> impl Iterator<Item = &str> {
        self.paths.iter().map(String::as_str)
    }
    pub(super) fn limited(
        &self,
        lookup: impl Fn(Reference) -> Result<Value>,
        fuel: &Cell<usize>,
    ) -> Result<Value> {
        self.root.eval(&lookup, 0, fuel)
    }
    pub fn references(&self) -> impl Iterator<Item = Reference> + '_ {
        self.refs.iter().map(|(_, r)| *r)
    }
    pub(crate) fn names(&self, label: impl Fn(Reference) -> String) -> String {
        let mut s = String::new();
        let mut cursor = 0;
        for (span, r) in &self.refs {
            s.push_str(&self.code[cursor..span.start]);
            s.push_str(&label(*r));
            cursor = span.end;
        }
        s.push_str(&self.code[cursor..]);
        s
    }
}
struct Parser<'a> {
    source: &'a str,
    rest: &'a str,
    code: String,
    refs: Vec<(Range<usize>, Reference)>,
    paths: std::collections::BTreeSet<String>,
    resolve: &'a dyn Fn(&str) -> Result<Reference>,
    remaining: usize,
    decimal_spans: Option<&'a mut Vec<Range<usize>>>,
    library: &'a Library,
}

impl Parser<'_> {
    fn offset(&self) -> usize {
        self.source[..self.source.len() - self.rest.len()]
            .chars()
            .count()
            + 1
    }
    fn skip(&mut self) {
        self.rest = self.rest.trim_start();
    }
    fn take(&mut self) -> Result<char> {
        let c = self
            .rest
            .chars()
            .next()
            .context("Неожиданный конец формулы")?;
        self.rest = &self.rest[c.len_utf8()..];
        Ok(c)
    }
    fn consume(&mut self, s: &str) -> bool {
        if let Some(after) = self.rest.strip_prefix(s) {
            self.rest = after;
            self.code.push_str(s);
            true
        } else {
            false
        }
    }
    fn expect(&mut self, s: &str) -> Result<()> {
        self.skip();
        ensure!(self.consume(s), "Ожидалось «{s}»");
        Ok(())
    }
    fn expr(&mut self, minimum: u8, depth: usize) -> Result<Expr> {
        ensure!(depth <= MAX_DEPTH, "Слишком много уровней вложенности");
        self.remaining = self
            .remaining
            .checked_sub(1)
            .context("Слишком длинное выражение")?;
        self.skip();
        let mut left = self.atom(depth)?;
        let mut chain = 0;
        loop {
            self.skip();
            if minimum == 0 && self.consume("?") {
                let yes = self.expr(0, depth + 1)?;
                self.expect(":")?;
                let no = self.expr(0, depth + 1)?;
                return Ok(Expr::If(Box::new(left), Box::new(yes), Box::new(no)));
            }
            let Some((op, priority)) = [
                ("|", 1),
                ("&", 2),
                (">=", 3),
                ("<=", 3),
                ("=>", 3),
                ("=<", 3),
                ("!=", 3),
                ("<>", 3),
                ("=", 3),
                (">", 3),
                ("<", 3),
                ("+", 5),
                ("-", 5),
                ("*", 6),
                ("/", 6),
                ("^", 8),
            ]
            .into_iter()
            .find(|(op, _)| self.rest.starts_with(op)) else {
                break;
            };
            if priority < minimum {
                break;
            }
            chain += 1;
            ensure!(chain <= MAX_DEPTH, "Слишком много операций одного уровня");
            self.consume(op);
            let right = self.expr(priority + 1, depth + 1)?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }
    fn atom(&mut self, depth: usize) -> Result<Expr> {
        if self.consume("(") {
            let e = self.expr(0, depth + 1)?;
            self.expect(")")?;
            return Ok(e);
        }
        let first = self.rest.chars().next().context("Пропущено значение")?;
        if matches!(first, '-' | '+' | '!') && !self.rest.starts_with("!=") {
            self.take()?;
            self.code.push(first);
            return Ok(Expr::Unary(
                first,
                Box::new(self.expr(if first == '!' { 4 } else { 7 }, depth + 1)?),
            ));
        }
        if first.is_ascii_digit() || matches!(first, ',' | '.') {
            let start = self.rest;
            let mut separator = false;
            while let Some(c) = self.rest.chars().next() {
                match c {
                    '.' | ',' if !separator => separator = true,
                    '0'..='9' => {}
                    _ => break,
                }
                self.take()?;
            }
            if separator && let Some(spans) = self.decimal_spans.as_deref_mut() {
                spans.push(self.source.len() - start.len()..self.source.len() - self.rest.len());
            }
            let literal = start[..start.len() - self.rest.len()].replace(',', ".");
            let number = literal.parse::<f64>().context("Неверное число")?;
            let value = Value::number(number)?;
            self.code.push_str(&number.to_string());
            return Ok(Expr::Const(value));
        }
        if matches!(first, '\'' | '"') {
            return self.string(first, depth);
        }
        let start = self.rest;
        if first == '[' {
            self.take()?;
            loop {
                match self.take().context("Ожидалась закрывающая скобка ]")?
                {
                    '\\' => {
                        self.take()?;
                    }
                    ']' => break,
                    _ => {}
                }
            }
        } else {
            ensure!(
                first.is_alphabetic() || first == '_',
                "Неожиданный символ «{first}»"
            );
            while self
                .rest
                .starts_with(|c: char| c.is_alphanumeric() || c == '_')
            {
                self.take()?;
            }
        }
        let name = &start[..start.len() - self.rest.len()];
        self.skip();
        if self.rest.starts_with('(') {
            let function = name.to_uppercase();
            let custom = self.library.lookup(name)?;
            self.code
                .push_str(if custom.is_some() { name } else { &function });
            self.consume("(");
            let mut args = vec![];
            self.skip();
            if !self.consume(")") {
                loop {
                    args.push(self.expr(0, depth + 1)?);
                    self.skip();
                    if self.consume(")") {
                        break;
                    }
                    self.expect(";")?;
                }
            }
            if let Some(f) = custom {
                ensure!(
                    args.len() == f.arity(),
                    "Функция {name} ожидает {} параметров",
                    f.arity()
                );
                self.paths.insert(f.path.clone());
                return Ok(Expr::Custom(f, args));
            }
            validate_function(&function, args.len())?;
            return Ok(Expr::Call(function, args));
        }
        if name.eq_ignore_ascii_case("NULL") {
            self.code.push_str("NULL");
            return Ok(Expr::Const(Value::Null));
        }
        let r = if let Some(r) = Reference::from_code(name) {
            r
        } else {
            (self.resolve)(name)?
        };
        let start = self.code.len();
        self.code.push_str(&r.code());
        self.refs.push((start..self.code.len(), r));
        Ok(Expr::Var(r))
    }

    fn string(&mut self, quote: char, depth: usize) -> Result<Expr> {
        self.take()?;
        self.code.push(quote);
        let mut pieces = vec![];
        let mut s = String::new();
        loop {
            let c = self.take().context("Незакрытые кавычки")?;
            self.code.push(c);
            if c == quote {
                break;
            }
            if c == '\\' {
                let c = self.take()?;
                self.code.push(c);
                s.push(c);
            } else if c == '#' && quote == '"' && self.consume("{") {
                if !s.is_empty() {
                    pieces.push(Expr::Const(Value::Text(std::mem::take(&mut s))))
                }
                pieces.push(self.expr(0, depth + 1)?);
                self.expect("}")?;
            } else {
                s.push(c);
            }
        }
        if pieces.is_empty() {
            return Ok(Expr::Const(Value::Text(s)));
        }
        if !s.is_empty() {
            pieces.push(Expr::Const(Value::Text(s)))
        }
        Ok(Expr::Interpolate(pieces))
    }
}
