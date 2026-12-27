//! Interchange for classifier and report tables. All spreadsheet input is
//! treated as values, never macros or executable formula text.
use crate::{
    Database, Id, Project,
    storage::{MAX_BYTES, read_file},
};
use anyhow::{Context, Result, bail, ensure};
use rust_xlsxwriter::{Color, ExcelDateTime, Format, FormatAlign, Workbook};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

mod prices;
mod source;
pub use source::{TableFile, Worksheet};

type CurrencyColumns = BTreeMap<usize, String>;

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
        } else if value.len() > 1
            && value.starts_with(['0', '+'])
            && value.as_bytes()[1].is_ascii_digit()
        {
            "Text"
        } else if value.parse::<i64>().is_ok() {
            "Long"
        } else if value
            .strip_prefix('-')
            .unwrap_or(&value)
            .bytes()
            .all(|b| b.is_ascii_digit())
        {
            // An unbounded account or registration code must not round to f64.
            "Text"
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

// Excel stores dates as serial numbers with either the 1900 or the 1904
// epoch. A time has no timezone, so don't invent one or discard the time.
fn cell_text(cell: &calamine::Data) -> String {
    if let calamine::Data::DateTime(day) = cell
        && day.is_datetime()
        && day.as_f64() >= 0.
        && day.as_f64() < 2_958_466.
    {
        let (y, m, d, h, mi, s, ms) = day.to_ymd_hms_milli();
        let mut text = if day.as_f64() >= 1. || y == 1904 {
            format!("{y:04}-{m:02}-{d:02}")
        } else {
            String::new()
        };
        if text.is_empty() || (h, mi, s, ms) != (0, 0, 0, 0) {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&format!("{h:02}:{mi:02}:{s:02}"));
            if ms != 0 {
                text.push_str(&format!(".{ms:03}"));
            }
        }
        text
    } else {
        cell.to_string()
    }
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
        Ok(TableFile::open(path)?.read(&[sheet])?.remove(0))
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
        Self::workbook(tables, &[], &[])
    }

    /// The report title occupies the first spreadsheet row. Range offsets
    /// start at the first data row in the exported grid.
    pub(crate) fn report_xlsx(&self, spans: &[[usize; 4]]) -> Result<Vec<u8>> {
        Self::workbook(std::slice::from_ref(self), spans, &[])
    }

    fn workbook(
        tables: &[Self],
        spans: &[[usize; 4]],
        currencies: &[CurrencyColumns],
    ) -> Result<Vec<u8>> {
        ensure!(!tables.is_empty(), "Нет таблиц для экспорта");
        let mut wb = Workbook::new();
        let header = Format::new()
            .set_bold()
            .set_font_color(Color::White)
            .set_background_color(Color::RGB(0x1e5ac5))
            .set_align(FormatAlign::VerticalCenter)
            .set_align(FormatAlign::Left)
            .set_indent(1);
        let date = Format::new().set_num_format("dd.mm.yyyy");
        // Give common amounts two decimal places. For exact fractional
        // rates use the original precision, without a long optional mask.
        let amounts = (2..=13)
            .map(|n| Format::new().set_num_format(format!("#,##0.{}", "0".repeat(n))))
            .collect::<Vec<_>>();
        let level = Format::new()
            .set_align(FormatAlign::Center)
            .set_font_color(Color::RGB(0x536b83));
        let labels = (0..=7)
            .map(|d| {
                Format::new()
                    .set_align(FormatAlign::Left)
                    .set_indent(d)
                    .set_text_wrap()
            })
            .collect::<Vec<_>>();
        let wrapped = Format::new().set_text_wrap();
        let mut names = BTreeSet::new();
        let mut units = BTreeMap::<(&str, usize), Format>::new();
        for (page, table) in tables.iter().enumerate() {
            let code = |col: usize| {
                currencies
                    .get(page)
                    .and_then(|row| row.get(&col))
                    .map(String::as_str)
            };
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
            let nested = table.headers.len() > 1 && table.headers[0] == DEPTH;
            sheet.set_freeze_panes(1, if nested { 2 } else { 1 })?;
            sheet.set_row_height(0, 22.)?;
            sheet
                .set_paper_size(9)
                .set_print_fit_to_pages(1, 0)
                .set_repeat_rows(0, 0)?;
            if table.headers.len() > 5 {
                sheet.set_landscape();
            }
            if nested {
                sheet.group_symbols_above(true);
            }
            let mut widths = Vec::with_capacity(table.headers.len());
            for (index, h) in table.headers.iter().enumerate() {
                let col = index.try_into()?;
                sheet.write_string_with_format(0, col, h, &header)?;
                let width = table
                    .rows
                    .iter()
                    .take(500)
                    .filter_map(|r| r.get(index))
                    .flat_map(|s| s.lines().map(|line| line.chars().count()))
                    .max()
                    .unwrap_or(1)
                    .max(h.chars().count() + 4);
                let padding = if nested && index == 1 {
                    12
                } else if code(index).is_some() {
                    14
                } else {
                    5
                };
                let width = (width + padding).clamp(14, 65);
                sheet.set_column_width(col, width as f64)?;
                widths.push(width);
            }
            for (idx, row) in table.rows.iter().enumerate() {
                let r = (idx + 1).try_into()?;
                // Excel supports seven nested outlines. Keep the exact level
                // in the first column even when the hierarchy goes deeper.
                let depth = if nested {
                    row.first()
                        .and_then(|d| d.parse::<usize>().ok())
                        .unwrap_or_default()
                        .min(7)
                } else {
                    0
                };
                for _ in 0..depth {
                    sheet.group_rows(r, r)?;
                }
                for (i, value) in row.iter().enumerate() {
                    let col = i.try_into()?;
                    if nested
                        && i == 0
                        && let Ok(n) = value.parse::<u32>()
                    {
                        sheet.write_number_with_format(r, col, n, &level)?;
                        continue;
                    }
                    if nested && i == 1 {
                        sheet.write_string_with_format(r, col, value, &labels[depth])?;
                        continue;
                    }
                    match table.kinds.get(i).map(|s| s.as_str()) {
                        Some("Long" | "Double" | "Price" | "Currency")
                            if value.len() <= 15
                                && value.parse::<f64>().is_ok_and(f64::is_finite) =>
                        {
                            let number = value.parse::<f64>()?;
                            let precision = || {
                                crate::catalog::numeric::comparable(value)
                                    .split_once('.')
                                    .map_or(0, |(_, digits)| digits.len())
                            };
                            if let Some(unit) = code(i) {
                                let places =
                                    precision().max(crate::catalog::currency::digits(unit));
                                if places <= 13 {
                                    let format = units.entry((unit, places)).or_insert_with(|| {
                                        let decimals = if places == 0 {
                                            String::new()
                                        } else {
                                            format!(".{}", "0".repeat(places))
                                        };
                                        Format::new()
                                            .set_num_format(format!("#,##0{decimals} \"{unit}\""))
                                    });
                                    sheet.write_number_with_format(r, col, number, format)?;
                                } else {
                                    // Preserve a small amount in scientific notation.
                                    let format =
                                        units.entry((unit, usize::MAX)).or_insert_with(|| {
                                            Format::new().set_num_format(format!(
                                                "0.##############E+00 \"{unit}\""
                                            ))
                                        });
                                    sheet.write_number_with_format(r, col, number, format)?;
                                }
                            } else if matches!(table.kinds[i].as_str(), "Price" | "Currency")
                                && let Some(format) = amounts.get(precision().saturating_sub(2))
                            {
                                sheet.write_number_with_format(r, col, number, format)?;
                            } else {
                                sheet.write_number(r, col, number)?;
                            }
                        }
                        Some("Date")
                            if value.len() == 10
                                && chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok()
                                && let Ok(day) = ExcelDateTime::parse_from_str(value) =>
                        {
                            sheet.write_datetime_with_format(r, col, day, &date)?;
                        }
                        Some("Boolean") if matches!(value.as_str(), "Да" | "Нет") => {
                            sheet.write_boolean(r, col, value == "Да")?;
                        }
                        _ if spans.is_empty()
                            && (value.contains('\n')
                                || widths
                                    .get(i)
                                    .is_some_and(|w| value.chars().count() + 2 > *w)) =>
                        {
                            sheet.write_string_with_format(r, col, value, &wrapped)?;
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
        Ok(Self::catalog_values(db, q)?.0)
    }

    /// Export just the selected classifier, even if it is also a parent.
    pub fn export_catalog(db: &Database, q: Id, ext: &str) -> Result<(String, Vec<u8>)> {
        let (grid, columns) = Self::catalog_values(db, q)?;
        let bytes = if ext == "xlsx" {
            Self::workbook(std::slice::from_ref(&grid), &[], &[columns])?
        } else {
            grid.bytes(ext)?
        };
        Ok((grid.title, bytes))
    }
    fn catalog_values(db: &Database, q: Id) -> Result<(Self, CurrencyColumns)> {
        let mut currencies = CurrencyColumns::new();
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
            // Never insert arbitrary text from an RSF into an Excel number format.
            if let Some(code) = db
                .currency_code(c.attr())
                .filter(|s| s.len() == 3 && s.bytes().all(|c| c.is_ascii_uppercase()))
            {
                currencies.insert(t.headers.len(), code.to_owned());
            }
            t.headers.push(c.get("ATTRIBUTE_NAME").into());
            t.kinds.push(db.kind(c.attr()).into());
        }
        for (id, depth) in tree {
            let mut row = vec![];
            if nested {
                row.push(depth.to_string());
            }
            row.extend(cols.iter().map(|col| {
                if matches!(db.kind(col.attr()), "HTMLText" | "OtherElement") {
                    db.display_cell(id, col.attr())
                } else {
                    db.cell(id, col.attr())
                }
            }));
            t.rows.push(row);
        }
        Ok((t, currencies))
    }
    pub fn matrix(db: &Database, attr: Id) -> Result<Self> {
        let config = db
            .rows("element_list_properties")
            .iter()
            .find(|r| r.live() && r.attr() == attr)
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
            .filter(|r| r.live() && r.attr() == attr)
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
    /// Export a branch in the same preorder as the classifier sidebar.
    /// Folders with data are possible in legacy files. Keep those rows and
    /// any empty leaves that serve as templates, skip only empty parents.
    fn selected_catalogs(&self, root: Option<Id>) -> Result<Vec<Id>> {
        let tree = self.catalog_tree();
        let selection = if let Some(q) = root {
            if self.models.iter().any(|m| m.qualifier == q) {
                return Ok(vec![q]);
            }
            let start = tree
                .iter()
                .position(|e| e.qualifier == q)
                .context("Нет классификатора")?;
            let tail = &tree[start + 1..];
            let descendants = tail
                .iter()
                .take_while(|e| e.depth > tree[start].depth)
                .count();
            &tree[start..=start + descendants]
        } else {
            &tree
        };
        Ok(selection
            .iter()
            .filter(|e| e.children == 0 || e.records > 0)
            .map(|e| e.qualifier)
            .collect())
    }

    pub fn catalog_grids(&self, root: Option<Id>) -> Result<Vec<Grid>> {
        Ok(self.catalog_values(root)?.0)
    }
    fn catalog_values(&self, root: Option<Id>) -> Result<(Vec<Grid>, Vec<CurrencyColumns>)> {
        self.selected_catalogs(root)?
            .into_iter()
            .map(|q| {
                Grid::catalog_values(&self.db, q).with_context(|| {
                    format!(
                        "Классификатор «{}»",
                        self.db.qualifier(q).map_or("", |r| r.get("QUALIFIER_NAME"))
                    )
                })
            })
            .collect()
    }

    pub fn export_catalogs(&self, root: Option<Id>, ext: &str) -> Result<Vec<u8>> {
        if ext == "xlsx" {
            let (tables, units) = self.catalog_values(root)?;
            return Grid::workbook(&tables, &[], &units);
        }
        let q = root.context("Укажите --catalog или книгу .xlsx для всех классификаторов")?;
        ensure!(
            !self.db.is_catalog_group(q),
            "Для группы выберите книгу .xlsx. Для CSV или TSV укажите один классификатор внутри группы."
        );
        Grid::catalog(&self.db, q)?.bytes(ext)
    }

    /// Import into a new qualifier in one transaction. A malformed cell never
    /// leaves an incomplete classifier or attribute behind.
    pub fn import_grid(&mut self, grid: &Grid, name: &str) -> Result<Id> {
        let mut next = self.clone();
        let q = next.add_catalog(name)?;
        next.fill_catalog(q, grid)?;
        *self = next;
        Ok(q)
    }

    /// Import an entire selection under one new group in one transaction.
    /// The caller can rename selected sheets without touching the source file.
    pub fn import_grids(&mut self, grids: &[Grid], group: &str) -> Result<Id> {
        ensure!(!grids.is_empty(), "Выберите хотя бы один лист");
        let mut next = self.clone();
        let q = next
            .add_catalog(group)
            .with_context(|| format!("Группа «{group}»"))?;
        let node = next
            .db
            .qualifier_node("QualifiersQualifier", q)
            .context("Не удалось создать группу")?;
        for grid in grids {
            next.add_catalog_at(&grid.title, node)
                .and_then(|id| next.fill_catalog(id, grid))
                .with_context(|| format!("Классификатор «{}»", grid.title))?;
        }
        *self = next;
        Ok(q)
    }

    fn fill_catalog(&mut self, q: Id, grid: &Grid) -> Result<()> {
        let first = usize::from(grid.headers.first().is_some_and(|h| h == DEPTH));
        ensure!(grid.headers.len() > first, "Не найден столбец названий");
        let mut columns = vec![];
        for (i, h) in grid.headers.iter().enumerate().skip(first + 1) {
            let kind = grid.kinds.get(i).map_or("Text", String::as_str);
            let kind = match kind {
                "Double" | "Long" | "Boolean" | "Date" | "Currency" => kind,
                _ => "Text",
            };
            columns.push(
                self.add_column(q, h, kind, -1)
                    .with_context(|| format!("Столбец «{h}»"))?,
            );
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
            let item = self.allocate();
            self.db.put_element(item, q, label, parent, previous);
            path.truncate(depth + 1);
            path[depth].1 = item;
            path.push((item, -1));
            for (i, (attr, value)) in columns.iter().zip(row.iter().skip(first + 1)).enumerate() {
                if !value.is_empty() {
                    self.db.set_cell_raw(item, *attr, value).with_context(|| {
                        format!(
                            "Строка {}, столбец «{}»",
                            index + 2,
                            grid.headers[first + 1 + i]
                        )
                    })?;
                }
            }
        }
        Ok(())
    }
}
