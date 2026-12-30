//! Structural errors fail import. Modelling errors remain editable and
//! carry a page/object address for navigation in the desktop editor.
use crate::hierarchy::{Interface, Interfaces, Port};
use crate::{End, Id, Model, Notation, routing::crosses};
mod blocks;
mod crossings;
mod flows;
mod help;
mod lexicon;
mod names;
mod russian;
use Rule::*;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Hint,
}

impl Severity {
    pub fn title(self) -> &'static str {
        match self {
            Self::Error => "Ошибка",
            Self::Hint => "Подсказка",
        }
    }
}

/// Machine-readable check identifiers are independent of the UI language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    EmptyPage,
    ContextCount,
    DecompositionCount,
    DecompositionLimit,
    HiddenLabel,
    DfdNoProcess,
    NotationObject,
    ActionName,
    ObjectName,
    DuplicateAction,
    ReviewInput,
    GenericLabel,
    FlowForm,
    Corner,
    BrokenLine,
    DfdInput,
    DfdOutput,
    DfdSameData,
    DfdCrossing,
    DfdSelfFlow,
    DetachedJoint,
    BlockName,
    BlockOutside,
    BlockOverlap,
    MissingControl,
    MissingOutput,
    IsolatedObject,
    FlowName,
    MissingContinuation,
    SideMismatch,
    FreeEnd,
    BrokenFork,
    WrongDirection,
    Diagonal,
    BlockCrossing,
    MissingProcess,
}

