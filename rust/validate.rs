//! Structural errors fail import. Modelling errors remain editable and
//! carry a page/object address for navigation in the desktop editor.
use crate::hierarchy::{Interface, Interfaces, Port};
use crate::{End, Id, Model, Notation, Side, routing::crosses};
mod help;
use Rule::*;
use serde::Serialize;
use std::collections::BTreeMap;

/// Machine-readable check identifiers are independent of the UI language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    EmptyPage,
    ContextCount,
    DecompositionCount,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Issue {
    pub page: Id,
    pub object: Option<Id>,
    pub message: String,
    pub rule: Rule,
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
            if target.is_some_and(|id| id != page)
                || (target.is_none() && page != self.root && !d.has_content())
            {
                continue;
            }
            let mut add = |rule: Rule, object, end, message: &str| {
                out.push(Issue {
                    page,
                    object,
                    rule,
                    end,
                    message: message.into(),
                })
            };
            let idef = d.notation == Notation::Idef0;
            let n = d.blocks.len();
            if n == 0 {
                add(EmptyPage, None, None, "Добавьте функциональный блок");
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
                add(
                    DecompositionCount,
                    None,
                    None,
                    "Для декомпозиции рекомендуется от 3 до 6 блоков",
                );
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
            for (i, b) in d.blocks.iter().enumerate() {
                let id = Some(b.id);
                let linked_role = d.notation == Notation::Dfds
                    && b.dfds_role()
                    && d.block(b.owner).is_some_and(|p| p.process());
                if self.role_title(b).trim().is_empty() {
                    add(BlockName, id, None, "Не задано название блока");
                }
                if !d.area().contains(b.rect.min()) || !d.area().contains(b.rect.max()) {
                    add(BlockOutside, id, None, "Блок выходит за границы листа");
                }
                if d.blocks[i + 1..]
                    .iter()
                    .any(|other| b.rect.overlaps(other.rect))
                {
                    add(
                        BlockOverlap,
                        id,
                        None,
                        &format!("Блок «{}» перекрывает другой блок", b.name),
                    );
                }
                if idef {
                    for side in [Side::Top, Side::Right] {
                        if !d.arrows.iter().any(|a|matches!(if side==Side::Right {a.a}else{a.b},End::Block(n,s,_) if n==b.id&&s==side)){
                            let name=if side==Side::Top{"управления"}else{"выхода"};
                            add(if side==Side::Top{MissingControl}else{MissingOutput},id,None,&format!("Нет {name} у блока «{}»",b.name));
                        }
                    }
                } else if !linked_role
                    && !d
                        .arrows
                        .iter()
                        .any(|a| a.ends().iter().any(|p| p.block() == id))
                {
                    let msg = if b.dfds_role() {
                        "Роль DFDS без процесса и стрелок"
                    } else {
                        "Изолированный объект DFD"
                    };
                    add(IsolatedObject, id, None, msg);
                }
            }
            for a in &d.arrows {
                let id = Some(a.id);
                if a.name.trim().is_empty() && a.ends().iter().all(|e| !matches!(e, End::Joint(..)))
                {
                    add(FlowName, id, None, "Не задано имя потока");
                }
                for (i, e) in a.ends().into_iter().enumerate() {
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
                if !idef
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
        }
        out
    }
}
