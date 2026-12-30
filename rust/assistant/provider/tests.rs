use super::*;
use crate::{Project, assistant::Workspace};
use serde_json::json;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

type Exchange = (String, Value);

fn mock(responses: Vec<(&str, String)>) -> (String, JoinHandle<Vec<Exchange>>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", server.local_addr().unwrap());
    let responses=responses.into_iter().map(|(status,content)|
        format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{content}",content.len())
    ).collect::<Vec<_>>();
    let received = thread::spawn(move || {
        responses
            .into_iter()
            .map(|response| {
                let (mut socket, _) = server.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(8)))
                    .unwrap();
                let mut input = BufReader::new(&mut socket);
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") {
                    assert_ne!(input.read_line(&mut head).unwrap(), 0);
                }
                let length = head
                    .lines()
                    .filter_map(|line| line.split_once(':'))
                    .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                    .map_or(0, |(_, n)| n.trim().parse().unwrap());
                let mut body = vec![0u8; length];
                input.read_exact(&mut body).unwrap();
                let _ = socket.write_all(response.as_bytes());
                (
                    head,
                    if length == 0 {
                        Value::Null
                    } else {
                        serde_json::from_slice(&body).unwrap()
                    },
                )
            })
            .collect()
    });
    (url, received)
}
fn local(api: Api, url: String, model: &str) -> Profile {
    Profile {
        id: "my-test".into(),
        name: "Тест".into(),
        api,
        base_url: url,
        json_only: false,
        models: vec![Model::manual(api, model).unwrap()],
    }
}

fn plan() -> Value {
    json!({"notation":"idef0","title":"Заявки","blocks":[{"id":"p","name":"Принять заявку"}],
        "flows":[{"from":"@control","to":"p","name":"Правила"},{"from":"p","to":"@output","name":"Заказ"}]})
}
fn call(api: Api, name: &str, args: Value) -> Value {
    let arguments = args.to_string();
    match api {
        Api::Compatible => {
            json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[
            {"type":"function","id":"c1","function":{"name":name,"arguments":arguments}}]}}],
            "usage":{"prompt_tokens":20,"completion_tokens":12,"completion_tokens_details":{"reasoning_tokens":3}}})
        }
        Api::Responses => json!({"output":[{"type":"reasoning","encrypted_content":"opaque"},
            {"type":"function_call","call_id":"c1","name":name,"arguments":arguments}],
            "usage":{"input_tokens":20,"output_tokens":12,"output_tokens_details":{"reasoning_tokens":3}}}),
        Api::Anthropic => {
            json!({"content":[{"type":"thinking","thinking":"internal","signature":"sig"},
            {"type":"tool_use","id":"c1","name":name,"input":args}],
            "stop_reason":"tool_use","usage":{"input_tokens":16,"cache_read_input_tokens":4,"output_tokens":12}})
        }
    }
}
fn done(api: Api) -> Value {
    match api {
        Api::Compatible => {
            json!({"choices":[{"message":{"role":"assistant","content":"Проверьте черновик."}}],
            "usage":{"prompt_tokens":50,"completion_tokens":10}})
        }
        Api::Responses => {
            json!({"output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Проверьте черновик."}]}],
            "usage":{"input_tokens":50,"output_tokens":10}})
        }
        Api::Anthropic => {
            json!({"content":[{"type":"text","text":"Проверьте черновик."}],"stop_reason":"end_turn","usage":{"input_tokens":50,"output_tokens":10}})
        }
    }
}

fn last_output(body: &Value, api: Api) -> Value {
    let item = |field: &str| body[field].as_array().unwrap().last().unwrap();
    let s = match api {
        Api::Compatible => {
            let last = item("messages");
            assert_eq!(last["role"], "tool");
            assert_eq!(last["tool_call_id"], "c1");
            &last["content"]
        }
        Api::Responses => {
            let last = item("input");
            assert_eq!(last["type"], "function_call_output");
            assert_eq!(last["call_id"], "c1");
            &last["output"]
        }
        Api::Anthropic => {
            let last = &item("messages")["content"][0];
            assert_eq!(last["tool_use_id"], "c1");
            &last["content"]
        }
    };
    serde_json::from_str(s.as_str().unwrap()).unwrap()
}

