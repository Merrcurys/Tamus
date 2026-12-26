//! Structural errors fail import. Modelling errors remain editable and
//! carry a page/object address for navigation in the desktop editor.
use crate::hierarchy::{Interface, Interfaces, Port};
use crate::{End, Id, Model, Notation, Side, routing::crosses};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Issue {
    pub page: Id,
    pub object: Option<Id>,
    pub message: String,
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
            let mut add = |object, message: &str| {
                out.push(Issue {
                    page,
                    object,
                    message: message.into(),
                })
            };
            let idef = d.notation == Notation::Idef0;
            let n = d.blocks.len();
            if n == 0 {
                add(None, "Добавьте функциональный блок");
            }
            if idef && page == self.root && n > 1 {
                add(None, "На контекстной диаграмме должен быть один блок");
            }
            if idef && page != self.root && n != 0 && !(3..=6).contains(&n) {
                add(None, "Для декомпозиции рекомендуется от 3 до 6 блоков");
            }
            let mut joints = BTreeMap::new();
            for a in &d.arrows {
                for (i, p) in a.ends().into_iter().enumerate() {
                    if let End::Joint(id, point) = p {
                        let (count, first) = joints.entry(id).or_insert(([0usize; 2], point));
                        count[i] += 1;
                        if first.distance(point) > 0.1 {
                            add(Some(a.id), "Разрыв в общей точке стрелок");
                        }
                    }
                }
            }
            for (i, b) in d.blocks.iter().enumerate() {
                let id = Some(b.id);
                if b.name.trim().is_empty() {
                    add(id, "Не задано название блока");
                }
                if !d.area().contains(b.rect.min()) || !d.area().contains(b.rect.max()) {
                    add(id, "Блок выходит за границы листа");
                }
                if d.blocks[i + 1..]
                    .iter()
                    .any(|other| b.rect.overlaps(other.rect))
                {
                    add(id, &format!("Блок «{}» перекрывает другой блок", b.name));
                }
                if idef {
                    for side in [Side::Top, Side::Right] {
                        if !d.arrows.iter().any(|a|matches!(if side==Side::Right {a.a}else{a.b},End::Block(n,s,_) if n==b.id&&s==side)){
                            let name=if side==Side::Top{"управления"}else{"выхода"};
                            add(id,&format!("Нет {name} у блока «{}»",b.name));
                        }
                    }
                } else if !d
                    .arrows
                    .iter()
                    .any(|a| a.ends().iter().any(|p| p.block() == id))
                {
                    add(id, "Изолированный объект DFD");
                }
            }
            for a in &d.arrows {
                let id = Some(a.id);
                if a.name.trim().is_empty() && a.ends().iter().all(|e| !matches!(e, End::Joint(..)))
                {
                    add(id, "Не задано имя потока");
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
                                id,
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
                                    id,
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
                        End::Free(_) if a.tunnel[i] == 0 => add(id, "Свободный конец стрелки"),
                        End::Joint(j, _) if joints[&j].0.contains(&0) => {
                            add(id, "Обрыв в точке ветвления")
                        }
                        _ if idef && e.source() == Some(i != 0) => {
                            add(id, "Неверное направление стрелки IDEF0")
                        }
                        _ => {}
                    }
                }
                let pts = d.route(a);
                if pts
                    .windows(2)
                    .any(|p| (p[0].x - p[1].x).abs() > 0.01 && (p[0].y - p[1].y).abs() > 0.01)
                {
                    add(id, "У стрелки есть диагональный участок");
                }
                if pts.windows(2).any(|p| {
                    d.blocks
                        .iter()
                        .any(|b| crosses(p[0], p[1], b.rect.expand(-0.2)))
                }) {
                    add(id, "Стрелка проходит сквозь блок");
                }
                if !idef
                    && let (Some(a), Some(b)) = (
                        a.a.block().and_then(|n| d.block(n)),
                        a.b.block().and_then(|n| d.block(n)),
                    )
                    && !a.process()
                    && !b.process()
                {
                    add(id, "Поток DFD должен проходить через процесс");
                }
            }
        }
        out
    }
}
