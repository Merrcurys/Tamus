use tamus::{
    Id, Project,
    tabular::{Grid, MatrixBlock, MatrixOptions},
};
type Setup = (Project, Id, [Id; 3], [Id; 2]);
fn setup() -> Setup {
    let mut p = Project::demo();
    let left = p.add_catalog("Роли").unwrap();
    let right = p.add_catalog("Документы").unwrap();
    let rows = ["Отдел снабжения", "Склад", "Офис"].map(|s| p.add_item(left, -1, s).unwrap());
    let cols = ["Счёт", "Накладная"].map(|s| p.add_item(right, -1, s).unwrap());
    let a = p
        .add_column(left, "Согласование", "ElementList", right)
        .unwrap();
    p.db.link(a, rows[0], cols[0], Some("Заказ")).unwrap();
    p.db.link(a, rows[0], cols[1], Some("")).unwrap();
    p.db.link(a, rows[1], cols[0], Some("Получает")).unwrap();
    (p, a, rows, cols)
}
fn save(p: &Project) -> Project {
    Project::from_rsf(&p.rsf().unwrap()).unwrap()
}
fn values(p: &Project, a: Id) -> Vec<Vec<String>> {
    Grid::matrix(&p.db, a)
        .unwrap()
        .rows
        .into_iter()
        .map(|r| r[1..].to_vec())
        .collect()
}
const DATA: &str =
    "Согласование\tНакладная\tСчёт\r\nСклад\tC\t×\r\nОтдел снабжения\tA\tI\r\nОфис\t\tR";
