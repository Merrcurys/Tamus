//! Parse commands exactly as a user would enter them. Each workflow uses a
//! private directory, including on Windows, without changing cwd or HOME.
use super::{Cli, Project, execute};
use clap::Parser;
use serde_json::Value;
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
};
use tempfile::TempDir;

struct Files(TempDir);

impl Files {
    fn new() -> Self {
        Self(
            tempfile::Builder::new()
                .prefix("Tamus проверка ")
                .tempdir()
                .unwrap(),
        )
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }
    fn parse(&self, args: &[&str]) -> Result<Cli, clap::Error> {
        // @ marks a file in our temporary folder, everything else is literal.
        let fields = args.iter().map(|arg| {
            arg.strip_prefix('@')
                .map(|file| self.path(file).into_os_string())
                .unwrap_or_else(|| std::ffi::OsString::from(arg))
        });
        Cli::try_parse_from(std::iter::once(std::ffi::OsString::from("tamus")).chain(fields))
    }
    fn run(&self, args: &[&str]) -> String {
        let mut output = vec![];
        execute(self.parse(args).unwrap(), &mut output)
            .unwrap_or_else(|e| panic!("{args:?} · {e:#}"));
        String::from_utf8(output).unwrap()
    }
    fn error(&self, args: &[&str]) -> String {
        let err = execute(self.parse(args).unwrap(), io::sink())
            .expect_err(&format!("Неожиданный успех {args:?}"));
        format!("{err:#}")
    }
    fn json(&self, args: &[&str]) -> Value {
        serde_json::from_str(&self.run(args)).unwrap()
    }
    fn read(&self, path: &str) -> Vec<u8> {
        fs::read(self.path(path)).unwrap()
    }
    fn text(&self, path: &str) -> String {
        String::from_utf8(self.read(path)).unwrap()
    }
    fn project(&self, name: &str) -> Project {
        Project::open(&self.path(name)).unwrap()
    }
    fn demo() -> Self {
        let files = Self::new();
        files.run(&["demo", "@заказ.rsf"]);
        files
    }
}

