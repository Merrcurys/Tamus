//! Paginate a table with multiple heading rows and merged cells. A short
//! vertical group stays on one page. Oversized groups are split at a row
//! boundary or, for a very tall row, on a complete line of text.
use super::*;
use crate::report::MergedCell;

struct Cell {
    area: MergedCell,
    x: f64,
    width: f64,
    text: Vec<String>,
    format: Format,
}
#[derive(Clone, Copy)]
struct Part {
    row: usize,
    start: usize,
    count: usize,
}
struct Layout {
    cells: Vec<Cell>,
    // Visible cell indices for each row, including cells from earlier rows.
    visible: Vec<Vec<usize>>,
    lines: Vec<usize>,
    offsets: Vec<usize>,
    leading: f64,
    headers: usize,
    border: u8,
}
impl Layout {
    fn new(t: &Table, widths: &[f64]) -> Self {
        let n = t.rows.len() + usize::from(t.header_rows > 0);
        let mut lines = vec![1; n];
        let mut visible = vec![Vec::new(); n];
        let mut cells = Vec::new();
        let mut leading: f64 = 1.;
        for (_, row) in t.visible() {
            for c in row {
                let area = c.area;
                let x = LEFT + widths[..area.column].iter().sum::<f64>();
                let width = widths[area.column..area.column + area.columns]
                    .iter()
                    .sum::<f64>();
                let format = c.props.format();
                let text = format
                    .family
                    .wrap(c.value, width - 10., format.size, format.style);
                leading = leading.max(format.size * 1.23);
                if area.rows == 1 {
                    lines[area.row] = lines[area.row].max(text.len());
                }
                for indices in &mut visible[area.row..area.row + area.rows] {
                    indices.push(cells.len());
                }
                cells.push(Cell {
                    area,
                    x,
                    width,
                    text,
                    format,
                });
            }
        }
        // Single-row cells give lower bounds. Only grow the last row when
        // a spanning label still needs extra space across the entire band.
        for cell in &cells {
            let m = cell.area;
            if m.rows > 1 {
                let end = m.row + m.rows;
                let have = lines[m.row..end].iter().sum::<usize>();
                lines[end - 1] += cell.text.len().saturating_sub(have);
            }
        }
        let mut offsets = vec![0];
        for &n in &lines {
            offsets.push(offsets.last().unwrap() + n);
        }
        Self {
            cells,
            visible,
            lines,
            offsets,
            leading,
            headers: t.header_rows.min(n),
            border: t.props.border(),
        }
    }
    fn height(&self, first: usize, end: usize) -> f64 {
        (self.offsets[end] - self.offsets[first]) as f64 * self.leading + 8. * (end - first) as f64
    }
    fn group_end(&self, first: usize) -> usize {
        let mut end = first + 1;
        let mut i = first;
        while i < end {
            for &id in &self.visible[i] {
                let area = self.cells[id].area;
                end = end.max(area.row + area.rows);
            }
            i += 1;
        }
        end
    }

    fn draw(&self, out: &mut PageSet<'_>, parts: &[Part]) {
        for (i, p) in parts.iter().enumerate() {
            let header = p.row < self.headers;
            for &id in &self.visible[p.row] {
                let c = &self.cells[id];
                let area = c.area;
                if area.row < p.row && i > 0 {
                    continue;
                }
                let span = (area.row + area.rows - p.row).min(parts.len() - i);
                let lines = parts[i..i + span].iter().map(|p| p.count).sum::<usize>();
                let height = lines as f64 * self.leading + span as f64 * 8.;
                let fill = if header {
                    "#e6eefb"
                } else if (area.row - self.headers) % 2 == 1 {
                    "#f4f7fb"
                } else {
                    "white"
                };
                out.background(
                    Rect::new(c.x, out.y, c.width, height),
                    fill,
                    c.format,
                    self.border,
                );
                let skip = self.offsets[p.row] - self.offsets[area.row] + p.start;
                for (j, text) in c.text.iter().skip(skip).take(lines).enumerate() {
                    let y = out.y + 4. + c.format.size + j as f64 * self.leading;
                    out.line(
                        c.x + 5.,
                        c.width - 10.,
                        y,
                        text,
                        c.format,
                        if header { 0x153967 } else { INK },
                    );
                }
            }
            out.y += 8. + p.count as f64 * self.leading;
        }
    }

    fn paint(&self, out: &mut PageSet<'_>) -> Result<()> {
        let headers = (0..self.headers)
            .map(|row| Part {
                row,
                start: 0,
                count: self.lines[row],
            })
            .collect::<Vec<_>>();
        let hh = self.height(0, self.headers);
        let capacity = BOTTOM - TOP - hh;
        ensure!(
            capacity >= 8. + self.leading,
            "Заголовок таблицы не помещается на странице"
        );
        let mut room = BOTTOM - out.y - hh;
        let mut body = Vec::new();
        // Delay painting until a page is full so merged rectangles have the
        // exact height of their visible part, even across a page boundary.
        let flush = |out: &mut PageSet<'_>, body: &mut Vec<Part>| -> Result<()> {
            if !body.is_empty() {
                self.draw(out, &headers);
                self.draw(out, body);
                body.clear();
            }
            out.advance()
        };
        if room < 0. || (room < 8. + self.leading && self.headers < self.lines.len()) {
            flush(out, &mut body)?;
            room = capacity;
        }
        let mut first = self.headers;
        while first < self.lines.len() {
            let end = self.group_end(first);
            let band = self.height(first, end);
            if band > room && band <= capacity {
                flush(out, &mut body)?;
                room = capacity;
            }
            for row in first..end {
                let row_height = self.height(row, row + 1);
                if row_height > room && row_height <= capacity {
                    flush(out, &mut body)?;
                    room = capacity;
                }
                let mut start = 0;
                while start < self.lines[row] {
                    let available = ((room - 8. + 0.00001) / self.leading).floor() as usize;
                    if available == 0 {
                        flush(out, &mut body)?;
                        room = capacity;
                        continue;
                    }
                    let count = available.min(self.lines[row] - start);
                    body.push(Part { row, start, count });
                    room -= 8. + count as f64 * self.leading;
                    start += count;
                }
            }
            first = end;
        }
        self.draw(out, &headers);
        self.draw(out, &body);
        out.y += 10.;
        Ok(())
    }
}
pub(super) fn table(out: &mut PageSet<'_>, t: &Table, widths: &[f64]) -> Result<()> {
    Layout::new(t, widths).paint(out)
}