fn plain() -> MatrixOptions {
    MatrixOptions {
        headers: false,
        ..Default::default()
    }
}
#[test]
fn headers_match_both_axes_by_casefolded_name_or_number_and_do_not_overwrite_by_default() {
    let (p, a, [x, y, z], [b, c]) = setup();
    let before = p.rsf().unwrap();
    let data = DATA
        .replace("Накладная", &format!("#{c}"))
        .replace("Склад", &format!("#{y}"))
        .replace("Офис", "  ОФИС  ");
    let block = MatrixBlock::from_clipboard(&data).unwrap();
    assert_eq!(block.dimensions(), (4, 3));
    let safe = block
        .plan(&p.db, a, (-1, -1), MatrixOptions::default())
        .unwrap();
    assert_eq!(
        (safe.added, safe.replaced, safe.removed, safe.kept),
        (2, 0, 0, 3)
    );
    assert_eq!(safe.changes()[0].pair, (y, c));
    assert_eq!(safe.changes()[1].pair, (z, b));
    assert_eq!(p.rsf().unwrap(), before);
    let mut copy = p.clone();
    safe.apply(&mut copy.db).unwrap();
    assert_eq!(
        values(&save(&copy), a),
        [["Заказ", "×"], ["Получает", "C"], ["R", ""]]
    );
    let replace = block
        .plan(
            &p.db,
            a,
            (z, c),
            MatrixOptions {
                replace: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        (
            replace.added,
            replace.replaced,
            replace.removed,
            replace.kept
        ),
        (2, 3, 0, 0)
    );
    let tag = replace.changes().iter().find(|r| r.pair == (x, c)).unwrap();
    assert_eq!(tag.before.as_deref(), Some(""));
    assert_eq!(tag.after.as_deref(), Some("A"));
    let mut copy = p.clone();
    replace.apply(&mut copy.db).unwrap();
    assert_eq!(values(&save(&copy), a), [["I", "A"], ["×", "C"], ["R", ""]]);
    assert_eq!(p.rsf().unwrap(), before);
}
#[test]
fn blank_cells_and_unnamed_links_are_three_distinct_operations() {
    let (mut p, a, [x, y, ..], [b, c]) = setup();
    let block = MatrixBlock::from_clipboard("\t×\n\tX").unwrap();
    let plan = block
        .plan(
            &p.db,
            a,
            (x, b),
            MatrixOptions {
                clear_blanks: true,
                ..plain()
            },
        )
        .unwrap();
    assert_eq!((plan.added, plan.removed, plan.kept), (1, 2, 0));
    let last = plan.changes().last().unwrap();
    assert_eq!(last.pair, (y, c));
    assert_eq!(last.after.as_deref(), Some("X"));
    plan.apply(&mut p.db).unwrap();
    assert_eq!(values(&save(&p), a), [["", "×"], ["", "X"], ["", ""]]);
    let clear = MatrixBlock::from_clipboard("").unwrap();
    let plan = clear.plan(&p.db, a, (x, c), plain()).unwrap();
    assert_eq!(plan.kept, 1);
    assert!(plan.changes().is_empty());
}
#[test]
fn do_not_skip_an_empty_line_or_a_quoted_tab_in_a_single_column() {
    let (mut p, a, [x, ..], [b, _]) = setup();
    let block =
        MatrixBlock::from_clipboard("\u{feff}\"A\tB\"\r\n\r\n\"два \"\"слова\"\"\nещё\"\r\n")
            .unwrap();
    assert_eq!(block.dimensions(), (3, 1));
    let round = MatrixBlock::from_clipboard(&block.clipboard().unwrap()).unwrap();
    let plan = round
        .plan(
            &p.db,
            a,
            (x, b),
            MatrixOptions {
                replace: true,
                ..plain()
            },
        )
        .unwrap();
    assert_eq!(plan.kept, 1);
    plan.apply(&mut p.db).unwrap();
    assert_eq!(
        values(&p, a),
        [["A\tB", "×"], ["Получает", ""], ["два \"слова\"\nещё", ""]]
    );
}
#[test]
fn spreadsheet_safe_text_and_literal_multiplication_sign_survive_a_round_trip() {
    let (mut p, a, rows, cols) = setup();
    let tags = ["×", "\\×", "\\", " =2+2", "'=1+1", "@user"];
    for (i, s) in tags.iter().enumerate() {
        p.db.link(a, rows[i / 2], cols[i % 2], Some(s)).unwrap();
    }
    let block = MatrixBlock::from_grid(Grid::matrix(&p.db, a).unwrap()).unwrap();
    let tsv = block.clipboard().unwrap();
    assert!(tsv.contains("\\×"));
    assert!(tsv.contains("' =2+2") && tsv.contains("'@user"));
    let other = MatrixBlock::from_clipboard(&tsv).unwrap();
    let options = MatrixOptions {
        replace: true,
        clear_blanks: true,
        ..Default::default()
    };
    assert!(
        other
            .plan(&p.db, a, (-1, -1), options)
            .unwrap()
            .changes()
            .is_empty()
    );
    assert_eq!(MatrixBlock::cell(None).unwrap(), "");
    assert_eq!(MatrixBlock::cell(Some("")).unwrap(), "×");
    for (i, s) in tags.iter().enumerate() {
        let one = MatrixBlock::from_clipboard(&MatrixBlock::cell(Some(s)).unwrap()).unwrap();
        let anchor = (rows[i / 2], cols[i % 2]);
        assert!(
            one.plan(
                &p.db,
                a,
                anchor,
                MatrixOptions {
                    headers: false,
                    ..options
                }
            )
            .unwrap()
            .changes()
            .is_empty()
        );
    }
}
#[test]
fn bad_headers_aliases_or_any_truncation_are_rejected_before_change() {
    let (p, a, [x, .., z], [b, c]) = setup();
    let before = p.rsf().unwrap();
    for data in [
        DATA.replace("Счёт", "Запрос"),
        DATA.replace("Офис", ""),
        DATA.replace("Склад", &format!("#{x}")),
        DATA.replace("Счёт", &format!("#{x}")),
        DATA.replace("Счёт", "#12345678"),
        DATA.replace("Счёт", &format!("#{c}")),
    ] {
        let block = MatrixBlock::from_clipboard(&data).unwrap();
        assert!(
            block
                .plan(&p.db, a, (x, b), MatrixOptions::default())
                .is_err()
        );
    }
    for (text, anchor) in [
        ("A\tB", (x, c)),
        ("A\nB", (z, b)),
        ("C", (-1, b)),
        ("D", (x, -1)),
    ] {
        assert!(
            MatrixBlock::from_clipboard(text)
                .unwrap()
                .plan(&p.db, a, anchor, plain())
                .is_err()
        );
    }
    assert_eq!(p.rsf().unwrap(), before);
}
#[test]
fn duplicate_names_require_an_id_and_export_provides_one() {
    let (mut p, a, [x, ..], [b, ..]) = setup();
    let q = p.db.element(x).unwrap().qualifier();
    let second = p.add_item(q, -1, "отдел снабжения").unwrap();
    let block = MatrixBlock::from_clipboard(DATA).unwrap();
    let msg = block
        .plan(&p.db, a, (x, b), MatrixOptions::default())
        .unwrap_err()
        .to_string();
    assert!(msg.contains("Неоднозначный"), "{msg}");
    let grid = Grid::matrix(&p.db, a).unwrap();
    assert_eq!(grid.rows[0][0], format!("#{x}"));
    assert_eq!(grid.rows[3][0], format!("#{second}"));
    assert!(
        MatrixBlock::from_grid(grid)
            .unwrap()
            .plan(&p.db, a, (x, b), MatrixOptions::default())
            .unwrap()
            .changes()
            .is_empty()
    );
}
#[test]
fn stale_preview_cannot_overwrite_a_new_value_or_a_reordered_axis() {
    let (mut p, a, [x, y, ..], [b, c]) = setup();
    let block = MatrixBlock::from_clipboard(DATA).unwrap();
    let plan = block
        .plan(&p.db, a, (x, b), MatrixOptions::default())
        .unwrap();
    let mut q = p.clone();
    q.db.link(a, y, c, Some("Моё изменение")).unwrap();
    let before = q.rsf().unwrap();
    assert!(plan.apply(&mut q.db).is_err());
    assert_eq!(before, q.rsf().unwrap());
    let attr = p.db.element(x).unwrap().qualifier();
    p.add_item(attr, -1, "Ещё одна строка").unwrap();
    assert!(plan.apply(&mut p.db).is_err());
}
#[test]
fn reject_ragged_ranges_bad_controls_unmatched_quotes_and_excess_width() {
    for s in [
        "a\tb\nc",
        "a\nb\tc",
        "\"a\nb",
        "\"a\"X",
        "x\ty\0",
        "a\tb\n\nc\td",
    ] {
        assert!(MatrixBlock::from_clipboard(s).is_err(), "{s:?}");
    }
    assert!(MatrixBlock::from_clipboard(&"\t".repeat(16_384)).is_err());
    assert!(MatrixBlock::from_grid(Grid::default()).is_err());
}

#[test]
fn workbook_uses_the_physical_sheet_and_preserves_raw_header_names() {
    use tamus::tabular::TableFile;
    let (p, a, _, _) = setup();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Книга.xlsx");
    let wrong = Grid::from_csv("Другое", "А;Б\nВ;Г".as_bytes()).unwrap();
    let mut grid = Grid::from_csv("Перенос", DATA.as_bytes()).unwrap();
    grid.headers[0] = grid.headers[1].clone();
    std::fs::write(&path, Grid::xlsx(&[wrong, grid]).unwrap()).unwrap();
    let mut file = TableFile::open(&path).unwrap();
    std::fs::write(&path, b"replaced after preview").unwrap();
    let table = file.matrix_grid(1).unwrap();
    assert_eq!(table.headers, ["Накладная", "Накладная", "Счёт"]);
    let b = MatrixBlock::from_grid(table).unwrap();
    let plan = b
        .plan(&p.db, a, (-1, -1), MatrixOptions::default())
        .unwrap();
    assert_eq!((plan.added, plan.kept), (2, 3));
    assert!(file.matrix_grid(2).is_err());
    let unexpected = MatrixBlock::from_grid(file.matrix_grid(0).unwrap()).unwrap();
    assert!(
        unexpected
            .plan(&p.db, a, (-1, -1), MatrixOptions::default())
            .is_err()
    );
}
#[test]
fn truncated_csv_invalid_utf8_and_missing_headers_cannot_clear_a_link() {
    use tamus::tabular::TableFile;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Данные.csv");
    for bad in [
        "Строки;А;Б\nX;R",
        ";x\n;C\n\n;I",
        ";x\n;\"И",
        "А;Б",
        "А\nБ",
        "",
    ] {
        std::fs::write(&path, bad).unwrap();
        assert!(
            TableFile::open(&path).unwrap().matrix_grid(0).is_err(),
            "{bad:?}"
        );
    }
    std::fs::write(&path, [0xff, 0xff, b';', b'B', b'\n', b'A', b';', b'B']).unwrap();
    assert!(TableFile::open(&path).unwrap().matrix_grid(0).is_err());
}
#[test]
fn excel_csv_and_tsv_matrix_exports_reimport_as_a_no_op() {
    use tamus::tabular::TableFile;
    let (mut p, a, [x, y, z], [b, c]) = setup();
    for (i, pair) in [(x, b), (x, c), (y, b), (y, c), (z, b), (z, c)]
        .into_iter()
        .enumerate()
    {
        p.db.link(
            a,
            pair.0,
            pair.1,
            Some(["×", "\\×", "A;\tB", "=2+2", "'@odd", "001"][i]),
        )
        .unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    for ext in ["csv", "tsv", "xlsx"] {
        let path = dir.path().join(format!("Перенос.{ext}"));
        let mut table = Grid::matrix(&p.db, a).unwrap();
        table.headers[0] = "Один,два,три;четыре".into();
        std::fs::write(&path, table.bytes(ext).unwrap()).unwrap();
        let data = TableFile::open(&path).unwrap().matrix_grid(0).unwrap();
        let block = MatrixBlock::from_grid(data).unwrap();
        let plan = block
            .plan(
                &p.db,
                a,
                (-1, -1),
                MatrixOptions {
                    replace: true,
                    clear_blanks: true,
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(plan.changes().is_empty(), "{ext} {:?}", plan.changes());
    }
}

#[test]
fn command_checks_the_whole_book_and_only_writes_a_new_project_when_requested() {
    use std::{fs, process::Command};
    let (p, a, _, _) = setup();
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("Проект 1.rsf");
    let table = dir.path().join("Связи 2.xlsx");
    let output = dir.path().join("Результат.rsf");
    let before = p.rsf().unwrap();
    fs::write(&input, &before).unwrap();
    let wrong = Grid::from_csv("Другое", "А;Б\nВ;Г".as_bytes()).unwrap();
    let grid = Grid::from_csv("Перенос", DATA.as_bytes()).unwrap();
    fs::write(&table, Grid::xlsx(&[wrong, grid]).unwrap()).unwrap();
    let call = |sheet: &str, save: Option<&std::path::Path>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tamus"));
        command
            .arg("matrix-import")
            .arg(&input)
            .arg(&table)
            .arg("--matrix")
            .arg(a.to_string())
            .args(["--sheet", sheet, "--replace"]);
        if let Some(path) = save {
            command.arg("--output").arg(path);
        }
        command.output().unwrap()
    };
    for bad in ["0", "1", "3"] {
        assert!(!call(bad, Some(&output)).status.success());
        assert!(!output.exists());
    }
    let dry = call("2", None);
    assert!(dry.status.success(), "{dry:?}");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    let ok = call("2", Some(&output));
    assert!(ok.status.success(), "{ok:?}");
    assert_eq!(
        values(&Project::open(&output).unwrap(), a),
        [["I", "A"], ["×", "C"], ["R", ""]]
    );
    let result = fs::read(&output).unwrap();
    assert!(!call("2", Some(&output)).status.success());
    assert!(!call("2", Some(&input)).status.success());
    assert_eq!(fs::read(&output).unwrap(), result);
    assert_eq!(fs::read(input).unwrap(), before);
}

#[test]
fn clipboard_range_is_bounded_before_visiting_any_cells() {
    assert!(MatrixBlock::from_values(usize::MAX, usize::MAX, |_, _| panic!()).is_err());
    assert!(MatrixBlock::from_values(0, 1, |_, _| panic!()).is_err());
    let a = MatrixBlock::from_values(2, 2, |i, j| match (i, j) {
        (0, 1) => Some("×"),
        (1, 0) => Some(""),
        _ => None,
    })
    .unwrap();
    assert_eq!(a.clipboard().unwrap(), "\t\\×\r\n×\t");
}

#[test]
fn transposed_workbook_and_clipboard_use_visible_coordinates_and_canonical_storage() {
    use tamus::tabular::MatrixAxes::Transposed;
    let (mut p, a, [x, y, z], [b, c]) = setup();
    let before = p.rsf().unwrap();
    let table = Grid::matrix_view(&p.db, a, Transposed).unwrap();
    assert_eq!(
        table.headers,
        ["Согласование", "Отдел снабжения", "Склад", "Офис"]
    );
    assert_eq!(table.rows[0], ["Счёт", "Заказ", "Получает", ""]);
    assert_eq!(table.rows[1], ["Накладная", "×", "", ""]);
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Отделы.xlsx");
    std::fs::write(&path, table.bytes("xlsx").unwrap()).unwrap();
    let mut grid = Grid::open(&path, 0).unwrap();
    assert_eq!(grid.headers, table.headers);
    grid.rows[1][2] = "A".into();
    grid.rows[0][3] = "R".into();
    let data = MatrixBlock::from_grid(grid).unwrap();
    let plan = data
        .plan_view(&p.db, a, (-1, -1), MatrixOptions::default(), Transposed)
        .unwrap();
    assert_eq!(
        plan.changes()
            .iter()
            .map(|edit| edit.pair)
            .collect::<Vec<_>>(),
        [(z, b), (y, c)]
    );
    assert_eq!(p.rsf().unwrap(), before);
    plan.apply(&mut p.db).unwrap();
    assert_eq!(
        values(&save(&p), a),
        [["Заказ", "×"], ["Получает", "A"], ["R", ""]]
    );
    let cells = MatrixBlock::from_clipboard("Информация\tПроверка").unwrap();
    assert!(
        cells
            .plan_view(&p.db, a, (b, z), plain(), Transposed)
            .is_err()
    );
    let edit = cells
        .plan_view(&p.db, a, (c, y), plain(), Transposed)
        .unwrap();
    assert_eq!((edit.added, edit.kept), (1, 1));
    assert_eq!(edit.changes()[0].pair, (z, c));
    edit.apply(&mut p.db).unwrap();
    assert_eq!(
        values(&save(&p), a),
        [["Заказ", "×"], ["Получает", "A"], ["R", "Проверка"]]
    );
    let copy = MatrixBlock::from_grid(Grid::matrix_view(&p.db, a, Transposed).unwrap()).unwrap();
    let check = MatrixBlock::from_clipboard(&copy.clipboard().unwrap())
        .unwrap()
        .plan_view(&p.db, a, (b, x), MatrixOptions::default(), Transposed)
        .unwrap();
    assert!(check.changes().is_empty());
}

#[test]
fn reversing_a_self_matrix_keeps_two_independent_directions() {
    use tamus::tabular::MatrixAxes::Transposed;
    let mut p = Project::empty();
    let q = p.add_catalog("Мастерские").unwrap();
    let first = p.add_item(q, -1, "Раскрой").unwrap();
    let second = p.add_item(q, -1, "Сборка").unwrap();
    let a = p.add_column(q, "Передача", "ElementList", q).unwrap();
    p.db.link(a, first, second, Some("Детали")).unwrap();
    let b = MatrixBlock::from_clipboard("Накладная").unwrap();
    let plan = b
        .plan_view(&p.db, a, (first, second), plain(), Transposed)
        .unwrap();
    assert_eq!(plan.changes()[0].pair, (second, first));
    plan.apply(&mut p.db).unwrap();
    let copy = save(&p);
    assert_eq!(values(&copy, a), [["", "Детали"], ["Накладная", ""]]);
    let view = Grid::matrix_view(&copy.db, a, Transposed).unwrap();
    assert_eq!(view.rows[0], ["Раскрой", "", "Накладная"]);
    assert_eq!(view.rows[1], ["Сборка", "Детали", ""]);
}
