//! Declarative plans produce ordinary editable objects. All IDs, positions,
//! routes and cross-sheet links are assigned here, never by a provider.
use crate::{End, Id, Notation, Page, Point, Project, Rect, Side, decomposition, hierarchy::Port};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const NAME_LIMIT: usize = 120;
const ID_LIMIT: usize = 64;
const MAX_FLOWS: usize = 40;
const MAX_IDEF: usize = 6;
const MAX_DFD: usize = 12;

/// Keep the outer schema an object for tool callers. Constraints involving
/// several properties (e.g. reference resolution) are checked by resolve().
pub fn schema() -> Value {
    let name = json!({"type":"string","minLength":1,"maxLength":NAME_LIMIT,
        "pattern":r"^[^\u0000-\u001F\u007F-\u009F]*[^\s\u0000-\u001F\u007F-\u009F][^\u0000-\u001F\u007F-\u009F]*$","description":"Непустое название без управляющих символов."});
    let id = json!({"type":"string","minLength":1,"maxLength":ID_LIMIT,
        "pattern":r"^[^@\s\u0000-\u001F\u007F-\u009F]+$",
        "description":"Уникальный идентификатор блока внутри плана, например p1."});
    json!({
        "type":"object","additionalProperties":false,
        "required":["notation","title","blocks","flows"],
        "properties":{
            "notation":{"type":"string","enum":["idef0","dfd"]},
            "title":name,
            "blocks":{"type":"array","minItems":1,"maxItems":MAX_DFD,
                "description":"IDEF0 — от 1 до 6 процессов в порядке выполнения. DFD — до 12 объектов, включая хотя бы один процесс.",
                "items":{"type":"object","additionalProperties":false,"required":["id","name"],
                    "properties":{"id":id,"name":name,"kind":{"type":"string",
                        "enum":["process","external","store"],"default":"process"}}}},
            "flows":{"type":"array","maxItems":MAX_FLOWS,
                "description":"DFD связывает блоки по id. В IDEF0 укажите хотя бы один блок на каждую стрелку.",
                "items":{"type":"object","additionalProperties":false,"required":["from","to","name"],
                    "properties":{
                        "from":{"type":"string","minLength":1,"maxLength":ID_LIMIT,
                            "description":"id источника. В IDEF0 также @input, @control или @mechanism."},
                        "to":{"type":"string","minLength":1,"maxLength":ID_LIMIT,
                            "description":"id получателя. В IDEF0 также @output."},
                        "name":name
                    }}}
        }
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan<'a> {
    notation: &'a str,
    title: &'a str,
    #[serde(borrow)]
    blocks: Vec<BlockSpec<'a>>,
    #[serde(borrow)]
    flows: Vec<Flow<'a>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BlockSpec<'a> {
    id: &'a str,
    name: &'a str,
    #[serde(default)]
    kind: Kind,
}

#[derive(Deserialize, Default, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    #[default]
    Process,
    External,
    Store,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Flow<'a> {
    from: &'a str,
    to: &'a str,
    name: &'a str,
}

#[derive(Clone, Copy)]
enum Link {
    Between(usize, usize),
    Boundary(usize, Side),
}

fn check_name(s: &str) -> Result<()> {
    ensure!(
        !s.trim().is_empty() && s.chars().count() <= NAME_LIMIT && !s.chars().any(char::is_control),
        "Введите название от 1 до {NAME_LIMIT} знаков без управляющих символов"
    );
    Ok(())
}

fn resolve(plan: &Plan<'_>) -> Result<(Notation, Vec<Link>)> {
    check_name(plan.title).context("Название модели")?;
    let (notation, limit) = match plan.notation {
        "idef0" => (Notation::Idef0, MAX_IDEF),
        "dfd" => (Notation::Dfd, MAX_DFD),
        _ => bail!("Укажите нотацию idef0 или dfd"),
    };
    ensure!(
        (1..=limit).contains(&plan.blocks.len()),
        "Укажите от 1 до {limit} блоков"
    );
    let mut ids = BTreeMap::new();
    for (i, b) in plan.blocks.iter().enumerate() {
        check_name(b.name).with_context(|| format!("Блок №{}", i + 1))?;
        ensure!(
            (1..=ID_LIMIT).contains(&b.id.chars().count())
                && !b
                    .id
                    .chars()
                    .any(|c| c == '@' || c.is_whitespace() || c.is_control()),
            "Недопустимый id блока №{}",
            i + 1
        );
        ensure!(ids.insert(b.id, i).is_none(), "Повторяется id «{}»", b.id);
        ensure!(
            notation == Notation::Dfd || b.kind == Kind::Process,
            "В IDEF0 допустимы только процессы"
        );
    }
    ensure!(
        plan.blocks.iter().any(|b| b.kind == Kind::Process),
        "Для DFD нужен хотя бы один процесс"
    );
    let mut links = Vec::with_capacity(plan.flows.len());
    for (i, f) in plan.flows.iter().enumerate() {
        check_name(f.name).with_context(|| format!("Поток №{}", i + 1))?;
        links.push(match (ids.get(f.from), ids.get(f.to)) {
            (Some(&a), Some(&b)) => Link::Between(a, b),
            (None, Some(&b)) if notation == Notation::Idef0 => Link::Boundary(
                b,
                match f.from {
                    "@input" => Side::Left,
                    "@control" => Side::Top,
                    "@mechanism" => Side::Bottom,
                    _ => bail!("Недопустимый источник потока №{}", i + 1),
                },
            ),
            (Some(&a), None) if notation == Notation::Idef0 && f.to == "@output" => {
                Link::Boundary(a, Side::Right)
            }
            _ => bail!("Проверьте ссылки from и to у потока №{}", i + 1),
        });
    }
    Ok((notation, links))
}

// Use the editor's staircase for IDEF0. In DFD only the positions may be
// permuted, not the object order (it determines the process numbers).
fn positions(page: &Page, count: usize, links: &[Link]) -> Result<Vec<Rect>> {
    use decomposition::{Layout, Order};
    let area = page.area();
    let large = page.size == "A3";
    let (w, h) = if large { (190., 116.) } else { (144., 80.) };
    if count == 1 {
        return Ok(vec![Rect::at(area.center(), w * 1.3, h * 1.3)]);
    }
    let inner = if large { area.expand(-60.) } else { area };
    let idef = page.notation == Notation::Idef0;
    let mut boxes = if idef {
        Layout::Stairs.boxes(inner, count)?
    } else if count <= 3 {
        let step = inner.w * 0.32;
        (0..count)
            .map(|i| {
                let x = step * (i as f64 - (count - 1) as f64 / 2.);
                Rect::at(area.center() + Point::new(x, 0.), w, h)
            })
            .collect()
    } else {
        Layout::Grid.boxes_in(inner, count, Order::Rows)?
    };
    if large {
        for r in &mut boxes {
            *r = Rect::at(r.center(), w, h);
        }
    }
    if !idef {
        // Prefer neighbours and left-to-right runs. Strict improvements and
        // stable tie order give identical layouts for identical flow lists.
        let score = |slots: &[Rect]| -> f64 {
            links
                .iter()
                .map(|link| {
                    let &Link::Between(i, j) = link else {
                        return 0.;
                    };
                    let d = slots[j].center() - slots[i].center();
                    d.x.abs() + d.y.abs() + (-d.x).max(0.) * 0.2
                })
                .sum()
        };
        let mut best = score(&boxes);
        for _ in 0..count {
            let start = best;
            for i in 0..count {
                for j in i + 1..count {
                    boxes.swap(i, j);
                    let trial = score(&boxes);
                    if trial + 0.01 < best {
                        best = trial;
                    } else {
                        boxes.swap(i, j);
                    }
                }
            }
            if best == start {
                break;
            }
        }
    }
    Ok(boxes)
}

fn add_block(p: &mut Project, page: Id, name: &str, kind: Kind, rect: Rect) -> Result<Id> {
    let (code, fill) = match kind {
        Kind::Process => (1, 0xeaf0ff),
        Kind::External => (1001, 0xe5f5f2),
        Kind::Store => (1002, 0xfff2d9),
    };
    let id = p.add_block_sized(page, rect.center(), name.trim(), code, Some(rect))?;
    let block = p
        .page_mut(page)
        .and_then(|d| d.blocks.last_mut())
        .context("Нет блока")?;
    block.fill = fill;
    block.ink = 0x20324c;
    Ok(id)
}

pub(super) fn boundary(block: Id, side: Side) -> [End; 2] {
    let port = End::Block(block, side, 0.5);
    let border = End::Border(side, 0.5);
    if side == Side::Right {
        [port, border]
    } else {
        [border, port]
    }
}

pub(super) fn facing(notation: Notation, displacement: Point) -> (Side, Side) {
    use Side::*;
    if notation == Notation::Idef0 {
        (Right, Left)
    } else if displacement.y.abs() > displacement.x.abs() {
        if displacement.y < 0. {
            (Top, Bottom)
        } else {
            (Bottom, Top)
        }
    } else if displacement.x < 0. {
        (Left, Right)
    } else {
        (Right, Left)
    }
}

// Sort the sockets on each side by the peer's projection. For an interface,
// place the frame end opposite the final socket to avoid unnecessary bends.
pub(super) fn spread(page: &mut Page) {
    let area = page.area();
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for (index, arrow) in page.arrows.iter().enumerate() {
        let ends = arrow.ends();
        for (end, anchor) in ends.into_iter().enumerate() {
            if let End::Block(id, side, _) = anchor {
                let coordinate = side.fraction(area, page.pos(ends[1 - end]));
                groups
                    .entry((id, side))
                    .or_default()
                    .push((coordinate, index, end));
            }
        }
    }
    for ((id, side), mut group) in groups {
        group.sort_by(|a, b| a.0.total_cmp(&b.0));
        let count = group.len();
        for (slot, (_, index, end)) in group.into_iter().enumerate() {
            let fraction = (slot + 1) as f64 / (count + 1) as f64;
            let port = End::Block(id, side, fraction);
            let offset = side.fraction(area, page.pos(port));
            let arrow = &mut page.arrows[index];
            let mut ends = arrow.ends();
            ends[end] = port;
            if matches!(ends[1 - end], End::Border(..)) {
                ends[1 - end] = End::Border(side, offset);
            }
            [arrow.a, arrow.b] = ends;
            arrow.reroute();
        }
    }
    page.separate_routes();
}

fn build(
    p: &mut Project,
    plan: &Plan<'_>,
    notation: Notation,
    links: &[Link],
    target: Option<Id>,
) -> Result<Id> {
    let root = if let Some(id) = target {
        let d = p.page(id).context("Открытый лист не найден")?;
        ensure!(
            p.model(id).is_some_and(|m| m.root == id) && d.blocks.is_empty() && d.arrows.is_empty(),
            "Для существующей схемы используйте add_block, connect_blocks, decompose_block или update_block. Сначала вызовите inspect_diagram."
        );
        ensure!(
            notation == d.notation,
            "Нотация плана не совпадает с открытым листом. Используйте нотацию из inspect_diagram."
        );
        id
    } else {
        p.add_model(plan.title.trim(), notation)?
    };
    let page = if notation == Notation::Idef0 && plan.blocks.len() > 1 {
        let n = links
            .iter()
            .filter(|e| matches!(e, Link::Boundary(..)))
            .count();
        let context = p.page_mut(root).context("Нет контекстной диаграммы")?;
        if n > 8 || plan.title.chars().count() > 52 {
            context.size = "A3".into();
        }
        let area = context.area();
        let rect = Rect::at(
            area.center(),
            (180. + 14. * n as f64).min(area.w * 0.5),
            (96. + 6. * n as f64).min(area.h * 0.55),
        );
        let child = add_block(p, root, plan.title, Kind::Process, rect)?;
        p.decompose(root, child, notation)?;
        child
    } else {
        root
    };
    let sheet = p.page_mut(page).context("Нет листа")?;
    let count = plan.blocks.len();
    if count > 4
        || (count == 4 && notation == Notation::Idef0)
        || links.len() > 9
        || plan.blocks.iter().any(|b| b.name.chars().count() > 48)
        || plan.flows.iter().any(|f| f.name.chars().count() > 48)
    {
        sheet.size = "A3".into();
    }
    let rects = positions(sheet, count, links)?;
    let mut ids = Vec::with_capacity(count);
    for (spec, rect) in plan.blocks.iter().zip(&rects) {
        ids.push(add_block(p, page, spec.name, spec.kind, *rect)?);
    }
    for (flow, &link) in plan.flows.iter().zip(links) {
        let [a, b] = match link {
            Link::Between(i, j) => {
                let (s, t) = facing(notation, rects[j].center() - rects[i].center());
                [End::Block(ids[i], s, 0.5), End::Block(ids[j], t, 0.5)]
            }
            Link::Boundary(i, side) => boundary(ids[i], side),
        };
        p.connect(page, a, b, flow.name.trim())?;
    }
    let child = p.page_mut(page).context("Нет листа")?;
    spread(child);
    if page != root {
        // Copy each distinct stream via the native crosspoint mechanism.
        // Two arrows with identical names are not interchangeable.
        let mut border = vec![];
        for a in &child.arrows {
            for (end, anchor) in a.ends().into_iter().enumerate() {
                if let End::Border(side, t) = anchor {
                    border.push((side, t, Port::new(page, a.id, end)));
                }
            }
        }
        border.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        for (side, _, port) in border {
            let target = p.continue_arrow(port)?;
            let arrow = p
                .page_mut(root)
                .and_then(|d| d.arrows.iter_mut().find(|a| a.id == target.arrow))
                .context("Не найдено продолжение стрелки")?;
            [arrow.a, arrow.b] = boundary(page, side);
        }
        spread(p.page_mut(root).context("Нет контекстной диаграммы")?);
    }
    Ok(root)
}

/// Make model creation atomic even for a legacy project that needs schema
/// expansion. Modelling issues stay editable and belong to Model::issues().
pub fn apply(project: &mut Project, value: &Value) -> Result<Id> {
    apply_at(project, value, None)
}

pub(super) fn apply_at(project: &mut Project, value: &Value, target: Option<Id>) -> Result<Id> {
    // Serde also supports positional structs in arrays. Accept only the
    // object form advertised to tools, before allocating typed vectors.
    for (key, limit) in [("blocks", MAX_DFD), ("flows", MAX_FLOWS)] {
        let items = value
            .get(key)
            .and_then(Value::as_array)
            .with_context(|| format!("Укажите массив {key}"))?;
        ensure!(
            items.len() <= limit,
            "В {key} допустимо до {limit} элементов"
        );
        ensure!(
            items
                .iter()
                .all(|v| v.is_object() && v.get("kind").is_none_or(Value::is_string)),
            "Проверьте формат объектов в {key}"
        );
    }
    let plan = Plan::deserialize(value)
        .context("Неверный формат плана. Проверьте имена полей и типы значений")?;
    let (notation, links) = resolve(&plan)?;
    let mut next = project.clone();
    let root = build(&mut next, &plan, notation, &links, target)?;
    let model = next.model(root).context("Нет созданной модели")?;
    model.ensure_consistent()?;
    use crate::validate::Rule::*;
    if let Some(issue) = model.issues().into_iter().find(|issue| {
        matches!(
            issue.rule,
            BlockOverlap
                | BlockOutside
                | WrongDirection
                | FreeEnd
                | SideMismatch
                | MissingContinuation
                | Corner
                | BlockCrossing
                | Diagonal
        )
    }) {
        bail!("Не удалось построить диаграмму. {}", issue.message);
    }
    for page in model.pages.values() {
        let area = page.area();
        let paths = page.arrow_geometry();
        for (i, g) in paths.iter().enumerate() {
            ensure!(
                g.points.len() >= 2 && g.points.iter().all(|p| area.contains(*p)),
                "Поток не помещается на листе"
            );
            ensure!(
                g.label.valid()
                    && area.contains(g.label.min())
                    && area.contains(g.label.max())
                    && !page.blocks.iter().any(|b| g.label.overlaps(b.rect))
                    && !paths[i + 1..]
                        .iter()
                        .any(|other| g.label.overlaps(other.label)),
                "Подписи не помещаются на листе. Сократите названия потоков"
            );
        }
    }
    *project = next;
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{hierarchy::Interfaces, validate::Rule};

    #[test]
    fn live_plan_populates_existing_context_and_preserves_its_identity() {
        let mut p = Project::empty();
        let root = p.add_model("Тест", Notation::Idef0).unwrap();
        let inspection = crate::assistant::inspect_open(&p, root, &json!({})).unwrap();
        assert!(inspection["issues"][0]["advice"].is_string());
        assert_eq!(apply_at(&mut p, &order(), Some(root)).unwrap(), root);
        assert_eq!(p.models.len(), 1);
        assert_eq!(p.models[0].name, "Тест");
        let context = p.page(root).unwrap();
        assert_eq!(context.blocks.len(), 1);
        assert_eq!(p.page(context.blocks[0].id).unwrap().blocks.len(), 3);
        assert!(apply_at(&mut p, &order(), Some(root)).is_err());
    }

    fn order() -> Value {
        json!({
            "notation":"idef0","title":"Обработать заказ",
            "blocks":[
                {"id":"a","name":"Принять заказ"},
                {"id":"b","name":"Собрать заказ"},
                {"id":"c","name":"Выдать заказ","kind":"process"}
            ],
            "flows":[
                {"from":"@input","to":"a","name":"Заказ"},
                {"from":"@control","to":"c","name":"Регламент"},
                {"from":"@control","to":"a","name":"Регламент"},
                {"from":"@control","to":"b","name":"Спецификация"},
                {"from":"a","to":"b","name":"Заявка"},
                {"from":"b","to":"c","name":"Посылка"},
                {"from":"c","to":"@output","name":"Готовый заказ"}
            ]
        })
    }

    fn check_order(p: &Project, root: Id) {
        let model = p.model(root).unwrap();
        assert!(model.issues().is_empty(), "{:?}", model.issues());
        let tree = model.tree();
        assert_eq!(tree[0].code, "A-0");
        assert_eq!(tree[1].code, "A0");
        let context = p.page(root).unwrap();
        assert_eq!(context.blocks.len(), 1);
        assert_eq!(context.blocks[0].name, "Обработать заказ");
        assert_eq!(context.arrows.len(), 5);
        let child = p.page(context.blocks[0].id).unwrap();
        assert_eq!(child.blocks.len(), 3);
        assert_eq!(child.arrows.len(), 7);
        let interfaces = Interfaces::new(model);
        for a in &context.arrows {
            let index = usize::from(a.a.block().is_none());
            let peer = interfaces
                .state(Port::new(root, a.id, index))
                .paired()
                .unwrap();
            assert_eq!(peer.page, child.id);
            let link = child.arrow(peer.arrow).unwrap();
            assert_eq!(link.stream, a.stream);
            assert_eq!(link.name, a.name);
            assert_eq!(a.ends()[index].side(), link.ends()[peer.end].side());
        }
        for page in [context, child] {
            let paths = page.arrow_geometry();
            for path in &paths {
                assert!(!paths.iter().any(|other| {
                    other
                        .points
                        .windows(2)
                        .any(|seg| crate::routing::crosses(seg[0], seg[1], path.label))
                }));
            }
        }
    }

    #[test]
    fn context_links_survive_rsf_even_with_equal_control_labels() {
        let mut p = Project::empty();
        let root = apply(&mut p, &order()).unwrap();
        check_order(&p, root);
        let copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        check_order(&copy, root);
    }

    #[test]
    fn single_function_needs_no_child_and_keeps_its_mechanism() {
        let mut p = Project::empty();
        let plan = json!({"notation":"idef0","title":"Пример",
            "blocks":[{"id":"p","name":"Проверить документ"}],
            "flows":[{"from":"@mechanism","to":"p","name":"Специалист"}]});
        let root = apply(&mut p, &plan).unwrap();
        let m = p.model(root).unwrap();
        assert_eq!(m.pages.len(), 1);
        let a = &m.pages[&root].arrows[0];
        assert!(matches!(a.a, End::Border(Side::Bottom, _)));
        assert!(matches!(a.b, End::Block(_, Side::Bottom, _)));
        assert!(m.issues().iter().any(|i| i.rule == Rule::MissingControl));
    }

    #[test]
    fn dfd_adds_editable_objects_without_changing_the_open_model() {
        let plan = json!({"notation":"dfd","title":"Поддержка",
            "blocks":[{"id":"p","name":"Принять заявку"},
                {"id":"u","name":"Клиент","kind":"external"},
                {"id":"s","name":"Журнал заявок","kind":"store"}],
            "flows":[{"from":"u","to":"p","name":"Запрос"},
                {"from":"p","to":"s","name":"Карточка заявки"}]});
        let mut p = Project::demo();
        let before = p.models[0].clone();
        let root = apply(&mut p, &plan).unwrap();
        assert_eq!(p.models.len(), 2);
        assert_eq!(p.models[0], before);
        assert!(p.model(root).unwrap().issues().is_empty());
        let page = p.page_mut(root).unwrap();
        assert_eq!(
            page.blocks.iter().map(|b| b.kind).collect::<Vec<_>>(),
            [1, 1001, 1002]
        );
        let original = page.route(&page.arrows[0]);
        let b = &page.blocks[0];
        page.place(b.id, b.rect.moved(Point::new(0., 70.)));
        assert_ne!(original, page.route(&page.arrows[0]));
        let copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        assert_eq!(copy.page(root).unwrap().blocks[2].kind, 1002);
    }

    #[test]
    fn largest_layouts_retain_block_order_and_fit_one_sheet() {
        for (notation, count) in [("idef0", MAX_IDEF), ("dfd", MAX_DFD)] {
            let blocks = (0..count)
                .map(|i| json!({"id":format!("p{i}"),"name":format!("Выполнить этап {i}")}))
                .collect::<Vec<_>>();
            let flows = (1..count)
                .map(|i| json!({"from":format!("p{}",i-1),"to":format!("p{i}"),"name":format!("Данные {i}")}))
                .collect::<Vec<_>>();
            let mut plan =
                json!({"title":"Этапы","notation":notation,"blocks":blocks,"flows":flows});
            let mut draft = Project::empty();
            let root = apply(&mut draft, &plan).unwrap();
            let sheet = draft
                .model(root)
                .unwrap()
                .pages
                .values()
                .find(|page| page.blocks.len() == count)
                .unwrap();
            assert_eq!(sheet.panels(), 1);
            for (i, block) in sheet.blocks.iter().enumerate() {
                assert_eq!(block.name, format!("Выполнить этап {i}"));
            }
            plan["blocks"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"extra","name":"Другой блок"}));
            assert!(apply(&mut Project::empty(), &plan).is_err());
        }
    }

    #[test]
    fn rejects_invalid_plans_without_consuming_project_ids() {
        let mut p = Project::demo();
        let before = p.clone();
        let mut bad = order();
        for (path, bad_value) in [
            ("/notation", json!("dfds")),
            ("/notation", json!("dfd")),
            ("/blocks/1/id", json!("a")),
            ("/blocks/1", json!(["b", "Собрать заказ", "process"])),
            ("/blocks/2/kind", json!({"process":null})),
            ("/blocks/1/id", json!("@output")),
            ("/blocks/2/kind", json!("store")),
            ("/blocks/2/name", json!(" ")),
            ("/title", json!("x".repeat(NAME_LIMIT + 1))),
            ("/flows/0/from", json!("unknown")),
            ("/flows/0/from", json!("@output")),
            ("/flows/0/to", json!("@output")),
            ("/flows/6/to", json!("@control")),
            ("/flows/1/name", json!("x\0y")),
            (
                "/flows",
                Value::Array(vec![order()["flows"][0].clone(); MAX_FLOWS + 1]),
            ),
        ] {
            *bad.pointer_mut(path).unwrap() = bad_value;
            assert!(apply(&mut p, &bad).is_err(), "{path}");
            bad = order();
        }
        bad["blocks"][0]["rect"] = json!([0, 0, 1, 1]);
        assert!(apply(&mut p, &bad).is_err());
        assert_eq!(p.models, before.models);
        assert_eq!(
            (p.next_id, p.next_cross),
            (before.next_id, before.next_cross)
        );
        assert_eq!(p.model_tree(), before.model_tree());
        assert_eq!(schema()["type"], "object");
    }
}
