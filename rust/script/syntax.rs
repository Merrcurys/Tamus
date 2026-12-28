//! Translate a small, closed set of JavaScript constructs to bounded local
//! operations. There are no dynamic calls, prototypes, imports or host APIs.
//! Blocks and short-circuit operands become jumps, never a recursive AST.
use super::{
    lexer::{self, Kind, Token},
    references::{Call, Calls},
    runtime::Val,
};
use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug)]
pub(super) struct Module {
    pub functions: BTreeMap<String, Function>,
    pub main: Function,
}
#[derive(Default, Debug)]
pub(super) struct Function {
    pub(super) symbols: Option<std::sync::Arc<super::debug::Symbols>>,
    pub params: Vec<String>,
    pub vars: usize,
    pub code: Vec<(usize, Op)>,
}
#[derive(Debug)]
pub(super) enum Op {
    Constant(Val),
    Variable(usize),
    Set(usize),
    RootVariable(usize),
    SetRoot(usize),
    Global(String),
    Binary(String),
    Unary(String),
    Member(String),
    Index,
    List(usize),
    Call(String, usize),
    Method(String, usize),
    Jump(usize),
    Conditional(bool, usize),
    Drop,
    Dup,
    Return,
}
struct Parser {
    t: Vec<Token>,
    i: usize,
    report: bool,
    console: bool,
    stops: Option<BTreeMap<usize, usize>>,
    locals: BTreeMap<String, usize>,
    outer: BTreeMap<String, (usize, bool)>,
    constants: BTreeSet<usize>,
    code: Vec<(usize, Op)>,
    breaks: Vec<Vec<usize>>,
    continues: Vec<usize>,
    references: Option<Calls>,
}
pub(super) fn compile(source: &str, report: bool) -> Result<Module> {
    compile_with(source, report, Mode::Normal).map(|(module, _)| module)
}

pub(super) fn report_calls(source: &str) -> Result<Calls> {
    compile_with(source, true, Mode::Collect).map(|(_, refs)| refs)
}

enum Mode {
    Normal,
    Collect,
    Console,
    Debug,
}

/// The console is the only mode with direct print() calls. Expression
/// statements at the end of the command display their value in this mode.
pub(super) fn command(source: &str, debug: bool) -> Result<Module> {
    let (mut module, _) = compile_with(
        source,
        true,
        if debug { Mode::Debug } else { Mode::Console },
    )?;
    if let Some((_, last)) = module.main.code.last_mut()
        && matches!(last, Op::Drop)
    {
        *last = Op::Return;
    }
    Ok(module)
}