impl Rule {
    pub fn severity(self) -> Severity {
        match self {
            HiddenLabel | DecompositionCount | ReviewInput | ActionName | ObjectName | FlowForm
            | DfdSameData | DfdCrossing => Severity::Hint,
            _ => Severity::Error,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Issue {
    pub page: Id,
    pub object: Option<Id>,
    pub message: String,
    pub rule: Rule,
    pub severity: Severity,
    /// Path endpoint, 0 for the beginning and 1 for the end.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<usize>,
}

impl Model {
    pub fn issues(&self) -> Vec<Issue> {
        self.check_pages(None)
    }

    /// Check the visible page, including its interfaces to neighbouring
    /// diagrams. Empty placeholders are only hidden in the model-wide list.
    pub fn page_issues(&self, id: Id) -> Vec<Issue> {
        self.check_pages(Some(id))
    }

    fn check_pages(&self, target: Option<Id>) -> Vec<Issue> {
        let mut out = vec![];
        let connections = Interfaces::new(self);
        for (&page, d) in &self.pages {
            if target.is_some_and(|id| id != page) {
                continue;
            }
            // Ramus stores boundary stubs even for functions which have
            // never been decomposed. They have no second SectorBorder row.
            // Keep the diagnostics when the author opens the sheet directly.
            if target.is_none()
                && page != self.root
                && d.blocks.is_empty()
                && d.notes.is_empty()
                && d.arrows.iter().all(|a| {
                    let border = match (a.a, a.b) {
                        (End::Border(..), End::Free(_)) => 0,
                        (End::Free(_), End::Border(..)) => 1,
                        _ => return false,
                    };
                    a.cross[1 - border] < 0
                        && matches!(
                            connections.state(Port::new(page, a.id, border)),
                            Interface::Linked(_)
                        )
                })
            {
                continue;
            }
            let mut add = |rule: Rule, object, end, message: &str| {
                out.push(Issue {
                    page,
                    object,
                    rule,
                    severity: rule.severity(),
                    end,
                    message: message.into(),
                })
            };
            let idef = d.notation == Notation::Idef0;
            let dfd = d.notation == Notation::Dfd;
            let n = d.blocks.len();
            let flows = flows::Flows::new(d);
            let mut routes = vec![];
            if n == 0 {
                add(EmptyPage, None, None, "Добавьте функциональный блок");
            }
            if dfd && n > 0 && !d.blocks.iter().any(crate::Block::process) {
                add(
                    DfdNoProcess,
                    None,
                    None,
                    "На листе DFD нет ни одного процесса",
                );
            }
            if idef && page == self.root && n > 1 {
                add(
                    ContextCount,
                    None,
                    None,
                    "На контекстной диаграмме должен быть один блок",
                );
            }
            if idef && page != self.root && n != 0 && !(3..=6).contains(&n) {
                if (2..=9).contains(&n) {
                    add(
                        DecompositionCount,
                        None,
                        None,
                        &format!("Число блоков ({n}) вне диапазона 3–6 по Р 50.1.028-2001"),
                    );
                } else {
                    add(
                        DecompositionLimit,
                        None,
                        None,
                        &format!(
                            "Сейчас блоков — {n}. Оставьте от 3 до 6 по Р 50.1.028 или от 2 до 9 по модели ISO"
                        ),
                    );
                }
            }
            let mut joints = BTreeMap::new();
            for a in &d.arrows {
                for (i, p) in a.ends().into_iter().enumerate() {
                    if let End::Joint(id, point) = p {
                        let (count, first) = joints.entry(id).or_insert(([0usize; 2], point));
                        count[i] += 1;
                        if first.distance(point) > 0.1 {
                            add(
                                DetachedJoint,
                                Some(a.id),
                                Some(i),
                                "Разрыв в общей точке стрелок",
                            );
                        }
                    }
                }
            }
            blocks::check(self, d, &flows, |rule, id, msg| add(rule, id, None, msg));
            for a in &d.arrows {
                let id = Some(a.id);
                if !flows.labelled.contains(&a.id) {
                    add(
                        FlowName,
                        id,
                        None,
                        &format!("Не задано имя потока. {}", names::question(a, d.notation)),
                    );
                } else if (idef || dfd)
                    && let Some((rule, msg)) = names::flow(a, d.notation)
                {
                    add(rule, id, None, &msg);
                }
                if (dfd || idef)
                    && a.hidden
                    && !a.name.trim().is_empty()
                    && !flows.visible.contains(&a.id)
                {
                    add(
                        HiddenLabel,
                        id,
                        None,
                        &format!(
                            "Подпись «{}» скрыта. Проверьте, виден ли смысл потока на листе",
                            a.name
                        ),
                    );
                }
                if idef
                    && (a.stroke.kind.repeated()
                        || a.dash
                            .split([',', ' '])
                            .filter_map(|s| s.parse::<f64>().ok())
                            .any(|x| x > 0. && x < 1e5))
                {
                    add(
                        BrokenLine,
                        id,
                        None,
                        "Для стрелки IDEF0 выберите сплошную линию",
                    );
                }
                for (i, e) in a.ends().into_iter().enumerate() {
                    if idef
                        && let End::Block(_, _, fraction) = e
                        && (fraction <= 0. || fraction >= 1.)
                    {
                        add(
                            Corner,
                            id,
                            Some(i),
                            "Стрелка IDEF0 присоединена к углу блока",
                        );
                    }
                    match connections.state(Port::new(page, a.id, i)) {
                        Interface::Missing => {
                            let which = if e.block().is_some() {
                                "дочернем"
                            } else {
                                "родительском"
                            };
                            add(
                                MissingContinuation,
                                id,
                                Some(i),
                                &format!("Нет продолжения стрелки «{}» на {which} листе", a.name),
                            );
                        }
                        Interface::Linked(other) if matches!(e, End::Block(..)) => {
                            if let Some(peer) = self
                                .pages
                                .get(&other.page)
                                .and_then(|d| d.arrow(other.arrow))
                                && e.side() != peer.ends()[other.end].side()
                                && idef
                                && self.pages[&other.page].notation == d.notation
                            {
                                add(
                                    SideMismatch,
                                    id,
                                    Some(i),
                                    &format!(
                                        "Граничная стрелка «{}» связана с другой стороной листа",
                                        a.name
                                    ),
                                );
                            }
                        }
                        _ => {}
                    }
                    match e {
                        End::Free(_) if a.tunnel[i] == 0 => {
                            add(FreeEnd, id, Some(i), "Свободный конец стрелки")
                        }
                        End::Joint(j, _) if joints[&j].0.contains(&0) => {
                            add(BrokenFork, id, Some(i), "Обрыв в точке ветвления")
                        }
                        _ if idef && e.source() == Some(i != 0) => add(
                            WrongDirection,
                            id,
                            Some(i),
                            "Неверное направление стрелки IDEF0",
                        ),
                        _ => {}
                    }
                }
                let pts = d.route(a);
                if pts
                    .windows(2)
                    .any(|p| (p[0].x - p[1].x).abs() > 0.01 && (p[0].y - p[1].y).abs() > 0.01)
                {
                    add(Diagonal, id, None, "У стрелки есть диагональный участок");
                }
                if pts.windows(2).any(|p| {
                    d.blocks
                        .iter()
                        .any(|b| crosses(p[0], p[1], b.rect.expand(-0.2)))
                }) {
                    add(BlockCrossing, id, None, "Стрелка проходит сквозь блок");
                }
                if dfd {
                    routes.push((a.id, pts));
                    if flows.returns.contains(&a.id) {
                        add(DfdSelfFlow, id, None, "Поток замкнут на тот же процесс DFD");
                    }
                    if flows.bypass.contains(&a.id) {
                        add(
                            MissingProcess,
                            id,
                            None,
                            "Поток DFD должен проходить через процесс",
                        );
                    }
                } else if !idef
                    && let (Some(a), Some(b)) = (
                        a.a.block().and_then(|n| d.block(n)),
                        a.b.block().and_then(|n| d.block(n)),
                    )
                    && !a.process()
                    && !b.process()
                {
                    add(
                        MissingProcess,
                        id,
                        None,
                        "Поток DFD должен проходить через процесс",
                    );
                }
            }
            for (arrow, _) in crossings::crossings(&routes) {
                add(
                    DfdCrossing,
                    Some(arrow),
                    None,
                    "Линии потоков пересекаются без соединения. По возможности разведите их",
                );
            }
        }
        out.sort_by_key(|i| matches!(i.severity, Severity::Hint));
        out
    }
}
