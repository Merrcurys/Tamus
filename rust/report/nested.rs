//! Native nesting for HTML and Word. A rectangular projection for page
//! layout and spreadsheets, where each value occurs once in its own cell.
//! Blank space beside a smaller grid is covered by merged cells.
use super::{
    Block, Document, Line, MergedCell, Table,
    inline::{self, Marks},
};
use anyhow::{Result, ensure};
use std::collections::BTreeMap;

const MAX_CELLS: usize = 200_000;
const MAX_DEPTH: usize = 8;
#[derive(Default)]
struct Cost {
    cells: usize,
    blocks: usize,
    bytes: usize,
}
impl Cost {
    fn account(&mut self, blocks: &[Block], depth: usize) -> Result<()> {
        self.blocks += blocks.len();
        ensure!(self.blocks <= 30_000, "В отчёте больше 30 000 разделов");
        for block in blocks {
            self.bytes += 128;
            match block {
                Block::Line(line) => {
                    self.bytes +=
                        line.text.len() + line.props.weight() + line.marks.as_slice().len()
                }
                Block::Table(t) => {
                    ensure!(depth < MAX_DEPTH, "В отчёте больше восьми уровней таблиц");
                    self.cells += t.columns.len() * t.records().count();
                    ensure!(self.cells <= MAX_CELLS, "Слишком много ячеек в отчёте");
                    self.bytes += t.props.weight() + 32 * t.merged.len();
                    for c in &t.columns {
                        self.bytes += c.title.weight() + c.body.weight();
                    }
                    for row in std::iter::once(&t.headers).chain(&t.rows) {
                        self.bytes += 24 + row.iter().map(|v| 32 + v.len()).sum::<usize>();
                    }
                    for m in t.marks.values() {
                        self.bytes += 32 + m.as_slice().len();
                    }
                    for part in t.nested.values() {
                        self.bytes += 64;
                        self.account(part, depth + 1)?;
                    }
                }
            }
        }
        Ok(())
    }
}
impl Document {
    pub(super) fn check_complexity(&self) -> Result<usize> {
        let mut cost = Cost::default();
        cost.account(&self.blocks, 0)?;
        Ok(cost.bytes + 128 + self.title.len())
    }
    pub(super) fn rectangular(&self) -> Result<Option<Self>> {
        if !self
            .blocks
            .iter()
            .any(|b| matches!(b,Block::Table(t) if !t.nested.is_empty()))
        {
            return Ok(None);
        }
        self.check_complexity()?;
        let mut left = MAX_CELLS;
        let blocks = self
            .blocks
            .iter()
            .map(|b| match b {
                Block::Line(l) => Ok(Block::Line(l.clone())),
                Block::Table(t) => project(t, &mut left).map(Block::Table),
            })
            .collect::<Result<_>>()?;
        Ok(Some(Self {
            title: self.title.clone(),
            blocks,
        }))
    }
}

