//! Interchange for classifier and report tables. All spreadsheet input is
//! treated as values, never macros or executable formula text.
use crate::{
    Database, Id, Project,
    storage::{MAX_BYTES, read_file},
};
use anyhow::{Context, Result, bail, ensure};
use calamine::{Reader, open_workbook_auto_from_rs};
use rust_xlsxwriter::{Color, Format, Workbook};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::path::Path;

const DEPTH: &str = "Уровень (Ramus)";
const MAX_CELLS: usize = 1_000_000;
pub fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grid {
    pub title: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub kinds: Vec<String>,
}

fn infer(values: impl Iterator<Item = String>) -> String {
    let mut kind = "";
    for value in values.filter(|s| !s.is_empty()) {
        let lower = value.to_lowercase();
        let k = if matches!(lower.as_str(), "да" | "нет" | "true" | "false") {
            "Boolean"
        } else if value.len() > 1 && value.starts_with('0') && value.as_bytes()[1].is_ascii_digit()
        {
            "Text"
        } else if value.parse::<i64>().is_ok() {
            "Long"
        } else if value
            .replace(',', ".")
            .parse::<f64>()
            .is_ok_and(f64::is_finite)
        {
            "Double"
        } else if chrono::NaiveDate::parse_from_str(&value, "%Y-%m-%d").is_ok() {
            "Date"
        } else {
            "Text"
        };
        kind = match (kind, k) {
            ("", other) => other,
            ("Long", "Double") | ("Double", "Long") => "Double",
            (a, b) if a == b => a,
            _ => "Text",
        };
        if kind == "Text" {
            break;
        }
    }
    if kind.is_empty() { "Text" } else { kind }.into()
}

impl Grid {
    fn parse(title: String, mut lines: Vec<Vec<String>>) -> Result<Self> {
        lines.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
        ensure!(!lines.is_empty(), "Отсутствует строка заголовков");
        let mut headers = lines.remove(0);
        let width = headers.len();
        ensure!(
            (1..=16_384).contains(&width) && lines.len().saturating_mul(width) <= MAX_CELLS,
            "Слишком большая таблица"
        );
        let mut seen = BTreeSet::new();
        for (i, h) in headers.iter_mut().enumerate() {
            *h = h.trim().to_owned();
            if h.is_empty() {
                *h = format!("Столбец {}", i + 1);
            }
            ensure!(seen.insert(h.to_lowercase()), "Повторяется столбец «{h}»");
        }
        for r in &mut lines {
            ensure!(r.len() <= width, "В строке больше значений, чем заголовков");
            r.resize(width, String::new());
        }
        let kinds = (0..width)
            .map(|i| infer(lines.iter().map(|r| r[i].clone())))
            .collect();
        Ok(Self {
            title,
            headers,
            rows: lines,
            kinds,
        })
    }

