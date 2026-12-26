use super::{Issue, Rule, Rule::*};
use crate::{End, Model, Page, Point, Rect, Side, routing::crosses};
use anyhow::{Context, Result, bail, ensure};

impl Rule {
    pub fn advice(self) -> &'static str {
        match self {
            EmptyPage => "Выберите инструмент «Блок» и укажите место на листе.",
            ContextCount => {
                "Оставьте на контекстной диаграмме один процесс. Детали перенесите в его декомпозицию."
            }
            DecompositionCount => {
                "Для наглядности разделите процесс на 3–6 работ. Это рекомендация."
            }
            DetachedJoint => {
                "Перетащите общий узел на нужную точку. Все его сегменты должны сходиться."
            }
            BlockName => "Назовите действие глаголом, например «Проверить заявку».",
            BlockOutside => "Верните блок внутрь рамки. Если места мало, увеличьте формат листа.",
            BlockOverlap => "Раздвиньте блоки или уменьшите их размер за правый нижний угол.",
            MissingControl => {
                "Покажите правило или условие. Проведите стрелку к верхней стороне блока."
            }
            MissingOutput => "Покажите результат работы. Начните стрелку с правой стороны блока.",
            IsolatedObject => "Свяжите объект DFD с процессом через поток данных.",
            FlowName => "Укажите название передаваемых данных или объекта, например «Заявка».",
            MissingContinuation => {
                "В свойствах стрелки откройте «Связи с листами». Добавьте продолжение или обозначьте туннель."
            }
            SideMismatch => {
                "Сверьте роль стрелки на двух листах. Переподключите конец к соответствующей стороне."
            }
            FreeEnd => "Перетащите отмеченный конец к блоку, рамке или другой стрелке.",
            BrokenFork => "Соедините ветви так, чтобы у узла был вход и выход.",
            WrongDirection => {
                "Проверьте стороны подключения. Вход слева, управление сверху, механизм снизу, выход справа."
            }
            Diagonal => "Переместите участок линии или восстановите прямоугольный маршрут.",
            BlockCrossing => "Обведите линию вокруг блока. Если прохода нет, раздвиньте блоки.",
            MissingProcess => "Свяжите источник и приёмник данных через процесс DFD.",
        }
    }

    pub fn can_repair(self) -> bool {
        matches!(self, BlockOutside | Diagonal | BlockCrossing)
    }
}

impl Issue {
    /// A named arrow may have its caption at the opposite end of the sheet.
    /// Locate the bad port or segment instead of navigating to the text.
    pub fn location(&self, page: &Page) -> Option<Rect> {
        if self.page != page.id {
            return None;
        }
        let id = self.object?;
        let point = |p: Point| Rect::at(p, 26., 26.);
        if let Some(b) = page.block(id) {
            return match self.rule {
                MissingControl => Some(point(b.rect.at_side(Side::Top, 0.5))),
                MissingOutput => Some(point(b.rect.at_side(Side::Right, 0.5))),
                _ => Some(b.rect),
            };
        }
        let arrow = page.arrow(id)?;
        if let Some(end) = self.end {
            let at = *arrow.ends().get(end)?;
            return Some(point(match at {
                End::Block(..) | End::Border(..) => page.pos(at),
                End::Joint(_, p) | End::Free(p) => p,
            }));
        }
        for pair in page.route(arrow).windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if self.rule == Diagonal && (a.x - b.x).abs() > 0.01 && (a.y - b.y).abs() > 0.01 {
                return Some(point((a + b) * 0.5));
            }
            if self.rule == BlockCrossing
                && let Some(block) = page
                    .blocks
                    .iter()
                    .find(|blk| crosses(a, b, blk.rect.expand(-0.2)))
            {
                let r = block.rect;
                let clamp =
                    |p: Point| Point::new(p.x.clamp(r.x, r.x + r.w), p.y.clamp(r.y, r.y + r.h));
                return Some(point((clamp(a) + clamp(b)) * 0.5));
            }
        }
        None
    }
}

impl Model {
    /// Only perform a geometry correction when the finding is still
    /// current, disappears after the change and causes no new issues.
    /// The caller can record the entire operation as a single undo step.
    pub fn repair(&mut self, issue: &Issue) -> Result<()> {
        ensure!(
            issue.rule.can_repair(),
            "Для этого замечания требуется ручная правка"
        );
        let before = self.page_issues(issue.page);
        ensure!(before.contains(issue), "Замечание уже устранено");
        let id = issue.object.context("Не указан объект")?;
        let original = self.pages.get_mut(&issue.page).context("Нет листа")?;
        let mut next = original.clone();
        match issue.rule {
            BlockOutside => {
                let rect = next.block(id).context("Нет блока")?.rect;
                let area = next.area().expand(-3.);
                ensure!(
                    rect.w <= area.w && rect.h <= area.h,
                    "Для этого блока нужен лист большего формата"
                );
                let placed = rect.inside(area);
                ensure!(
                    !next
                        .blocks
                        .iter()
                        .any(|b| b.id != id && placed.overlaps(b.rect)),
                    "Для блока нет свободного места у границы листа"
                );
                next.place(id, placed);
            }
            Diagonal | BlockCrossing => {
                let a = next
                    .arrows
                    .iter_mut()
                    .find(|a| a.id == id)
                    .context("Нет стрелки")?;
                a.reroute();
            }
            _ => unreachable!(),
        }
        let old = std::mem::replace(original, next);
        let after = self.page_issues(issue.page);
        let mut allowed = std::collections::BTreeMap::new();
        let key = |i: &Issue| (i.rule, i.object, i.end);
        for i in &before {
            *allowed.entry(key(i)).or_insert(0usize) += 1;
        }
        let mut causes_new = |i: &Issue| {
            let count = allowed.entry(key(i)).or_default();
            if *count == 0 {
                return true;
            }
            *count -= 1;
            false
        };
        if after.contains(issue) || after.iter().any(&mut causes_new) {
            self.pages.insert(issue.page, old);
            bail!("Недостаточно места. Раздвиньте блоки или измените маршрут вручную")
        }
        Ok(())
    }
}