// Minimum consecutive integer tracks satisfying end >= start + length
// for every span. Columns shared by two tables grow only once.
struct Tracks(Vec<Vec<(usize, usize)>>);
impl Tracks {
    fn new(n: usize) -> Self {
        Self(vec![Vec::new(); n])
    }
    fn fit(&mut self, at: usize, span: usize, min: usize) {
        if span < min {
            self.0[at].push((at + span, min));
        }
    }
    fn cuts(self) -> Vec<usize> {
        let mut edges = vec![0; self.0.len() + 1];
        for (i, constraints) in self.0.into_iter().enumerate() {
            edges[i + 1] = edges[i + 1].max(edges[i] + 1);
            for (end, needed) in constraints {
                edges[end] = edges[end].max(edges[i] + needed);
            }
        }
        edges
    }
}
struct Detail {
    blocks: Vec<Block>,
    width: usize,
    height: usize,
}
impl Detail {
    fn new(parts: &[Block], left: &mut usize) -> Result<Self> {
        let mut width = 1;
        let mut height = 0;
        let mut blocks = Vec::new();
        for part in parts {
            match part {
                Block::Line(l) => {
                    height += 1;
                    blocks.push(Block::Line(l.clone()));
                }
                Block::Table(t) => {
                    let inner = project(t, left)?;
                    width = width.max(inner.columns.len());
                    height += inner.records().count();
                    blocks.push(Block::Table(inner));
                }
            }
        }
        ensure!(height > 0, "Вложенная таблица пуста");
        Ok(Self {
            blocks,
            width,
            height,
        })
    }
    fn render(&self, out: &mut Grid, area: MergedCell) {
        let y = |row| area.row + scale(row, area.rows, self.height);
        let mut offset = 0;
        for block in &self.blocks {
            match block {
                Block::Line(Line { text, marks, .. }) => {
                    out.place(
                        MergedCell {
                            row: y(offset),
                            rows: y(offset + 1) - y(offset),
                            ..area
                        },
                        text,
                        marks.as_slice(),
                        false,
                    );
                    offset += 1;
                }
                Block::Table(table) => {
                    let x = |col| area.column + scale(col, area.columns, table.columns.len());
                    for (header, row) in table.visible() {
                        for cell in row {
                            let a = cell.area;
                            let r = offset + a.row;
                            out.place(
                                MergedCell {
                                    row: y(r),
                                    rows: y(r + a.rows) - y(r),
                                    column: x(a.column),
                                    columns: x(a.column + a.columns) - x(a.column),
                                },
                                cell.value,
                                cell.marks,
                                header,
                            );
                        }
                    }
                    offset += table.records().count();
                }
            }
        }
    }
}
fn scale(value: usize, space: usize, count: usize) -> usize {
    ((value as u64) * (space as u64) / (count as u64)) as usize
}
struct Grid {
    values: Vec<Vec<String>>,
    merged: Vec<MergedCell>,
    marks: BTreeMap<(usize, usize), Marks>,
}
impl Grid {
    fn place(&mut self, area: MergedCell, text: &str, marks: &[u8], bold: bool) {
        self.values[area.row][area.column] = text.to_owned();
        if area.rows > 1 || area.columns > 1 {
            self.merged.push(area);
        }
        if !marks.is_empty() || (bold && !text.is_empty()) {
            let mut style = Marks::default();
            if bold {
                let mut flags = vec![inline::BOLD; text.len()];
                for (b, m) in flags.iter_mut().zip(marks) {
                    *b |= *m;
                }
                style.add_slice(0, &flags);
            } else {
                style.add_slice(0, marks);
            }
            self.marks.insert((area.row, area.column), style);
        }
    }
}

fn project(t: &Table, left: &mut usize) -> Result<Table> {
    let n = t.columns.len();
    let m = t.records().count();
    ensure!(
        n > 0 && m > 0 && n <= 128 && m <= MAX_CELLS,
        "Неверный размер таблицы"
    );
    if t.nested.is_empty() {
        ensure!(n * m <= *left, "Слишком много ячеек в отчёте");
        *left -= n * m;
        return Ok(t.clone());
    }
    let mut details = BTreeMap::new();
    let mut columns = Tracks::new(n);
    let mut rows = Tracks::new(m);
    for (_, row) in t.visible() {
        for cell in row.into_iter().filter(|c| !c.parts.is_empty()) {
            let a = cell.area;
            let inner = Detail::new(cell.parts, left)?;
            columns.fit(a.column, a.columns, inner.width);
            rows.fit(a.row, a.rows, inner.height);
            details.insert((a.row, a.column), inner);
        }
    }
    let x = columns.cuts();
    let y = rows.cuts();
    let width = x[n];
    let height = y[m];
    ensure!(
        width <= 128,
        "Для плоской таблицы нужно не более 128 столбцов с учётом вложений"
    );
    ensure!(
        height <= *left / width,
        "Вложенные таблицы дают больше 200 000 ячеек. Разделите отчёт"
    );
    *left -= width * height;
    let mut grid = Grid {
        values: vec![vec![String::new(); width]; height],
        merged: Vec::new(),
        marks: BTreeMap::new(),
    };
    for (_, row) in t.visible() {
        for cell in row {
            let a = cell.area;
            let area = MergedCell {
                row: y[a.row],
                rows: y[a.row + a.rows] - y[a.row],
                column: x[a.column],
                columns: x[a.column + a.columns] - x[a.column],
            };
            if let Some(detail) = details.get(&(a.row, a.column)) {
                detail.render(&mut grid, area);
            } else {
                grid.place(area, cell.value, cell.marks, false);
            }
        }
    }
    grid.merged.sort_unstable_by_key(|a| (a.row, a.column));
    let headers = if t.header_rows == 0 {
        vec![String::new(); width]
    } else {
        grid.values.remove(0)
    };
    let columns = t
        .columns
        .iter()
        .enumerate()
        .flat_map(|(i, c)| std::iter::repeat_n(c.clone(), x[i + 1] - x[i]))
        .collect();
    Ok(Table {
        props: t.props.clone(),
        columns,
        headers,
        rows: grid.values,
        header_rows: y[t.header_rows],
        merged: grid.merged,
        marks: grid.marks,
        nested: BTreeMap::new(),
    })
}
