//! Use the same rectangular projection, cell ranges and emphasis as the
//! printed report. A report has a page title and may contain several tables.
//! Treat its contents as literal text, even when they start with "=" or a URL.
use super::{
    Block, Document, MergedCell, Table,
    format::{Decoration, Format},
    inline,
};
use crate::{render::Family, tabular::sheet_name};
use anyhow::{Result, ensure};
use rust_xlsxwriter::{
    Color, Format as Style, FormatAlign, FormatBorder, FormatUnderline, Workbook, Worksheet,
};

const INK: u32 = 0x192f4c;
const BLUE: u32 = 0x1e5ac5;
const LINE: u32 = 0xbccada;

impl Document {
    pub(super) fn xlsx(&self) -> Result<Vec<u8>> {
        if let Some(flat) = self.rectangular()? {
            return flat.xlsx();
        }
        let tables = self
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Table(t) => Some(t),
                _ => None,
            })
            .collect::<Vec<_>>();
        let count = tables.iter().map(|t| t.columns.len()).max().unwrap_or(1);
        ensure!(
            (1..=16_384).contains(&count),
            "Недопустимое число столбцов Excel"
        );
        let length: usize = self
            .blocks
            .iter()
            .map(|b| match b {
                Block::Table(t) => t.records().count(),
                Block::Line(_) => 1,
            })
            .sum();
        ensure!(
            length.saturating_mul(count) <= 1_000_000,
            "Слишком много ячеек для экспорта в таблицу"
        );

        let mut book = Workbook::new();
        let sheet = book.add_worksheet();
        sheet.set_name(sheet_name(&self.title))?;
        sheet
            .set_screen_gridlines(false)
            .set_paper_size(9)
            .set_margins(0.52, 0.52, 0.62, 0.66, 0.25, 0.28)
            .set_print_center_horizontally(true)
            .set_print_fit_to_pages(1, 0)
            .set_tab_color(Color::RGB(BLUE))
            .set_footer("&LTamus&R&P / &N");
        let wide = count > 5;
        if wide {
            sheet.set_landscape();
        }
        let total = if wide { 138. } else { 94. };
        // A shared grid can only have one set of column widths. Honour
        // explicitly sized columns when all tables have the same layout.
        let widths = if let Some(w) = tables.first().map(|t| t.widths())
            && w.len() == count
            && tables[1..]
                .iter()
                .all(|t| t.columns.len() == count && t.widths() == w)
        {
            let sum = w.iter().sum::<f64>();
            w.iter()
                .map(|value| (value * total / sum).max(10.))
                .collect::<Vec<_>>()
        } else {
            vec![(total / count as f64).max(10.); count]
        };
        for (i, &w) in widths.iter().enumerate() {
            sheet.set_column_width(i as u16, w)?;
        }
        // Repeat column names only if the entire remainder is one table.
        // Another table or a signature must not inherit unrelated labels.
        let repeat = match self.blocks.as_slice() {
            [Block::Table(t)] if t.header_rows <= 6 => t.header_rows as u32,
            _ => 0,
        };
        sheet.set_repeat_rows(0, repeat)?;
        sheet.set_freeze_panes(repeat + 1, 0)?;
        let mut page = Page {
            sheet,
            widths,
            heights: vec![0.; length + 1],
            rich_runs: 0,
        };
        let row_area = |row| MergedCell {
            row,
            column: 0,
            rows: 1,
            columns: count,
        };
        let title = Format {
            family: Family::Sans,
            size: 15.,
            style: 1,
            align: "left",
            color: Some(0xffffff),
            background: Some(BLUE),
            decoration: Decoration::None,
        };
        page.write(row_area(0), &self.title, &[], title, 0, true)?;
        let mut at = 1;
        for block in &self.blocks {
            match block {
                Block::Line(line) => {
                    let style = line.props.format();
                    page.write(
                        row_area(at),
                        &line.text,
                        line.marks.as_slice(),
                        style,
                        0,
                        false,
                    )?;
                    at += 1;
                }
                Block::Table(t) => {
                    page.table(at, t)?;
                    at += t.records().count();
                }
            }
        }
        for (i, height) in page.heights.into_iter().enumerate() {
            // The XLSX row limit is 409 points. Keep the whole text in the
            // cell even when the viewer cannot show it on one printed row.
            page.sheet
                .set_row_height(i as u32, height.clamp(22., 409.))?;
        }
        Ok(book.save_to_buffer()?)
    }
}

struct Page<'a> {
    sheet: &'a mut Worksheet,
    widths: Vec<f64>,
    heights: Vec<f64>,
    rich_runs: usize,
}