#[test]
fn cli_closed_stdout_is_normal_for_text_and_streamed_json_but_other_failures_surface() {
    struct Fails(io::ErrorKind);
    impl Write for Fails {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(self.0.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let f = Files::demo();
    for args in [
        &["info", "@заказ.rsf"][..],
        &["compare", "@заказ.rsf", "@заказ.rsf", "--json"],
    ] {
        execute(f.parse(args).unwrap(), Fails(io::ErrorKind::BrokenPipe)).unwrap();
        assert!(
            execute(
                f.parse(args).unwrap(),
                Fails(io::ErrorKind::PermissionDenied)
            )
            .is_err()
        );
    }
    assert!(
        execute(
            f.parse(&["info", "@нет.rsf"]).unwrap(),
            Fails(io::ErrorKind::BrokenPipe)
        )
        .is_err()
    );
}

#[test]
fn cli_inspection_finds_process_and_tracks_interfaces_without_changing_rsf() {
    let f = Files::demo();
    let before = f.read("заказ.rsf");
    let hits = f.json(&["find", "@заказ.rsf", "А1", "--json", "--limit", "1"]);
    assert_eq!(hits.as_array().unwrap().len(), 1);
    assert_eq!(hits[0]["code"], "A1");
    assert_eq!(hits[0]["title"], "Принять заказ");
    assert_eq!(hits[0]["kind"], "block");
    let issues = f.json(&["check", "@заказ.rsf", "--json"]);
    assert_eq!(issues, serde_json::json!([]));
    let trace = f.json(&[
        "trace",
        "@заказ.rsf",
        "--page",
        "A0",
        "--arrow",
        "Заказ",
        "--json",
    ]);
    assert_eq!(trace["sources"][0]["stop"], "boundary");
    assert!(
        trace["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["block_code"] == "A1")
    );
    let copy = f.json(&[
        "ramus-copy",
        "@заказ.rsf",
        "--output",
        "@Java.rsf",
        "--json",
    ]);
    assert_eq!(copy["blocks"], 4);
    assert_eq!(copy["missing"], serde_json::json!([]));
    assert!(
        f.project("заказ.rsf")
            .compare(&f.project("Java.rsf"))
            .unwrap()
            .changes
            .is_empty()
    );
    assert_eq!(before, f.read("заказ.rsf"));
    f.run(&["demo", "@связи.rsf", "--example", "order"]);
    let graph = f.json(&[
        "links",
        "@связи.rsf",
        "Оператор",
        "--to",
        "Заявка на сборку",
        "--json",
    ]);
    let links = graph["links"].as_array().unwrap();
    for edge in ["owner", "document"] {
        assert!(links.iter().any(|v| v["relation"] == edge));
    }
}

#[test]
fn cli_print_controls_vector_layout_and_refuses_to_replace_a_file() {
    use tamus::printing::{self, ColorMode, Margins, Options, Orientation, Pagination, Paper};
    let f = Files::demo();
    let args = [
        "print",
        "@заказ.rsf",
        "@листы.pdf",
        "--sheets",
        "A-0,A0",
        "--paper",
        "A4",
        "--orientation",
        "portrait",
        "--margin",
        "12",
        "--left",
        "21",
        "--bottom",
        "16",
        "--color",
        "monochrome",
        "--layout",
        "two-up",
    ];
    let result = f.run(&args);
    let p = f.project("заказ.rsf");
    let model = &p.models[0];
    let ids = printing::select(model, &["A-0".into(), "A0".into()], None).unwrap();
    let options = Options {
        paper: Paper::A4,
        orientation: Orientation::Portrait,
        color: ColorMode::Monochrome,
        margins: Margins {
            left: 21.,
            bottom: 16.,
            ..Margins::uniform(12.)
        },
    };
    let count = options
        .output(model, &ids, Pagination::TwoUp)
        .unwrap()
        .len();
    assert!(result.contains(&format!("листов · {count} ·")));
    let bytes = f.read("листы.pdf");
    assert!(bytes.starts_with(b"%PDF-"));
    let target = options
        .pdf_with_layout(model, &ids, Pagination::TwoUp)
        .unwrap();
    assert!(bytes == target, "не совпадает результат формирования PDF");
    assert!(f.error(&args).contains("уже существует"));
    assert!(bytes == f.read("листы.pdf"));
    assert!(
        f.parse(&[
            "print",
            "@заказ.rsf",
            "@нет.pdf",
            "--branch",
            "A0",
            "--sheets",
            "A0"
        ])
        .is_err()
    );
    for tail in [
        ["--model", "0"],
        ["--margin", "NaN"],
        ["--left", "5000"],
        ["--branch", "A999"],
    ] {
        f.error(&["print", "@заказ.rsf", "@нет.pdf", tail[0], tail[1]]);
        assert!(!f.path("нет.pdf").exists());
    }
    f.error(&["print", "@заказ.rsf", "@нет.svg"]);
    assert!(!f.path("нет.svg").exists());
}

#[test]
fn cli_leaf_level_is_reversible_and_reflow_keeps_reachable_nodes() {
    let f = Files::demo();
    f.run(&["level", "insert", "@заказ.rsf", "@плюс.rsf", "--node", "A1"]);
    assert!(f.run(&["info", "@плюс.rsf"]).contains("A11  Принять заказ"));
    f.run(&["level", "remove", "@плюс.rsf", "@минус.rsf", "--node", "A1"]);
    let back = f.json(&["compare", "@заказ.rsf", "@минус.rsf", "--json"]);
    assert_eq!(back["changes"], serde_json::json!([]));
    f.run(&["reflow", "@минус.rsf", "@вид.rsf", "--mode", "all"]);
    assert_eq!(
        f.json(&["check", "@вид.rsf", "--json"]),
        serde_json::json!([])
    );
    let copy = f.json(&["ramus-copy", "@вид.rsf", "--json"]);
    assert_eq!(copy["sheets"], 2);
    assert_eq!(copy["arrows"], 12);
}

#[test]
fn cli_merge_one_unchanged_side_and_publish_a_self_contained_model() {
    let f = Files::demo();
    let before = f.read("заказ.rsf");
    f.run(&["copy", "@заказ.rsf", "@ветка.rsf", "--node", "A1"]);
    f.run(&[
        "paste",
        "@заказ.rsf",
        "@ветка.rsf",
        "@новый.rsf",
        "--node",
        "A2",
    ]);
    let diff = f.json(&["compare", "@заказ.rsf", "@новый.rsf", "--json"]);
    assert!(diff["added"].as_u64().unwrap() > 0);
    f.run(&[
        "merge",
        "@заказ.rsf",
        "@заказ.rsf",
        "@новый.rsf",
        "@слито.rsf",
    ]);
    assert!(
        f.run(&["info", "@слито.rsf"])
            .contains("A21  Принять заказ")
    );
    let back = f.json(&["compare", "@слито.rsf", "@новый.rsf", "--json"]);
    assert_eq!(back["changes"], serde_json::json!([]));
    f.run(&[
        "organize",
        "folder",
        "@слито.rsf",
        "@группа.rsf",
        "--name",
        "Бюро",
    ]);
    f.run(&[
        "organize",
        "move",
        "@группа.rsf",
        "@каталог.rsf",
        "--name",
        "Выполнить заказ",
        "--parent",
        "Бюро",
    ]);
    f.run(&["web", "@каталог.rsf", "@заказ.html"]);
    let html = f.text("заказ.html");
    assert!(html.contains("class=\"folder\">Бюро") && html.contains("Принять заказ"));
    assert_eq!(f.read("заказ.rsf"), before);
}

#[test]
fn cli_model_exports_round_trip_name_and_codes_with_legacy_text_encodings() {
    let f = Files::demo();
    f.run(&["new", "@поток.rsf", "--name", "Поставка", "--dfd"]);
    let info = f.run(&["info", "@поток.rsf"]);
    assert!(info.contains("Поставка") && info.contains("DFD"));
    f.run(&[
        "convert",
        "@заказ.rsf",
        "@файл.idl",
        "--encoding",
        "windows-1251",
    ]);
    f.run(&["convert", "@файл.idl", "@из IDL.rsf"]);
    assert!(
        f.run(&["info", "@из IDL.rsf"])
            .contains("A1  Принять заказ")
    );
    f.run(&["convert", "@заказ.rsf", "@папка.ramus"]);
    f.run(&["export", "@папка.ramus", "@схема.svg", "--page", "A0"]);
    let xml = f.text("схема.svg");
    assert_eq!(
        roxmltree::Document::parse(&xml)
            .unwrap()
            .root_element()
            .tag_name()
            .name(),
        "svg"
    );
    f.run(&[
        "images",
        "@папка.ramus",
        "@листы.zip",
        "--format",
        "svg",
        "--branch",
        "A-0",
    ]);
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(f.read("листы.zip"))).unwrap();
    let mut names = vec![];
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).unwrap();
        let name = file.enclosed_name().unwrap();
        if name.extension().is_some_and(|x| x == "svg") {
            let svg = std::io::read_to_string(&mut file).unwrap();
            assert!(roxmltree::Document::parse(&svg).is_ok());
            names.push(name);
        }
    }
    assert_eq!(names.len(), 2);
    assert_ne!(names[0], names[1]);
    let original = f.read("заказ.rsf");
    f.error(&["new", "@заказ.rsf"]);
    f.error(&["convert", "@поток.rsf", "@заказ.rsf"]);
    assert_eq!(original, f.read("заказ.rsf"));
    f.error(&["export", "@заказ.rsf", "@ошибка.pdf", "--model", "0"]);
    assert!(!f.path("ошибка.pdf").exists());
}

