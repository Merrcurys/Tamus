use super::{Format, alignment, runs};
use crate::report::Table;
use anyhow::{Result, ensure};
use std::io::Write;

// Word needs a cell at the start of every row covered by a vertical
// merge. The same horizontal span must be repeated on the continuation.
#[derive(Clone, Copy)]
struct Region {
    until: usize,
    columns: usize,
    format: Format,
    fill: u32,
}

fn grid(t: &Table) -> Vec<u32> {
    let mut x = 0.;
    let mut previous = 0;
    t.widths()
        .into_iter()
        .map(|width| {
            x += width * 20.;
            let edge = x.round() as u32;
            let width = edge - previous;
            previous = edge;
            width
        })
        .collect()
}

fn start(out: &mut impl Write, widths: &[u32], border: u8) -> Result<()> {
    out.write_all(br#"<w:tbl><w:tblPr><w:tblW w:w="10540" w:type="dxa"/><w:jc w:val="center"/>"#)?;
    if border > 0 {
        out.write_all(b"<w:tblBorders>")?;
        let size = 6 * border;
        for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
            write!(
                out,
                r#"<w:{side} w:val="single" w:sz="{size}" w:color="BCCADA"/>"#
            )?;
        }
        out.write_all(b"</w:tblBorders>")?;
    }
    out.write_all(
        br#"<w:tblLayout w:type="fixed"/><w:tblCellMar>
<w:top w:w="75" w:type="dxa"/><w:left w:w="90" w:type="dxa"/>
<w:bottom w:w="75" w:type="dxa"/><w:right w:w="90" w:type="dxa"/>
</w:tblCellMar></w:tblPr><w:tblGrid>"#,
    )?;
    for width in widths {
        write!(out, r#"<w:gridCol w:w="{width}"/>"#)?;
    }
    out.write_all(b"</w:tblGrid>")?;
    Ok(())
}

pub(super) fn write(out: &mut impl Write, t: &Table) -> Result<()> {
    let n = t.columns.len();
    ensure!(
        (1..=63).contains(&n),
        "Для Word оставьте в таблице от 1 до 63 столбцов"
    );
    if t.records().next().is_none() {
        return Ok(());
    }
    let widths = grid(t);
    start(out, &widths, t.props.border())?;
    let mut active: Vec<Option<Region>> = vec![None; n];
    for (row, (header, cells)) in t.visible().enumerate() {
        out.write_all(b"<w:tr>")?;
        if header {
            out.write_all(b"<w:trPr><w:tblHeader/></w:trPr>")?;
        }
        let mut cells = cells.into_iter();
        let mut col = 0;
        while col < n {
            let (region, merge, text, marks) =
                if let Some(region) = active[col].filter(|r| r.until > row) {
                    (region, Some("continue"), "", &[][..])
                } else {
                    let Some(cell) = cells.next().filter(|cell| cell.area.column == col) else {
                        anyhow::bail!("В строке {} нарушена сетка таблицы Word", row + 1);
                    };
                    let format = cell.props.format();
                    let default = if header {
                        0xe8eff9
                    } else if (row - t.header_rows) % 2 == 1 {
                        0xf5f8fc
                    } else {
                        0xffffff
                    };
                    let region = Region {
                        until: row + cell.area.rows,
                        columns: cell.area.columns,
                        format,
                        fill: format.background.unwrap_or(default),
                    };
                    let merge = (cell.area.rows > 1).then_some("restart");
                    if merge.is_some() {
                        active[col] = Some(region);
                    }
                    (region, merge, cell.value, cell.marks)
                };
            let span = region.columns;
            let width: u32 = widths[col..col + span].iter().sum();
            write!(out, r#"<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/>"#)?;
            if span > 1 {
                write!(out, r#"<w:gridSpan w:val="{span}"/>"#)?;
            }
            if let Some(value) = merge {
                write!(out, r#"<w:vMerge w:val="{value}"/>"#)?;
            }
            write!(
                out,
                r#"<w:shd w:val="clear" w:fill="{:06X}"/><w:vAlign w:val="{}"/></w:tcPr>"#,
                region.fill,
                if header { "center" } else { "top" }
            )?;
            out.write_all(br#"<w:p><w:pPr><w:pStyle w:val="TableText"/>"#)?;
            if header {
                out.write_all(b"<w:keepNext/>")?;
            }
            write!(
                out,
                r#"<w:jc w:val="{}"/></w:pPr>"#,
                alignment(region.format.align)
            )?;
            runs(
                out,
                text,
                marks,
                region.format,
                if header { 0x153967 } else { 0x192f4c },
            )?;
            out.write_all(b"</w:p></w:tc>")?;
            col += span;
        }
        out.write_all(b"</w:tr>")?;
    }
    out.write_all(b"</w:tbl>")?;
    Ok(())
}