impl Page<'_> {
    fn table(&mut self, start: usize, table: &Table) -> Result<()> {
        let n = table.columns.len();
        let m = table.records().count();
        ensure!(
            n > 0 && table.header_rows <= m && table.records().all(|row| row.len() == n),
            "Нарушена сетка таблицы Excel"
        );
        // visible() clamps ranges for on-screen display. An invalid input
        // must never cover unrelated rows or silently drop a value on export.
        let mut until = vec![0; n];
        let mut previous = None;
        for area in &table.merged {
            let here = (area.row, area.column);
            ensure!(
                area.rows > 0
                    && area.columns > 0
                    && area.row.saturating_add(area.rows) <= m
                    && area.column.saturating_add(area.columns) <= n
                    && previous.is_none_or(|p| p < here)
                    && until[area.column..area.column + area.columns]
                        .iter()
                        .all(|end| *end <= area.row),
                "Некорректная область объединения"
            );
            until[area.column..area.column + area.columns].fill(area.row + area.rows);
            previous = Some(here);
        }
        for (row, (header, cells)) in table.visible().enumerate() {
            let fill = if header {
                0xe8eff9
            } else if (row - table.header_rows) % 2 == 1 {
                0xf5f8fc
            } else {
                0xffffff
            };
            for cell in cells {
                let mut area = cell.area;
                area.row += start;
                let mut style = cell.props.format();
                style.background.get_or_insert(fill);
                self.write(
                    area,
                    cell.value,
                    cell.marks,
                    style,
                    table.props.border(),
                    header,
                )?;
            }
        }
        Ok(())
    }

    fn write(
        &mut self,
        a: MergedCell,
        text: &str,
        marks: &[u8],
        mut f: Format,
        border: u8,
        header: bool,
    ) -> Result<()> {
        if header {
            f.style |= 1;
        }
        ensure!(
            text.encode_utf16().count() <= 32_767,
            "Строка {}, столбец {}. В ячейке больше 32 767 символов Excel",
            a.row + 1,
            a.column + 1
        );
        // Each run becomes a font record in sharedStrings. Avoid building
        // a workbook much larger than the original bounded document.
        let fragments = inline::runs(text, marks).take(4097).collect::<Vec<_>>();
        if fragments.len() > 1 {
            self.rich_runs += fragments.len();
            ensure!(
                fragments.len() <= 4096 && self.rich_runs <= 200_000,
                "Строка {}, столбец {}. Слишком много смен оформления в документе Excel",
                a.row + 1,
                a.column + 1
            );
        }
        let mut style = font(
            f,
            if fragments.len() == 1 {
                fragments[0].0
            } else {
                0
            },
        )
        .set_align(match f.align {
            "center" => FormatAlign::Center,
            "right" => FormatAlign::Right,
            "justify" => FormatAlign::Justify,
            _ => FormatAlign::Left,
        })
        .set_align(if header || a.rows == 1 {
            FormatAlign::VerticalCenter
        } else {
            FormatAlign::Top
        })
        .set_text_wrap();
        if matches!(f.align, "left" | "right") {
            style = style.set_indent(1);
        }
        if let Some(color) = f.background {
            style = style.set_background_color(Color::RGB(color));
        }
        if border > 0 {
            style = style
                .set_border(match border {
                    1 => FormatBorder::Thin,
                    2 => FormatBorder::Medium,
                    _ => FormatBorder::Thick,
                })
                .set_border_color(Color::RGB(LINE));
        }

        let row = a.row as u32;
        let col = a.column as u16;
        if a.rows > 1 || a.columns > 1 {
            self.sheet.merge_range(
                row,
                col,
                (a.row + a.rows - 1) as u32,
                (a.column + a.columns - 1) as u16,
                if fragments.len() > 1 { "" } else { text },
                &style,
            )?;
        } else if fragments.len() <= 1 {
            self.sheet
                .write_string_with_format(row, col, text, &style)?;
        }
        if fragments.len() > 1 {
            let fonts = fragments
                .iter()
                .map(|(flags, _)| font(f, *flags))
                .collect::<Vec<_>>();
            let rich = fonts
                .iter()
                .zip(fragments.iter().map(|(_, s)| *s))
                .collect::<Vec<_>>();
            self.sheet
                .write_rich_string_with_format(row, col, &rich, &style)?;
        }

        let points = self.widths[a.column..a.column + a.columns]
            .iter()
            .sum::<f64>()
            * 5.15;
        let width = (points - 2. * f.size).max(f.size);
        let style = if marks.iter().any(|flags| flags & inline::BOLD != 0) {
            f.style | 1
        } else {
            f.style
        };
        let lines = f.family.wrap(text, width, f.size, style).len().max(1);
        let height = (lines as f64 * f.size * 1.35 + if header { 12. } else { 9. }) / a.rows as f64;
        for target in &mut self.heights[a.row..a.row + a.rows] {
            *target = target.max(height);
        }
        Ok(())
    }
}

fn font(f: Format, flags: u8) -> Style {
    let name = match f.family {
        Family::Sans => "Arial",
        Family::Serif => "Times New Roman",
        Family::Mono => "Courier New",
    };
    let mut font = Style::new()
        .set_font_name(name)
        .set_font_size(f.size)
        .set_font_color(Color::RGB(f.color.unwrap_or(INK)));
    let style = f.style | i32::from(flags);
    if style & 1 != 0 {
        font = font.set_bold();
    }
    if style & 2 != 0 {
        font = font.set_italic();
    }
    if flags & inline::UNDERLINE != 0 || f.decoration == Decoration::Underline {
        font = font.set_underline(FormatUnderline::Single);
    }
    if flags & inline::STRIKE != 0 || f.decoration == Decoration::Strike {
        font = font.set_font_strikethrough();
    }
    font
}
