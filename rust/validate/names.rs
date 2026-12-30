use super::{Rule, Rule::*, russian};
use crate::{Arrow, Block, End, Notation, Side};

pub(super) fn normalized(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub(super) fn block(b: &Block) -> Option<(Rule, String)> {
    let name = b.name.trim();
    if b.process() {
        let tip = russian::action(name)?;
        return Some((ActionName, format!("«{name}» · {tip}")));
    }
    let (kind, example) = match b.kind {
        1001 => ("Внешняя сущность", "Клиент"),
        1002 => ("Хранилище", "Журнал заявок"),
        _ => return None,
    };
    russian::object(name)?;
    Some((
        ObjectName,
        format!("{kind} «{name}» · используйте существительное, например «{example}»"),
    ))
}

/// For an internal control/feedback link, explain its role at the receiving
/// end. The right edge of the source alone cannot distinguish the roles.
pub(super) fn question(a: &Arrow, notation: Notation) -> &'static str {
    if notation != Notation::Idef0 {
        return "Поток · какие данные передаются? Например, «Заявка»";
    }
    let side = match a.b {
        End::Block(_, side, _) => Some(side),
        _ => a.a.side().or_else(|| a.b.side()),
    };
    match side {
        Some(Side::Top) => "Управление · на основании чего? Например, «Регламент»",
        Some(Side::Bottom) => {
            "Механизм · кто выполняет работу и с помощью чего? Например, «Оператор» или «Сканер»"
        }
        Some(Side::Left) => "Вход · что обрабатывают? Например, «Заявка»",
        Some(Side::Right) => "Выход · что получено? Например, «Отчёт»",
        None => "Что передаётся по стрелке? Например, «Заявка»",
    }
}

pub(super) fn flow(a: &Arrow, notation: Notation) -> Option<(Rule, String)> {
    let name = a.name.trim();
    if notation == Notation::Idef0
        && matches!(
            normalized(name).as_str(),
            "вход"
                | "выход"
                | "управление"
                | "механизм"
                | "функция"
                | "вызов"
                | "input"
                | "output"
                | "control"
                | "mechanism"
                | "function"
                | "call"
        )
    {
        return Some((
            GenericLabel,
            format!("«{name}» обозначает роль. {}", question(a, notation)),
        ));
    }
    let tip = russian::object(name)?;
    Some((
        FlowForm,
        format!("«{name}» · {tip}. {}", question(a, notation)),
    ))
}
