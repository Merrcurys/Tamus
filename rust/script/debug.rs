//! Statement stops are a side table attached to console bytecode. There
//! are no extra instructions to alter branch targets or the execution budget.
//! Pausing never calls a property getter or converts an opaque host handle
//! into a path, pointer or script expression.
use super::{BTreeMap, BTreeSet, Val};
use anyhow::{Result, bail, ensure};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(super) const BUDGET: usize = 1_000_000;

#[derive(Debug)]
pub(super) struct Symbols {
    pub(super) function: String,
    pub(super) names: Vec<String>,
    pub(super) lines: BTreeMap<usize, usize>,
}
pub(crate) struct Point<'a> {
    pub(super) line: usize,
    pub(super) symbols: &'a Arc<Symbols>,
    pub(super) depth: usize,
    pub(super) locals: &'a [Val],
    pub(super) outer: &'a [Val],
    pub(super) remaining: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DebugAction {
    Into,
    Over,
    Out,
    Continue,
    Stop,
}
#[derive(Debug)]
pub struct DebugControl {
    pub action: DebugAction,
    /// One-based lines. A new set is applied on each resume.
    pub breakpoints: BTreeSet<usize>,
}
impl DebugAction {
    pub fn until(self, lines: impl IntoIterator<Item = usize>) -> DebugControl {
        DebugControl {
            action: self,
            breakpoints: lines.into_iter().collect(),
        }
    }
}
impl From<DebugAction> for DebugControl {
    fn from(action: DebugAction) -> Self {
        action.until([])
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variable {
    pub name: String,
    pub value: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub function: String,
    pub line: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pause {
    /// The caller closest to the stopped statement comes first.
    pub current: Location,
    pub callers: Vec<Location>,
    pub locals: Vec<Variable>,
    pub globals: Vec<Variable>,
    pub text: String,
    pub steps: usize,
}

fn sample(v: &Val) -> String {
    match v {
        Val::Text(text) => {
            let mut chars = text.chars();
            let start = chars.by_ref().take(128).collect::<String>();
            let suffix = if chars.next().is_some() { "…" } else { "" };
            format!("{start:?}{suffix}")
        }
        Val::Null => "null".into(),
        Val::List(values) => {
            let items = values
                .iter()
                .take(4)
                .map(sample)
                .collect::<Vec<_>>()
                .join(", ");
            let suffix = if values.len() > 4 { ", …" } else { "" };
            format!("[{items}{suffix}]")
        }
        Val::Host(_) => "Объект".into(),
        Val::Math => "Math".into(),
        Val::Bool(b) => b.to_string(),
        Val::Number(n) => n.to_string(),
        Val::ElementId(n) => n.to_string(),
        Val::Date(_) => v.string().unwrap_or_default(),
    }
}

fn variables(symbols: &Symbols, values: &[Val]) -> Vec<Variable> {
    symbols
        .names
        .iter()
        .zip(values)
        .map(|(name, v)| Variable {
            name: name.clone(),
            value: sample(v),
        })
        .collect()
}

pub(crate) struct Monitor<'a> {
    cancelled: &'a AtomicBool,
    pause: &'a mut dyn FnMut(Pause) -> DebugControl,
    // At most the recursion limit plus one. No retained values or frames
    // of completed iterations, even when running an entire loop at once.
    calls: Vec<(Arc<Symbols>, usize)>,
    target: Option<usize>,
    breaks: BTreeSet<usize>,
}

impl<'a> Monitor<'a> {
    pub(crate) fn new(
        cancelled: &'a AtomicBool,
        pause: &'a mut dyn FnMut(Pause) -> DebugControl,
    ) -> Self {
        Self {
            cancelled,
            pause,
            calls: vec![],
            target: Some(0),
            breaks: BTreeSet::new(),
        }
    }
    pub(crate) fn visit(&mut self, point: Point<'_>, text: &str) -> Result<()> {
        ensure!(
            !self.cancelled.load(Ordering::Relaxed),
            "Отладка остановлена"
        );
        let Point {
            line,
            symbols,
            depth,
            locals,
            outer,
            remaining,
        } = point;
        self.calls.truncate(depth + 1);
        if let Some((caller, at)) = self.calls.get_mut(depth) {
            if !Arc::ptr_eq(caller, symbols) {
                *caller = symbols.clone();
            }
            *at = line;
        } else {
            self.calls.push((symbols.clone(), line));
        }
        if self.target.is_none_or(|max| depth > max) && !self.breaks.contains(&line) {
            return Ok(());
        }
        let current = Location {
            function: symbols.function.clone(),
            line,
        };
        let callers = self
            .calls
            .iter()
            .rev()
            .skip(1)
            .map(|(s, line)| Location {
                function: s.function.clone(),
                line: *line,
            })
            .collect();
        let reply = (self.pause)(Pause {
            current,
            callers,
            locals: variables(symbols, locals),
            globals: variables(&self.calls[0].0, outer),
            text: text.to_owned(),
            steps: BUDGET - remaining,
        });
        self.breaks = reply.breakpoints;
        self.target = match reply.action {
            DebugAction::Into => Some(usize::MAX),
            DebugAction::Over => Some(depth),
            DebugAction::Out => depth.checked_sub(1),
            DebugAction::Continue => None,
            DebugAction::Stop => bail!("Отладка остановлена"),
        };
        Ok(())
    }
}
