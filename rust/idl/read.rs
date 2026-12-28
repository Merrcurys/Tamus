use super::parse::{Diagram, Document, Segment, field};
use super::*;
use crate::render::measure;

struct Label {
    name: String,
    ink: u32,
    fill: u32,
    font: Font,
}
fn label(text: &str, fonts: &BTreeMap<usize, Font>) -> Label {
    let (meta, name) = text
        .strip_prefix('{')
        .and_then(|v| v.split_once('}'))
        .filter(|(k, _)| field(k, "LWI I").is_some())
        .unwrap_or(("", text));
    let mut args = meta
        .split_whitespace()
        .skip(2)
        .map(|s| s.parse::<usize>().unwrap_or(255));
    let font = args
        .next()
        .and_then(|i| fonts.get(&i))
        .cloned()
        .unwrap_or_default();
    let ink = args
        .next()
        .and_then(|i| COLORS.get(i))
        .copied()
        .unwrap_or(0);
    let fill = args
        .next()
        .and_then(|i| COLORS.get(i))
        .copied()
        .unwrap_or(0xffffff);
    Label {
        name: name.to_string(),
        ink,
        fill,
        font,
    }
}

fn page_size(d: &Diagram) -> String {
    // Ramus stores coordinates in fixed units even on extended sheets.
    let mut max = Point::default();
    for p in d
        .boxes
        .iter()
        .map(|b| b.rect.max())
        .chain(d.segments.iter().flat_map(|s| s.points.iter().copied()))
    {
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    let (base, span) = if max.y > 446. {
        ("A3", 1600.)
    } else {
        ("A4", 800.)
    };
    let n = ((max.x - 2.) / span).ceil().clamp(1., 10.) as usize;
    if n == 1 {
        base.into()
    } else {
        format!("{base}x{n}")
    }
}

pub(super) fn model(project: &mut Project, mut doc: Document) -> Result<()> {
    let name = if doc.name.trim().is_empty() {
        "Новая модель"
    } else {
        doc.name.trim()
    };
    let mut title = name.to_owned();
    for n in 2.. {
        if !project.models.iter().any(|m| m.name == title) {
            break;
        }
        title = format!("{name} ({n})");
    }
    let root = project.add_model(&title, Notation::Idef0)?;
    let mut model = project.models.pop().unwrap();
    model.project = doc.project;
    model.author = doc.author;
    if !doc.created.is_empty() {
        model.created = doc.created;
    }
    let first = doc
        .pages
        .iter()
        .position(|v| v.code.ends_with("-0"))
        .unwrap_or(0);
    doc.pages.swap(0, first);
    let letter = doc.pages[0]
        .code
        .trim_end_matches(|c: char| c.is_ascii_digit() || c == '-');
    if !letter.is_empty() && letter.len() <= 12 {
        model.letter = letter.to_string();
    }
    // Some releases emit A0 both for the context and its sole child.
    // The first page always belongs to the root, never its first box.
    let mut refs = BTreeMap::new();
    let mut allocated = Vec::new();
    let mut codes = BTreeSet::new();
    for (i, d) in doc.pages.iter_mut().enumerate() {
        if i > 0 {
            ensure!(
                codes.insert(d.code.clone()),
                "Дважды указан лист {}",
                d.code
            );
        }
        d.boxes.sort_by_key(|b| b.index);
        let mut ids = BTreeMap::new();
        for b in &d.boxes {
            let id = project.allocate();
            ensure!(
                ids.insert(b.index, id).is_none(),
                "Повторяется номер блока {} на {}",
                b.index,
                d.code
            );
            let name = if !b.reference.is_empty() {
                b.reference.clone()
            } else if i == 0 || d.code == format!("{}0", model.letter) {
                format!(
                    "{}{}",
                    model.letter,
                    crate::model::ordinal(b.index as usize)
                )
            } else {
                format!("{}{}", d.code, crate::model::ordinal(b.index as usize))
            };
            ensure!(
                refs.insert(name.clone(), id).is_none(),
                "Несколько блоков указывают на {name}"
            );
        }
        allocated.push(ids);
    }
    let mut ctx = Links::default();
    for (i, (d, ids)) in doc.pages.into_iter().zip(allocated).enumerate() {
        let id = if i == 0 {
            root
        } else {
            *refs
                .get(&d.code)
                .with_context(|| format!("У диаграммы {} нет родительского блока", d.code))?
        };
        let mut page = Page::new(id, Notation::Idef0);
        page.size = page_size(&d);
        page.status = d.status;
        page.other_status = d.other;
        page.created = d.created;
        page.revised = d.revised;
        if i == 0 {
            if !page.created.is_empty() {
                model.created.clone_from(&page.created);
            }
            if !page.revised.is_empty() {
                model.updated.clone_from(&page.revised);
            }
        }
        for b in d.boxes {
            let style = label(&b.name, &doc.fonts);
            let mut item = Block::new(ids[&b.index], style.name, b.rect.center());
            item.rect = b.rect;
            item.fill = style.fill;
            item.ink = style.ink;
            item.font = style.font;
            page.blocks.push(item);
        }
        ctx.arrows(project, &mut page, &doc.fonts, &ids, &d.segments)
            .with_context(|| format!("Диаграмма {}", d.code))?;
        model.pages.insert(id, page);
    }
    ensure!(
        model.tree().len() == refs.len() + 1,
        "В IDL обнаружена изолированная или циклическая ветка"
    );
    model.ensure_consistent()?;
    project.models.push(model);
    Ok(())
}

// Connected sector ends are components of an undirected incidence graph.
// A segment connects its own tail to other segments' heads or vice versa.
// Iterative union-find handles branches and joins in arbitrary file order.
struct Junctions(Vec<usize>);
impl Junctions {
    fn root(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }
    fn join(&mut self, i: usize, k: usize) {
        let a = self.root(i);
        let b = self.root(k);
        self.0[a.max(b)] = a.min(b);
    }
    fn collect(p: &mut Project, segments: &[Segment]) -> Result<BTreeMap<usize, End>> {
        let map = segments
            .iter()
            .enumerate()
            .map(|(i, a)| (a.index, i))
            .collect::<BTreeMap<_, _>>();
        ensure!(map.len() == segments.len(), "Повторяется номер стрелки");
        let mut uf = Self((0..segments.len() * 2).collect());
        let mut pins = BTreeSet::new();
        for (i, s) in segments.iter().enumerate() {
            for (end, desc) in s.ends.iter().enumerate() {
                if let Some(list) = field(desc, "BRANCH").or_else(|| field(desc, "JOIN")) {
                    ensure!(!list.is_empty(), "Не заданы сегменты разветвления");
                    for other in list.split_whitespace() {
                        let n = other.parse::<u32>().context("Неверная ссылка на сегмент")?;
                        let &k = map.get(&n).with_context(|| format!("Нет сегмента {n}"))?;
                        let a = 2 * i + end;
                        let b = 2 * k + 1 - end;
                        pins.extend([a, b]);
                        uf.join(a, b);
                    }
                }
            }
        }
        let mut groups = BTreeMap::new();
        let mut result = BTreeMap::new();
        for i in pins {
            let a = &segments[i / 2];
            ensure!(
                field(&a.ends[i % 2], "BRANCH").is_some()
                    || field(&a.ends[i % 2], "JOIN").is_some(),
                "Несовместимые концы сегмента {}",
                a.index
            );
            let pt = if i % 2 == 0 {
                a.points[0]
            } else {
                *a.points.last().unwrap()
            };
            let (j, pos) = *groups
                .entry(uf.root(i))
                .or_insert_with(|| (p.new_joint(), pt));
            result.insert(i, End::Joint(j, pos));
        }
        Ok(result)
    }
}

#[derive(Default)]
struct Links {
    streams: BTreeMap<String, Id>,
    ports: BTreeMap<(Id, Side, u32), (Id, bool, bool)>,
}
fn port(token: &str) -> Result<(Side, u32)> {
    let mut letters = token.chars();
    let side = match letters.next().map(|c| c.to_ascii_uppercase()) {
        Some('C') => Side::Top,
        Some('M') => Side::Bottom,
        Some('I') => Side::Left,
        Some('O') => Side::Right,
        _ => bail!("Неизвестный тип порта «{token}»"),
    };
    let n = letters.as_str().split('(').next().unwrap_or("");
    Ok((
        side,
        if n.is_empty() {
            0
        } else {
            n.parse::<u32>().context("Некорректный номер порта")?
        },
    ))
}
impl Links {
    fn cross(&mut self, p: &mut Project, id: Id, side: Side, n: u32, border: bool) -> Result<Id> {
        if n == 0 {
            return Ok(-1);
        }
        let (joint, outer, inner) = self
            .ports
            .entry((id, side, n))
            .or_insert_with(|| (p.new_joint(), false, false));
        let v = if border { inner } else { outer };
        ensure!(!*v, "Повторяется порт {n} на стороне «{}»", side.role());
        *v = true;
        Ok(*joint)
    }
    fn endpoint(
        &mut self,
        p: &mut Project,
        d: &Page,
        ids: &BTreeMap<u32, Id>,
        s: &str,
        pt: Point,
    ) -> Result<(End, Id, Id)> {
        let text = s.to_ascii_uppercase();
        let tunnel = text.starts_with("TUNNEL");
        let hard = text.contains("{LWI Q}");
        let mode = if tunnel && !hard { 3 } else { 0 };
        if let Some((_, v)) = text.split_once("BOX") {
            let name = v.trim();
            let digits = name.bytes().take_while(u8::is_ascii_digit).count();
            let b = name[..digits]
                .parse::<u32>()
                .context("Не задан номер блока")?;
            let &id = ids.get(&b).with_context(|| format!("Нет блока {b}"))?;
            let (side, n) = port(name[digits..].trim())?;
            let t = side.fraction(d.block(id).unwrap().rect, pt);
            return Ok((
                End::Block(id, side, t),
                self.cross(p, id, side, n, false)?,
                mode,
            ));
        }
        if let Some((_, v)) = text.split_once("BORDER") {
            if let Some(token) = v.split_whitespace().next().filter(|v| !v.starts_with('(')) {
                let (side, n) = port(token)?;
                let t = side.fraction(d.area(), pt);
                return Ok((
                    End::Border(side, t),
                    self.cross(p, d.id, side, n, true)?,
                    mode,
                ));
            }
            let (side, t, dist) = d.area().nearest(pt);
            if tunnel && hard && dist > 12. {
                return Ok((End::Free(pt), -1, 0));
            }
            return Ok((End::Border(side, t), -1, mode));
        }
        bail!(
            "Неподдерживаемый тип конца стрелки «{}»",
            text.chars().take(80).collect::<String>()
        )
    }

    fn arrows(
        &mut self,
        p: &mut Project,
        d: &mut Page,
        fonts: &BTreeMap<usize, Font>,
        ids: &BTreeMap<u32, Id>,
        segments: &[Segment],
    ) -> Result<()> {
        let junctions = Junctions::collect(p, segments)?;
        for (i, s) in segments.iter().enumerate() {
            let style = label(&s.label, fonts);
            let stream = if style.name.is_empty() {
                p.allocate()
            } else {
                *self
                    .streams
                    .entry(style.name.clone())
                    .or_insert_with(|| p.allocate())
            };
            let mut ends = [End::Free(Point::default()); 2];
            let mut cross = [-1; 2];
            let mut tunnel = [0; 2];
            let mut points = s.points.clone();
            for end in 0..=1 {
                let k = if end == 0 { 0 } else { points.len() - 1 };
                if let Some(&j) = junctions.get(&(2 * i + end)) {
                    ends[end] = j;
                    points[k] = d.pos(j);
                } else {
                    (ends[end], cross[end], tunnel[end]) = self
                        .endpoint(p, d, ids, &s.ends[end], points[k])
                        .with_context(|| format!("Сегмент {}", s.index))?;
                }
            }
            let mut arrow = Arrow::new(p.allocate(), stream, ends[0], ends[1], style.name);
            arrow.cross = cross;
            arrow.tunnel = tunnel;
            arrow.points = points;
            arrow.font = style.font;
            arrow.color = style.ink;
            arrow.hidden = s.coord.is_none();
            if let Some(pos) = s.coord {
                let size = arrow.font.size as f64;
                let width = arrow
                    .name
                    .lines()
                    .map(|line| measure(line, size, arrow.font.style))
                    .fold(0., f64::max)
                    + 5.;
                let h = (arrow.name.lines().count().max(1) as f64 * size * 1.35 + 1.).max(12.);
                arrow.label =
                    Some(Rect::new(pos.x, pos.y - h * 0.5, width.max(20.), h).inside(d.area()));
            }
            if !s.leader.is_empty() {
                arrow.leader = true;
                arrow.leader_at = crate::layout::leader_at(&arrow.points, &s.leader);
            }
            d.arrows.push(arrow);
        }
        Ok(())
    }
}
