//! Small, editable starter projects. They use the ordinary model, catalog,
//! formula and report APIs, just like a project created in the editor.
mod library;
mod sheet;
pub use library::{Entry, Library};
pub use sheet::Sheet;

use crate::{
    End, Id, Notation, Point, Project,
    Side::{self, *},
    chart::{Chart, Kind, Source},
    formula::Target,
};
use anyhow::Result;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Example {
    Order,
    Helpdesk,
    Team,
    Cost,
}

impl Example {
    pub const ALL: [Self; 4] = [Self::Order, Self::Helpdesk, Self::Team, Self::Cost];
    pub fn title(self) -> &'static str {
        match self {
            Self::Order => "Обработка заказа",
            Self::Helpdesk => "Служба поддержки",
            Self::Team => "Матрица ролей",
            Self::Cost => "Стоимость тиража",
        }
    }
    pub fn build(self) -> Result<Project> {
        let mut p = match self {
            Self::Order => order()?,
            Self::Helpdesk => helpdesk()?,
            Self::Team => team()?,
            Self::Cost => cost()?,
        };
        p.materialize()?;
        Ok(p)
    }
}
fn center(p: &Project) -> Id {
    let m = &p.models[0];
    m.pages[&m.root].blocks[0].id
}
fn steps(p: &Project) -> Vec<Id> {
    p.page(center(p))
        .unwrap()
        .blocks
        .iter()
        .map(|b| b.id)
        .collect()
}
fn report(p: &mut Project, q: Id, name: &str) -> Result<()> {
    let template = p.standard_report(q)?;
    p.add_report(-1, name, &template)?;
    Ok(())
}
fn order() -> Result<Project> {
    let mut p = Project::demo();
    p.models[0].description="Заказ проходит приёмку, сборку и выдачу. Владельцы этапов указаны в классификаторе «Исполнители», документы привязаны к потокам.".into();
    let roles = p.add_catalog("Исполнители")?;
    let docs = p.add_catalog("Документы")?;
    let contact = p.add_column(roles, "Внутренний номер", "Text", -1)?;
    let process = center(&p);
    for (i, name) in ["Оператор", "Комплектовщик", "Курьер"].iter().enumerate()
    {
        let id = p.add_item(roles, -1, name)?;
        p.db.set_cell(id, contact, &format!("10{}", i + 1))?;
        p.page_mut(process).unwrap().blocks[i].owner = id;
    }
    let streams = p.models[0]
        .pages
        .values()
        .flat_map(|d| &d.arrows)
        .map(|a| (a.stream, a.name.clone()))
        .collect::<std::collections::BTreeMap<_, _>>();
    for (name, doc) in [
        ("Заказ", "Заказ клиента"),
        ("Регламент", "Порядок обработки заказа"),
        ("Заявка", "Заявка на сборку"),
        ("Посылка", "Упаковочный лист"),
        ("Готовый заказ", "Накладная"),
    ] {
        let item = p.add_item(docs, -1, doc)?;
        for (&id, _) in streams.iter().filter(|(_, title)| *title == name) {
            p.set_stream_items(id, &[(item, String::new())], false)?;
        }
    }
    let q = p.models[0].qualifier;
    report(&mut p, q, "Этапы обработки заказа")?;
    Ok(p)
}

fn helpdesk() -> Result<Project> {
    let mut p = Project::new("Обработать обращение", Notation::Dfd);
    let m = &mut p.models[0];
    m.project = Example::Helpdesk.title().into();
    m.author = "Tamus".into();
    m.description="Клиент отправляет вопрос, оператор регистрирует его и передаёт специалисту. Ход работы сохраняется в журнале.".into();
    let root = m.root;
    let mut add = |name, kind, x, y| p.add_block(root, Point::new(x, y), name, kind);
    let customer = add("Клиент", 1001, 106., 216.)?;
    let register = add("Принять обращение", 1, 383., 104.)?;
    let log = add("Журнал заявок", 1002, 678., 104.)?;
    let solve = add("Подготовить ответ", 1, 383., 334.)?;
    let kb = add("База знаний", 1002, 678., 334.)?;
    for (b, color) in p
        .page_mut(root)
        .unwrap()
        .blocks
        .iter_mut()
        .zip([0xe5f5f2, 0xeaf0ff, 0xfff2d9, 0xeaf0ff, 0xfff2d9])
    {
        b.fill = color;
        b.ink = 0x20324c;
    }
    let pin = |b, s: Side| End::Block(b, s, 0.5);
    for (a, b, name) in [
        (pin(customer, Top), pin(register, Left), "Вопрос"),
        (pin(register, Right), pin(log, Left), "Карточка заявки"),
        (
            pin(register, Bottom),
            pin(solve, Top),
            "Зарегистрированный запрос",
        ),
        (pin(solve, Left), pin(customer, Bottom), "Ответ"),
        (pin(kb, Left), pin(solve, Right), "Инструкция"),
        (
            End::Block(solve, Top, 0.82),
            pin(log, Bottom),
            "Статус решения",
        ),
    ] {
        p.connect(root, a, b, name)?;
    }
    let group = p.add_catalog("Команда")?;
    for (i, n) in [(1, "Оператор"), (3, "Специалист")] {
        let id = p.add_item(group, -1, n)?;
        p.page_mut(root).unwrap().blocks[i].owner = id;
    }
    Ok(p)
}

