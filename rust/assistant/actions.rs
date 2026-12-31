//! Typed, local editing operations shared by MCP and the three model APIs.
//! Arguments never contain paths, code, database statements or credentials.
use crate::{
    End, Id, Notation, Page, Project, Rect, Side, dates,
    decomposition::{Layout, Order},
    hierarchy::{Interfaces, Port, free_slot},
    model::{Font, Reader, STATUSES},
};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

pub struct Function {
    pub name: &'static str,
    pub description: &'static str,
    pub parameters: Value,
    pub read_only: bool,
}

fn object(required: &[&str], properties: Value) -> Value {
    json!({"type":"object","additionalProperties":false,"required":required,"properties":properties})
}

pub fn functions() -> Vec<Function> {
    let id = json!({"type":"integer","minimum":0});
    let text = json!({"type":"string","maxLength":160});
    let color = json!({"type":"string","pattern":"^#[0-9A-Fa-f]{6}$"});
    let font = object(
        &[],
        json!({
            "name":{"type":"string","maxLength":80},
            "size":{"type":"integer","minimum":4,"maximum":240},
            "bold":{"type":"boolean"},"italic":{"type":"boolean"}
        }),
    );
    let date = json!({"type":"string","description":"YYYY-MM-DD or DD.MM.YYYY"});
    let reader = object(&["name", "date"], json!({"name":text,"date":date}));
    let mut block = json!({
        "page":id,"block":id,"name":text,"fill":color,"ink":color,"font":font,
        "x":{"type":"number"},"y":{"type":"number"},
        "width":{"type":"number","minimum":36},"height":{"type":"number","minimum":24}
    });
    let update = object(&["page", "block"], block.clone());
    block.as_object_mut().unwrap().remove("block");
    block["kind"] = json!({"type":"string","enum":["process","external","store"]});
    let make = |name, description, parameters| Function {
        name,
        description,
        parameters,
        read_only: false,
    };
    vec![
        Function {
            name: "inspect_diagram",
            description: "List model and sheet IDs. Inspect one sheet (default current) with live block, arrow, style and title block data. Inspect before editing. Use offset to read more objects.",
            parameters: object(
                &[],
                json!({"page":id,"offset":{"type":"integer","minimum":0}}),
            ),
            read_only: true,
        },
        make(
            "create_diagram",
            "Build a new editable IDEF0 or Gane–Sarson DFD model. Use an action for each process, nouns for data. Returns real IDs for further edits.",
            super::plan::schema(),
        ),
        make(
            "update_sheet",
            "Edit frame, size and readers on one sheet. Omitted values remain unchanged. readers replaces the local list. An empty list inherits project readers. model_title, model_author, description, prefix, project and used_at apply to the whole model.",
            object(
                &["page"],
                json!({
                    "page":id,"size":{"type":"string","pattern":"^A[34](x([2-9]|10))?$"},
                    "status":{"type":"string","enum":["in_progress","draft","recommended","published","custom"]},
                    "custom_status":text,"author":text,"model_author":text,"project":text,"used_at":text,
                    "model_title":text,"description":{"type":"string","maxLength":4096},"prefix":{"type":"string","maxLength":4},
                    "created":date,"revised":date,
                    "readers":{"type":"array","maxItems":100,"items":reader}
                }),
            ),
        ),
        make(
            "update_block",
            "Rename, move, resize or restyle a block. x and y are top left in sheet units. fill and ink are #RRGGBB. Routes follow the block.",
            update,
        ),
        make(
            "add_block",
            "Place an additional block in free space on a sheet. Specify top left x,y. IDEF0 context only supports one block.",
            object(&["page", "name", "x", "y"], block),
        ),
        make(
            "update_arrow",
            "Edit an arrow's label, line width, color, pattern, font or attach a free end. Shared flow names update other linked segments. Omitted properties are preserved.",
            object(
                &["page", "arrow"],
                json!({
                    "page":id,"arrow":id,"name":text,"color":color,"font":font,
                    "width":{"type":"number","minimum":0.1,"maximum":50},
                    "line":{"type":"string","enum":["solid","dashed","dotted","dash_dot"]},
                    "from_block":id,"to_block":id,"show_label":{"type":"boolean"},"transparent":{"type":"boolean"},"leader":{"type":"boolean"}
                }),
            ),
        ),
        make(
            "connect_blocks",
            "Connect two blocks, or one IDEF0 block to the sheet boundary. input/control/mechanism require to_block, output requires from_block. On a child IDEF0 sheet never add boundary controls. Reuse the inherited arrow via update_arrow with to_block. Returns an arrow ID.",
            object(
                &["page", "name"],
                json!({
                    "page":id,"from_block":id,"to_block":id,"name":text,"boundary":{"type":"string","enum":["input","control","mechanism","output"]}
                }),
            ),
        ),
        make(
            "branch_control",
            "Fix missing IDEF0 controls by branching one existing top boundary arrow inside the sheet to the top of additional processes. Use the local arrow ID in sheet.controls and block IDs in to_blocks. Preserves the original target, parent link and layout.",
            object(
                &["page", "arrow", "to_blocks"],
                json!({
                    "page":id,"arrow":id,"to_blocks":{"type":"array","items":id,"minItems":1,"maxItems":64,"uniqueItems":true}
                }),
            ),
        ),
        make(
            "decompose_block",
            "Create a linked child sheet under a leaf process. Specify 2–6 IDEF0 actions or 2–12 DFD processes. Optional transitions names consecutive flows in order. Controls are inherited one-to-one and distributed in order. Other parent arrows go to the first/last child. Override targets by 1-based position in interfaces.",
            object(
                &["page", "block", "names"],
                json!({
                    "page":id,"block":id,"notation":{"type":"string","enum":["idef0","dfd"]},
                    "layout":{"type":"string","enum":["stairs","grid"]},
                    "names":{"type":"array","minItems":2,"maxItems":12,"items":text},
                    "transitions":{"type":"array","maxItems":11,"items":text},
                    "interfaces":{"type":"array","maxItems":80,"items":object(&["arrow","position"],json!({"arrow":id,"position":{"type":"integer","minimum":1,"maximum":12}}))}
                }),
            ),
        ),
    ]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FontChange {
    name: Option<String>,
    size: Option<i32>,
    bold: Option<bool>,
    italic: Option<bool>,
}

fn text(s: &str, limit: usize, required: bool) -> Result<String> {
    ensure!(
        !s.chars().any(char::is_control)
            && s.chars().count() <= limit
            && (!required || !s.trim().is_empty()),
        "Проверьте название или текст в рамке. Допустимо до {limit} знаков без переноса строки."
    );
    Ok(s.trim().to_owned())
}

fn paint(s: &str) -> Result<u32> {
    ensure!(
        s.len() == 7 && s.starts_with('#') && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit),
        "Укажите цвет в виде #RRGGBB."
    );
    Ok(u32::from_str_radix(&s[1..], 16)?)
}

