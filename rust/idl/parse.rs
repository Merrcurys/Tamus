use super::*;

#[derive(Default)]
pub(super) struct Document {
    pub name: String,
    pub project: String,
    pub author: String,
    pub created: String,
    pub fonts: BTreeMap<usize, Font>,
    pub pages: Vec<Diagram>,
}
#[derive(Default)]
pub(super) struct Diagram {
    pub code: String,
    pub title: String,
    pub created: String,
    pub revised: String,
    pub status: i32,
    pub other: String,
    pub boxes: Vec<Shape>,
    pub segments: Vec<Segment>,
}
#[derive(Default)]
pub(super) struct Shape {
    pub index: u32,
    pub name: String,
    pub rect: Rect,
    pub reference: String,
}
#[derive(Default)]
pub(super) struct Segment {
    pub index: u32,
    pub label: String,
    pub coord: Option<Point>,
    pub leader: Vec<Point>,
    pub points: Vec<Point>,
    pub ends: [String; 2],
}

// A semicolon inside quoted text, an LWI block, or the locale-specific
// coordinates "(0,25;0,75)" is data, not a record terminator.
fn records(text: &str, mut visit: impl FnMut(&str) -> Result<()>) -> Result<()> {
    let (mut quote, mut slash, mut braces, mut parens) = (false, false, 0usize, 0usize);
    let (mut from, mut line, mut number) = (0, 1, 0);
    for (i, c) in text.char_indices() {
        if c == '\n' {
            line += 1;
        }
        if quote {
            if slash {
                slash = false;
            } else if c == '\\' {
                slash = true;
            } else if c == '\'' {
                quote = false;
            }
        } else {
            match c {
                '\'' => quote = true,
                '{' => braces += 1,
                '}' => braces = braces.checked_sub(1).context("Лишняя фигурная скобка")?,
                '(' if braces == 0 => parens += 1,
                ')' if braces == 0 => {
                    parens = parens.checked_sub(1).context("Лишняя круглая скобка")?
                }
                ';' if braces == 0 && parens == 0 => {
                    let s = text[from..i].trim();
                    if !s.is_empty() {
                        number += 1;
                        ensure!(number <= 1_250_000, "Слишком много полей IDL");
                        visit(s).with_context(|| format!("IDL, строка {line}"))?;
                    }
                    from = i + 1;
                }
                _ => {}
            }
        }
        ensure!(
            i + 1 - from <= 2 * 1024 * 1024,
            "Слишком длинная запись IDL"
        );
    }
    ensure!(
        !quote && braces == 0 && parens == 0,
        "Незакрытые кавычки или скобки в IDL"
    );
    let tail = text[from..].trim();
    if !tail.is_empty() {
        visit(tail).with_context(|| format!("IDL, строка {line}"))?;
    }
    Ok(())
}

pub(super) fn field<'s>(s: &'s str, key: &str) -> Option<&'s str> {
    let mut rest = s;
    for word in key.split_ascii_whitespace() {
        let n = rest.find(char::is_whitespace).unwrap_or(rest.len());
        if !rest[..n].eq_ignore_ascii_case(word) {
            return None;
        }
        rest = rest[n..].trim_start();
    }
    Some(rest)
}

pub(super) fn quoted(s: &str) -> Result<String> {
    let Some((_, body)) = s.split_once('\'') else {
        ensure!(s.len() <= MAX_TEXT, "Слишком длинный текст");
        return Ok(s.trim().to_owned());
    };
    let mut out = String::new();
    let mut iter = body.chars();
    while let Some(c) = iter.next() {
        match c {
            '\'' if iter.as_str().starts_with('\'') => {
                out.push('\'');
                iter.next();
            }
            '\'' => return Ok(out),
            '\\' => out.push(iter.next().context("Неполная escape-последовательность")?),
            '\r' | '\n' => {}
            '<' if iter.as_str().starts_with("CR>") => {
                out.push('\n');
                iter.nth(2);
            }
            _ => out.push(c),
        }
        ensure!(out.len() <= MAX_TEXT, "Слишком длинная строка IDL");
    }
    bail!("Незакрытая кавычка")
}

fn date(s: &str) -> Result<String> {
    let raw = quoted(s)?;
    let v = raw.split_whitespace().next().unwrap_or_default();
    for fmt in ["%d/%m/%Y", "%Y-%m-%d", "%d.%m.%Y", "%m/%d/%Y"] {
        if let Ok(d) = NaiveDate::parse_from_str(v, fmt) {
            return Ok(format!("{d}T00:00:00.000Z"));
        }
    }
    Ok(String::new())
}

