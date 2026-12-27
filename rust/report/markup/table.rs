//! HTML table and DocBook CALS geometry. Values live only in the first
//! position of a merged rectangle. The other positions stay empty for TSV.
use crate::report::{Block, Column, MergedCell, Properties, Table, inline::Marks};
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;

const MAX_COLUMNS: usize = 128;
const MAX_CELLS: usize = 200_000;
#[derive(Default)]
pub(super) struct PendingTable {
    row: Vec<String>,
    marks: BTreeMap<(usize, usize), Marks>,
    rows: Vec<Vec<String>>,
    width: usize,
    header_rows: usize,
    heading: bool,
    data: bool,
    pub(super) body: bool,
    pub(super) started: bool,
    occupied: Vec<usize>,
    merges: Vec<MergedCell>,
    next: Option<(Option<usize>, usize, usize)>,
    names: BTreeMap<String, usize>,
    specs: BTreeMap<String, (usize, usize)>,
    position: usize,
    declared: Option<usize>,
    group_start: usize,
    nested: BTreeMap<(usize, usize), Vec<Block>>,
}
fn number(s: &str, max: usize) -> Result<usize> {
    s.trim()
        .parse::<usize>()
        .ok()
        .filter(|v| *v <= max)
        .with_context(|| format!("Неверная граница ячейки. Допустимо число до {max}"))
}
impl PendingTable {
    fn column(&self, name: &str) -> Result<usize> {
        self.names
            .get(name)
            .copied()
            .with_context(|| format!("Неизвестный столбец DocBook «{name}»"))
    }