fn apply_font(f: &mut Font, change: FontChange) -> Result<()> {
    if let Some(name) = change.name {
        f.name = text(&name, 80, true)?;
    }
    if let Some(size) = change.size {
        ensure!((4..=240).contains(&size), "Размер шрифта от 4 до 240 пт");
        f.size = size;
    }
    for (flag, mask) in [(change.bold, 1), (change.italic, 2)] {
        if let Some(enable) = flag {
            f.style = if enable {
                f.style | mask
            } else {
                f.style & !mask
            };
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReaderEntry {
    name: String,
    date: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SheetChange {
    page: Id,
    size: Option<String>,
    status: Option<String>,
    custom_status: Option<String>,
    author: Option<String>,
    model_author: Option<String>,
    model_title: Option<String>,
    description: Option<String>,
    prefix: Option<String>,
    project: Option<String>,
    used_at: Option<String>,
    created: Option<String>,
    revised: Option<String>,
    readers: Option<Vec<ReaderEntry>>,
}

const STATUSES_API: [&str; 5] = ["in_progress", "draft", "recommended", "published", "custom"];

fn sheet(p: &mut Project, args: SheetChange) -> Result<Id> {
    if let Some(title) = args.model_title {
        let root = p.model(args.page).context("Лист не найден")?.root;
        p.rename_model_entry(root, &text(&title, 160, true)?)?;
    }
    let model = p.model_mut(args.page).context("Лист не найден")?;
    if let Some(prefix) = args.prefix {
        model.letter = text(&prefix, 4, true)?;
    }
    if let Some(description) = args.description {
        ensure!(
            description.chars().count() <= 4096
                && description
                    .chars()
                    .all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t')),
            "Введите описание до 4096 знаков"
        );
        model.description = description;
    }
    let d = model.pages.get_mut(&args.page).context("Лист не найден")?;
    for (dest, change) in [
        (&mut d.author, args.author),
        (&mut model.author, args.model_author),
        (&mut model.project, args.project),
        (&mut model.used_at, args.used_at),
    ] {
        if let Some(name) = change {
            *dest = text(&name, 160, false)?;
        }
    }
    if let Some(size) = args.size {
        ensure!(crate::paper::valid(&size), "Выберите формат от A4 до A3x10");
        if size != d.size {
            d.resize_paper(&size);
        }
    }
    if let Some(status) = args.status {
        d.status = STATUSES_API
            .iter()
            .position(|&s| s == status)
            .context("Неизвестный статус листа")? as i32;
    }
    if let Some(label) = args.custom_status {
        d.other_status = text(&label, 160, true)?;
        d.status = 4;
    }
    ensure!(
        d.status != 4 || !d.other_status.trim().is_empty(),
        "Укажите свой статус листа в custom_status"
    );
    for (dest, change) in [
        (&mut d.created, args.created),
        (&mut d.revised, args.revised),
    ] {
        if let Some(date) = change {
            *dest = dates::with_day(dest, dates::day(&date).context("Проверьте дату в рамке")?);
        }
    }
    if let Some(rows) = args.readers {
        ensure!(
            rows.len() <= 100,
            "В одном запросе допустимо до 100 читателей"
        );
        d.readers = rows
            .into_iter()
            .map(|r| {
                Ok(Reader {
                    name: text(&r.name, 160, true)?,
                    date: dates::day(&r.date)
                        .context("Проверьте дату чтения")?
                        .to_string(),
                })
            })
            .collect::<Result<_>>()?;
    }
    Ok(args.page)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BlockChange {
    page: Id,
    block: Option<Id>,
    name: Option<String>,
    kind: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
    width: Option<f64>,
    height: Option<f64>,
    fill: Option<String>,
    ink: Option<String>,
    font: Option<FontChange>,
}

fn block(p: &mut Project, args: BlockChange, add: bool) -> Result<Id> {
    let d = p.page(args.page).context("Лист не найден")?;
    let old = if add {
        ensure!(
            args.block.is_none() && d.blocks.len() < 256,
            "Укажите новый блок без идентификатора на листе с числом блоков до 256"
        );
        p.check_block_addition(args.page, 1)?;
        Rect::new(
            args.x.context("Укажите x")?,
            args.y.context("Укажите y")?,
            144.,
            80.,
        )
    } else {
        ensure!(
            args.kind.is_none(),
            "Нельзя менять тип уже созданного блока"
        );
        d.block(args.block.context("Укажите block")?)
            .context("Блок не найден")?
            .rect
    };
    let rect = Rect::new(
        args.x.unwrap_or(old.x),
        args.y.unwrap_or(old.y),
        args.width.unwrap_or(old.w),
        args.height.unwrap_or(old.h),
    );
    if add || old != rect {
        let board = d.area().expand(-5.);
        ensure!(
            rect.valid()
                && rect.w >= 36.
                && rect.h >= 24.
                && board.contains(rect.min())
                && board.contains(rect.max()),
            "Проверьте размер и положение блока внутри рамки."
        );
        ensure!(
            !d.blocks
                .iter()
                .any(|b| Some(b.id) != args.block && b.rect.overlaps(rect)),
            "Блоки перекрываются. Выберите другие координаты."
        );
    }
    let id = if add {
        let kind = match args.kind.as_deref().unwrap_or("process") {
            "process" => 1,
            "external" if d.notation == Notation::Dfd => 1001,
            "store" if d.notation == Notation::Dfd => 1002,
            _ => bail!("Недопустимый тип для этой нотации"),
        };
        let name = text(
            args.name
                .as_deref()
                .context("Укажите название нового блока")?,
            160,
            true,
        )?;
        p.add_block_sized(args.page, rect.center(), &name, kind, Some(rect))?
    } else {
        let id = args.block.context("Укажите блок")?;
        if rect != old {
            p.page_mut(args.page).unwrap().place(id, rect);
        }
        id
    };
    let b = p
        .page_mut(args.page)
        .unwrap()
        .blocks
        .iter_mut()
        .find(|b| b.id == id)
        .context("Блок не найден")?;
    if let Some(name) = args.name {
        b.name = text(&name, 160, true)?;
    }
    if let Some(color) = args.fill {
        b.fill = paint(&color)?;
    }
    if let Some(color) = args.ink {
        b.ink = paint(&color)?;
    }
    if let Some(font) = args.font {
        apply_font(&mut b.font, font)?;
    }
    Ok(args.page)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArrowChange {
    page: Id,
    arrow: Id,
    name: Option<String>,
    font: Option<FontChange>,
    color: Option<String>,
    width: Option<f64>,
    line: Option<String>,
    show_label: Option<bool>,
    transparent: Option<bool>,
    leader: Option<bool>,
    from_block: Option<Id>,
    to_block: Option<Id>,
}

fn arrow(p: &mut Project, args: ArrowChange) -> Result<Id> {
    let d = p.page(args.page).context("Лист не найден")?;
    let old = d.arrow(args.arrow).context("Стрелка не найдена")?;
    let mut a = old.clone();
    if let Some(name) = args.name {
        a.name = text(&name, 160, true)?;
        a.derived = false;
    }
    if let Some(color) = args.color {
        a.color = paint(&color)?;
    }
    if let Some(width) = args.width {
        ensure!(
            (0.1..=50.).contains(&width),
            "Толщина линии от 0,1 до 50 пт"
        );
        a.width = width;
    }
    if let Some(line) = args.line {
        a.dash = match line.as_str() {
            "solid" => "",
            "dashed" => "8,5",
            "dotted" => "2,3",
            "dash_dot" => "10,4,2,4",
            _ => bail!("Неизвестный вид линии"),
        }
        .to_owned();
        a.stroke.kind = crate::line::Kind::Basic;
    }
    if let Some(font) = args.font {
        apply_font(&mut a.font, font)?;
    }
    if let Some(flag) = args.transparent {
        a.transparent = flag;
    }
    if let Some(flag) = args.leader {
        a.leader = flag;
    }
    if let Some(visible) = args.show_label {
        a.hidden = !visible;
    }
    if args.from_block.is_some() || args.to_block.is_some() {
        let mut ends = a.ends();
        for (i, key) in [args.from_block, args.to_block].into_iter().enumerate() {
            let Some(id) = key else { continue };
            ensure!(
                matches!(ends[i], End::Block(..) | End::Free(_)) && a.cross[i] < 0,
                "Нельзя заменить продолжение стрелки или узел"
            );
            let block = d.block(id).context("Блок для привязки не найден")?;
            let side = match ends[1 - i] {
                End::Border(s, _) => s,
                peer => {
                    let delta = d.pos(peer) - block.rect.center();
                    let sides =
                        super::plan::facing(d.notation, if i == 0 { delta } else { delta * -1. });
                    if i == 0 { sides.0 } else { sides.1 }
                }
            };
            ends[i] = End::Block(id, side, 0.5);
        }
        ensure!(
            ends[0].block().is_none() || ends[0].block() != ends[1].block(),
            "Выберите разные блоки."
        );
        [a.a, a.b] = ends;
        a.points.clear();
        a.reset_caption();
    }
    if a.name != old.name || a.font != old.font {
        a.invalidate_caption();
    }
    if a.name != old.name && !a.alternative && a.stream >= 0 {
        p.rename_stream(a.stream, &a.name);
    }
    let page = p.page_mut(args.page).unwrap();
    *page.arrows.iter_mut().find(|e| e.id == args.arrow).unwrap() = a;
    Ok(args.page)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Connect {
    page: Id,
    name: String,
    from_block: Option<Id>,
    to_block: Option<Id>,
    boundary: Option<String>,
}

fn connect(p: &mut Project, args: Connect) -> Result<Id> {
    let d = p.page(args.page).context("Лист не найден")?;
    ensure!(
        d.arrows.len() < 512,
        "На листе уже слишком много стрелок для автоматического построения"
    );
    let [a, b] = match (args.from_block, args.to_block, args.boundary.as_deref()) {
        (Some(a), Some(b), None) if a != b => {
            let src = d.block(a).context("Источник не найден")?;
            let dst = d.block(b).context("Приёмник не найден")?;
            ensure!(
                d.notation != Notation::Dfd || src.process() || dst.process(),
                "Соедините объекты DFD через процесс"
            );
            let (s, t) = super::plan::facing(d.notation, dst.rect.center() - src.rect.center());
            [End::Block(a, s, 0.5), End::Block(b, t, 0.5)]
        }
        (None, Some(b), Some(role)) if d.notation == Notation::Idef0 => {
            let side = match role {
                "input" => Side::Left,
                "control" => Side::Top,
                "mechanism" => Side::Bottom,
                _ => bail!("Укажите тип входящей стрелки"),
            };
            if side == Side::Top {
                ensure!(
                    p.model(args.page).is_some_and(|m| m.root == args.page),
                    "Управления дочернего листа наследуются от родительского блока один к одному. Для общего управления вызовите branch_control с номером стрелки из sheet.controls и номерами работ в to_blocks. Не добавляйте новые управления без просьбы пользователя."
                );
                let socket = free_slot(d, Some(b), side, 0.5);
                let block = End::Block(b, side, socket);
                let border = free_slot(d, None, side, side.fraction(d.area(), d.pos(block)));
                [End::Border(side, border), block]
            } else {
                super::plan::boundary(b, side)
            }
        }
        (Some(a), None, Some("output")) if d.notation == Notation::Idef0 => {
            super::plan::boundary(a, Side::Right)
        }
        _ => bail!("Проверьте начало и конец потока"),
    };
    let arrow = p.connect(args.page, a, b, &text(&args.name, 160, true)?)?;
    if matches!(b, End::Block(_, Side::Top, _)) {
        p.continue_into_child(Port::new(args.page, arrow, 1))?;
    }
    Ok(args.page)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BranchControl {
    page: Id,
    arrow: Id,
    to_blocks: Vec<Id>,
}

fn branch_control(p: &mut Project, args: BranchControl) -> Result<Id> {
    let page = args.page;
    let d = p.page(page).context("Лист не найден")?;
    let source = d
        .arrow(args.arrow)
        .context("Выберите управление из sheet.controls текущего листа")?
        .clone();
    ensure!(
        d.notation == Notation::Idef0 && matches!(source.a, End::Border(Side::Top, _)),
        "Нужна граничная стрелка управления IDEF0 на этом листе"
    );
    ensure!(
        (1..=64).contains(&args.to_blocks.len()),
        "Укажите от 1 до 64 блоков"
    );
    let mut targets = Vec::new();
    for id in args.to_blocks {
        let block = d.block(id).context("Блок управления не найден на листе")?;
        ensure!(
            block.process(),
            "Управление можно подвести только к функции"
        );
        if !targets.contains(&id)
            && !d
                .arrows
                .iter()
                .any(|a| matches!(a.b,End::Block(b,Side::Top,_) if b==id))
        {
            targets.push(id);
        }
    }
    ensure!(
        !targets.is_empty(),
        "Все указанные блоки уже имеют управление. Проверьте лист через inspect_diagram."
    );
    ensure!(
        d.arrows.len() + targets.len() < 512,
        "На листе слишком много стрелок"
    );
    let joint = match source.b {
        End::Joint(..) => source.b,
        End::Block(_, Side::Top, _) => {
            let path = d.route(&source);
            let first = path.first().context("Нет линии управления")?;
            let next = path.get(1).context("Нет сегмента управления")?;
            let at = *first + (*next - *first) * 0.5;
            p.split(page, source.id, at)?
        }
        _ => bail!(
            "Сначала подключите свободное управление к верхней стороне первой работы через update_arrow"
        ),
    };
    let End::Joint(cross, _) = joint else {
        bail!("Не удалось создать узел ветвления")
    };
    for block in targets {
        let id = p.allocate();
        let d = p.page_mut(page).context("Лист не найден")?;
        let mut branch =
            crate::hierarchy::segment(&source, id, joint, End::Block(block, Side::Top, 0.5));
        branch.cross[0] = cross;
        branch.hidden = true;
        d.arrows.push(branch);
        d.separate_arrow(id);
        p.continue_into_child(Port::new(page, id, 1))?;
    }
    Ok(page)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Interface {
    arrow: Id,
    position: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decompose {
    page: Id,
    block: Id,
    notation: Option<String>,
    layout: Option<String>,
    names: Vec<String>,
    #[serde(default)]
    transitions: Vec<String>,
    #[serde(default)]
    interfaces: Vec<Interface>,
}

fn decompose(p: &mut Project, args: Decompose) -> Result<Id> {
    let parent = p.page(args.page).context("Родительский лист не найден")?;
    let notation = match args.notation.as_deref() {
        None => parent.notation,
        Some("idef0") => Notation::Idef0,
        Some("dfd") => Notation::Dfd,
        _ => bail!("Выберите IDEF0 или DFD"),
    };
    let limit = if notation == Notation::Idef0 { 6 } else { 12 };
    ensure!(
        (2..=limit).contains(&args.names.len()),
        "Для декомпозиции нужно от 2 до {limit} работ"
    );
    ensure!(
        parent.notation == notation,
        "Связанные листы должны иметь одну нотацию"
    );
    ensure!(
        args.transitions.is_empty() || args.transitions.len() + 1 == args.names.len(),
        "Нужно по одному названию потока между соседними работами"
    );
    let layout = match args
        .layout
        .as_deref()
        .unwrap_or(if notation == Notation::Idef0 {
            "stairs"
        } else {
            "grid"
        }) {
        "stairs" => Layout::Stairs,
        "grid" => Layout::Grid,
        _ => bail!("Выберите расположение stairs или grid"),
    };
    for name in args.names.iter().chain(&args.transitions) {
        text(name, 160, true)?;
    }
    let mut slots = std::collections::BTreeMap::new();
    ensure!(args.interfaces.len() <= 80, "Допустимо до 80 привязок");
    for link in &args.interfaces {
        ensure!(
            (1..=args.names.len()).contains(&link.position)
                && slots.insert(link.arrow, link.position - 1).is_none(),
            "Проверьте привязки дочерних блоков"
        );
    }
    let ids = p.decompose_ordered(
        args.page,
        args.block,
        notation,
        layout,
        Order::Rows,
        &args.names,
    )?;
    let parent = p.page(args.page).unwrap();
    // Match by parent arrow ID, never by label. Explicit assignments win.
    if notation == Notation::Idef0 {
        let mut controls = parent
            .arrows
            .iter()
            .filter_map(|a| match a.b {
                End::Block(id, Side::Top, t) if id == args.block && a.cross[1] >= 0 => {
                    Some((t, a.id))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        controls.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut loads = vec![0usize; ids.len()];
        for (_, arrow) in &controls {
            if let Some(&slot) = slots.get(arrow) {
                loads[slot] += 1;
            }
        }
        for (_, arrow) in controls {
            slots.entry(arrow).or_insert_with(|| {
                let slot = (0..ids.len()).min_by_key(|&i| loads[i]).unwrap();
                loads[slot] += 1;
                slot
            });
        }
    }
    let mut pins = std::collections::BTreeMap::new();
    for a in &parent.arrows {
        for (i, anchor) in a.ends().into_iter().enumerate() {
            if anchor.block() == Some(args.block) && a.cross[i] >= 0 {
                let default = if i == 0 { ids.len() - 1 } else { 0 };
                let index = slots.remove(&a.id).unwrap_or(default);
                pins.insert(a.cross[i], ids[index]);
            }
        }
    }
    ensure!(
        slots.is_empty(),
        "Не найдена граничная стрелка для привязки"
    );
    let d = p.page_mut(args.block).unwrap();
    for a in &mut d.arrows {
        for (i, cross) in a.cross.into_iter().enumerate() {
            if let Some(&id) = pins.get(&cross) {
                let side = a.ends()[i]
                    .side()
                    .context("Нет стороны продолжения стрелки")?;
                let socket = End::Block(id, side, 0.5);
                if i == 0 {
                    a.b = socket;
                } else {
                    a.a = socket;
                }
                a.reset_caption();
            }
        }
    }
    for (pair, name) in ids.windows(2).zip(args.transitions) {
        connect(
            p,
            Connect {
                page: args.block,
                name,
                from_block: Some(pair[0]),
                to_block: Some(pair[1]),
                boundary: None,
            },
        )?;
    }
    super::plan::spread(p.page_mut(args.block).unwrap());
    Ok(args.block)
}

fn color(v: u32) -> String {
    format!("#{:06X}", v & 0xffffff)
}
fn font(f: &Font) -> Value {
    json!({"name":f.name,"size":f.size,"bold":f.style&1!=0,"italic":f.style&2!=0})
}

fn describe(d: &Page, offset: usize) -> Value {
    let end = |e: End| match e {
        End::Block(id, s, _) => json!({"block":id,"side":format!("{s:?}")}),
        End::Border(s, _) => json!({"border":format!("{s:?}")}),
        End::Free(_) => json!("free"),
        End::Joint(id, _) => json!({"joint":id}),
    };
    let area = d.area();
    let mut objects = Vec::new();
    const COUNT: usize = 48;
    let blocks=d.blocks.iter().map(|b|json!({
        "block":b.id,"name":b.name,"kind":if b.kind==1001{"external"}else if b.kind==1002{"store"}else{"process"},
        "x":b.rect.x,"y":b.rect.y,"width":b.rect.w,"height":b.rect.h,
        "fill":color(b.fill),"ink":color(b.ink),"font":font(&b.font)
    }));
    let arrows=d.arrows.iter().map(|a|json!({
        "arrow":a.id,"name":a.name,"from":end(a.a),"to":end(a.b),
        "color":color(a.color),"width":a.width,"font":font(&a.font),"show_label":!a.hidden,"transparent":a.transparent,"leader":a.leader,
        "line":match a.dash.as_str(){""=>"solid","8,5"=>"dashed","2,3"=>"dotted","10,4,2,4"=>"dash_dot",_=>"custom"}
    }));
    objects.extend(blocks.chain(arrows).skip(offset).take(COUNT));
    let next = offset.saturating_add(objects.len());
    json!({"page":d.id,"notation":d.notation.title(),"size":d.size,"width":area.w,"height":area.h,
        "status":STATUSES_API.get(d.status as usize),"status_name":STATUSES.get(d.status as usize),
        "custom_status":d.other_status,"author":d.author,"created":d.created,"revised":d.revised,
        "readers":d.readers.iter().take(100).collect::<Vec<_>>(),
        "objects":objects,"next_offset":(next<d.blocks.len()+d.arrows.len()).then_some(next)})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    page: Option<Id>,
    offset: Option<usize>,
}

pub(super) fn inspect(p: &Project, current: Option<Id>, args: &Value) -> Result<Value> {
    let q = Query::deserialize(args)?;
    let page = q
        .page
        .or(current)
        .or_else(|| p.models.first().map(|m| m.root));
    let mut result = json!({"models":p.models.iter().take(64).map(|m|{
        let pages=m.tree().into_iter().filter(|n|m.pages.contains_key(&n.id)).take(256)
            .map(|n|json!({"page":n.id,"code":n.code,"title":n.name})).collect::<Vec<_>>();
        json!({"root":m.root,"title":m.name,"project":m.project,"model_author":m.author,"used_at":m.used_at,"prefix":m.letter,"pages":pages})
    }).collect::<Vec<_>>()});
    if let Some(page) = page {
        let d = p
            .page(page)
            .context("Лист не найден. Вызовите inspect_diagram без параметров.")?;
        let m = p.model(page).unwrap();
        result["sheet"] = describe(d, q.offset.unwrap_or_default());
        result["sheet"]["model_title"] = json!(m.name);
        if d.notation == Notation::Idef0 {
            let links = Interfaces::new(m);
            result["sheet"]["controls"] = json!(d.arrows.iter().filter(|a| matches!(a.a, End::Border(Side::Top,_))).map(|a|{
                let parent = links.state(Port::new(page,a.id,0)).paired();
                json!({"arrow":a.id, "parent_arrow":parent.map(|p|p.arrow), "parent_page":parent.map(|p|p.page)})
            }).collect::<Vec<_>>());
        }
        result["sheet"]["description"] =
            json!(m.description.chars().take(4096).collect::<String>());
        let source = m.reader_source(d);
        result["sheet"]["readers_source"] = json!(source.id);
        if source.id != page {
            result["sheet"]["inherited_readers"] =
                json!(source.readers.iter().take(100).collect::<Vec<_>>());
        }
        let issues = m.page_issues(page);
        if d.notation == Notation::Idef0 {
            let missing: Vec<_> = issues
                .iter()
                .filter(|i| i.rule == crate::validate::Rule::MissingControl)
                .filter_map(|i| i.object)
                .take(64)
                .collect();
            if !missing.is_empty()
                && let Some([control]) = result["sheet"]["controls"].as_array().map(Vec::as_slice)
            {
                result["suggested_branch"] = json!({"tool":"branch_control","arguments":{"page":page,"arrow":control["arrow"],"to_blocks":missing}});
            }
        }
        result["issues"] = json!(
            issues
                .iter()
                .filter(|i| i.page == page)
                .take(32)
                .map(|issue| {
                    let mut data = json!(issue);
                    data["advice"] = json!(issue.rule.advice());
                    data
                })
                .collect::<Vec<_>>()
        );
    }
    ensure!(
        serde_json::to_vec(&result)?.len() <= super::LIMIT as usize,
        "Слишком большой лист для передачи модели"
    );
    Ok(result)
}

pub(super) fn edit(p: &mut Project, name: &str, args: &Value) -> Result<Id> {
    ensure!(
        args.as_object().is_some_and(|o| o
            .iter()
            .any(|(key, v)| !matches!(key.as_str(), "page" | "block" | "arrow") && !v.is_null())),
        "Укажите объект и его свойства"
    );
    if name != "create_diagram" {
        let page = args["page"]
            .as_i64()
            .context("Укажите page из inspect_diagram")?;
        ensure!(
            p.page(page).is_some_and(|d| d.notation != Notation::Dfds),
            "Нужен существующий лист IDEF0 или DFD"
        );
    }
    match name {
        "create_diagram" => super::plan::apply(p, args),
        "update_sheet" => sheet(p, SheetChange::deserialize(args)?),
        "update_block" | "add_block" => {
            block(p, BlockChange::deserialize(args)?, name == "add_block")
        }
        "update_arrow" => arrow(p, ArrowChange::deserialize(args)?),
        "connect_blocks" => connect(p, Connect::deserialize(args)?),
        "branch_control" => branch_control(p, BranchControl::deserialize(args)?),
        "decompose_block" => decompose(p, Decompose::deserialize(args)?),
        _ => bail!("Неизвестная команда"),
    }
}
