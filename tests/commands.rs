use std::{fs, process::Command};
use tamus::{Id, Project, script};

fn fixture() -> (Project, Id, Id, Id) {
    let mut p = Project::demo();
    let q = p.add_catalog("Продажи").unwrap();
    let n = p.add_column(q, "Штук", "Long", -1).unwrap();
    let a = p.add_item(q, -1, "Сплав <A> & B").unwrap();
    let b = p.add_item(q, -1, "Поставка").unwrap();
    p.db.set_cell(a, n, "3").unwrap();
    p.db.set_cell(b, n, "8").unwrap();
    (p, q, a, b)
}
const SOURCE: &str = r#"
    function количество(запись) {
        return запись.getAttribute("Штук");
    }
    var rows = data.getBaseRows();
    var sum=0;
    for (var i=0; i<rows.size(); i++){
        var row=rows.get(i);
        sum+=количество(row);
        console.log(row.getName(), количество(row));
    }
    print("Итого", sum);
    sum * 100;
"#;

#[test]
fn explicit_js_command_reads_current_selection_and_keeps_source_project_intact() {
    let (mut p, q, a, b) = fixture();
    let before = p.rsf().unwrap();
    let all = p.run_script(SOURCE, Some(q), &[]).unwrap();
    assert_eq!(all.text, "Сплав <A> & B 3\nПоставка 8\nИтого 11\n");
    assert_eq!(all.result.as_deref(), Some("1100"));
    assert!(all.steps > 0 && all.steps < 1_000_000);
    let single = p.run_script(SOURCE, Some(q), &[b]).unwrap();
    assert_eq!(single.text, "Поставка 8\nИтого 8\n");
    assert_eq!(single.result.as_deref(), Some("800"));
    assert_eq!(before, p.rsf().unwrap());
    assert!(
        p.run_script(SOURCE, Some(p.models[0].qualifier), &[a])
            .is_err()
    );
    assert!(p.run_script(SOURCE, None, &[]).is_err());
    let q_name = r#"data.getRows("Продажи").get(0).getName()"#;
    assert_eq!(
        p.run_script(q_name, None, &[]).unwrap().result.as_deref(),
        Some("Сплав <A> & B")
    );
    let label = p.db.qualifier(q).unwrap().id("ATTRIBUTE_FOR_NAME");
    p.db.set_cell(a, label, "Текущее имя").unwrap();
    assert_eq!(
        p.run_script(q_name, None, &[]).unwrap().result.as_deref(),
        Some("Текущее имя")
    );
}

#[test]
fn console_printing_is_plain_text_and_independent_from_formula_and_report_modes() {
    let (p, _, _, _) = fixture();
    let output=p.run_script(r#"doc.print("<h1>запрос</h1>"); println(" = ", 2+3); console.warn([1, 2, 3]); console.error("Сбой"); true"#,None,&[]).unwrap();
    assert_eq!(
        output.text,
        "<h1>запрос</h1> =  5\nВнимание · [1, 2, 3]\nОшибка · Сбой\n"
    );
    assert_eq!(output.result.as_deref(), Some("true"));
    assert_eq!(
        p.run_script("1 + 2 * 3", None, &[])
            .unwrap()
            .result
            .as_deref(),
        Some("7")
    );
    assert_eq!(
        p.run_script("print('Без результата')", None, &[])
            .unwrap()
            .result,
        None
    );
    assert!(script::inspect("Модуль", "function p(){print(2);}").is_err());
    assert!(
        p.preview_jssp("Тест", "<%console.log('test');%>", None, &[])
            .is_err()
    );
    let diagnostic = p
        .run_script("var a=1;\nvar b=0;\nreturn a/b;", None, &[])
        .unwrap_err();
    assert!(format!("{diagnostic:#}").contains("Строка 3"));
}

#[test]
fn a_command_has_no_file_network_java_or_nested_report_access_and_work_is_bounded() {
    let (p, _, _, _) = fixture();
    for source in [
        "",
        "while(true){}",
        "function f(){ return f(); } f();",
        "load('local.js')",
        "Packages.java.lang.System.exit(0)",
        "fetch('https://example.invalid/')",
        "eval('doc.print(1)')",
        "data.getReport('Вложенный')",
        "data.setAttribute(1,2,3)",
        "console.constructor",
        "var text='x'; while(true){ text+=text; print(text); }",
    ] {
        assert!(p.run_script(source, None, &[]).is_err(), "{source}");
    }
    let text = p
        .run_script("print('a\u{001b}[0mb')", None, &[])
        .unwrap()
        .text;
    assert!(!text.contains('\u{001b}'));
    assert_eq!(
        p.run_script("42", None, &[]).unwrap().result.as_deref(),
        Some("42")
    );
}

#[test]
fn module_run_never_executes_a_script_on_import_and_returns_machine_readable_output() {
    let (p, q, _, b) = fixture();
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("Просмотр.js");
    let file = tmp.path().join("Заказы.rsf");
    let bytes = p.rsf().unwrap();
    fs::write(&source, format!("\u{feff}{SOURCE}")).unwrap();
    fs::write(&file, &bytes).unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_tamus"))
            .args(["module", "run"])
            .arg(&file)
            .arg(&source)
            .arg("--base")
            .arg(q.to_string())
            .arg("--row")
            .arg(b.to_string())
            .arg("--json")
            .output()
            .unwrap()
    };
    let response = run();
    assert!(
        response.status.success(),
        "{}",
        String::from_utf8_lossy(&response.stderr)
    );
    let out: serde_json::Value = serde_json::from_slice(&response.stdout).unwrap();
    assert_eq!(out["text"], "Поставка 8\nИтого 8\n");
    assert_eq!(out["result"], "800");
    fs::write(&source, b"while (true) {}").unwrap();
    assert_eq!(script::read_command(&source).unwrap(), "while (true) {}");
    assert!(!run().status.success());
    fs::write(&source, vec![b'a'; 256 * 1024 + 1]).unwrap();
    assert!(script::read_command(&source).is_err());
    assert_eq!(fs::read(&file).unwrap(), bytes);
}