fn compile_with(source: &str, report: bool, mode: Mode) -> Result<(Module, Calls)> {
    let mut p = Parser {
        t: lexer::tokens(source)?,
        i: 0,
        report,
        console: matches!(mode, Mode::Console | Mode::Debug),
        stops: matches!(mode, Mode::Debug).then(BTreeMap::new),
        locals: Default::default(),
        outer: Default::default(),
        constants: Default::default(),
        code: vec![],
        breaks: vec![],
        continues: vec![],
        references: matches!(mode, Mode::Collect).then(Calls::default),
    };
    let module = p.module().with_context(|| format!("Строка {}", p.line()))?;
    if !report {
        for name in module.functions.keys() {
            ensure!(
                !crate::formula::reserved_function(name),
                "Имя {name} занято встроенной функцией формул"
            );
        }
    }
    for f in module.functions.values().chain([&module.main]) {
        for (line, op) in &f.code {
            if let Op::Call(name, n) = op {
                if let Some(other) = module.functions.get(name) {
                    ensure!(
                        other.params.len() == *n,
                        "Строка {line} · {name} ожидает {} параметров",
                        other.params.len()
                    );
                } else {
                    ensure!(builtin(name), "Строка {line} · функция {name} недоступна");
                }
            }
        }
    }
    Ok((module, p.references.unwrap_or_default()))
}
pub(super) fn builtin(s: &str) -> bool {
    matches!(
        s,
        "Number" | "String" | "Boolean" | "parseFloat" | "parseInt" | "isFinite" | "isNaN"
    )
}
fn allowed_member(s: &str, report: bool) -> bool {
    matches!(
        s,
        "doubleValue"
            | "numberValue"
            | "isString"
            | "booleanValue"
            | "getValue"
            | "longValue"
            | "intValue"
            | "stringValue"
            | "toString"
            | "dateValue"
            | "valueOf"
            | "length"
            | "toUpperCase"
            | "toLowerCase"
            | "trim"
            | "trimStart"
            | "trimEnd"
            | "substring"
            | "substr"
            | "slice"
            | "charAt"
            | "charCodeAt"
            | "indexOf"
            | "lastIndexOf"
            | "includes"
            | "startsWith"
            | "endsWith"
            | "replace"
            | "concat"
            | "split"
            | "join"
            | "toFixed"
            | "toPrecision"
            | "getFullYear"
            | "getUTCFullYear"
            | "getYear"
            | "getMonth"
            | "getUTCMonth"
            | "getDate"
            | "getUTCDate"
            | "getDay"
            | "getUTCDay"
            | "getTime"
            | "getHours"
            | "getUTCHours"
            | "getMinutes"
            | "getUTCMinutes"
            | "getSeconds"
            | "getUTCSeconds"
            | "getMilliseconds"
            | "getUTCMilliseconds"
            | "getTimezoneOffset"
            | "toJSON"
            | "toUTCString"
            | "toISOString"
            | "PI"
            | "E"
            | "LN2"
            | "LN10"
            | "SQRT2"
            | "abs"
            | "round"
            | "floor"
            | "ceil"
            | "sqrt"
            | "cbrt"
            | "trunc"
            | "min"
            | "max"
            | "pow"
            | "exp"
            | "log"
            | "log10"
            | "log2"
            | "sin"
            | "cos"
            | "tan"
            | "asin"
            | "acos"
            | "atan"
            | "atan2"
            | "hypot"
            | "sign"
    ) || (report && super::report_member(s))
}
impl Parser {
    fn symbols(&mut self, function: &str) -> Option<std::sync::Arc<super::debug::Symbols>> {
        let lines = self.stops.as_mut()?;
        let mut names = vec![String::new(); self.locals.len()];
        for (name, &slot) in &self.locals {
            names[slot] = name.clone();
        }
        Some(std::sync::Arc::new(super::debug::Symbols {
            function: function.to_owned(),
            names,
            lines: std::mem::take(lines),
        }))
    }
    fn mark(&mut self, line: usize) {
        if let Some(stops) = &mut self.stops {
            stops.insert(self.code.len(), line);
        }
    }
    fn module(&mut self) -> Result<Module> {
        let mut functions = BTreeMap::new();
        if self.t[self.i].kind == Kind::Text && self.text() == "use strict" {
            self.i += 1;
            self.semicolon()?;
        }
        while !self.done() {
            if self.take(";") {
                continue;
            }
            if self.take("function") {
                ensure!(functions.len() < 256, "Слишком много функций в модуле");
                let name = self.name()?;
                ensure!(
                    !builtin(&name)
                        && !(self.console && matches!(name.as_str(), "print" | "println"))
                        && !functions.contains_key(&name),
                    "Повторное определение {name}"
                );
                if self.report {
                    self.outer = self
                        .locals
                        .iter()
                        .map(|(s, &k)| (s.clone(), (k, self.constants.contains(&k))))
                        .collect();
                }
                let old = (
                    std::mem::take(&mut self.code),
                    std::mem::take(&mut self.locals),
                    std::mem::take(&mut self.constants),
                    self.stops.as_mut().map(std::mem::take),
                );
                self.expect("(")?;
                let mut params = vec![];
                if !self.take(")") {
                    loop {
                        ensure!(params.len() < 64, "У функции может быть до 64 параметров");
                        let arg = self.name()?;
                        self.variable(&arg, false, false)?;
                        params.push(arg);
                        if self.take(")") {
                            break;
                        }
                        self.expect(",")?;
                    }
                }
                self.expect("{")?;
                self.block(0)?;
                let symbols = self.symbols(&name);
                functions.insert(
                    name,
                    Function {
                        symbols,
                        params,
                        vars: self.locals.len(),
                        code: std::mem::take(&mut self.code),
                    },
                );
                (self.code, self.locals, self.constants, self.stops) = old;
                self.outer.clear();
            } else if self.report {
                self.statement(0)?;
            } else {
                bail!("В модуле разрешены только объявления функций");
            }
        }
        ensure!(
            self.report || !functions.is_empty(),
            "В модуле не найдено функций"
        );
        Ok(Module {
            functions,
            main: Function {
                symbols: self.symbols("Команда"),
                params: vec![],
                vars: self.locals.len(),
                code: std::mem::take(&mut self.code),
            },
        })
    }
    fn text(&self) -> &str {
        &self.t[self.i].text
    }
    fn done(&self) -> bool {
        self.t[self.i].kind == Kind::End
    }
    fn line(&self) -> usize {
        self.t[self.i].line
    }
    fn at(&self, s: &str) -> bool {
        matches!(self.t[self.i].kind, Kind::Name | Kind::Op) && self.text() == s
    }
    fn take(&mut self, s: &str) -> bool {
        if self.at(s) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, s: &str) -> Result<()> {
        ensure!(self.take(s), "Ожидается «{s}»");
        Ok(())
    }
    fn name(&mut self) -> Result<String> {
        ensure!(self.t[self.i].kind == Kind::Name, "Ожидается имя");
        let s = self.text().to_string();
        self.i += 1;
        Ok(s)
    }
    fn semicolon(&mut self) -> Result<()> {
        ensure!(
            self.take(";")
                || self.at("}")
                || self.done()
                || self.i > 0 && self.line() > self.t[self.i - 1].line,
            "Ожидается «;»"
        );
        Ok(())
    }
    fn emit(&mut self, op: Op) -> usize {
        let k = self.code.len();
        self.code.push((self.line(), op));
        k
    }
    fn patch(&mut self, k: usize) {
        let after = self.code.len();
        match &mut self.code[k].1 {
            Op::Jump(i) | Op::Conditional(_, i) => *i = after,
            _ => unreachable!(),
        }
    }
    fn variable(&mut self, name: &str, constant: bool, repeat: bool) -> Result<usize> {
        ensure!(
            !matches!(
                name,
                "true"
                    | "false"
                    | "null"
                    | "undefined"
                    | "this"
                    | "return"
                    | "if"
                    | "else"
                    | "while"
                    | "for"
                    | "let"
                    | "var"
                    | "const"
                    | "new"
                    | "function"
                    | "class"
                    | "import"
            ),
            "Недопустимое имя переменной «{name}»"
        );
        if let Some(&v) = self.locals.get(name) {
            ensure!(
                repeat && !self.constants.contains(&v),
                "Имя «{name}» уже занято"
            );
            return Ok(v);
        }
        let v = self.locals.len();
        ensure!(v < 256, "Слишком много переменных");
        self.locals.insert(name.to_owned(), v);
        if constant {
            self.constants.insert(v);
        }
        Ok(v)
    }
    fn block(&mut self, depth: usize) -> Result<()> {
        while !self.take("}") {
            ensure!(!self.done(), "Не закрыт блок");
            self.statement(depth + 1)?;
        }
        Ok(())
    }
    fn statement(&mut self, d: usize) -> Result<()> {
        ensure!(d < 32, "Слишком много вложенных блоков");
        if self.take(";") {
            return Ok(());
        }
        if self.take("{") {
            return self.block(d);
        }
        let line = self.line();
        self.mark(line);
        if self.take("if") {
            self.expect("(")?;
            self.expression(0, 0)?;
            self.expect(")")?;
            let skip = self.emit(Op::Conditional(false, 0));
            self.statement(d + 1)?;
            if self.take("else") {
                let end = self.emit(Op::Jump(0));
                self.patch(skip);
                self.statement(d + 1)?;
                self.patch(end);
            } else {
                self.patch(skip);
            }
            return Ok(());
        }
        let for_loop = self.take("for");
        if for_loop || self.take("while") {
            self.expect("(")?;
            if for_loop {
                if !self.at(";") {
                    self.simple()?;
                }
                self.expect(";")?;
            }
            let test = self.code.len();
            if for_loop && self.at(";") {
                self.emit(Op::Constant(Val::Bool(true)));
            } else {
                self.expression(0, 0)?;
            }
            let done = self.emit(Op::Conditional(false, 0));
            let next = if for_loop {
                self.expect(";")?;
                let skip = self.emit(Op::Jump(0));
                let step = self.code.len();
                // Revisit the loop header on every increment, also for
                // continue and loops without an explicit step expression.
                self.mark(line);
                if !self.at(")") {
                    self.simple()?;
                }
                self.emit(Op::Jump(test));
                self.patch(skip);
                step
            } else {
                test
            };
            self.expect(")")?;
            self.continues.push(next);
            self.breaks.push(vec![done]);
            self.statement(d + 1)?;
            self.emit(Op::Jump(next));
            for k in self.breaks.pop().unwrap() {
                self.patch(k);
            }
            self.continues.pop();
            return Ok(());
        }
        if self.take("break") {
            let k = self.emit(Op::Jump(0));
            self.breaks.last_mut().context("break вне цикла")?.push(k);
        } else if self.take("continue") {
            let next = *self.continues.last().context("continue вне цикла")?;
            self.emit(Op::Jump(next));
        } else if self.take("return") {
            if self.at(";") || self.at("}") || self.done() || self.line() > self.t[self.i - 1].line
            {
                self.emit(Op::Constant(Val::Null));
            } else {
                self.expression(0, 0)?;
            }
            self.emit(Op::Return);
        } else {
            self.simple()?;
        }
        self.semicolon()
    }
    fn simple(&mut self) -> Result<()> {
        let var = self.take("var");
        let constant = !var && self.take("const");
        if var || constant || self.take("let") {
            loop {
                let name = self.name()?;
                let slot = self.variable(&name, constant, var)?;
                if self.take("=") {
                    self.expression(0, 0)?;
                    self.emit(Op::Set(slot));
                } else {
                    ensure!(!constant, "Не указано значение константы {name}");
                }
                if !self.take(",") {
                    break;
                }
            }
        } else {
            let prefix = self.at("++") || self.at("--");
            if prefix
                || self.t[self.i].kind == Kind::Name
                    && self.t.get(self.i + 1).is_some_and(|t| {
                        t.kind == Kind::Op
                            && matches!(
                                t.text.as_str(),
                                "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "++" | "--"
                            )
                    })
            {
                let op = self.t[if prefix { self.i } else { self.i + 1 }]
                    .text
                    .clone();
                if prefix {
                    self.i += 1;
                }
                let name = self.name()?;
                if !prefix {
                    self.i += 1;
                }
                let (v, outer, constant) = if let Some(&v) = self.locals.get(&name) {
                    (v, false, self.constants.contains(&v))
                } else if let Some(&(v, constant)) = self.outer.get(&name) {
                    (v, true, constant)
                } else if self.report && op == "=" {
                    // Older JSSP forms omit var for temporary result rows.
                    // Keep them local to this invocation.
                    (self.variable(&name, false, false)?, false, false)
                } else {
                    bail!("Неизвестная переменная {name}")
                };
                ensure!(!constant, "Изменение константы {name}");
                if op != "=" {
                    self.emit(if outer {
                        Op::RootVariable(v)
                    } else {
                        Op::Variable(v)
                    });
                }
                if matches!(op.as_str(), "++" | "--") {
                    self.emit(Op::Constant(Val::Number(1.)));
                } else {
                    self.expression(0, 0)?;
                }
                if op != "=" {
                    self.emit(Op::Binary(op[..1].into()));
                }
                self.emit(if outer { Op::SetRoot(v) } else { Op::Set(v) });
            } else {
                self.expression(0, 0)?;
                self.emit(Op::Drop);
            }
        }
        Ok(())
    }
    fn expression(&mut self, minimum: u8, depth: usize) -> Result<()> {
        ensure!(depth < 36, "Слишком глубокое выражение");
        if minimum == 0
            && self.t[self.i].kind == Kind::Name
            && self
                .t
                .get(self.i + 1)
                .is_some_and(|tok| tok.kind == Kind::Op && tok.text == "=")
        {
            let name = self.name()?;
            let &slot = self
                .locals
                .get(&name)
                .with_context(|| format!("Неизвестная переменная {name}"))?;
            ensure!(
                !self.constants.contains(&slot),
                "Изменение константы {name}"
            );
            self.expect("=")?;
            self.expression(0, depth + 1)?;
            self.emit(Op::Dup);
            self.emit(Op::Set(slot));
            return Ok(());
        }
        if self.at("+") || self.at("-") || self.at("!") || self.at("typeof") {
            let op = self.text().to_owned();
            self.i += 1;
            self.expression(10, depth + 1)?;
            self.emit(Op::Unary(op));
        } else {
            self.primary(depth)?;
        }
        while self.t[self.i].kind == Kind::Op {
            let prec = match self.text() {
                "?" => 1,
                "||" => 2,
                "&&" => 3,
                "==" | "!=" | "===" | "!==" => 4,
                "<" | ">" | "<=" | ">=" => 5,
                "+" | "-" => 6,
                "*" | "/" | "%" => 7,
                "**" => 8,
                _ => break,
            };
            if prec < minimum {
                break;
            }
            let op = self.text().to_string();
            self.i += 1;
            if op == "?" {
                let skip = self.emit(Op::Conditional(false, 0));
                self.expression(0, depth + 1)?;
                self.expect(":")?;
                let end = self.emit(Op::Jump(0));
                self.patch(skip);
                self.expression(0, depth + 1)?;
                self.patch(end);
            } else if matches!(op.as_str(), "&&" | "||") {
                self.emit(Op::Dup);
                let skip = self.emit(Op::Conditional(op == "||", 0));
                self.emit(Op::Drop);
                self.expression(prec + 1, depth + 1)?;
                self.patch(skip);
            } else {
                self.expression(if op == "**" { prec } else { prec + 1 }, depth + 1)?;
                self.emit(Op::Binary(op));
            }
        }
        Ok(())
    }
    fn args(&mut self, end: &str, d: usize) -> Result<usize> {
        let mut count = 0;
        if !self.take(end) {
            loop {
                ensure!(count < 64, "Не более 64 аргументов");
                self.expression(0, d + 1)?;
                count += 1;
                if self.take(end) {
                    break;
                }
                self.expect(",")?;
            }
        }
        Ok(count)
    }
    fn primary(&mut self, d: usize) -> Result<()> {
        let start = self.code.len();
        let token = &self.t[self.i];
        let kind = token.kind;
        match kind {
            Kind::Number => {
                let n = if token.text.starts_with("0x") || token.text.starts_with("0X") {
                    u64::from_str_radix(&token.text[2..], 16)? as f64
                } else {
                    token.text.parse::<f64>()?
                };
                ensure!(n.is_finite(), "Недопустимое число");
                self.emit(Op::Constant(Val::Number(n)));
                self.i += 1;
            }
            Kind::Text => {
                self.emit(Op::Constant(Val::Text(token.text.as_str().into())));
                self.i += 1;
            }
            Kind::Name => {
                let name = self.name()?;
                if self.take("(") {
                    if self.console && matches!(name.as_str(), "print" | "println") {
                        self.emit(Op::Global("console".into()));
                        let count = self.args(")", d)?;
                        self.emit(Op::Method("log".into(), count));
                    } else {
                        let count = self.args(")", d)?;
                        self.emit(Op::Call(name, count));
                    }
                } else if let Some(&v) = self.locals.get(&name) {
                    self.emit(Op::Variable(v));
                } else if let Some(&(v, _)) = self.outer.get(&name) {
                    self.emit(Op::RootVariable(v));
                } else {
                    self.emit(match name.as_str() {
                        "true" => Op::Constant(Val::Bool(true)),
                        "false" => Op::Constant(Val::Bool(false)),
                        "null" | "undefined" => Op::Constant(Val::Null),
                        "Math" => Op::Global(name),
                        "console" if self.console => Op::Global(name),
                        "doc" | "document" | "out" | "data" if self.report => Op::Global(name),
                        _ => bail!("Недоступное имя {name}"),
                    });
                }
            }
            _ if self.at("(") => {
                self.i += 1;
                self.expression(0, d + 1)?;
                self.expect(")")?;
            }
            _ if self.at("[") => {
                self.i += 1;
                let count = self.args("]", d)?;
                self.emit(Op::List(count));
            }
            _ => bail!("Ожидается выражение"),
        }
        loop {
            if self.take(".") {
                let name = self.name()?;
                ensure!(
                    allowed_member(&name, self.report)
                        || (self.console && matches!(name.as_str(), "log" | "warn" | "error")),
                    "Недоступное свойство {name}"
                );
                if matches!(name.as_str(), "id" | "getId")
                    && let Some(refs) = self.references.as_mut()
                    && !matches!(self.code.last(),
                        Some((_, Op::Method(s, _) | Op::Member(s)))
                        if matches!(s.as_str(),"getElement"|"element"|"getQualifier"|"qualifier"))
                {
                    refs.possible_row_ids += 1;
                }
                if self.take("(") {
                    let mut arg = self.i;
                    let receiver_end = self.code.len();
                    let count = self.args(")", d)?;
                    if name == "getRow"
                        && let Some(refs) = self.references.as_mut()
                    {
                        // Only the emitted single literal is unambiguous. In
                        // Rhino getRow(0) can select getRow(long) instead of
                        // the documented getRow(int). get(0) is positional.
                        match &self.code[receiver_end..] {
                            [(_, Op::Constant(Val::Number(n)))]
                                if count == 1
                                    && (0.0..=i32::MAX as f64).contains(n)
                                    && n.fract() == 0.
                                    && self.t[arg..self.i - 1].iter().all(|t| match t.kind {
                                        Kind::Op => matches!(t.text.as_str(), "(" | ")"),
                                        Kind::Number => {
                                            t.text == "0"
                                                || (!t.text.starts_with('0')
                                                    && t.text.bytes().all(|c| c.is_ascii_digit()))
                                        }
                                        _ => false,
                                    }) =>
                            {
                                refs.indices.push(self.t[arg - 2].range.clone());
                            }
                            [(_, Op::Constant(Val::Text(_)))] => {}
                            [
                                (_, Op::Variable(_) | Op::RootVariable(_)),
                                (_, Op::Method(method, 0)),
                            ] if method == "getElementId" => {}
                            [
                                (_, Op::Variable(_) | Op::RootVariable(_)),
                                (_, Op::Member(prop)),
                            ] if prop == "elementId" => {}
                            [
                                ..,
                                (_, Op::Method(method, 0) | Op::Member(method)),
                                (_, Op::Method(id, 0) | Op::Member(id)),
                            ] if matches!(method.as_str(), "getElement" | "element")
                                && matches!(id.as_str(), "getId" | "id") => {}
                            _ => refs.row_expressions += 1,
                        }
                    }
                    if name == "getReport"
                        && let Some(refs) = self.references.as_mut()
                    {
                        let mut end = self.i - 1;
                        // Only the built-in data object with a literal
                        // argument is safe to rename. Local variables can
                        // shadow that name inside a user function.
                        let direct = matches!(&self.code[start..receiver_end], [(_,Op::Global(name))] if name=="data");
                        while end >= arg + 3
                            && self.t[arg].kind == Kind::Op
                            && self.t[arg].text == "("
                            && self.t[end - 1].kind == Kind::Op
                            && self.t[end - 1].text == ")"
                        {
                            arg += 1;
                            end -= 1;
                        }
                        if direct && count == 1 && end == arg + 1 && self.t[arg].kind == Kind::Text
                        {
                            refs.literal.push(Call {
                                selector: self.t[arg].text.clone(),
                                range: self.t[arg].range.clone(),
                            });
                        } else {
                            refs.dynamic += 1;
                        }
                    }
                    self.emit(Op::Method(name, count));
                } else {
                    self.emit(Op::Member(name));
                }
            } else if self.take("[") {
                self.expression(0, d + 1)?;
                self.expect("]")?;
                self.emit(Op::Index);
            } else {
                break;
            }
        }
        Ok(())
    }
}
