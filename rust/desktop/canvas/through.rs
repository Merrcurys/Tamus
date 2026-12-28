//! Drawing between existing tabs. A pending transfer contains no provisional
//! model objects. Switching back restores the original first click.
use super::*;
use tamus::hierarchy::{Port, ThroughStart};

#[derive(Clone, Copy, Debug)]
pub(super) struct Pending {
    start: ThroughStart,
    local: Target,
    revision: u64,
}

impl Pending {
    pub(super) fn pick(doc: &Session, local: Target, p: Point, threshold: f64) -> Option<Self> {
        let page = doc.page()?;
        let start = if let Target::Port(anchor @ End::Block(..)) = local {
            ThroughStart::New {
                page: page.id,
                anchor,
            }
        } else {
            let port = page
                .arrows
                .iter()
                .rev()
                .flat_map(|arrow| {
                    arrow
                        .ends()
                        .into_iter()
                        .enumerate()
                        .filter_map(move |(i, end)| {
                            if !matches!(end, End::Free(_) | End::Border(..)) {
                                return None;
                            }
                            let distance = page.pos(end).distance(p);
                            (distance <= threshold * 1.55)
                                .then_some((Port::new(page.id, arrow.id, i), distance))
                        })
                })
                .min_by(|a, b| {
                    let rank = |id| doc.selected() != Some(Selection::Arrow(id));
                    a.1.total_cmp(&b.1)
                        .then_with(|| rank(a.0.arrow).cmp(&rank(b.0.arrow)))
                })?
                .0;
            ThroughStart::Existing(port)
        };
        Some(Self {
            start,
            local,
            revision: doc.revision(),
        })
    }
}
impl Canvas {
    pub(super) fn remote(&self) -> Option<Pending> {
        self.across
            .filter(|_| self.start.is_none() && self.tool == Tool::Arrow)
    }
    pub(in crate::desktop) fn pending_sheet(&self) -> Option<Id> {
        self.across.map(|a| a.start.page())
    }
}
impl Editor {
    /// Only actual tab switches carry a draft. Opening another document,
    /// closing the origin, changing tools and history navigation cancel it.
    pub(in crate::desktop) fn follow_tab(&mut self, sheet: Id) {
        if sheet == self.doc.page_id() {
            return;
        }
        let mut pending = None;
        if self.canvas.tool == Tool::Arrow && self.canvas.gesture.is_none() {
            pending = self
                .canvas
                .across
                .filter(|p| p.revision == self.doc.revision());
            if pending.is_none()
                && self.canvas.across.is_none()
                && let Some(local @ Target::Port(End::Block(..))) = self.canvas.start
            {
                pending = Pending::pick(&self.doc, local, Point::default(), 0.);
            }
        }
        if self.show_sheet(sheet, true)
            && let Some(draft) = pending
        {
            self.canvas.select_tool(Tool::Arrow);
            self.canvas.across = Some(draft);
            self.canvas.start = (sheet == draft.start.page()).then_some(draft.local);
            if self.canvas.start.is_none() {
                let code = self
                    .project()
                    .model(draft.start.page())
                    .and_then(|m| m.tree().into_iter().find(|n| n.id == draft.start.page()))
                    .map(|n| n.code)
                    .unwrap_or_default();
                self.notify(format!(
                    "Сквозная стрелка · {code}   Выберите сторону блока или нажмите Esc"
                ));
            }
        }
    }

    pub(super) fn finish_through(&mut self, draft: Pending, to: End) {
        if draft.revision != self.doc.revision() {
            self.canvas.select_tool(Tool::Select);
            self.notify("Диаграмма изменилась. Укажите начало стрелки заново");
            return;
        }
        let sheet = self.doc.page_id();
        if let Err(e) = self.project().through_preview(draft.start, sheet, to) {
            self.notify(e.to_string());
            return;
        }
        let brush = self.prefs.options.arrow().clone();
        if let Some((_, end)) = self.edit("Сквозная стрелка", |p| {
            let pair = p.through_connect(draft.start, sheet, to, "Поток")?;
            if matches!(draft.start, ThroughStart::New { .. }) {
                for port in [pair.0, pair.1] {
                    brush.set_arrow(p, port.page, port.arrow);
                }
            }
            Ok(pair)
        }) {
            self.canvas.select_tool(Tool::Select);
            if matches!(draft.start, ThroughStart::New { .. }) {
                self.new_object(Selection::Arrow(end.arrow));
            } else {
                self.doc.select(Some(Selection::Arrow(end.arrow)));
            }
            self.notify("Сквозная стрелка соединяет оба листа");
        }
    }
    pub(super) fn preview_through(
        &self,
        p: &Painter,
        t: Transform,
        d: &Page,
        q: Point,
        draft: Pending,
    ) {
        if draft.revision != self.doc.revision() {
            return;
        }
        let target = d.snap(q);
        let pen = Stroke::new(1.7_f32, palette().accent);
        for b in &d.blocks {
            if b.rect.expand(24.).contains(q) {
                p.rect_stroke(t.rect(b.rect), 1., pen, StrokeKind::Outside);
                for side in Side::ALL {
                    p.circle(
                        t.point(b.rect.at_side(side, 0.5)),
                        3.6,
                        palette().paper,
                        pen,
                    );
                }
            }
        }
        if !matches!(target, End::Block(..)) {
            return;
        }
        let Ok([a, b]) = self.project().through_preview(draft.start, d.id, target) else {
            let at = t.point(d.pos(target));
            let bad = Stroke::new(2.2_f32, palette().danger);
            for s in [-1., 1.] {
                let v = vec2(4., 4. * s);
                p.line_segment([at - v, at + v], bad);
            }
            return;
        };
        let path = routing::route(d, a, b);
        if path.len() > 1 {
            let tip = t.point(*path.last().unwrap());
            let v = (tip - t.point(path[path.len() - 2])).normalized() * 10.;
            p.arrow(tip - v, v, pen);
        }
        t.path(p, path, pen);
        for end in [a, b] {
            let at = d.pos(end);
            if matches!(end, End::Border(..)) {
                p.circle(
                    t.point(at + end.normal() * 5.),
                    5. * t.scale,
                    palette().paper,
                    pen,
                );
            } else {
                p.circle(t.point(at), 4., palette().paper, pen);
            }
        }
    }
}
