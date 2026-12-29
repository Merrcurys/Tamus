use super::{
    Rule,
    Rule::*,
    flows::{Flows, Ports},
    names,
};
use crate::{Arrow, Id, Model, Notation, Page, Side};
use std::collections::BTreeSet;

pub(super) fn check(
    model: &Model,
    d: &Page,
    flows: &Flows<'_>,
    mut add: impl FnMut(Rule, Option<Id>, &str),
) {
    let mut actions = BTreeSet::new();
    let idef = d.notation == Notation::Idef0;
    let dfd = d.notation == Notation::Dfd;
    let empty = Ports::default();
    for (i, b) in d.blocks.iter().enumerate() {
        let id = Some(b.id);
        let linked_role = d.notation == Notation::Dfds
            && b.dfds_role()
            && d.block(b.owner).is_some_and(|p| p.process());
        let incompatible =
            (idef && !b.process()) || (dfd && !b.process() && !matches!(b.kind, 1001 | 1002));
        if incompatible {
            add(
                NotationObject,
                id,
                &format!(
                    "Тип блока «{}» не входит в нотацию {}",
                    b.name,
                    d.notation.title()
                ),
            );
        }
        if model.role_title(b).trim().is_empty() {
            let msg = match b.kind {
                1001 => "Назовите внешнюю сущность, например «Клиент»",
                1002 => "Назовите хранилище, например «Журнал заявок»",
                1003 => "Не задано название роли",
                _ => "Не задано название блока",
            };
            add(BlockName, id, msg);
        } else if (idef || dfd) && !incompatible {
            if b.process() && !actions.insert(names::normalized(&b.name)) {
                add(
                    DuplicateAction,
                    id,
                    &format!("Название действия «{}» повторяется на листе", b.name),
                );
            }
            if let Some((rule, msg)) = names::block(b) {
                add(rule, id, &msg);
            }
        }
        if !d.area().contains(b.rect.min()) || !d.area().contains(b.rect.max()) {
            add(BlockOutside, id, "Блок выходит за границы листа");
        }
        if d.blocks[i + 1..]
            .iter()
            .any(|other| b.rect.overlaps(other.rect))
        {
            add(
                BlockOverlap,
                id,
                &format!("Блок «{}» перекрывает другой блок", b.name),
            );
        }
        if incompatible {
            continue;
        }

        let ports = flows.ports.get(&b.id).unwrap_or(&empty);
        if idef {
            let receives = |side| ports.inputs.iter().any(|a| a.b.side() == Some(side));
            if !receives(Side::Top) {
                add(
                    MissingControl,
                    id,
                    &format!("Нет управления у блока «{}»", b.name),
                );
            }
            if !ports
                .outputs
                .iter()
                .any(|a| a.a.side() == Some(Side::Right))
            {
                add(
                    MissingOutput,
                    id,
                    &format!("Нет выхода у блока «{}»", b.name),
                );
            }
            if !receives(Side::Left) {
                add(
                    ReviewInput,
                    id,
                    &format!(
                        "«{}» без отдельного входа. Проверьте совмещение с управлением",
                        b.name
                    ),
                );
            }
        } else if !linked_role && ports.inputs.is_empty() && ports.outputs.is_empty() {
            let msg = if b.dfds_role() {
                "Роль DFDS без процесса и стрелок"
            } else if b.process() {
                "Изолированный процесс DFD. Добавьте входящий и исходящий потоки"
            } else {
                "Изолированный объект DFD"
            };
            add(IsolatedObject, id, msg);
        } else if dfd && b.process() {
            if ports.inputs.is_empty() {
                add(
                    DfdInput,
                    id,
                    &format!("Процесс «{}» выдаёт данные без входящего потока", b.name),
                );
            } else if ports.outputs.is_empty() {
                add(
                    DfdOutput,
                    id,
                    &format!("Процесс «{}» получает данные без исходящего потока", b.name),
                );
            } else if !ports.inputs.iter().any(|a| flows.returns.contains(&a.id)) {
                let titles = |arrows: &[&Arrow]| {
                    arrows
                        .iter()
                        .map(|a| names::normalized(&a.name))
                        .collect::<BTreeSet<_>>()
                };
                let before = titles(&ports.inputs);
                if !before.contains("") && before == titles(&ports.outputs) {
                    add(
                        DfdSameData,
                        id,
                        &format!(
                            "У «{}» совпадают названия входов и выходов. Что изменилось?",
                            b.name
                        ),
                    );
                }
            }
        }
    }
}
