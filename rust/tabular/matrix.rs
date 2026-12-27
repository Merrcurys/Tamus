//! An Excel paste or file import is one checked patch against a particular
//! ordered pair of classifiers. Headers are resolved before any cell is edited.
use super::{
    BTreeMap, BTreeSet, Context, Database, Grid, Id, MAX_BYTES, MAX_CELLS, Result, bail, ensure,
};
use crate::catalog::{MatrixCells, check_branch};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MatrixOptions {
    pub headers: bool,
    pub replace: bool,
    pub clear_blanks: bool,
}
impl Default for MatrixOptions {
    fn default() -> Self {
        Self {
            headers: true,
            replace: false,
            clear_blanks: false,
        }
    }
}
/// Axis order is a local view preference. Relation keys in a MatrixPlan,
/// including matrices with identical classifiers, always use the physical
/// order of the two ends of the attribute.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum MatrixAxes {
    #[default]
    Original,
    Transposed,
}
impl MatrixAxes {
    /// This permutation is its own inverse. Use it at the boundary between
    /// the view (labels and coordinates) and storage (ordered pairs).
    pub fn orient<T>(self, (x, y): (T, T)) -> (T, T) {
        match self {
            Self::Original => (x, y),
            Self::Transposed => (y, x),
        }
    }
}