    fn columns(&self, start: &str, end: &str) -> Result<(usize, usize)> {
        let start = self.column(start)?;
        let end = self.column(end)?;
        ensure!(start <= end, "Перепутаны границы объединённых столбцов");
        Ok((start, end + 1 - start))
    }
    pub(super) fn configure<'a>(
        &mut self,
        tag: &str,
        attr: impl Fn(&str) -> Option<&'a str>,
    ) -> Result<()> {
        match tag {
            "tgroup" => {
                ensure!(
                    self.rows.is_empty() && !self.started && self.width == 0,
                    "Для следующей группы столбцов создайте отдельную таблицу"
                );
                if let Some(cols) = attr("cols") {
                    let n = number(cols, MAX_COLUMNS)?;
                    ensure!(n > 0, "В таблице нет столбцов");
                    self.declared = Some(n);
                    self.width = n;
                }
            }
            "colspec" => {
                let col = if let Some(num) = attr("colnum") {
                    number(num, MAX_COLUMNS)?
                        .checked_sub(1)
                        .context("Нумерация столбцов начинается с 1")?
                } else {
                    self.position
                };
                ensure!(
                    col < self.declared.unwrap_or(MAX_COLUMNS) && col >= self.position,
                    "Неверный номер столбца DocBook"
                );
                if let Some(name) = attr("colname") {
                    ensure!(
                        name.len() <= 256 && self.names.insert(name.to_owned(), col).is_none(),
                        "Повторяется название столбца DocBook"
                    );
                }
                self.position = col + 1;
                self.width = self.width.max(self.position);
            }
            "spanspec" => {
                let name = attr("spanname").context("Укажите имя диапазона DocBook")?;
                let span = self.columns(
                    attr("namest").context("Не задан первый столбец диапазона")?,
                    attr("nameend").context("Не задан последний столбец диапазона")?,
                )?;
                ensure!(
                    name.len() <= 256
                        && self.specs.len() < 1024
                        && self.specs.insert(name.to_string(), span).is_none(),
                    "Неверное имя диапазона DocBook"
                );
            }
            "td" | "th" | "entry" => {
                if tag == "th" && !matches!(attr("scope"), Some("row" | "rowgroup")) {
                    self.heading = true;
                } else {
                    self.data = true;
                }
                let (column, width) = if let Some(name) = attr("spanname") {
                    let &(c, w) = self
                        .specs
                        .get(name)
                        .context("Неизвестный диапазон DocBook")?;
                    (Some(c), w)
                } else if attr("namest").is_some() || attr("nameend").is_some() {
                    let (c, w) = self.columns(
                        attr("namest").context("Не задан первый столбец")?,
                        attr("nameend").context("Не задан последний столбец")?,
                    )?;
                    (Some(c), w)
                } else {
                    let col = attr("colname").map(|v| self.column(v)).transpose()?;
                    (col, number(attr("colspan").unwrap_or("1"), MAX_COLUMNS)?)
                };
                ensure!(width > 0, "В объединении должен быть хотя бы один столбец");
                let height = if let Some(extra) = attr("morerows") {
                    number(extra, MAX_CELLS - 1)? + 1
                } else {
                    number(attr("rowspan").unwrap_or("1"), MAX_CELLS)?
                };
                self.next = Some((column, width, height));
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn push(&mut self, text: &str, marks: Marks, parts: Vec<Block>) -> Result<()> {
        let (position, columns, rows) = self.next.take().unwrap_or((None, 1, 1));
        let row = self.rows.len();
        let mut column = position.unwrap_or(self.row.len());
        ensure!(column >= self.row.len(), "Нарушен порядок ячеек в строке");
        if position.is_none() {
            while self.occupied.get(column).is_some_and(|&end| end > row) {
                column += 1;
            }
        }
        let end = column + columns;
        ensure!(end <= MAX_COLUMNS, "В таблице больше 128 столбцов");
        ensure!(
            self.declared.is_none_or(|n| end <= n),
            "Ячейка выходит за объявленное число столбцов"
        );
        self.width = self.width.max(end);
        self.occupied.resize(self.width, 0);
        let occupied = &mut self.occupied[column..end];
        ensure!(
            occupied.iter().all(|&end| end <= row),
            "Ячейки таблицы пересекаются в строке {}",
            row + 1
        );
        // HTML rowspan=0 reaches the end of the current row group.
        occupied.fill(if rows == 0 { usize::MAX } else { row + rows });
        if columns != 1 || rows != 1 {
            self.merges.push(MergedCell {
                row,
                column,
                rows,
                columns,
            });
        }
        self.row.resize(end, String::new());
        if parts.is_empty() {
            self.row[column] = text.trim().to_owned();
            if !marks.is_empty() {
                self.marks.insert((row, column), marks);
            }
        } else {
            self.nested.insert((row, column), parts);
        }
        self.started = true;
        Ok(())
    }
    pub(super) fn end_row(&mut self, header: bool, previous: usize) -> Result<()> {
        if self.started && (self.width != 0 || !self.row.is_empty()) {
            ensure!(
                previous + (self.rows.len() + 1) * self.width <= MAX_CELLS,
                "Слишком большая таблица в отчёте"
            );
            if (header || self.heading && !self.data)
                && !self.body
                && self.header_rows == self.rows.len()
            {
                self.header_rows += 1;
            }
            self.rows.push(std::mem::take(&mut self.row));
        }
        self.started = false;
        self.heading = false;
        self.data = false;
        Ok(())
    }
    pub(super) fn end_group(&mut self) -> Result<()> {
        for m in &mut self.merges[self.group_start..] {
            if m.rows == 0 {
                m.rows = self.rows.len() - m.row;
            }
            if m.row + m.rows > self.rows.len() {
                bail!("Объединение выходит за последнюю строку раздела таблицы");
            }
            ensure!(
                m.row >= self.header_rows || m.row + m.rows <= self.header_rows,
                "Объединение пересекает границу заголовка таблицы"
            );
        }
        self.group_start = self.merges.len();
        for end in &mut self.occupied {
            if *end == usize::MAX {
                *end = self.rows.len();
            }
        }
        Ok(())
    }
    pub(super) fn finish(mut self, previous: &mut usize) -> Result<Option<Table>> {
        self.end_group()?;
        if self.width == 0 || self.rows.is_empty() {
            return Ok(None);
        }
        *previous += self.width * self.rows.len();
        ensure!(*previous <= MAX_CELLS, "Слишком много ячеек в отчёте");
        for row in &mut self.rows {
            row.resize(self.width, String::new());
        }
        let headers = if self.header_rows > 0 {
            self.rows.remove(0)
        } else {
            vec![String::new(); self.width]
        };
        let columns = headers.iter().map(|name| Column::new(name, "")).collect();
        let mut props = Properties::default();
        props.set("Border", 1);
        self.merges.retain(|m| m.rows > 1 || m.columns > 1);
        Ok(Some(Table {
            props,
            columns,
            headers,
            rows: self.rows,
            header_rows: self.header_rows,
            merged: self.merges,
            marks: self.marks,
            nested: self.nested,
        }))
    }
}
