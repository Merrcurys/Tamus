use tamus::{Project, formula::Target, script};

const MATH: &str = r#"
    // The sample from the Ramus manual, plus a helper and a Cyrillic name.
    function sum(a,b){ return a.doubleValue() + b.doubleValue(); }
    function roundMoney(x){return Math.round(x*100)/100;}
    function Налог(cost, rate) {
        const price=cost.doubleValue();
        let k=rate.doubleValue();
        if (k<0) { k=0; } else if (k>100) k=100;
        return roundMoney((price*k)/100);
    }
    function caption(x) { return x.stringValue().trim().toUpperCase()+": "+sum(2, 3).toFixed(2); }
"#;
#[test]
fn manual_example_typed_conversions_and_javascript_control_flow() {
    assert_eq!(script::inspect("Расчёт.js", MATH).unwrap().len(), 4);
    let eval = |source: &str| {
        script::try_formula("Модуль", MATH, source)
            .unwrap()
            .as_text()
    };
    assert_eq!(eval("sum(2;2)"), "4");
    assert_eq!(eval("sum(2;3)+SQRT(9)"), "8");
    assert_eq!(eval("Налог(12.33;20)"), "2.47");
    assert_eq!(eval("Налог(10;-5)"), "0");
    assert_eq!(eval("Налог(10;200)"), "10");
    assert_eq!(eval("caption(' ёж ')"), "ЁЖ: 5.00");
    let source = r#"
        'use strict';
        function odds(n) {
            var result=0;
            for (var i=0; i<n.intValue(); i++) {
                if (i%2===0) continue;
                if (i===9) break;
                result+=i;
            }
            return result;
        }
        function text(x){ return x.toString().substring(0,3).split(" ").join("-");
        }
        function cut(a){ return a.stringValue().slice(-3).toLowerCase(); }
        function year(d){return d.dateValue().getFullYear();}
        function safe(x){return (x.intValue() > 0 && 5/x.doubleValue()) || (x.longValue() ? -1 : 7);}
        function flag(n){var v=0; while(n>1){v++;--n;}return v>1 ? "yes":"no";}
        function unicode(){return "\u0410\uD83D\uDE00".length;}
    "#;
    for (formula, expected) in [
        ("odds(15)", "16"),
        ("text('A B C')", "A-B"),
        ("cut('ДОМ!')", "ом!"),
        ("year('30.06.2022')", "2022"),
        ("safe(0)", "7"),
        ("safe(-3)", "-1"),
        ("safe(5)", "1"),
        ("flag(8)", "yes"),
        ("flag(1)", "no"),
        ("unicode()", "3"),
    ] {
        let got = script::try_formula("Пример", source, formula).unwrap();
        assert_eq!(got.as_text(), expected, "{formula}");
    }
}
#[test]
fn used_module_recalculation_rolls_back_and_survives_both_file_formats() {
    let mut p = Project::empty();
    let q = p.add_catalog("Продажи").unwrap();
    let price = p.add_column(q, "Цена", "Double", -1).unwrap();
    let tax = p.add_column(q, "Налог", "Double", -1).unwrap();
    let total = p.add_column(q, "Всего", "Double", -1).unwrap();
    let id = p.add_item(q, -1, "Товар").unwrap();
    p.db.set_cell(id, price, "150").unwrap();
    let col = |attribute| Target::Column {
        qualifier: q,
        attribute,
    };
    p.set_module("Расчёт", MATH).unwrap();
    p.set_formula(col(tax), "Налог([Цена];20)", true).unwrap();
    p.set_formula(col(total), "sum([Цена];[Налог])", true)
        .unwrap();
    assert_eq!(p.db.cell(id, total), "180");
    let mut p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(
        p.db.formula(col(total)).unwrap().source,
        "sum([Цена];[Налог])"
    );
    assert_eq!(p.db.module_source("Расчёт.js").unwrap(), MATH);
    assert_eq!(p.db.modules().len(), 1);
    assert_eq!(
        p.db.preview_formula(col(tax), "Налог([Цена];7)", Some(id))
            .unwrap(),
        "10.5"
    );
    let before = p.rsf().unwrap();
    assert!(p.remove_module("Расчёт").is_err());
    assert!(
        p.set_module("Расчёт", "function gone() {return 1;}")
            .is_err()
    );
    assert!(
        p.set_module(
            "Расчёт",
            &MATH.replace("return a.doubleValue()", "return 1/0")
        )
        .is_err()
    );
    assert!(p.set_module("Другой", MATH).is_err());
    assert_eq!(p.rsf().unwrap(), before);
    assert_eq!(
        p.set_module("Расчёт", &MATH.replace("price*k", "price*k/2"))
            .unwrap(),
        2
    );
    assert_eq!(p.db.cell(id, total), "165");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Модель.ramus");
    p.write_directory(&path).unwrap();
    let mut p = Project::open(&path).unwrap();
    assert_eq!(p.db.modules().len(), 1);
    let q = p.db.formula_targets()[0];
    let Target::Column { qualifier, .. } = q else {
        panic!()
    };
    let id = p.db.items(qualifier)[0].element();
    let a = |name: &str| {
        p.db.columns(qualifier)
            .into_iter()
            .find(|c| c.get("ATTRIBUTE_NAME") == name)
            .unwrap()
            .attr()
    };
    let price = a("Цена");
    let total = a("Всего");
    p.db.set_cell(id, price, "200").unwrap();
    assert_eq!(p.db.cell(id, total), "220");
}
#[test]
fn unsupported_modules_have_no_effect_and_round_trip_unchanged() {
    let mut p = Project::demo();
    let bytes = b"function hidden(a){return a.getEngine().readFile('no');}";
    p.db.put_file("script/js/eval/original.js", bytes.to_vec())
        .unwrap();
    p.db.put_file("script/js/eval/invalid.js", vec![0xff])
        .unwrap();
    let mut copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(
        copy.db
            .modules()
            .iter()
            .filter(|m| m.issue.is_some())
            .count(),
        2
    );
    copy.set_module("Обычный", MATH).unwrap();
    assert_eq!(copy.db.evaluate("sum(5;3)").unwrap().as_text(), "8");
    assert!(copy.db.evaluate("hidden(5)").is_err());
    copy.remove_module("Обычный").unwrap();
    let p = Project::from_rsf(&copy.rsf().unwrap()).unwrap();
    assert_eq!(p.db.file("script/js/eval/original.js").unwrap(), bytes);
    assert_eq!(p.db.file("script/js/eval/invalid.js").unwrap(), &[0xff]);
}
#[test]
fn no_host_access_unbounded_loops_deep_recursion_or_dynamic_calls() {
    for s in [
        "print('x'); function x(){return 3;}",
        "function x(){ return eval('2+2'); }",
        "function x(){ return data.getRows('X'); }",
        "function x(a){ return a.constructor(); }",
        "function x(a){ return a['test'](); }",
        "function x(){ return this; }",
        "function x(){ const z=5; z++; return z; }",
        "function x(){ break; }",
        "function x(){ return ; /*",
        "function x(){ return '\\uD800'; }",
    ] {
        assert!(script::inspect("test", s).is_err(), "{s}");
    }
    for source in [
        "function x(){while(true) {}}",
        "function x(){for(;;){}}",
        "function x(){return x();}",
        "function x(){let a='ab'; while(true){a=a+a;} return a;}",
        "function x(){return parseInt('12',100000);}",
        "function x(){return 1/0;}",
    ] {
        assert!(
            script::try_formula("test", source, "x()").is_err(),
            "{source}"
        );
    }
    for name in ["", "..", "a/b", "a\\b", "a:b", ".js"] {
        assert!(script::inspect(name, MATH).is_err());
    }
    let deep = format!(
        "function x(){{return {}1{};}}",
        "(".repeat(2000),
        ")".repeat(2000)
    );
    assert!(script::inspect("test", &deep).is_err());
}