#[test]
fn three_protocols_complete_real_function_calls_and_include_token_totals() {
    for (api, id, path) in [
        (Api::Compatible, "gpt-5", "chat/completions"),
        (Api::Responses, "o3-mini", "responses"),
        (Api::Anthropic, "claude-sonnet-4-6", "messages"),
    ] {
        let (url, received) = mock(vec![
            ("200 OK", call(api, "create_diagram", plan()).to_string()),
            ("200 OK", done(api).to_string()),
        ]);
        let mut profile = local(api, url, id);
        profile.models[0].reasoning = true;
        let mut events = vec![];
        let answer = ask(
            &profile,
            "private-key",
            id,
            &[
                Turn::User("Кто ты?".into()),
                Turn::Assistant("Редактор".into()),
                Turn::User("Создай схему".into()),
            ],
            Workspace::empty(),
            &AtomicBool::new(false),
            |p| events.push(p),
        )
        .unwrap();
        assert_eq!(answer.message, "Проверьте черновик.");
        assert_eq!(answer.calls, 1);
        assert!(
            events
                .iter()
                .any(|e| e.action.as_deref() == Some("create_diagram"))
        );
        assert_eq!(answer.usage.input, 70);
        assert_eq!(answer.usage.output, 22);
        assert_eq!(answer.usage.total(), 92);
        assert_eq!(answer.usage.reports, 2);
        assert_eq!(answer.usage.requests, 2);
        assert_eq!(
            answer.usage.reasoning,
            if api == Api::Anthropic { 0 } else { 3 }
        );
        let draft = answer.draft.unwrap();
        assert_eq!(draft.project().models[0].name, "Заявки");
        let exchanges = received.join().unwrap();
        let head = exchanges[0].0.to_ascii_lowercase();
        assert!(head.starts_with(&format!("post /v1/{path} ")));
        let body = &exchanges[0].1;
        assert!(body.to_string().contains("Кто ты?"));
        assert!(!body.to_string().contains("private-key"));
        assert_eq!(body["tools"].as_array().unwrap().len(), 8);
        assert!(!body.to_string().contains("save_project"));
        assert_eq!(body["model"], id);
        assert_eq!(
            last_output(&exchanges[1].1, api)["models"][0]["title"],
            "Заявки"
        );
        if api != Api::Anthropic {
            assert!(head.contains("authorization: bearer private-key"));
        }
        match api {
            Api::Compatible => {
                assert_eq!(body["tools"][0]["function"]["name"], "inspect_diagram");
                assert_eq!(body["reasoning_effort"], "medium");
            }
            Api::Responses => {
                assert_eq!(body["tools"][0]["name"], "inspect_diagram");
                assert_eq!(body["store"], false);
                assert_eq!(body["reasoning"]["effort"], "medium");
                assert!(exchanges[1].1.to_string().contains("opaque"));
            }
            Api::Anthropic => {
                assert!(head.contains("x-api-key: private-key"));
                assert!(head.contains("anthropic-version: 2023-06-01"));
                assert!(!head.contains("authorization:"));
                assert!(body["tools"][0]["input_schema"].is_object());
                assert_eq!(body["thinking"]["type"], "adaptive");
                assert!(exchanges[1].1.to_string().contains("internal"));
            }
        }
    }
}

