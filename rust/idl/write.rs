use super::*;
use crate::{
    hierarchy::{Interface, Interfaces, Port},
    layout::ArrowGeometry,
};
use std::fmt::Write as _;

const CR: &str = "\r\n";
fn quoted(s: &str) -> String {
    let mut out = String::from("'");
    for (pos, c) in s.char_indices() {
        match c {
            '\'' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("<CR>"),
            '\r' if !s[pos + 1..].starts_with('\n') => out.push_str("<CR>"),
            '\r' => {}
            '<' if s[pos..].starts_with("<CR>") => out.push_str("\\<"),
            c if c.is_control() && c != '\t' => out.push(' '),
            _ => out.push(c),
        }
    }
    out.push('\'');
    out
}
fn date(s: &str, fallback: &str) -> String {
    for value in [s, fallback] {
        if let Some(first) = value.get(..10)
            && let Ok(d) = NaiveDate::parse_from_str(first, "%Y-%m-%d")
        {
            return d.format("%-d/%-m/%Y").to_string();
        }
    }
    chrono::Utc::now().format("%-d/%-m/%Y").to_string()
}
fn status(d: &Page) -> String {
    if d.status == 4 && !d.other_status.trim().is_empty() {
        return quoted(&d.other_status);
    }
    STATUS
        .get(d.status as usize)
        .unwrap_or(&"WORKING")
        .to_string()
}
fn color(rgb: u32, background: bool) -> usize {
    let closest = COLORS
        .iter()
        .enumerate()
        .min_by_key(|(_, c)| {
            [0_u32, 8, 16]
                .iter()
                .map(|&s| {
                    let d = ((rgb >> s) & 255) as i32 - ((**c >> s) & 255) as i32;
                    d * d
                })
                .sum::<i32>()
        })
        .unwrap()
        .0;
    match (closest, background) {
        (6, true) | (7, false) => 255,
        _ => closest,
    }
}
fn xy(p: Point) -> String {
    format!("({:.9},{:.9})", p.x / WIDTH + X_ADD, p.y / HEIGHT + Y_ADD)
}
fn side(s: Side) -> char {
    match s {
        Side::Left => 'I',
        Side::Right => 'O',
        Side::Top => 'C',
        Side::Bottom => 'M',
    }
}

struct Fonts(Vec<Font>);
impl Fonts {
    fn new(model: &Model) -> Result<Self> {
        let mut fonts = Self(vec![]);
        for (name, size) in [("Arial", 13), ("Arial", 24), ("Courier New", 11)] {
            fonts.0.push(Font {
                name: name.into(),
                size,
                style: 0,
            });
        }
        for d in model.pages.values() {
            for f in d
                .blocks
                .iter()
                .map(|b| &b.font)
                .chain(d.arrows.iter().map(|a| &a.font))
            {
                if !fonts.0.contains(f) {
                    ensure!(
                        fonts.0.len() < 1024 && f.name.len() <= 256,
                        "Слишком большая таблица шрифтов"
                    );
                    fonts.0.push(f.clone());
                }
            }
        }
        Ok(fonts)
    }
    fn index(&self, f: &Font) -> usize {
        self.0.iter().position(|v| v == f).unwrap_or(0)
    }
    fn write(&self, out: &mut String) -> Result<()> {
        for (i, font) in self.0.iter().enumerate() {
            let size = font.size.clamp(4, 240);
            write!(
                out,
                "    F {i} -{size} 0 0 0 400{CR}      {} 0 {} 204 3 2 1 34{CR}      {} {}{CR}",
                (font.style >> 1) & 1,
                font.style & 1,
                (size * 8 / 10) * 10,
                quoted(&font.name)
            )?;
        }
        Ok(())
    }
}