#[test]
fn modules_cannot_shadow_the_existing_functions_or_change_stored_results() {
    let mut p = Project::demo();
    let before = p.rsf().unwrap();
    for name in [
        "ROUND",
        "Round",
        "round",
        "STRING",
        "substring",
        "MaX",
        "Now",
    ] {
        let code = format!("function {name}(x){{return 99;}}");
        assert!(p.set_module("Замена", &code).is_err(), "{name}");
    }
    assert_eq!(p.rsf().unwrap(), before);
    let code = b"function round(x){return 99;}";
    p.db.put_file("script/js/eval/old.js", code.to_vec())
        .unwrap();
    assert!(p.db.modules()[0].issue.is_some());
    assert_eq!(p.db.evaluate("round(4.7)").unwrap().as_text(), "5");
    let copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(copy.db.file("script/js/eval/old.js").unwrap(), code);
}

#[test]
fn utc_date_methods_agree_across_offsets_and_the_repeated_hour() {
    // ISO, millisecond component, epoch and English UTC string checked with JS Date.
    let module = r#"
        function clockStamp(x) {
            var d=x.dateValue();
            if(d.getMilliseconds()!==d.getUTCMilliseconds())return "different millisecond";
            if(d.getTimezoneOffset()!==0)return "local time";
            if(d.toJSON()!==d.toISOString())return "different ISO";
            return d.toJSON()+"|"+d.getMilliseconds()+"|"+d.getTime()+"|"+d.toUTCString();
        }
    "#;
    let mut p = Project::empty();
    p.set_module("Часы", module).unwrap();
    let copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    for (input, expected) in [
        (
            "1969-12-31T23:59:59.999Z",
            "1969-12-31T23:59:59.999Z|999|-1|Wed, 31 Dec 1969 23:59:59 GMT",
        ),
        (
            "1970-01-01T00:00:00.000Z",
            "1970-01-01T00:00:00.000Z|0|0|Thu, 01 Jan 1970 00:00:00 GMT",
        ),
        (
            "2024-03-01T00:00:00.001+05:45",
            "2024-02-29T18:15:00.001Z|1|1709230500001|Thu, 29 Feb 2024 18:15:00 GMT",
        ),
        (
            "2024-02-29T23:59:59.123-04:00",
            "2024-03-01T03:59:59.123Z|123|1709265599123|Fri, 01 Mar 2024 03:59:59 GMT",
        ),
        (
            "2024-11-03T01:30:45.007-04:00",
            "2024-11-03T05:30:45.007Z|7|1730611845007|Sun, 03 Nov 2024 05:30:45 GMT",
        ),
        (
            "2024-11-03T01:30:45.007-05:00",
            "2024-11-03T06:30:45.007Z|7|1730615445007|Sun, 03 Nov 2024 06:30:45 GMT",
        ),
        (
            "2025-01-01T00:00:00.005+14:00",
            "2024-12-31T10:00:00.005Z|5|1735639200005|Tue, 31 Dec 2024 10:00:00 GMT",
        ),
        (
            "2024-12-31T23:59:59.045-11:00",
            "2025-01-01T10:59:59.045Z|45|1735729199045|Wed, 01 Jan 2025 10:59:59 GMT",
        ),
    ] {
        let expr = format!("clockStamp('{input}')");
        assert_eq!(
            copy.db.evaluate(&expr).unwrap().as_text(),
            expected,
            "{expr}"
        );
    }
    assert_eq!(
        copy.db.evaluate("clockStamp(-1)").unwrap().as_text(),
        "1969-12-31T23:59:59.999Z|999|-1|Wed, 31 Dec 1969 23:59:59 GMT"
    );
    for input in ["2023-02-29", "2024-01-01T12:34:56.1234Z", "bad"] {
        let expr = format!("clockStamp('{input}')");
        assert!(copy.db.evaluate(&expr).is_err(), "{expr}");
    }
}