#[test]
fn tool_error_can_be_corrected_without_editing_the_original() {
    let api = Api::Compatible;
    let project = Project::demo();
    let page = project.models[0].root;
    let (url, received) = mock(vec![
        (
            "200 OK",
            call(api, "save_project", json!({"path":"../file.tamus"})).to_string(),
        ),
        (
            "200 OK",
            call(
                api,
                "update_sheet",
                json!({"page":page,"author":"Новый автор"}),
            )
            .to_string(),
        ),
        ("200 OK", done(api).to_string()),
    ]);
    let profile = local(api, url, "local");
    let result = ask(
        &profile,
        "",
        "local",
        &[Turn::User("Измени автора".into())],
        Workspace::attached(project.clone(), Some(page)).unwrap(),
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    let exchanges = received.join().unwrap();
    assert!(
        exchanges
            .iter()
            .all(|(head, _)| !head.to_ascii_lowercase().contains("authorization"))
    );
    assert!(!exchanges[0].1.to_string().contains(&project.models[0].name));
    assert!(last_output(&exchanges[1].1, api)["error"].is_string());
    assert_eq!(
        last_output(&exchanges[2].1, api)["sheet"]["author"],
        "Новый автор"
    );
    assert_ne!(project.page(page).unwrap().author, "Новый автор");
    assert_eq!(result.draft.unwrap().changes().count(), 1);
}

#[test]
fn cancellation_prevents_any_further_calls() {
    let api = Api::Compatible;
    let (url, received) = mock(vec![(
        "200 OK",
        call(api, "create_diagram", plan()).to_string(),
    )]);
    let profile = local(api, url, "local");
    let cancel = AtomicBool::new(false);
    let result = ask(
        &profile,
        "",
        "local",
        &[Turn::User("План".into())],
        Workspace::empty(),
        &cancel,
        |p| {
            if p.usage.requests > 0 {
                cancel.store(true, Ordering::Relaxed)
            }
        },
    );
    assert!(result.err().unwrap().to_string().contains("отменён"));
    assert_eq!(received.join().unwrap().len(), 1);
}

#[test]
fn discovery_preserves_enabled_models_disables_unknown_reasoning_and_pages() {
    for api in Api::ALL {
        let pages = [
            json!({"data":[{"id":"first","capabilities":{"reasoning":true,"thinking":{"supported":true}}}],"has_more":true,"last_id":"first"}),
            json!({"data":[{"id":"other"},{"id":"other"}],"has_more":false}),
        ];
        let (url, received) = mock(pages.iter().map(|v| ("200 OK", v.to_string())).collect());
        let profile = local(api, url, "first");
        let list = discover(&profile, "hidden-key").unwrap();
        assert_eq!(list.len(), 2);
        assert!(list[0].enabled && list[0].reasoning_available());
        assert!(!list[1].enabled && !list[1].reasoning_available());
        let req = received.join().unwrap();
        assert!(req[0].0.starts_with("GET /v1/models"));
        assert!(req[1].0.contains("after_id=first"));
        assert!(
            !serde_json::to_string(&profile)
                .unwrap()
                .contains("hidden-key")
        );
    }
}

#[test]
fn refuses_redirects_oversized_replies_and_never_echoes_provider_errors() {
    for (status, body, expected) in [
        (
            "302 Found\r\nLocation: /other",
            String::new(),
            "перенаправлением",
        ),
        ("401 Unauthorized", "test-token".into(), "доступ"),
        ("200 OK", "secret-content".into(), "JSON"),
        ("200 OK", "x".repeat(4 * 1024 * 1024 + 1), "4 МиБ"),
    ] {
        let (url, received) = mock(vec![(status, body)]);
        let failure =
            discover(&local(Api::Compatible, url.clone(), "local"), "test-token").unwrap_err();
        let _ = received.join().unwrap();
        let detail = format!("{failure:#}");
        assert!(detail.contains(expected), "{detail}");
        for value in ["test-token", "secret-content", &url] {
            assert!(!detail.contains(value));
        }
    }
}

#[test]
fn server_probe_is_get_only_and_distinguishes_the_optional_catalogue() {
    for (status, body) in [
        ("404 Not Found", ""),
        ("405 Method Not Allowed", ""),
        ("200 OK", r#"{"data":[]}"#),
    ] {
        let (url, received) = mock(vec![(status, body.into())]);
        let profile = local(Api::Compatible, format!("{url}/chat/completions"), "manual");
        assert!(probe(&profile, "").unwrap().is_none());
        let requests = received.join().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].0.starts_with("GET /v1/models "));
        assert_eq!(requests[0].1, Value::Null);
        assert!(profile.selected("manual").is_some());
        assert_eq!(
            profile.endpoint().unwrap(),
            format!("{url}/chat/completions")
        );
    }
}

