//! Open the input once. Sheet previews and import use the same bytes even
//! if another application replaces the file during the dialog.
use super::{
    BTreeSet, Context, Grid, MAX_BYTES, MAX_CELLS, Path, Result, cell_text, ensure, extension,
    read_file,
};
use calamine::{
    Data, DataRef, Reader, SheetType, SheetVisible, Sheets, open_workbook_auto_from_rs,
};
use std::io::Cursor;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct Worksheet {
    /// Zero-based index in the original file, including non-worksheet tabs.
    pub index: usize,
    pub title: String,
    pub hidden: bool,
}

enum Input {
    Csv(Vec<u8>, bool),
    Book(Box<Sheets<Cursor<Arc<[u8]>>>>),
}

pub struct TableFile {
    source: Input,
    sheets: Vec<Worksheet>,
}
impl TableFile {
    pub fn open(path: &Path) -> Result<Self> {
        let bytes = read_file(path)?;
        if matches!(extension(path).as_str(), "csv" | "tsv" | "txt") {
            let name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            return Ok(Self {
                source: Input::Csv(bytes, extension(path) == "tsv"),
                sheets: vec![Worksheet {
                    index: 0,
                    title: name,
                    hidden: false,
                }],
            });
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
        let book = open_workbook_auto_from_rs(Cursor::new(Arc::<[u8]>::from(bytes)))
            .context("Не удалось открыть таблицу")?;
        let sheets: Vec<_> = book
            .sheets_metadata()
            .iter()
            .enumerate()
            .filter(|(_, s)| s.typ == SheetType::WorkSheet)
            .map(|(index, s)| Worksheet {
                index,
                title: s.name.clone(),
                hidden: s.visible != SheetVisible::Visible,
            })
            .collect();
        ensure!(!sheets.is_empty(), "В книге нет листов с таблицами");
        Ok(Self {
            source: Input::Book(Box::new(book)),
            sheets,
        })
    }

    pub fn sheets(&self) -> &[Worksheet] {
        &self.sheets
    }

    /// Keep the corner and both axes as data. A matrix name may equal a
    /// column name and the corner may be blank. Never pad a short CSV row.
    pub fn matrix_grid(&mut self, index: usize) -> Result<Grid> {
        let title = &self
            .sheets
            .iter()
            .find(|s| s.index == index)
            .context("Нет листа с таким номером")?
            .title;
        let rows = match &mut self.source {
            Input::Csv(bytes, tab) => {
                let text = std::str::from_utf8(bytes).context("Ожидался файл в кодировке UTF-8")?;
                let delimiter = if *tab { '\t' } else { matrix_separator(text) };
                super::matrix::delimited(text, delimiter)?
            }
            Input::Book(book) => read_sheet(book, title, &mut Budget::default())
                .with_context(|| format!("Лист «{title}»"))?,
        };
        let mut lines = rows.into_iter();
        let headers = lines.next().context("Нет заголовков матрицы")?;
        ensure!(
            headers.len() >= 2 && !lines.as_slice().is_empty(),
            "Нужны заголовки строк, столбцов и ячейки данных"
        );
        Ok(Grid {
            title: title.clone(),
            headers,
            rows: lines.collect(),
            ..Default::default()
        })
    }

    pub fn read_visible(&mut self) -> Result<Vec<Grid>> {
        let selected = self
            .sheets
            .iter()
            .filter(|s| !s.hidden)
            .map(|s| s.index)
            .collect::<Vec<_>>();
        ensure!(!selected.is_empty(), "В книге нет видимых листов");
        self.read(&selected)
    }

    /// Keep the caller's order. Hidden sheets require an explicit index.
    pub fn read(&mut self, selected: &[usize]) -> Result<Vec<Grid>> {
        ensure!(!selected.is_empty(), "Выберите хотя бы один лист");
        let mut budget = Budget::default();
        let mut seen = BTreeSet::new();
        let mut result = Vec::new();
        for &idx in selected {
            ensure!(seen.insert(idx), "Лист выбран дважды");
            let title = &self
                .sheets
                .iter()
                .find(|s| s.index == idx)
                .context("Нет листа с таким номером")?
                .title;
            let grid = match &mut self.source {
                Input::Csv(bytes, _) => Grid::from_csv(title, bytes),
                Input::Book(book) => read_sheet(book, title, &mut budget)
                    .and_then(|rows| Grid::parse(title.to_owned(), rows)),
            }
            .with_context(|| format!("Лист «{title}»"))?;
            result.push(grid);
        }
        Ok(result)
    }
}

#[derive(Default)]
struct Budget {
    cells: usize,
    bytes: u64,
}

impl Budget {
    fn reserve(&mut self, count: usize) -> Result<()> {
        self.cells = self.cells.saturating_add(count);
        ensure!(
            self.cells <= MAX_CELLS,
            "Слишком много ячеек в выбранных листах. Выберите меньше листов."
        );
        Ok(())
    }
    fn text(&mut self, cell: &Data, pos: (u32, u32)) -> Result<String> {
        if let Data::Error(error) = cell {
            anyhow::bail!(
                "Строка {}, столбец {}. Ошибка в ячейке {error}",
                pos.0 as u64 + 1,
                pos.1 as u64 + 1
            );
        }
        let text = cell_text(cell);
        self.bytes = self.bytes.saturating_add(text.len() as u64);
        ensure!(
            self.bytes <= MAX_BYTES,
            "Слишком большой объём текста в выбранных листах"
        );
        Ok(text)
    }
}

fn matrix_separator(text: &str) -> char {
    let (mut quote, mut semis, mut commas) = (false, 0, 0);
    for c in text.chars() {
        match c {
            '"' => quote = !quote,
            '\t' if !quote => return '\t',
            '\n' | '\r' if !quote => break,
            ';' if !quote => semis += 1,
            ',' if !quote => commas += 1,
            _ => {}
        }
    }
    if semis >= commas { ';' } else { ',' }
}

fn read_sheet(
    book: &mut Sheets<Cursor<Arc<[u8]>>>,
    title: &str,
    budget: &mut Budget,
) -> Result<Vec<Vec<String>>> {
    // Check the occupied rectangle before expanding a sparse Excel worksheet
    // to a dense matrix. A single cell far below the table can span millions
    // of otherwise empty rows. Formatting-only cells do not count.
    let rows = match book {
        Sheets::Xlsx(xlsx) => {
            let mut reader = xlsx.worksheet_cells_reader(title)?;
            sparse(budget, || Ok(reader.next_cell()?))?
        }
        Sheets::Xlsb(xlsb) => {
            let mut reader = xlsb.worksheet_cells_reader(title)?;
            sparse(budget, || Ok(reader.next_cell()?))?
        }
        Sheets::Ods(_) | Sheets::Xls(_) => {
            let range = book.worksheet_range(title)?;
            budget.reserve(range.width().saturating_mul(range.height()))?;
            let (top, left) = range.start().unwrap_or_default();
            range
                .rows()
                .enumerate()
                .map(|(r, row)| {
                    row.iter()
                        .enumerate()
                        .map(|(c, cell)| budget.text(cell, (top + r as u32, left + c as u32)))
                        .collect()
                })
                .collect::<Result<_>>()?
        }
    };
    Ok(rows)
}

fn sparse<'a>(
    budget: &mut Budget,
    mut next: impl FnMut() -> Result<Option<calamine::Cell<DataRef<'a>>>>,
) -> Result<Vec<Vec<String>>> {
    let mut values = Vec::new();
    let mut top = u32::MAX;
    let mut left = u32::MAX;
    let mut bottom = 0;
    let mut right = 0;
    while let Some(cell) = next()? {
        if matches!(cell.get_value(), DataRef::Empty) {
            continue;
        }
        let (r, c) = cell.get_position();
        let text = budget.text(&Data::from(cell.get_value().clone()), (r, c))?;
        if text.is_empty() {
            continue;
        }
        top = top.min(r);
        left = left.min(c);
        bottom = bottom.max(r);
        right = right.max(c);
        ensure!(values.len() < MAX_CELLS, "Слишком много заполненных ячеек");
        values.push((r, c, text));
    }
    ensure!(!values.is_empty(), "Нет заполненных ячеек");
    let width = (right - left) as usize + 1;
    let height = (bottom - top) as usize + 1;
    ensure!(width <= 16_384, "Слишком много столбцов");
    budget.reserve(width.saturating_mul(height))?;
    let mut rows = vec![vec![String::new(); width]; height];
    for (r, c, text) in values {
        rows[(r - top) as usize][(c - left) as usize] = text;
    }
    Ok(rows)
}