#[test]
fn cli_rules_feed_report_and_charts_after_spreadsheet_import_and_reopen() {
    use tamus::tabular::Grid;
    let f = Files::new();
    fs::write(
        f.path("товары.tsv"),
        "Название\tКоличество\tЦена\tСумма\r\nМонтаж\t3\t5.5\t0.1\r\nДоставка\t4\t2.4\t0.1\r\n",
    )
    .unwrap();
    f.run(&["import", "@товары.tsv", "@продажи.rsf", "--name", "Продажи"]);
    f.run(&[
        "formula",
        "@продажи.rsf",
        "@расчёт.rsf",
        "[Количество]*[Цена]",
        "--catalog",
        "Продажи",
        "--column",
        "Сумма",
    ]);
    f.run(&["recalculate", "@расчёт.rsf", "@готово.rsf"]);
    f.run(&[
        "table",
        "@готово.rsf",
        "@готово.xlsx",
        "--catalog",
        "Продажи",
    ]);
    let table = Grid::open(&f.path("готово.xlsx"), 0).unwrap();
    assert_eq!(table.rows.len(), 2);
    let at = table.headers.iter().position(|v| v == "Сумма").unwrap();
    for (row, want) in table.rows.iter().zip([16.5, 9.6]) {
        assert_eq!(row[at].replace(',', ".").parse::<f64>().unwrap(), want);
    }
    f.run(&[
        "add-chart",
        "@готово.rsf",
        "@доли.rsf",
        "--name",
        "Доли",
        "--kind",
        "pie",
        "--catalog",
        "Продажи",
        "--key",
        "Название",
        "--value",
        "Сумма",
    ]);
    f.run(&[
        "add-chart-set",
        "@доли.rsf",
        "@набор.rsf",
        "--name",
        "Ведомость",
        "--chart",
        "Доли",
    ]);
    f.run(&["chart", "@набор.rsf", "@листы.xlsx", "--name", "Ведомость"]);
    let chart = Grid::open(&f.path("листы.xlsx"), 0).unwrap();
    assert!(chart.rows.iter().any(|r| r.iter().any(|s| s == "Доставка")));
    f.run(&[
        "add-report",
        "@готово.rsf",
        "@отчёты.rsf",
        "--name",
        "Счёт",
        "--catalog",
        "Продажи",
    ]);
    f.run(&["report-links", "@отчёты.rsf"]);
    f.run(&["report", "@отчёты.rsf", "@счёт.html", "--name", "Счёт"]);
    let html = f.text("счёт.html");
    assert!(html.contains("Монтаж") && html.contains("Доставка"));
    f.run(&["report", "@отчёты.rsf", "@счёт.docx", "--name", "Счёт"]);
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(f.read("счёт.docx"))).unwrap();
    let doc = std::io::read_to_string(zip.by_name("word/document.xml").unwrap()).unwrap();
    assert!(doc.contains("Монтаж") && doc.contains("Доставка"));
}

