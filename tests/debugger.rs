use std::sync::atomic::{AtomicBool, Ordering};
use tamus::{
    Project,
    script::{DebugAction::*, Pause},
};

fn get<'a>(p: &'a Pause, name: &str) -> &'a str {
    p.locals
        .iter()
        .chain(&p.globals)
        .find(|v| v.name == name)
        .unwrap()
        .value
        .as_str()
}

const EXAMPLE: &str = r#"let итог = 10;
function двойное(x) {
    var y = x * 2;
    итог += y;
    return y;
}
var часть = двойное(3);
print(часть);
двойное(1);
итог;"#;

#[test]
fn stepping_through_cyrillic_functions_exposes_the_stack_without_replaying_print() {
    let p = Project::demo();
    let before = p.rsf().unwrap();
    let expected = p.run_script(EXAMPLE, None, &[]).unwrap();
    let mut at = vec![];
    let actual = p
        .debug_script(EXAMPLE, None, &[], &AtomicBool::new(false), |snap| {
            let line = snap.current.line;
            at.push(line);
            match line {
                1 => Over.into(),
                7 => {
                    assert_eq!(get(&snap, "итог"), "10");
                    Into.into()
                }
                3 => {
                    assert_eq!(snap.current.function, "двойное");
                    assert_eq!(snap.callers[0].line, 7);
                    assert_eq!(get(&snap, "x"), "3");
                    assert_eq!(get(&snap, "итог"), "10");
                    Into.into()
                }
                4 => {
                    assert_eq!(get(&snap, "y"), "6");
                    Out.into()
                }
                8 => {
                    assert_eq!(get(&snap, "итог"), "16");
                    Continue.until([9])
                }
                9 => {
                    assert_eq!(snap.text, "6\n");
                    Over.into()
                }
                10 => {
                    assert_eq!(get(&snap, "итог"), "18");
                    Continue.into()
                }
                _ => panic!("Лишняя остановка {line}"),
            }
        })
        .unwrap();
    assert_eq!(at, [1, 7, 3, 4, 8, 9, 10]);
    assert_eq!(expected, actual);
    assert_eq!(actual.result.as_deref(), Some("18"));
    assert_eq!(actual.text, "6\n");
    assert_eq!(p.rsf().unwrap(), before);
}

#[test]
fn nested_breakpoints_win_over_step_and_all_loop_visits_use_the_same_budget() {
    let p = Project::demo();
    let text = r#"function inc(x) {
  return x+1;
}
function total(z) {
  return inc(z);
}
var a=0;
for(var i=0; i<4; i++) {
    if(i===2) continue;
    a+=total(i);
}
a;"#;
    let mut visits = vec![];
    let actual = p
        .debug_script(text, None, &[], &AtomicBool::new(false), |s| {
            if s.current.line == 2 {
                assert_eq!(
                    s.callers.iter().map(|s| s.line).collect::<Vec<_>>(),
                    [5, 10]
                );
                assert_eq!(s.callers[0].function, "total");
                visits.push(get(&s, "x").to_owned());
            }
            Over.until([2])
        })
        .unwrap();
    assert_eq!(visits, ["0", "1", "3"]);
    assert_eq!(actual, p.run_script(text, None, &[]).unwrap());
    assert_eq!(actual.result.as_deref(), Some("7"));
}

#[test]
fn debugging_keeps_the_selected_data_read_only_and_does_not_evaluate_variable_previews() {
    let mut p = Project::demo();
    let q = p.add_catalog("Магазины").unwrap();
    p.add_item(q, -1, "А").unwrap();
    let b = p.add_item(q, -1, "Б").unwrap();
    let snapshot = p.rsf().unwrap();
    let text =
        "var r=data.getBaseRows();\nlet a=[1,2,3,4,5];\nprint(r.get(0).getName());\nr.size();";
    let mut visited = false;
    let actual = p
        .debug_script(text, Some(q), &[b], &AtomicBool::new(false), |snap| {
            if snap.current.line == 3 {
                visited = true;
                assert_eq!(get(&snap, "r"), "Объект");
                assert_eq!(get(&snap, "a"), "[1, 2, 3, 4, …]");
            }
            Continue.until([3])
        })
        .unwrap();
    assert!(visited);
    assert_eq!(actual.text, "Б\n");
    assert_eq!(actual.result.as_deref(), Some("1"));
    assert_eq!(p.rsf().unwrap(), snapshot);
}

#[test]
fn abort_and_disconnect_stop_before_side_effects_and_never_bypass_limits() {
    let p = Project::demo();
    let cancel = AtomicBool::new(false);
    let stopped = p
        .debug_script("while(true){}", None, &[], &cancel, |_| {
            cancel.store(true, Ordering::Relaxed);
            Continue.into()
        })
        .unwrap_err();
    assert!(stopped.to_string().contains("остановлена"));
    assert!(
        p.debug_script("print(1)", None, &[], &AtomicBool::new(false), |_| Stop
            .into())
            .is_err()
    );
    let limit = p
        .debug_script("while(true){}", None, &[], &AtomicBool::new(false), |_| {
            Continue.into()
        })
        .unwrap_err();
    assert!(format!("{limit:#}").contains("лимит"));
    let mut called = false;
    for src in [
        "notAvailable()",
        "function bad( {",
        "data.getReport(1);",
        "new Date()",
    ] {
        assert!(
            p.debug_script(src, None, &[], &AtomicBool::new(false), |_| {
                called = true;
                Continue.into()
            })
            .is_err()
        );
    }
    assert!(called);
}