struct Network<'m> {
    interfaces: Interfaces<'m>,
    keys: BTreeMap<Port, (usize, Side, usize)>,
    junctions: BTreeMap<(Id, Id), [Vec<usize>; 2]>,
    root: Id,
}
impl<'m> Network<'m> {
    fn new(m: &'m Model) -> Result<Self> {
        let mut keys = BTreeMap::new();
        let mut junctions = BTreeMap::<_, [Vec<usize>; 2]>::new();
        for d in m.pages.values() {
            let offset = usize::from(d.id != m.root);
            let ord = d
                .blocks
                .iter()
                .enumerate()
                .map(|(i, b)| (b.id, i + offset))
                .collect::<BTreeMap<_, _>>();
            let mut numbers = BTreeMap::new();
            for (i, a) in d.arrows.iter().enumerate() {
                for (e, v) in a.ends().into_iter().enumerate() {
                    match v {
                        End::Block(id, s, _) => {
                            let n = numbers.entry((id, s)).or_insert(0);
                            *n += 1;
                            keys.insert(Port::new(d.id, a.id, e), (ord[&id], s, *n));
                        }
                        End::Border(s, _) if d.id == m.root => {
                            let n = numbers.entry((d.id, s)).or_insert(0);
                            *n += 1;
                            keys.insert(Port::new(d.id, a.id, e), (0, s, *n));
                        }
                        End::Joint(id, _) => {
                            junctions.entry((d.id, id)).or_default()[e].push(i + 1)
                        }
                        _ => {}
                    }
                }
            }
        }
        for [heads, tails] in junctions.values() {
            ensure!(
                !heads.is_empty() && !tails.is_empty(),
                "У разветвления отсутствует вход или выход"
            );
            ensure!(
                heads.len() == 1 || tails.len() == 1,
                "Разделите совмещённое слияние и разветвление"
            );
        }
        Ok(Self {
            interfaces: Interfaces::new(m),
            keys,
            junctions,
            root: m.root,
        })
    }
    fn end(&self, d: &Page, a: &Arrow, e: usize, pos: Point) -> String {
        let p = Port::new(d.id, a.id, e);
        let state = self.interfaces.state(p);
        match a.ends()[e] {
            End::Block(..) => {
                let (b, s, n) = self.keys[&p];
                let prefix = match a.tunnel[e] {
                    1 | 3 => "TUNNEL ",
                    _ => "",
                };
                format!("{prefix}BOX {b}{}{n}", side(s))
            }
            // Ramus only commits numbered borders when importing IDL.
            // A zero marks a tunnel without borrowing a real port.
            End::Border(s, _) if d.id == self.root => {
                let (_, _, n) = self.keys[&p];
                format!("BORDER {}{n} {}", side(s), xy(pos))
            }
            End::Border(pin, _) => {
                if let Interface::Linked(other) = state
                    && let Some(&(_, s, n)) = self.keys.get(&other)
                {
                    return format!("BORDER {}{n} {}", side(s), xy(pos));
                }
                if state == Interface::Missing {
                    format!("TUNNEL  {{LWI Q}}BORDER {}0 {}", side(pin), xy(pos))
                } else {
                    format!("TUNNEL BORDER {}0 {}", side(pin), xy(pos))
                }
            }
            End::Free(_) => "TUNNEL {LWI Q} BORDER".into(),
            End::Joint(id, _) => {
                let code = &self.junctions[&(d.id, id)];
                let mut out = if code[1].len() == 1 {
                    "BRANCH".to_owned()
                } else {
                    "JOIN".to_owned()
                };
                for i in &code[1 - e] {
                    write!(&mut out, " {i}").unwrap();
                }
                out
            }
        }
    }
}

fn on_path(path: &[Point], t: f64) -> Point {
    let mut dist = t.clamp(0., 1.) * path.windows(2).map(|p| p[0].distance(p[1])).sum::<f64>();
    for seg in path.windows(2) {
        let len = seg[0].distance(seg[1]);
        if dist < len {
            return seg[0] + (seg[1] - seg[0]) * (dist / len);
        }
        dist -= len;
    }
    *path.last().unwrap()
}