#[test]
fn cli_module_import_preview_replacement_and_removal_do_not_mutate_the_input() {
    let f = Files::demo();
    let text = "function total(a, b) { return a*b; }\n";
    fs::write(f.path("total.js"), text).unwrap();
    assert_eq!(
        f.run(&["module", "check", "@total.js", "--expression", "total(6;7)"])
            .trim(),
        "42"
    );
    let source = f.read("заказ.rsf");
    f.run(&["module", "add", "@заказ.rsf", "@расчёт.rsf", "@total.js"]);
    assert!(
        f.run(&["module", "list", "@расчёт.rsf"])
            .contains("total(a; b)")
    );
    assert_eq!(
        f.run(&["eval", "total(6;7)", "--project", "@расчёт.rsf"])
            .trim(),
        "42"
    );
    assert_eq!(f.run(&["eval", "GETEXPONENT(8)"]).trim(), "3");
    f.run(&[
        "module",
        "export",
        "@расчёт.rsf",
        "@копия.js",
        "--name",
        "total",
    ]);
    assert_eq!(f.text("копия.js"), text);
    fs::write(f.path("total.js"), "function total(a, b) { return a+b; }").unwrap();
    f.error(&["module", "add", "@расчёт.rsf", "@новый.rsf", "@total.js"]);
    assert!(!f.path("новый.rsf").exists());
    f.run(&[
        "module",
        "add",
        "@расчёт.rsf",
        "@новый.rsf",
        "@total.js",
        "--replace",
    ]);
    assert_eq!(
        f.run(&["eval", "total(6;7)", "--project", "@новый.rsf"])
            .trim(),
        "13"
    );
    f.run(&[
        "module",
        "remove",
        "@расчёт.rsf",
        "@чисто.rsf",
        "--name",
        "total",
    ]);
    assert!(!f.run(&["module", "list", "@чисто.rsf"]).contains("total"));
    assert_eq!(f.read("заказ.rsf"), source);
}