    pub fn from_csv(title: &str, bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() as u64 <= MAX_BYTES,
            "Слишком большой файл таблицы"
        );
        let data = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
        let header = data.split(|b| *b == b'\n').next().unwrap_or_default();
        let delimiter = (*b",\t;")
            .into_iter()
            .max_by_key(|sep| header.iter().filter(|b| *b == sep).count())
            .unwrap();
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(delimiter)
            .has_headers(false)
            .flexible(true)
            .from_reader(data);
        let mut lines = vec![];
        let mut cells = 0;
        for row in reader.records() {
            let row = row.context("Ожидался CSV в кодировке UTF-8")?;
            cells += row.len();
            ensure!(cells <= MAX_CELLS, "Слишком много ячеек");
            lines.push(row.iter().map(str::to_string).collect());
        }
        Self::parse(title.to_string(), lines)
    }
    pub fn open(path: &Path, sheet: usize) -> Result<Self> {
        let bytes = read_file(path)?;
        if matches!(extension(path).as_str(), "csv" | "tsv" | "txt") {
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            return Self::from_csv(&name, &bytes);
        }
        if bytes.starts_with(b"PK") {
            let mut z = zip::ZipArchive::new(Cursor::new(&bytes))?;
            let mut size = 0u64;
            ensure!(z.len() < 8192, "Слишком много частей книги");
            for i in 0..z.len() {
                size = size.saturating_add(z.by_index_raw(i)?.size());
                ensure!(size <= MAX_BYTES, "Слишком большая книга после распаковки");
            }
        }
        let mut book =
            open_workbook_auto_from_rs(Cursor::new(bytes)).context("Не удалось открыть таблицу")?;
        let title = book
            .sheet_names()
            .get(sheet)
            .context("Нет листа с таким номером")?
            .clone();
        let range = book.worksheet_range(&title)?;
        ensure!(
            range.width().saturating_mul(range.height()) <= MAX_CELLS,
            "Слишком много ячеек"
        );
        let lines = range
            .rows()
            .map(|row| row.iter().map(ToString::to_string).collect())
            .collect();
        Self::parse(title, lines)
    }
    pub fn csv(&self, delimiter: u8) -> Result<Vec<u8>> {
        let mut out = csv::WriterBuilder::new()
            .delimiter(delimiter)
            .terminator(csv::Terminator::CRLF)
            .from_writer(vec![0xef, 0xbb, 0xbf]);
        for row in std::iter::once(&self.headers).chain(&self.rows) {
            out.write_record(row.iter().map(|s| {
                // Avoid evaluating text as formulas in desktop spreadsheets.
                if s.trim_start().starts_with(['=', '+', '-', '@']) && s.parse::<f64>().is_err() {
                    format!("'{s}")
                } else {
                    s.to_owned()
                }
            }))?;
        }
        Ok(out.into_inner()?)
    }
    pub fn bytes(&self, ext: &str) -> Result<Vec<u8>> {
        match ext {
            "csv" => self.csv(b';'),
            "tsv" => self.csv(b'\t'),
            "xlsx" => Self::xlsx(std::slice::from_ref(self)),
            _ => bail!("Выберите .csv, .tsv или .xlsx"),
        }
    }

    pub fn xlsx(tables: &[Self]) -> Result<Vec<u8>> {
        Self::workbook(tables, &[])
    }

    /// The report title occupies the first spreadsheet row. Range offsets
    /// start at the first data row in the exported grid.
    pub(crate) fn report_xlsx(&self, spans: &[[usize; 4]]) -> Result<Vec<u8>> {
        Self::workbook(std::slice::from_ref(self), spans)
    }

    fn workbook(tables: &[Self], spans: &[[usize; 4]]) -> Result<Vec<u8>> {
        ensure!(!tables.is_empty(), "Нет таблиц для экспорта");
        let mut wb = Workbook::new();
        let header = Format::new()
            .set_bold()
            .set_font_color(Color::White)
            .set_background_color(Color::RGB(0x1e5ac5));
        let mut names = BTreeSet::new();
        for table in tables {
            ensure!(!table.headers.is_empty(), "Нет столбцов");
            let sheet = wb.add_worksheet();
            let title = table
                .title
                .trim()
                .replace(['[', ']', '/', '\\', '?', ':', '*', '\''], " ");
            let base = if title.trim().is_empty() {
                "Данные"
            } else {
                title.trim()
            };
            let mut name = base.chars().take(31).collect::<String>();
            for id in 2.. {
                if names.insert(name.to_lowercase()) {
                    break;
                }
                name = format!("{} {id}", base.chars().take(22).collect::<String>());
            }
            sheet.set_name(name)?;
            sheet.set_freeze_panes(1, 1)?;
            sheet.set_row_height(0, 22.)?;
            for (index, h) in table.headers.iter().enumerate() {
                let col = index.try_into()?;
                sheet.write_string_with_format(0, col, h, &header)?;
                let width = table
                    .rows
                    .iter()
                    .take(500)
                    .filter_map(|r| r.get(index))
                    .map(|s| s.chars().count())
                    .max()
                    .unwrap_or(1)
                    .max(h.chars().count());
                sheet.set_column_width(col, (width + 5).clamp(12, 65) as f64)?;
            }
            for (idx, row) in table.rows.iter().enumerate() {
                let r = (idx + 1).try_into()?;
                for (i, value) in row.iter().enumerate() {
                    let col = i.try_into()?;
                    match table.kinds.get(i).map(|s| s.as_str()) {
                        Some("Long" | "Double" | "Price" | "Currency")
                            if value.len() <= 15
                                && value.parse::<f64>().is_ok_and(f64::is_finite) =>
                        {
                            sheet.write_number(r, col, value.parse::<f64>()?)?;
                        }
                        Some("Boolean") if matches!(value.as_str(), "Да" | "Нет") => {
                            sheet.write_boolean(r, col, value == "Да")?;
                        }
                        _ => {
                            sheet.write_string(r, col, value)?;
                        }
                    }
                }
            }
            if spans.is_empty() {
                sheet.autofilter(
                    0,
                    0,
                    table.rows.len().try_into()?,
                    (table.headers.len() - 1).try_into()?,
                )?;
            } else {
                // A filter can hide some rows of a vertical merge.
                let format = Format::new()
                    .set_text_wrap()
                    .set_align(rust_xlsxwriter::FormatAlign::Top);
                for &[r, c, end, last] in spans {
                    ensure!(
                        r <= end
                            && c <= last
                            && end < table.rows.len()
                            && last < table.headers.len(),
                        "Некорректная область объединения"
                    );
                    let text = table.rows[r].get(c).context("Не хватает столбцов")?;
                    sheet.merge_range(
                        (r + 1).try_into()?,
                        c.try_into()?,
                        (end + 1).try_into()?,
                        last.try_into()?,
                        text,
                        &format,
                    )?;
                }
            }
        }
        Ok(wb.save_to_buffer()?)
    }

    pub fn catalog(db: &Database, q: Id) -> Result<Self> {
        let group = db.qualifier(q).context("Нет классификатора")?;
        let mut t = Self {
            title: group.get("QUALIFIER_NAME").into(),
            ..Default::default()
        };
        let mut cols = db.columns(q);
        cols.sort_by_key(|r| r.attr() != group.id("ATTRIBUTE_FOR_NAME"));
        let tree = db.item_tree(q);
        let nested = tree.iter().any(|(_, depth)| *depth > 0);
        if nested {
            t.headers.push(DEPTH.into());
            t.kinds.push("Long".into());
        }
        for c in &cols {
            t.headers.push(c.get("ATTRIBUTE_NAME").into());
            t.kinds.push(db.kind(c.attr()).into());
        }
        for (id, depth) in tree {
            let mut row = vec![];
            if nested {
                row.push(depth.to_string());
            }
            row.extend(cols.iter().map(|col| db.cell(id, col.attr())));
            t.rows.push(row);
        }
        Ok(t)
    }
    pub fn matrix(db: &Database, attr: Id) -> Result<Self> {
        let config = db
            .rows("element_list_properties")
            .iter()
            .find(|r| r.attr() == attr)
            .context("Матрица не найдена")?;
        let title = db
            .attribute(attr)
            .context("Нет атрибута")?
            .get("ATTRIBUTE_NAME");
        let mut table = Self {
            title: title.into(),
            headers: vec![title.into()],
            ..Default::default()
        };
        let cols = db.item_tree(config.id("QUALIFIER2"));
        let links = db
            .rows("element_lists")
            .iter()
            .filter(|r| r.attr() == attr)
            .map(|r| {
                (
                    (r.id("ELEMENT1_ID"), r.id("ELEMENT2_ID")),
                    r.get("CONNECTION_TYPE"),
                )
            })
            .collect::<BTreeMap<_, _>>();
        table
            .headers
            .extend(cols.iter().map(|(id, _)| db.label(*id).to_owned()));
        for (id, _) in db.item_tree(config.id("QUALIFIER1")) {
            let mut row = vec![db.label(id).to_owned()];
            row.extend(cols.iter().map(|(other, _)| {
                match links.get(&(id, *other)) {
                    Some(&"") => "×",
                    Some(s) => s,
                    None => "",
                }
                .to_owned()
            }));
            table.rows.push(row);
        }
        Ok(table)
    }
}