fn fonts(s: &str) -> Result<BTreeMap<usize, Font>> {
    let mut out = BTreeMap::new();
    let Some((_, body)) = s.split_once("{LWI") else {
        return Ok(out);
    };
    let mut lines = body
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .peekable();
    while let Some(line) = lines.next() {
        let Some(f) = field(line, "F") else { continue };
        let tokens = f.split_whitespace().collect::<Vec<_>>();
        let Some(index) = tokens.first().and_then(|v| v.parse().ok()) else {
            continue;
        };
        let size = tokens
            .get(1)
            .and_then(|v| v.trim_start_matches('-').parse::<i32>().ok())
            .unwrap_or(11)
            .clamp(4, 240);
        let mut style = i32::from(
            tokens
                .get(5)
                .and_then(|s| s.parse::<i32>().ok())
                .is_some_and(|v| v >= 600),
        );
        let mut last = line;
        if !line.contains('\'')
            && let Some(flags) = lines.next()
        {
            let flags = flags.split_whitespace().collect::<Vec<_>>();
            if flags.first() == Some(&"1") {
                style |= 2;
            }
            if flags.get(2) == Some(&"1") {
                style |= 1;
            }
            last = lines.next().unwrap_or("");
        }
        if last.contains('\'') {
            let name = quoted(last)?;
            ensure!(
                name.len() <= 256 && out.len() < 1024,
                "Слишком большая таблица шрифтов"
            );
            out.insert(index, Font { name, size, style });
        }
    }
    Ok(out)
}

fn number(s: &str) -> Result<f64> {
    let n = s
        .trim()
        .replace(',', ".")
        .parse::<f64>()
        .context("Ошибка в координате")?;
    ensure!(
        n.is_finite() && n.abs() < 100.,
        "Координата IDL вне диапазона"
    );
    Ok(n)
}
fn points(mut s: &str, limit: usize) -> Result<Vec<Point>> {
    let mut out = Vec::new();
    while !s.trim().is_empty() {
        let body = s
            .trim_start()
            .strip_prefix('(')
            .context("Ожидалась пара координат")?;
        let (pair, rest) = body.split_once(')').context("Нет закрывающей скобки")?;
        let (x, y) = pair
            .split_once(';')
            .or_else(|| pair.split_once(','))
            .context("Укажите обе координаты")?;
        out.push(Point::new(
            (number(x)? - X_ADD) * WIDTH,
            (number(y)? - Y_ADD) * HEIGHT,
        ));
        ensure!(out.len() <= limit, "Слишком много точек");
        s = rest;
    }
    Ok(out)
}
fn code(s: &str) -> Result<String> {
    let value = quoted(s)?;
    let name = value.trim().to_uppercase();
    ensure!(
        !name.is_empty() && name.len() <= 256,
        "Некорректный код диаграммы"
    );
    Ok(name)
}
fn index(s: &str) -> Result<u32> {
    s.split_whitespace()
        .next()
        .context("Нет номера")?
        .parse()
        .context("Некорректный номер")
}
fn status(d: &mut Diagram, v: &str) -> Result<()> {
    let name = quoted(v)?;
    let value = name.trim().to_uppercase();
    d.status = match value.as_str() {
        "RECOMMENDED" => 2,
        "PUBLISHED" => 3,
        _ => STATUS.iter().position(|v| *v == value).unwrap_or(4) as i32,
    };
    if d.status == 4 {
        d.other = name;
    }
    Ok(())
}