struct Writer<'a> {
    fonts: Fonts,
    network: Network<'a>,
    codes: BTreeMap<Id, String>,
    out: String,
}
impl Writer<'_> {
    fn shape(&mut self, index: usize, b: &Block) -> Result<()> {
        let ink = color(b.ink, false);
        let fill = color(b.fill, true);
        let name = quoted(&format!(
            "{{LWI I {} {ink} {fill} {ink}}}{}",
            self.fonts.index(&b.font),
            b.name
        ));
        let r = b.rect;
        let lb = xy(Point::new(r.x, r.y + r.h));
        let rt = xy(Point::new(r.x + r.w, r.y));
        write!(
            self.out,
            "      BOX {index} ;{CR}        NAME {name} ;{CR}        BOX COORDINATES {lb} {rt} ;{CR}        DETAIL REFERENCE N {} ;{CR}      ENDBOX ;{CR}",
            self.codes[&b.id]
        )?;
        Ok(())
    }
    fn arrow(&mut self, d: &Page, i: usize, a: &Arrow, geometry: &ArrowGeometry) -> Result<()> {
        let points = &geometry.points;
        ensure!(points.len() >= 2, "Неполная линия №{}", a.id);
        let from = self.network.end(d, a, 0, points[0]);
        let to = self.network.end(d, a, 1, *points.last().unwrap());
        write!(
            self.out,
            "      ARROWSEG {i} ;{CR}        SOURCE {from} ;{CR}        PATH "
        )?;
        for p in points {
            self.out.push_str(&xy(*p));
        }
        write!(self.out, " ;{CR}")?;
        if !a.name.is_empty() {
            let ink = color(a.color, false);
            let text = quoted(&format!(
                "{{LWI I {} {ink} {ink} }}{}",
                self.fonts.index(&a.font),
                a.name
            ));
            write!(self.out, "        LABEL {text} ;{CR}")?;
            if !a.hidden {
                let r = geometry.label;
                let origin = Point::new(r.x, r.center().y);
                write!(self.out, "        LABEL COORDINATES {} ;{CR}", xy(origin))?;
                if a.leader {
                    let point = on_path(points, a.leader_at);
                    let (s, t, _) = r.nearest(point);
                    write!(
                        self.out,
                        "        SQUIGGLE COORDINATES {} {} ;{CR}",
                        xy(r.at_side(s, t)),
                        xy(point)
                    )?;
                }
            }
        }
        write!(self.out, "        SINK {to} ;{CR}      ENDSEG ;{CR}")?;
        Ok(())
    }
    fn sheet(&mut self, d: &Page, m: &Model, name: &str) -> Result<()> {
        let code = &self.codes[&d.id];
        let created = date(&d.created, &m.created);
        let revised = date(&d.revised, &m.updated);
        write!(
            self.out,
            "    DIAGRAM GRAPHIC {code} ;{CR}      CREATION DATE {created} ;{CR}      REVISION DATE {revised} ;{CR}      TITLE {} ;{CR}      STATUS {} ;{CR}{CR}",
            quoted(name),
            status(d)
        )?;
        for (i, b) in d.blocks.iter().enumerate() {
            self.shape(i + usize::from(d.id != m.root), b)?;
        }
        let geometry = d.arrow_geometry();
        for (i, a) in d.arrows.iter().enumerate() {
            self.arrow(d, i + 1, a, &geometry[i])?;
            ensure!(self.out.len() < MAX_BYTES * 2, "Слишком большой файл IDL");
        }
        write!(self.out, "    ENDDIAGRAM ;{CR}")?;
        Ok(())
    }
}
pub(super) fn model(m: &Model) -> Result<String> {
    ensure!(
        m.pages
            .values()
            .all(|d| d.notation == Notation::Idef0 && d.blocks.iter().all(Block::process)),
        "IDL поддерживает только IDEF0"
    );
    let nodes = m.tree();
    let mut used = BTreeSet::new();
    let mut codes = BTreeMap::new();
    for node in &nodes {
        let rest = node.code.strip_prefix(&m.letter).unwrap_or_default();
        let mut code = if node.id == m.root {
            "A-0".to_string()
        } else {
            format!("A{rest}")
        };
        if code.len() > 250
            || !code[1..].bytes().all(|b| b.is_ascii_digit() || b == b'-')
            || !used.insert(code.clone())
        {
            code = format!("A_{}", node.id);
        }
        codes.insert(node.id, code);
    }
    let mut w = Writer {
        fonts: Fonts::new(m)?,
        network: Network::new(m)?,
        codes,
        out: String::new(),
    };
    let name = quoted(&m.name);
    let author = quoted(&m.author);
    let project = quoted(&m.project);
    let creation = date(&m.created, &m.updated);
    write!(
        w.out,
        "KIT ;{CR}  IDL VERSION 1.2.8 ;{CR}  TITLE {name} ;{CR}  AUTHOR {author} ;{CR}  CREATION DATE {creation} ;{CR}  PROJECT NAME {project} ;{CR}{CR}  MODEL {name}{CR}    {{LWI{CR}"
    )?;
    w.fonts.write(&mut w.out)?;
    let base_status = STATUS
        .get(m.pages[&m.root].status as usize)
        .unwrap_or(&"WORKING");
    write!(
        w.out,
        "    D 0 0 0 0 0 1 0 0 2{CR}    G 0 1{CR}    T '{base_status}'{CR}    R 77{CR}    M 0 }}{CR}   ;{CR}    AUTHOR {author} ;{CR}    PROJECT NAME {project} ;{CR}"
    )?;
    for n in nodes {
        if let Some(d) = m.pages.get(&n.id)
            && (n.id == m.root || d.has_content())
        {
            w.sheet(d, m, &n.name)?;
        }
    }
    write!(w.out, "  ENDMODEL ;{CR}ENDKIT ;{CR}")?;
    Ok(w.out)
}