#[test]
fn json_mode_refines_one_isolated_plan_and_never_uses_tools_or_project_data() {
    let original = plan();
    let mut revision = original.clone();
    revision["title"] = json!("Обработать заявку");
    let reply = |v: &Value| {
        json!({"choices":[{"message":{"role":"assistant","content":v.to_string()}}]}).to_string()
    };
    let (url, received) = mock(vec![
        ("200 OK", reply(&original)),
        ("200 OK", reply(&revision)),
        ("200 OK", reply(&revision)),
    ]);
    let mut p = local(Api::Compatible, url, "manual");
    assert!(!serde_json::to_string(&p).unwrap().contains("json_only"));
    p.json_only = true;
    let ask_plan = |work, text: &str| {
        ask(
            &p,
            "",
            "manual",
            &[Turn::User(text.into())],
            work,
            &AtomicBool::new(false),
            |_| {},
        )
    };
    let shared = Workspace::attached(Project::demo(), None).unwrap();
    assert!(ask_plan(shared, "Не отправлять").is_err());
    let first = ask_plan(Workspace::empty(), "Создай IDEF0").unwrap();
    let draft = first.draft.unwrap();
    let turns = [
        Turn::User("Предыдущая завершённая схема".into()),
        Turn::Assistant("Устаревший ответ".into()),
        Turn::User("Создай IDEF0".into()),
        Turn::Assistant(first.message),
        Turn::User("Уточни название".into()),
    ];
    let second = ask(
        &p,
        "",
        "manual",
        &turns,
        draft.clone(),
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap()
    .draft
    .unwrap();
    assert_eq!(draft.project().models[0].name, "Заявки");
    assert_eq!(second.project().models.len(), 1);
    assert_eq!(second.project().models[0].name, "Обработать заявку");
    assert!(ask_plan(draft, "Уточни без истории").is_ok());
    let requests = received.join().unwrap();
    assert_eq!(requests.len(), 3);
    for (_, body) in &requests {
        assert!(body.get("tools").is_none() && body.get("tool_choice").is_none());
        assert_eq!(body["response_format"]["type"], "json_object");
        assert!(!body.to_string().contains("Выполнить заказ"));
    }
    let history = requests[1].1["messages"].as_array().unwrap();
    assert_eq!(
        history
            .iter()
            .map(|m| m["role"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["system", "user", "assistant", "user"]
    );
    assert_eq!(history[1]["content"], "Создай IDEF0");
    assert_eq!(history.last().unwrap()["content"], "Уточни название");
    assert_eq!(history[history.len() - 2]["content"], original.to_string());
    let direct = requests[2].1["messages"].as_array().unwrap();
    assert_eq!(direct.len(), 2);
    assert_eq!(direct[1]["role"], "user");
    let prompt = direct[1]["content"].as_str().unwrap();
    assert!(prompt.contains(&original.to_string()) && prompt.ends_with("Уточни без истории"));
}

#[test]
fn discovery_rejects_a_server_echoing_credentials_even_in_valid_json() {
    let value = format!("memory-{:016x}", fastrand::u64(..));
    let body = json!({"data":[{"id":format!("copied {value}")}]}).to_string();
    let (url, received) = mock(vec![("200 OK", body)]);
    let error = probe(&local(Api::Compatible, url, "local"), &value).unwrap_err();
    received.join().unwrap();
    assert!(!format!("{error:#}").contains(&value));
}