impl Project {
    /// Import into a new qualifier in one transaction. A malformed cell never
    /// leaves an incomplete classifier or attribute behind.
    pub fn import_grid(&mut self, grid: &Grid, name: &str) -> Result<Id> {
        let mut next = self.clone();
        let q = next.add_catalog(name)?;
        let first = usize::from(grid.headers.first().is_some_and(|h| h == DEPTH));
        ensure!(grid.headers.len() > first, "Не найден столбец названий");
        let mut columns = vec![];
        for (i, h) in grid.headers.iter().enumerate().skip(first + 1) {
            let kind = grid.kinds.get(i).map_or("Text", String::as_str);
            let kind = match kind {
                "Double" | "Long" | "Boolean" | "Date" | "Currency" => kind,
                _ => "Text",
            };
            columns.push(next.add_column(q, h, kind, -1)?);
        }
        // A newly created qualifier has no formulas or existing children.
        // Track the last sibling at each depth instead of sorting the entire
        // growing tree before appending every single item.
        let mut path = vec![(-1, -1)];
        for (index, row) in grid.rows.iter().enumerate() {
            ensure!(
                row.len() == grid.headers.len(),
                "Неверная ширина строки {}",
                index + 2
            );
            let depth = if first == 1 {
                row[0].parse::<usize>().context("Неверный уровень")?
            } else {
                0
            };
            ensure!(
                depth < path.len(),
                "Пропущен уровень в строке {}",
                index + 2
            );
            let label = &row[first];
            ensure!(
                !label.trim().is_empty(),
                "Строка {}. Укажите название элемента",
                index + 2
            );
            let (parent, previous) = path[depth];
            let item = next.allocate();
            next.db.put_element(item, q, label, parent, previous);
            path.truncate(depth + 1);
            path[depth].1 = item;
            path.push((item, -1));
            for (attr, value) in columns.iter().zip(row.iter().skip(first + 1)) {
                if !value.is_empty() {
                    next.db
                        .set_cell_raw(item, *attr, value)
                        .with_context(|| format!("Строка {}", index + 2))?;
                }
            }
        }
        *self = next;
        Ok(q)
    }
}