#[derive(Default)]
struct Parser {
    started: bool,
    ended: bool,
    defaults: Document,
    models: Vec<Document>,
    model: Option<Document>,
    diagram: Option<Diagram>,
    shape: Option<Shape>,
    segment: Option<Segment>,
    shapes: usize,
    points: usize,
    sheets: usize,
}
impl Parser {
    fn record(&mut self, s: &str) -> Result<()> {
        ensure!(!self.ended, "Данные после ENDKIT");
        if !self.started {
            ensure!(s.eq_ignore_ascii_case("KIT"), "Ожидалось начало KIT");
            self.started = true;
            return Ok(());
        }
        if let Some(b) = &mut self.shape {
            if let Some(v) = field(s, "NAME") {
                b.name = quoted(v)?;
            } else if let Some(v) = field(s, "BOX COORDINATES") {
                let xy = points(v, 2)?;
                let [a, z] = xy.as_slice() else {
                    bail!("Нужны два угла блока")
                };
                b.rect = Rect::new(
                    a.x.min(z.x),
                    a.y.min(z.y),
                    (z.x - a.x).abs(),
                    (z.y - a.y).abs(),
                );
            } else if let Some(v) = field(s, "DETAIL REFERENCE") {
                b.reference = code(field(v, "N").unwrap_or(v))?;
            } else if field(s, "ENDBOX").is_some() {
                ensure!(b.rect.valid(), "Не заданы границы блока {}", b.index);
                self.diagram
                    .as_mut()
                    .unwrap()
                    .boxes
                    .push(self.shape.take().unwrap());
            } else {
                reject_misplaced(s)?;
            }
        } else if let Some(a) = &mut self.segment {
            if let Some(v) = field(s, "SOURCE") {
                a.ends[0] = v.into();
            } else if let Some(v) = field(s, "SINK") {
                a.ends[1] = v.into();
            } else if let Some(v) = field(s, "PATH") {
                a.points = points(v, 65536)?;
                self.points += a.points.len();
            } else if let Some(v) = field(s, "LABEL COORDINATES") {
                a.coord = points(v, 1)?.first().copied();
            } else if let Some(v) = field(s, "SQUIGGLE COORDINATES") {
                a.leader = points(v, 2)?;
            } else if let Some(v) = field(s, "LABEL") {
                a.label = quoted(v)?;
            } else if field(s, "ENDSEG").is_some() {
                ensure!(
                    a.points.len() >= 2 && a.ends.iter().all(|v| !v.is_empty()),
                    "Неполный сегмент {}",
                    a.index
                );
                self.diagram
                    .as_mut()
                    .unwrap()
                    .segments
                    .push(self.segment.take().unwrap());
            } else {
                reject_misplaced(s)?;
            }
        } else if let Some(d) = &mut self.diagram {
            if let Some(v) = field(s, "TITLE") {
                d.title = quoted(v)?;
            } else if let Some(v) = field(s, "STATUS") {
                status(d, v)?;
            } else if let Some(v) = field(s, "CREATION DATE") {
                d.created = date(v)?;
            } else if let Some(v) = field(s, "REVISION DATE") {
                d.revised = date(v)?;
            } else if let Some(v) = field(s, "BOX") {
                self.shape = Some(Shape {
                    index: index(v)?,
                    ..Default::default()
                });
                self.shapes += 1;
            } else if let Some(v) = field(s, "ARROWSEG") {
                self.segment = Some(Segment {
                    index: index(v)?,
                    ..Default::default()
                });
                self.shapes += 1;
            } else if field(s, "ENDDIAGRAM").is_some() {
                self.model
                    .as_mut()
                    .unwrap()
                    .pages
                    .push(self.diagram.take().unwrap());
            } else {
                reject_misplaced(s)?;
            }
        } else if let Some(v) = field(s, "MODEL") {
            ensure!(self.model.is_none(), "Вложенная запись MODEL");
            let mut name = quoted(v)?;
            if name.trim().is_empty() {
                name.clone_from(&self.defaults.name);
            }
            self.model = Some(Document {
                name,
                project: self.defaults.project.clone(),
                author: self.defaults.author.clone(),
                created: self.defaults.created.clone(),
                fonts: fonts(v)?,
                pages: vec![],
            });
        } else if field(s, "ENDMODEL").is_some() {
            let mut m = self.model.take().context("ENDMODEL без MODEL")?;
            ensure!(!m.pages.is_empty(), "В модели нет диаграмм");
            if m.name.trim().is_empty() {
                m.name.clone_from(&m.pages[0].title);
            }
            self.models.push(m);
        } else if field(s, "ENDKIT").is_some() {
            ensure!(self.model.is_none(), "Не завершена модель");
            self.ended = true;
        } else if let Some(v) = field(s, "DIAGRAM GRAPHIC") {
            ensure!(self.model.is_some(), "Диаграмма вне модели");
            self.diagram = Some(Diagram {
                code: code(v)?,
                ..Default::default()
            });
            self.sheets += 1;
        } else {
            let m = self.model.as_mut().unwrap_or(&mut self.defaults);
            if let Some(v) = field(s, "AUTHOR") {
                m.author = quoted(v)?;
            } else if let Some(v) = field(s, "PROJECT NAME") {
                m.project = quoted(v)?;
            } else if let Some(v) = field(s, "CREATION DATE") {
                m.created = date(v)?;
            } else if let Some(v) = field(s, "TITLE") {
                m.name = quoted(v)?;
            } else {
                reject_misplaced(s)?;
            }
        }
        ensure!(
            self.models.len() <= 256
                && self.shapes <= MAX_SHAPES
                && self.sheets <= 10000
                && self.points <= MAX_POINTS,
            "Слишком много объектов IDL"
        );
        Ok(())
    }
}
fn reject_misplaced(s: &str) -> Result<()> {
    let first = s
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    ensure!(
        !matches!(
            first.as_str(),
            "KIT"
                | "ENDKIT"
                | "MODEL"
                | "ENDMODEL"
                | "BOX"
                | "ENDBOX"
                | "DIAGRAM"
                | "ENDDIAGRAM"
                | "ARROWSEG"
                | "ENDSEG"
        ),
        "Неожиданная запись {first}"
    );
    Ok(())
}
pub(super) fn kit(s: &str) -> Result<Vec<Document>> {
    let mut p = Parser::default();
    records(s, |s| p.record(s))?;
    ensure!(p.ended && !p.models.is_empty(), "Нет полной модели IDL");
    Ok(p.models)
}