#[derive(Clone, Debug)]
pub struct MatrixBlock {
    cells: Vec<Vec<String>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MatrixChange {
    pub pair: (Id, Id),
    pub before: Option<String>,
    pub after: Option<String>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
struct Snapshot {
    title: String,
    axes: [Id; 2],
    rows: Vec<(Id, String)>,
    columns: Vec<(Id, String)>,
    links: BTreeMap<(Id, Id), String>,
}
#[derive(Clone, Debug)]
pub struct MatrixPlan {
    attribute: Id,
    snapshot: Snapshot,
    changes: Vec<MatrixChange>,
    pub added: usize,
    pub removed: usize,
    pub replaced: usize,
    /// Existing links kept despite different incoming values.
    pub kept: usize,
}
impl MatrixPlan {
    pub fn changes(&self) -> &[MatrixChange] {
        &self.changes
    }
    pub fn apply(&self, db: &mut Database) -> Result<()> {
        ensure!(
            self.snapshot == Snapshot::read(db, self.attribute)?,
            "После проверки изменились записи или связи. Проверьте диапазон заново."
        );
        let changes = self
            .changes
            .iter()
            .map(|c| (c.pair, c.after.clone()))
            .collect::<MatrixCells>();
        db.set_matrix_cells(self.attribute, &changes)
    }
}

fn is_number(name: &str) -> bool {
    name.strip_prefix('#')
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
}
fn axis(
    entries: &[(Id, String)],
    labels: impl Iterator<Item = String>,
    which: &str,
) -> Result<Vec<Id>> {
    let mut by_name = BTreeMap::<String, Option<Id>>::new();
    let mut numbers = BTreeSet::new();
    for (id, s) in entries {
        numbers.insert(*id);
        by_name
            .entry(s.trim().to_lowercase())
            .and_modify(|id| *id = None)
            .or_insert(Some(*id));
    }
    let mut seen = BTreeSet::new();
    let mut ids = Vec::new();
    for (i, s) in labels.enumerate() {
        let s = s.trim();
        ensure!(!s.is_empty(), "Пустой заголовок {which} {}", i + 2);
        let id = if is_number(s) {
            let id = s[1..]
                .parse::<Id>()
                .with_context(|| format!("Неверный номер {which} «{s}»"))?;
            ensure!(numbers.contains(&id), "Нет записи {which} «{s}»");
            id
        } else {
            match by_name.get(&s.to_lowercase()) {
                None => bail!("Не найден заголовок {which} «{s}»"),
                Some(None) => {
                    bail!("Неоднозначный заголовок {which} «{s}». Укажите номер записи через #.")
                }
                Some(Some(id)) => *id,
            }
        };
        ensure!(
            seen.insert(id),
            "Повторяется заголовок {which} «{s}» (#{id})"
        );
        ids.push(id);
    }
    Ok(ids)
}
fn slice(entries: &[(Id, String)], start: Id, len: usize, which: &str) -> Result<Vec<Id>> {
    let i = entries
        .iter()
        .position(|(id, _)| *id == start)
        .context("Выберите начальную ячейку")?;
    ensure!(
        len <= entries.len() - i,
        "Диапазон выходит за пределы матрицы. Требуется {which} — {len}, доступно {}.",
        entries.len() - i
    );
    Ok(entries[i..i + len].iter().map(|(id, _)| *id).collect())
}
fn encode_tag(s: &str) -> String {
    if s.is_empty() {
        "×".into()
    } else if s == "×"
        || s.starts_with('\\')
        || s.strip_prefix('\'').is_some_and(super::formula_text)
    {
        format!("\\{s}")
    } else {
        s.into()
    }
}
fn decode_tag(s: &str) -> Option<&str> {
    match s {
        "" => None,
        "×" => Some(""),
        _ if s == "\\×"
            || s.starts_with("\\\\")
            || s.strip_prefix("\\'").is_some_and(super::formula_text) =>
        {
            Some(&s[1..])
        }
        _ => Some(s),
    }
}
/// Use a record number only where a display name would make a subsequent
/// import ambiguous or name a different item.
fn headers(entries: &[(Id, String)]) -> Vec<String> {
    let mut counts = BTreeMap::<String, usize>::new();
    for (_, s) in entries {
        *counts.entry(s.trim().to_lowercase()).or_default() += 1;
    }
    entries
        .iter()
        .map(|(id, s)| {
            if s.trim().is_empty()
                || s.strip_prefix('\'').is_some_and(super::formula_text)
                || is_number(s.trim())
                || counts[&s.trim().to_lowercase()] > 1
            {
                format!("#{id}")
            } else {
                s.clone()
            }
        })
        .collect()
}
impl Snapshot {
    fn read(db: &Database, attr: Id) -> Result<Self> {
        let mut configs = db
            .rows("element_list_properties")
            .iter()
            .filter(|r| r.live() && r.attr() == attr);
        let config = configs.next().context("Матрица не найдена")?;
        ensure!(configs.next().is_none(), "Свойства матрицы повторяются");
        let title = db
            .attribute(attr)
            .context("Нет матрицы")?
            .get("ATTRIBUTE_NAME")
            .to_owned();
        let axes = [config.id("QUALIFIER1"), config.id("QUALIFIER2")];
        let [rows, columns] = axes.map(|q| {
            db.item_tree(q)
                .into_iter()
                .map(|(id, _)| (id, db.label(id).to_owned()))
                .collect()
        });
        let mut links = BTreeMap::new();
        for r in db
            .rows("element_lists")
            .iter()
            .filter(|r| r.live() && r.attr() == attr)
        {
            let pair = (r.id("ELEMENT1_ID"), r.id("ELEMENT2_ID"));
            ensure!(
                links
                    .insert(pair, r.get("CONNECTION_TYPE").to_owned())
                    .is_none(),
                "Одна пара записей имеет несколько связей (#{}, #{})",
                pair.0,
                pair.1
            );
        }
        Ok(Self {
            title,
            axes,
            rows,
            columns,
            links,
        })
    }
}
impl Grid {
    pub fn matrix(db: &Database, attr: Id) -> Result<Self> {
        Self::matrix_view(db, attr, MatrixAxes::Original)
    }
    pub fn matrix_view(db: &Database, attr: Id, axes: MatrixAxes) -> Result<Self> {
        let s = Snapshot::read(db, attr)?;
        let (rows, columns) = axes.orient((&s.rows, &s.columns));
        check_size(rows.len() + 1, columns.len() + 1)?;
        let mut grid = Self {
            title: s.title.clone(),
            headers: vec![s.title],
            ..Default::default()
        };
        grid.headers.extend(headers(columns));
        for ((x, _), name) in rows.iter().zip(headers(rows)) {
            let mut row = vec![name];
            row.extend(columns.iter().map(|(y, _)| {
                s.links
                    .get(&axes.orient((*x, *y)))
                    .map_or_else(String::new, |v| encode_tag(v))
            }));
            grid.rows.push(row);
        }
        Ok(grid)
    }
}
fn check_size(rows: usize, cols: usize) -> Result<()> {
    ensure!(rows > 0 && cols > 0, "В диапазоне нет ячеек");
    ensure!(
        cols <= 16_384 && rows.saturating_mul(cols) <= MAX_CELLS,
        "Слишком большой диапазон"
    );
    Ok(())
}

/// A blank row in TSV is meaningful. csv::Reader normally skips it, which
/// could move the following link onto a different pair. Keep it and check the
/// complete rectangle before resolving any target. Excel doubles interior quotes.
pub(super) fn delimited(text: &str, delimiter: char) -> Result<Vec<Vec<String>>> {
    ensure!(text.len() as u64 <= MAX_BYTES, "Слишком большой диапазон");
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut s = String::new();
    let mut input = text.chars().peekable();
    let (mut quoted, mut closed, mut cells) = (false, false, 0usize);
    while let Some(c) = input.next() {
        if quoted {
            if c == '"' {
                if input.next_if_eq(&'"').is_some() {
                    s.push(c);
                } else {
                    quoted = false;
                    closed = true;
                }
            } else {
                s.push(c);
            }
        } else if c == delimiter || matches!(c, '\n' | '\r') {
            row.push(unprotect(std::mem::take(&mut s)));
            cells += 1;
            ensure!(
                cells <= MAX_CELLS && row.len() <= 16_384,
                "Слишком большой диапазон"
            );
            closed = false;
            if c != delimiter {
                if c == '\r' {
                    input.next_if_eq(&'\n');
                }
                rows.push(std::mem::take(&mut row));
            }
        } else {
            ensure!(
                !closed,
                "Лишний символ после закрывающей кавычки в строке {}",
                rows.len() + 1
            );
            if c == '"' && s.is_empty() {
                quoted = true;
            } else {
                s.push(c);
            }
        }
    }
    ensure!(!quoted, "Не закрыты кавычки в строке {}", rows.len() + 1);
    if !row.is_empty() || !s.is_empty() || closed || rows.is_empty() {
        row.push(unprotect(s));
        rows.push(row);
    }
    validate(&rows)?;
    Ok(rows)
}
fn unprotect(mut s: String) -> String {
    if let Some(value) = s.strip_prefix('\'')
        && super::formula_text(value)
    {
        s.remove(0);
    }
    s
}
fn validate(rows: &[Vec<String>]) -> Result<()> {
    let width = rows.first().map_or(0, Vec::len);
    check_size(rows.len(), width)?;
    let mut bytes = 0u64;
    for (i, row) in rows.iter().enumerate() {
        ensure!(
            row.len() == width,
            "Строка {} содержит {} ячеек вместо {width}. Нужен прямоугольный диапазон.",
            i + 1,
            row.len()
        );
        for v in row {
            bytes += v.len() as u64;
            ensure!(bytes <= MAX_BYTES, "Слишком большой диапазон");
            ensure!(
                !v.chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r')),
                "Недопустимый символ в строке {}",
                i + 1
            );
        }
    }
    Ok(())
}
impl MatrixBlock {
    pub fn from_clipboard(text: &str) -> Result<Self> {
        Ok(Self {
            cells: delimited(text, '\t')?,
        })
    }
    pub fn from_grid(g: Grid) -> Result<Self> {
        let cells = std::iter::once(g.headers).chain(g.rows).collect::<Vec<_>>();
        validate(&cells)?;
        Ok(Self { cells })
    }
    pub fn dimensions(&self) -> (usize, usize) {
        (self.cells.len(), self.cells[0].len())
    }
    pub fn clipboard(&self) -> Result<String> {
        let mut out = csv::WriterBuilder::new()
            .delimiter(b'\t')
            .terminator(csv::Terminator::CRLF)
            .from_writer(Vec::new());
        for row in &self.cells {
            out.write_record(row.iter().map(|s| {
                if super::formula_text(s) {
                    format!("'{s}")
                } else {
                    s.clone()
                }
            }))?;
        }
        let mut bytes = out.into_inner()?;
        bytes.truncate(bytes.len().saturating_sub(2));
        // A trailing empty one-column row needs a record of its own.
        if self
            .cells
            .last()
            .is_some_and(|r| r.len() == 1 && r[0].is_empty())
            && bytes.ends_with(b"\r\n")
        {
            bytes.extend_from_slice(b"\"\"");
        }
        Ok(String::from_utf8(bytes)?)
    }
    /// Build a clipboard rectangle or a uniform selection without allocating
    /// the entire (potentially much larger) underlying matrix.
    pub fn from_values<'a>(
        rows: usize,
        cols: usize,
        mut value: impl FnMut(usize, usize) -> Option<&'a str>,
    ) -> Result<Self> {
        check_size(rows, cols)?;
        let mut bytes = 0u64;
        let mut cells = Vec::with_capacity(rows);
        for i in 0..rows {
            let mut row = Vec::with_capacity(cols);
            for j in 0..cols {
                let s = value(i, j);
                bytes += s.map_or(0, |t| t.len() as u64);
                ensure!(bytes <= MAX_BYTES, "Слишком большой диапазон");
                row.push(s.map_or_else(String::new, encode_tag));
            }
            cells.push(row);
        }
        validate(&cells)?;
        Ok(Self { cells })
    }
    pub fn cell(value: Option<&str>) -> Result<String> {
        match value {
            None => Ok(String::new()),
            Some(text) => Self {
                cells: vec![vec![encode_tag(text)]],
            }
            .clipboard(),
        }
    }
    pub fn plan(
        &self,
        db: &Database,
        a: Id,
        anchor: (Id, Id),
        options: MatrixOptions,
    ) -> Result<MatrixPlan> {
        self.plan_view(db, a, anchor, options, MatrixAxes::Original)
    }
    pub fn plan_view(
        &self,
        db: &Database,
        a: Id,
        anchor: (Id, Id),
        options: MatrixOptions,
        axes: MatrixAxes,
    ) -> Result<MatrixPlan> {
        db.matrix_definition(a)?;
        let snap = Snapshot::read(db, a)?;
        let (display_rows, display_columns) = axes.orient((&snap.rows, &snap.columns));
        let (height, width) = self.dimensions();
        let offset = usize::from(options.headers);
        let (rows, columns) = if options.headers {
            ensure!(
                height >= 2 && width >= 2,
                "Нужна строка и столбец заголовков, а также хотя бы одна ячейка данных"
            );
            (
                axis(
                    display_rows,
                    self.cells[1..].iter().map(|r| r[0].clone()),
                    "строки",
                )?,
                axis(
                    display_columns,
                    self.cells[0][1..].iter().cloned(),
                    "столбца",
                )?,
            )
        } else {
            (
                slice(display_rows, anchor.0, height, "строк")?,
                slice(display_columns, anchor.1, width, "столбцов")?,
            )
        };
        let mut plan = MatrixPlan {
            attribute: a,
            snapshot: snap,
            changes: Vec::new(),
            added: 0,
            removed: 0,
            replaced: 0,
            kept: 0,
        };
        for (&x, row) in rows.iter().zip(&self.cells[offset..]) {
            for (&y, s) in columns.iter().zip(&row[offset..]) {
                let pair = axes.orient((x, y));
                let before = plan.snapshot.links.get(&pair).map(String::as_str);
                let after = decode_tag(s);
                if before == after {
                    continue;
                }
                match (before, after) {
                    (None, Some(_)) => plan.added += 1,
                    (Some(_), None) if options.clear_blanks => plan.removed += 1,
                    (Some(_), Some(_)) if options.replace => plan.replaced += 1,
                    _ => {
                        plan.kept += 1;
                        continue;
                    }
                }
                plan.changes.push(MatrixChange {
                    pair,
                    before: before.map(str::to_owned),
                    after: after.map(str::to_owned),
                });
            }
        }
        for r in db
            .rows("element_lists")
            .iter()
            .filter(|r| r.live() && r.attr() == a)
        {
            check_branch(r, "element_lists")?;
        }
        Ok(plan)
    }
}
