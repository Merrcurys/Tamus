use calamine::{Data, Reader, open_workbook_auto_from_rs};
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};
use std::io::Cursor;
use tamus::{Id, Project, catalog::CatalogDrop, tabular::Grid};

fn branch() -> (Project, Id, Id) {
    let mut p = Project::empty();
    let outside = p.add_catalog("За границей").unwrap();
    let q = p.add_catalog("Заявки").unwrap();
    let template = p.add_catalog("Шаблон").unwrap();
    let nested = p.group_catalog(q, "Папка").unwrap();
    let root = p.group_catalog(nested, "Логистика").unwrap();
    p.move_catalog(template, CatalogDrop::Before(q)).unwrap();
    p.move_catalog(outside, CatalogDrop::After(root)).unwrap();
    let other = p.add_catalog("Курьеры").unwrap();
    p.move_catalog(other, CatalogDrop::Inside(root)).unwrap();
    let code = p.add_column(q, "Номер", "Text", -1).unwrap();
    let date = p.add_column(q, "Срок", "Date", -1).unwrap();
    let top = p.add_item(q, -1, "Уфа").unwrap();
    let sub = p.add_item(q, top, "=SUM(1,2)").unwrap();
    p.db.set_cell(sub, code, "000821").unwrap();
    p.db.set_cell(sub, date, "2024-02-29").unwrap();
    p.add_item(other, -1, "Отдел 1").unwrap();
    (p, root, q)
}

#[test]
fn branch_export_tracks_tree_order_keeps_empty_leaves_and_stops_at_siblings() {
    let (p, root, q) = branch();
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let list = |r| {
        p.catalog_grids(r)
            .unwrap()
            .into_iter()
            .map(|x| (x.title, x.rows.len()))
            .collect::<Vec<_>>()
    };
    let mut inside = vec![
        ("Шаблон".to_string(), 0),
        ("Заявки".into(), 2),
        ("Курьеры".into(), 1),
    ];
    assert_eq!(list(Some(root)), inside);
    assert_eq!(list(Some(q)), inside[1..2]);
    inside.push(("За границей".into(), 0));
    assert_eq!(list(None), inside);
    assert!(
        p.export_catalogs(Some(root), "tsv")
            .unwrap_err()
            .to_string()
            .contains(".xlsx")
    );
    assert!(p.export_catalogs(Some(-100), "xlsx").is_err());
    let bytes = p.export_catalogs(Some(q), "csv").unwrap();
    assert!(String::from_utf8(bytes).unwrap().contains("'=SUM(1,2)"));
}

#[test]
fn workbook_preserves_tree_codes_typed_dates_and_literal_formulas() {
    let (p, root, q) = branch();
    let bytes = p.export_catalogs(Some(root), "xlsx").unwrap();
    let mut wb = open_workbook_auto_from_rs(Cursor::new(&bytes)).unwrap();
    assert_eq!(wb.sheet_names(), ["Шаблон", "Заявки", "Курьеры"]);
    let cells = wb.worksheet_range("Заявки").unwrap();
    assert_eq!(cells[(2, 0)], Data::Float(1.));
    assert_eq!(cells[(2, 1)], Data::String("=SUM(1,2)".into()));
    assert_eq!(cells[(2, 2)], Data::String("000821".into()));
    assert!(
        matches!(cells[(2,3)],Data::DateTime(day) if day.to_ymd_hms_milli()==(2024,2,29,0,0,0,0))
    );
    assert!(wb.worksheet_formula("Заявки").unwrap().is_empty());
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Книга.xlsx");
    std::fs::write(&file, bytes).unwrap();
    let g = Grid::open(&file, 1).unwrap();
    assert_eq!(g.rows, Grid::catalog(&p.db, q).unwrap().rows);
    assert_eq!(g.kinds, ["Long", "Text", "Text", "Date"]);
}

#[test]
fn a_time_or_datetime_is_not_truncated_to_a_date() {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    let date = Format::new().set_num_format("dd.mm.yyyy hh:mm:ss");
    let time = Format::new().set_num_format("hh:mm:ss");
    let value = ExcelDateTime::from_ymd(2026, 1, 16)
        .unwrap()
        .and_hms_milli(15, 26, 37, 983)
        .unwrap();
    let clock = ExcelDateTime::from_hms(10, 45, 33.).unwrap();
    ws.write_row(0, 0, ["Событие", "Время"]).unwrap();
    ws.write_datetime_with_format(1, 0, value, &date).unwrap();
    ws.write_datetime_with_format(1, 1, clock, &time).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Книга.xlsx");
    wb.save(&file).unwrap();
    let g = Grid::open(&file, 0).unwrap();
    assert_eq!(g.rows[0], ["2026-01-16 15:26:37.983", "10:45:33"]);
    assert_eq!(g.kinds, ["Text", "Text"]);
}

#[test]
fn keep_all_levels_after_reopening_deep_collapsible_branches() {
    use std::io::Read;
    let mut p = Project::empty();
    let q = p.add_catalog("Адреса").unwrap();
    let mut parent = -1;
    for depth in 0..=11 {
        parent = p.add_item(q, parent, &format!("Запись {depth}")).unwrap();
    }
    p.add_item(q, -1, "По соседству").unwrap();
    let data = p.export_catalogs(Some(q), "xlsx").unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(&data)).unwrap();
    let mut xml = String::new();
    archive
        .by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(xml.contains("summaryBelow=\"0\""));
    assert!(xml.contains("outlineLevel=\"7\""));
    assert!(xml.contains("topLeftCell=\"C2\""));
    let file = tempfile::Builder::new().suffix(".xlsx").tempfile().unwrap();
    std::fs::write(file.path(), data).unwrap();
    let grid = Grid::open(file.path(), 0).unwrap();
    assert_eq!(grid.rows[11][0], "11");
    let other = p.import_grid(&grid, "Расположение").unwrap();
    assert_eq!(
        p.db.item_tree(other)
            .iter()
            .map(|(_, d)| *d)
            .collect::<Vec<_>>(),
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0]
    );
}