#[test]
fn cli_backup_contains_history_but_grants_no_inherited_access() {
    let f = Files::demo();
    let dir = "@рабочий.tamus-server";
    let backup = "@копия.tamus-server";
    f.run(&[
        "server",
        "init",
        dir,
        "@заказ.rsf",
        "--name",
        "Поставки",
        "--compact",
    ]);
    assert!(
        f.run(&["server", "models", dir])
            .contains("#2 · Выполнить заказ")
    );
    f.run(&["server", "group", dir, "--name", "Бюро", "--model", "2"]);
    assert!(
        f.run(&["server", "groups", dir])
            .contains("Бюро · модели #2")
    );
    f.run(&[
        "server",
        "grant",
        dir,
        "--role",
        "editor",
        "--group",
        "1",
        "--name",
        "Лев",
        "--key",
        "@проба.tamus-key",
    ]);
    let key = f.read("проба.tamus-key");
    assert!(!key.is_empty());
    assert!(
        f.run(&["server", "members", dir])
            .contains("Лев · Редактирование · группы #1")
    );
    f.error(&[
        "server",
        "grant",
        dir,
        "--name",
        "Лишний",
        "--key",
        "@проба.tamus-key",
    ]);
    assert!(key == f.read("проба.tamus-key"));
    assert!(!f.run(&["server", "members", dir]).contains("Лишний"));
    f.run(&["server", "quota", dir, "100"]);
    f.run(&["server", "backup", dir, backup, "--full"]);
    assert!(f.run(&["server", "verify", backup]).contains("версий · 1"));
    assert!(
        f.run(&["server", "members", backup])
            .contains("Лев · Без доступа")
    );
    assert!(
        f.run(&["server", "members", dir])
            .contains("Лев · Редактирование · группы #1")
    );
    f.run(&["server", "assign", dir, "1", "--all-models"]);
    f.run(&["server", "role", dir, "1", "viewer"]);
    assert!(f.run(&["server", "members", dir]).contains("Лев · Чтение"));
    f.run(&["server", "revoke", dir, "1"]);
    assert!(
        f.run(&["server", "members", dir])
            .contains("Лев · Без доступа")
    );
}

#[test]
fn access_inspection_cannot_write_a_project_or_a_team_folder() {
    let f = Files::new();
    let review = "--review-access";
    let args = ["import-h2", "@base.sql", "--offset", "UTC", review];
    assert!(f.parse(&args).is_ok());
    let mut output = args.to_vec();
    output.extend(["--output", "@test.rsf"]);
    assert!(f.parse(&output).is_err());
    let mut team = args.to_vec();
    team.extend(["--team-dir", "@common", "--title", "Отдел"]);
    assert!(f.parse(&team).is_err());
    assert!(!f.path("test.rsf").exists());
    assert!(!f.path("common").exists());
}

#[test]
fn check_copy_agrees_with_the_live_model_and_leaves_the_folder_untouched() {
    let files = Files::demo();
    let path = "@заказ.rsf";
    let original = files.read("заказ.rsf");
    let report = files.json(&["check-copy", path, "--json"]);
    assert_eq!(report["intact"], true);
    let details = &report["details"];
    assert_eq!(details["portable"], "verified");
    assert_eq!(details["rows"]["matched"], details["rows"]["total"]);
    assert!(details["tables"]["total"].as_u64().unwrap() > 0);
    let human = files.run(&["check-copy", path]);
    let project = files.project("заказ.rsf");
    let expected = project.check_copy().unwrap().summary();
    assert_eq!(human.trim(), expected);
    assert!(!report.to_string().contains("заказ.rsf"));
    assert!(!human.contains("заказ.rsf"));
    assert_eq!(files.read("заказ.rsf"), original);
    let count = files.0.path().read_dir().unwrap().count();
    assert_eq!(count, 1);
    let output = ["check-copy", path, "--output", "@test.rsf"];
    assert!(files.parse(&output).is_err());
}

#[test]
fn cli_validation_matches_the_sheet_and_preserves_russian_names() {
    let f = Files::new();
    let mut p = Project::demo();
    let root = p.models[0].root;
    let d = p.page_mut(root).unwrap();
    d.blocks[0].name = "Проверка данных".into();
    // A local label changes just this segment, even on a shared stream.
    d.arrows[0].alternative = true;
    d.arrows[0].name = "Вход".into();
    let original = p.rsf().unwrap();
    fs::write(f.path("схема.rsf"), &original).unwrap();
    let rows = f.json(&["check", "@схема.rsf", "--json"]);
    let m = &f.project("схема.rsf").models[0];
    assert_eq!(rows, serde_json::to_value(m.page_issues(root)).unwrap());
    assert_eq!(rows[0]["severity"], "error");
    assert_eq!(rows[0]["rule"], "generic_label");
    assert_eq!(rows[1]["severity"], "hint");
    assert_eq!(rows[1]["rule"], "action_name");
    let report = f.run(&["check", "@схема.rsf"]);
    assert!(report.contains("Проверить данные") && report.contains("Подсказка"));
    assert_eq!(original, f.read("схема.rsf"));
}