fn process(example: Example, context: &str, names: [&str; 3], flows: [&str; 6]) -> Result<Project> {
    let mut p = Project::demo();
    let root = p.models[0].root;
    p.rename_model_entry(root, context)?;
    let first = center(&p);
    let m = &mut p.models[0];
    m.project = example.title().into();
    m.used_at.clear();
    m.pages.get_mut(&root).unwrap().blocks[0].name = context.into();
    for (block, name) in m
        .pages
        .get_mut(&first)
        .unwrap()
        .blocks
        .iter_mut()
        .zip(names)
    {
        block.name = name.into();
    }
    let src = [
        "Заказ",
        "Регламент",
        "Сотрудник",
        "Готовый заказ",
        "Заявка",
        "Посылка",
    ];
    for d in m.pages.values_mut() {
        for a in &mut d.arrows {
            if let Some(i) = src.iter().position(|v| *v == a.name) {
                a.name = flows[i].into();
            }
        }
    }
    p.materialize()?;
    Ok(p)
}

fn team() -> Result<Project> {
    let mut p = process(
        Example::Team,
        "Выпустить продукт",
        ["Подготовить план", "Проверить сборку", "Опубликовать релиз"],
        [
            "Требования",
            "План качества",
            "Команда",
            "Продукт",
            "План",
            "Готовая сборка",
        ],
    )?;
    p.models[0].description="В матрице RACI назначьте исполнителя (R) и ответственного за результат (A). Отметьте, с кем свериться (C) и кому сообщить об итоге (I).".into();
    let q = p.models[0].qualifier;
    let roles = p.add_catalog("Роли")?;
    let title = "Распределение ролей · RACI";
    let attr = p.add_column(q, title, "ElementList", roles)?;
    p.db.configure_matrix(attr, title, &["R", "A", "C", "I"].map(str::to_owned))?;
    let mut ids = Vec::new();
    for role in ["Руководитель", "Аналитик", "Тестировщик", "Инженер"]
    {
        ids.push(p.add_item(roles, -1, role)?);
    }
    let page = center(&p);
    let levels = [
        ["A", "R", "C", "I"],
        ["A", "C", "R", "C"],
        ["A", "I", "C", "R"],
    ];
    for (i, (task, row)) in steps(&p).into_iter().zip(levels).enumerate() {
        let responsible = ids[i + 1];
        p.page_mut(page).unwrap().blocks[i].owner = responsible;
        for (&role, key) in ids.iter().zip(row) {
            p.db.link(attr, task, role, Some(key))?;
        }
    }
    p.page_mut(p.models[0].root).unwrap().blocks[0].owner = ids[0];
    p.db.link(attr, page, ids[0], Some("A"))?;
    p.db.link(attr, page, ids[3], Some("R"))?;
    report(&mut p, q, "Этапы выпуска продукта")?;
    Ok(p)
}

fn cost() -> Result<Project> {
    let mut p = process(
        Example::Cost,
        "Изготовить тираж",
        ["Сверстать макет", "Напечатать тираж", "Упаковать тираж"],
        [
            "Материалы",
            "Техзадание",
            "Оборудование",
            "Готовый тираж",
            "Макет",
            "Оттиски",
        ],
    )?;
    p.models[0].description="Стоимость этапа равна количеству часов, умноженному на ставку. Измените ставку в смете и сравните диаграммы затрат.".into();
    let q = p.add_catalog("Смета")?;
    let title = p.db.qualifier(q).unwrap().id("ATTRIBUTE_FOR_NAME");
    let time = p.add_column(q, "Часы", "Double", -1)?;
    let hourly = p.add_column(q, "Ставка", "Double", -1)?;
    let amount = p.add_column(q, "Стоимость", "Double", -1)?;
    let task = p.add_column(q, "Этап", "OtherElement", p.models[0].qualifier)?;
    for (block, (line, t, h)) in steps(&p).into_iter().zip([
        ("Вёрстка", "3", "1200"),
        ("Печать", "6", "1500"),
        ("Упаковка", "2", "800"),
    ]) {
        let id = p.add_item(q, -1, line)?;
        p.db.set_cell(id, time, t)?;
        p.db.set_cell(id, hourly, h)?;
        p.db.set_cell(id, task, &format!("#{block}"))?;
    }
    p.set_formula(
        Target::Column {
            qualifier: q,
            attribute: amount,
        },
        "[Часы]*[Ставка]",
        true,
    )?;
    let mut c = Chart::new(Kind::Bar, Source::new(&p.db, q)?, title, vec![amount]);
    c.y_label = "Стоимость, руб.".into();
    c.x_label = "Этап".into();
    p.add_chart("Затраты по этапам", &c)?;
    c.kind = Kind::Pie;
    p.add_chart("Доли затрат", &c)?;
    report(&mut p, q, "Смета на изготовление тиража")?;
    Ok(p)
}
