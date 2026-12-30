use super::*;
use crate::desktop::test_window::Window;
use serde_json::{Value, json};

fn editing(dir: &Path) -> Editor {
    let mut app = Editor::new(Preferences::from_dir(dir.to_owned()));
    app.request(Request::Demo);
    app
}
fn agent(dir: &Path, channel: Option<&Path>, calls: &[(&str, Value)]) -> Vec<Value> {
    let mut requests = vec![
        json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"editor","version":"1"}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    ];
    for (i, (tool, args)) in calls.iter().enumerate() {
        requests.push(json!({"jsonrpc":"2.0","id":i+1,"method":"tools/call","params":{"name":tool,"arguments":args}}));
    }
    let input = requests
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let mut output = vec![];
    tamus::assistant::mcp::serve_project(input.as_bytes(), &mut output, dir, None, channel)
        .unwrap();
    String::from_utf8(output)
        .unwrap()
        .lines()
        .skip(1)
        .map(|s| {
            let v: Value = serde_json::from_str(s).unwrap();
            assert_eq!(v["result"]["isError"], false, "{v}");
            v["result"]["structuredContent"].clone()
        })
        .collect()
}

#[test]
fn editor_tab_mcp_request_to_review_edit_and_undo() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("mcp");
    let mut app = editing(temp.path());
    let page = app.doc.page_id();
    let before = app.doc.page().unwrap().author.clone();
    let mut w = Window::new(&mut app, vec2(1250., 810.));
    assert!(!w.shows("Схема с ИИ"));
    w.click(&mut app, "Ассистент");
    assert!(app.view == View::Diagram && app.board.assistant);
    w.click(&mut app, "Агент MCP");
    w.click(&mut app, "Настроить MCP");
    w.click(&mut app, "Скопировать конфигурацию");
    let json: Value = serde_json::from_str(w.copied.last().unwrap()).unwrap();
    let config = &json["mcpServers"]["tamus"];
    let channel = PathBuf::from(config["args"][2].as_str().unwrap());
    assert_eq!(config["args"], json!(["mcp", "--channel", channel]));
    assert!(Path::new(config["command"].as_str().unwrap()).is_absolute());
    assert!(channel.starts_with(&dir));
    w.click(&mut app, "Перейти в чат");
    assert!(!w.shows("Правка листа"));
    w.click(&mut app, "Доступ к проекту");
    assert!(app.chat.active.shared() && w.shows("Правка листа"));
    app.chat.active.input = "Укажи новое имя автора и статус".to_owned();
    w.redraw(&mut app);
    w.accessible_button(&mut app, "Отправить");
    assert!(app.chat.busy());
    let req = &agent(&dir, Some(&channel), &[("get_chat_request", json!({}))])[0];
    assert_eq!(req["attached"], true);
    agent(
        &dir,
        Some(&channel),
        &[
            ("get_chat_request", json!({})),
            ("inspect_diagram", json!({})),
            ("update_sheet", json!({"page":page,"author":"Новый автор"})),
            ("update_sheet", json!({"page":page,"status":"draft"})),
            (
                "reply_chat",
                json!({"request_id":req["request_id"],"message":"Готово"}),
            ),
        ],
    );
    w.redraw(&mut app);
    assert!(!app.chat.busy());
    assert_eq!(app.doc.page().unwrap().author, before);
    app.chat.active.input = "Ещё укажи статус «Рекомендовано»".to_owned();
    w.redraw(&mut app);
    w.click(&mut app, "Уточнить");
    assert!(app.chat.busy());
    let progress = agent(
        &dir,
        Some(&channel),
        &[
            ("get_chat_request", json!({})),
            ("inspect_diagram", json!({})),
        ],
    );
    assert_eq!(progress[0]["has_draft"], true);
    assert_eq!(progress[1]["sheet"]["author"], "Новый автор");
    agent(
        &dir,
        Some(&channel),
        &[
            ("get_chat_request", json!({})),
            ("update_sheet", json!({"page":page,"status":"recommended"})),
            (
                "reply_chat",
                json!({"request_id":progress[0]["request_id"],"message":"Готово с дополнениями"}),
            ),
        ],
    );
    w.redraw(&mut app);
    assert!(!app.chat.busy());
    assert_eq!(app.doc.page().unwrap().author, before);
    assert!(app.in_draft());
    w.click(&mut app, "Проверить изменения");
    assert!(w.shows("Новый автор"));
    w.click(&mut app, "Применить изменения");
    assert_eq!(app.view, View::Diagram);
    assert_eq!(app.doc.page().unwrap().author, "Новый автор");
    assert_eq!(app.doc.page().unwrap().status, 2);
    assert_eq!(app.doc.can_undo(), Some("Изменения из чата"));
    app.history(false);
    assert_eq!(app.doc.page().unwrap().author, before);
    assert!(!app.doc.dirty());
    app.history(true);
    assert_eq!(app.doc.page().unwrap().author, "Новый автор");

    w.redraw(&mut app);
    assert!(app.chat.active.shared());
    app.chat.active.input = "Независимый запрос".to_owned();
    w.click(&mut app, "Доступ к проекту");
    assert!(!app.chat.active.shared() && app.chat.active.entries.is_empty());
    assert_eq!(app.chat.active.input, "Независимый запрос");
    assert_eq!(std::fs::read_dir(&channel).unwrap().count(), 0);
    w.accessible_button(&mut app, "Отправить");
    let isolated = agent(
        &dir,
        Some(&channel),
        &[
            ("get_chat_request", json!({})),
            ("inspect_diagram", json!({})),
        ],
    );
    assert_eq!(isolated[0]["attached"], false);
    assert_eq!(isolated[0]["has_draft"], false);
    assert!(isolated[0]["page"].is_null());
    assert_eq!(isolated[1], json!({"models":[]}));
    assert_eq!(std::fs::read_dir(&channel).unwrap().count(), 1);
    w.click(&mut app, "Остановить");
    assert_eq!(std::fs::read_dir(&channel).unwrap().count(), 0);

    app.chat.activate_thread(0);
    w.redraw(&mut app);
    assert!(w.shows("Доступ отозван") && !app.chat.can_message());
    assert!(!app.chat.active.shared());
    w.click(&mut app, "Доступ к проекту");
    assert!(app.chat.active.shared() && app.chat.can_message());
}

#[test]
fn autonomous_mcp_inbox_can_be_rejected_or_added_in_one_action() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("mcp");
    let mut app = editing(temp.path());
    let count = app.project().models.len();
    let mut w = Window::new(&mut app, vec2(1100., 745.));
    w.menu(&mut app, "Модель", "Чат с ИИ");
    w.click(&mut app, "Агент MCP");
    w.click(&mut app, "Настроить MCP");
    agent(&dir, None, &[("propose_diagram", sample_plan())]);
    w.click(&mut app, "Черновики");
    w.click(&mut app, "Обновить список");
    w.click(&mut app, "Предпросмотр");
    assert!(w.shows("Приём заявок"));
    w.click(&mut app, "Отклонить");
    assert_eq!(app.project().models.len(), count);
    w.key(&mut app, Key::Comma, egui::Modifiers::COMMAND);
    w.click(&mut app, "Агент MCP");
    w.click(&mut app, "Черновики");
    w.click(&mut app, "Предпросмотр");
    assert_eq!(app.project().models.len(), count);
    w.click(&mut app, "Добавить модель");
    assert_eq!(app.view, View::Diagram);
    assert_eq!(app.project().models.len(), count + 1);
    assert_eq!(app.doc.page().unwrap().arrows.len(), 2);
    app.history(false);
    assert_eq!(app.project().models.len(), count);
}

#[test]
fn short_settings_expose_the_model_probe_and_the_mcp_configuration_without_scrolling() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = editing(dir.path());
    app.open_ai_settings(Setup::Api);
    let mut w = Window::new(&mut app, vec2(820., 560.));
    for size in [vec2(1280., 800.), vec2(1180., 720.), vec2(820., 560.)] {
        w.resize(&mut app, size);
        let probe = w.text_bounds("Проверить подключение").unwrap();
        let more = w.text_bounds("Модели и параметры").unwrap();
        let save = w.text_bounds("Сохранить профиль").unwrap();
        assert!(probe.bottom() < more.top());
        assert!(more.height() > 12. && more.bottom() < save.top() - 12.);
    }
    w.click(&mut app, "Агент MCP");
    w.click(&mut app, "Показать JSON");
    assert!(w.shows("mcpServers"));
    w.click(&mut app, "Скопировать конфигурацию");
    assert!(w.copied.last().unwrap().contains("--output-dir"));
}

#[test]
fn provider_profiles_keep_keys_and_conversations_out_of_preferences() {
    let temp = tempfile::tempdir().unwrap();
    let mut app = editing(temp.path());
    let mut w = Window::new(&mut app, vec2(1290., 905.));
    w.click(&mut app, "Ассистент");
    w.click(&mut app, "Подключить провайдера");
    assert!(w.shows("Ollama"));
    w.click(&mut app, "Необязательно для локальных моделей");
    w.text(&mut app, "local-private-key");
    w.click(&mut app, "ID модели вручную");
    w.text(&mut app, "qwen-local");
    w.click(&mut app, "Сохранить профиль");
    assert!(w.shows("qwen-local"), "Модель не выбрана");
    assert_eq!(app.prefs.providers.len(), 1);
    assert_eq!(app.prefs.providers[0].name, "Ollama");
    assert_eq!(app.prefs.providers[0].models[0].id, "qwen-local");
    assert_eq!(
        app.chat.key_for(&app.prefs.providers[0]).as_str(),
        "local-private-key"
    );
    w.click(&mut app, "Новая IDEF0");
    assert!(app.chat.active.input.contains("Построй"));
    let saved = std::fs::read_to_string(temp.path().join("preferences.json")).unwrap();
    assert!(!saved.contains("local-private-key") && !saved.contains("Построй"));
    let prefs = Preferences::from_dir(temp.path().to_owned());
    assert!(prefs.providers[0].selected("qwen-local").is_some());
    w.key(&mut app, Key::Comma, egui::Modifiers::COMMAND);
    w.click(&mut app, "Модели API");
    w.accessible_button(&mut app, "Удалить профиль");
    w.click(&mut app, "Подтвердить удаление");
    w.click(&mut app, "Сохранить профиль");
    assert!(app.prefs.providers.is_empty() && app.chat.keys.is_empty());
}

#[test]
fn json_mode_has_one_isolation_label_and_missing_usage_is_not_a_zero_cost() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = editing(dir.path());
    let api = provider::Api::Compatible;
    app.prefs.providers.push(Profile {
        id: "test".into(),
        name: "Тест".into(),
        api,
        base_url: api.example().into(),
        json_only: true,
        models: vec![Model::manual(api, "local-model").unwrap()],
    });
    app.switch(View::Chat);
    let mut w = Window::new(&mut app, vec2(1440., 900.));
    assert!(w.shows("JSON · изолированный черновик"));
    assert!(w.shows("Новая IDEF0") && !w.shows("Правка листа"));
    assert!(!w.shows("Только черновик") && !w.shows("Доступ к проекту"));
    app.chat.complete(
        "Тест".into(),
        Ok(Box::new(Answer {
            message: "Готово".into(),
            usage: Usage {
                requests: 1,
                ..Usage::default()
            },
            calls: 0,
            draft: Some(order_draft()),
        })),
        Usage::default(),
    );
    w.redraw(&mut app);
    assert!(w.shows("Провайдер не сообщил расход") && !w.shows("Токены  0"));
}

#[test]
fn normal_messages_are_horizontal_in_light_and_dark_chat() {
    for (dark, size) in [(false, vec2(1024., 720.)), (true, vec2(1390., 872.))] {
        let temp = tempfile::tempdir().unwrap();
        let mut app = editing(temp.path());
        app.prefs.follow_system = false;
        app.prefs.dark = dark;
        app.switch(View::Chat);
        let question = "Построй DFD приёма заявок с клиентом и обратной связью.";
        let answer = "В черновике два объекта и два потока данных. Проверьте названия на диаграмме перед добавлением в проект.";
        app.chat
            .active
            .entries
            .push(Entry::User(question.to_owned()));
        let usage = Usage {
            input: 562,
            output: 174,
            requests: 2,
            reports: 2,
            reasoning: 32,
        };
        app.chat.complete(
            "Пример · gpt-5".to_owned(),
            Ok(Box::new(Answer {
                message: answer.to_owned(),
                usage,
                draft: None,
                calls: 1,
            })),
            usage,
        );
        let window = Window::new(&mut app, size);
        let q = window
            .text_bounds(question)
            .expect("В чате должен быть виден вопрос");
        let a = window
            .text_bounds(answer)
            .expect("В чате должен быть виден ответ");
        assert!(
            q.width() > 190.
                && a.width() > 260.
                && a.height() < 115.
                && a.top() > q.bottom()
                && q.left() > a.left()
                && a.right() <= size.x
                && q.right() <= size.x,
            "{q:?} / {a:?}"
        );
        assert!(window.shows("Токены  736") && window.shows("Вызовы функций  1"));
        assert!(window.shows("Токены рассуждения  32"));
    }
}

#[test]
fn switching_provider_does_not_forward_history_and_project_switch_disposes_mcp_channel() {
    let temp = tempfile::tempdir().unwrap();
    let mut app = editing(temp.path());
    let mut chat = Chat::default();
    let choice = |provider: &str| {
        Some(Choice {
            provider: provider.into(),
            id: "model".into(),
        })
    };
    chat.active.choice = choice("first");
    chat.active
        .entries
        .push(Entry::User("Первый запрос".into()));
    chat.active.entries.push(Entry::Assistant {
        label: "Модель".into(),
        text: "Конфиденциальный ответ".into(),
        usage: Usage::default(),
        calls: 0,
    });
    chat.set_access(true);
    chat.active.input = "Новый вопрос".into();
    chat.switch_provider(choice("second"));
    assert_eq!(chat.active.turns(&chat.active.input).len(), 1);
    assert!(!chat.active.shared());
    assert_eq!(chat.active.input, "Новый вопрос");
    assert_eq!(chat.other.len(), 1);
    chat.change_source(Source::Mcp);
    chat.connect(&app.prefs);
    let channel = chat.channel.as_mut().unwrap();
    let path = channel.path().to_owned();
    channel
        .send("Декомпозируй", Some(app.project()), None)
        .unwrap();
    chat.keys.insert(
        "test".into(),
        Credential::new(&Profile::default(), Zeroizing::new("memory-only".into())),
    );
    app.chat = chat;
    app.request(Request::New("Другая".into(), Notation::Idef0));
    assert!(!path.exists());
    assert!(app.chat.other.is_empty() && app.chat.active.entries.is_empty() && !app.chat.busy());
    assert!(app.chat.keys.contains_key("test"));
}

#[test]
fn chat_api_button_sends_to_local_provider_and_applies_confirmed_functions() {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
    };
    let temp = tempfile::tempdir().unwrap();
    let mut app = editing(temp.path());
    let author = fastrand::u128(..).to_string();
    let filename = format!("project-{}.rsf", fastrand::u128(..));
    app.file = Some(temp.path().join(&filename));
    app.edit_page("Автор", |p| p.author.clone_from(&author));
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = server.local_addr().unwrap();
    let api = provider::Api::Compatible;
    let profile = Profile {
        id: "local".into(),
        name: "Тест".into(),
        api,
        base_url: format!("http://{addr}/v1"),
        json_only: false,
        models: vec![Model::manual(api, "editor").unwrap()],
    };
    app.prefs.providers.push(profile);
    let sample = sample_plan();
    let responder = std::thread::spawn(move || {
        for i in 0..2 {
            let (mut client, _) = server.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(8)))
                .unwrap();
            let mut reader = BufReader::new(&client);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
            }
            let n = headers
                .lines()
                .find_map(|s| {
                    s.to_lowercase()
                        .strip_prefix("content-length:")
                        .map(|v| v.trim().parse::<usize>().unwrap())
                })
                .unwrap();
            let mut body = vec![0u8; n];
            reader.read_exact(&mut body).unwrap();
            let body: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body["model"], "editor");
            let request = body.to_string();
            assert!(request.contains("Создать схему"));
            assert!(!request.contains(&filename) && !request.contains(&author));
            assert!(!request.contains("Выполнить заказ") && !request.contains("Интернет-магазин"));
            let message = if i == 0 {
                json!({"role":"assistant","tool_calls":[{"id":"c1","type":"function","function":{"name":"create_diagram","arguments":sample.to_string()}}]})
            } else {
                let last = body["messages"].as_array().unwrap().last().unwrap();
                assert_eq!(last["role"], "tool");
                assert!(last["content"].as_str().unwrap().contains("Приём заявок"));
                json!({"role":"assistant","content":"Черновик подготовлен"})
            };
            let reply=json!({"choices":[{"message":message}],"usage":{"prompt_tokens":87,"completion_tokens":12}}).to_string();
            write!(client,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{reply}",reply.len()).unwrap();
        }
    });
    let count = app.project().models.len();
    let mut w = Window::new(&mut app, vec2(1220., 850.));
    w.click(&mut app, "Чат с ИИ");
    w.click(
        &mut app,
        "Опишите задачу…    Shift + Enter для новой строки",
    );
    w.text(&mut app, "Создать схему");
    w.key(&mut app, Key::Enter, egui::Modifiers::NONE);
    let start = Instant::now();
    while app.chat.busy() && start.elapsed() < Duration::from_secs(20) {
        w.redraw(&mut app);
    }
    w.redraw(&mut app);
    assert!(w.shows("Черновик подготовлен") && w.shows("Токены  198"));
    responder.join().unwrap();
    assert_eq!(app.project().models.len(), count);
    assert!(app.in_draft() && w.shows("План составлен"));
    w.click(&mut app, "Добавить модель");
    assert_eq!(app.project().models.len(), count + 1);
    app.history(false);
    assert_eq!(app.project().models.len(), count);
}

#[test]
fn no_preferences_directory_still_has_a_private_temporary_mcp_connection() {
    let mut app = Editor::new(Preferences::default());
    app.request(Request::Demo);
    app.switch(View::Chat);
    let mut w = Window::new(&mut app, vec2(1024., 720.));
    w.click(&mut app, "Агент MCP");
    w.click(&mut app, "Настроить MCP");
    assert!(!w.shows("Папка данных Tamus недоступна"));
    w.click(&mut app, "Скопировать конфигурацию");
    let channel = app.chat.channel.as_ref().unwrap().path().to_owned();
    assert!(channel.is_dir());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(channel.metadata().unwrap().permissions().mode() & 0o077, 0);
    }
    app.chat.close_project();
    assert!(!channel.exists());
}

fn complete_draft(chat: &mut Chat, name: &str, draft: Workspace) {
    chat.active
        .entries
        .push(Entry::User(format!("Вопрос {name}")));
    chat.complete(
        "Модель".to_owned(),
        Ok(Box::new(Answer {
            message: format!("Вариант {name}"),
            usage: Usage::default(),
            calls: 1,
            draft: Some(draft),
        })),
        Usage::default(),
    );
}
fn order_draft() -> Workspace {
    let mut work = Workspace::empty();
    work.invoke("create_diagram", &sample_order_plan()).unwrap();
    work
}

#[test]
fn card_canvas_and_read_only_preview_keep_the_real_project_and_undo_separate() {
    let temp = tempfile::tempdir().unwrap();
    let mut app = editing(temp.path());
    let before = app.project().rsf().unwrap();
    let root = app.doc.page_id();
    app.switch(View::Chat);
    complete_draft(&mut app.chat, "1", order_draft());
    let mut w = Window::new(&mut app, vec2(1440., 900.));
    assert!(app.in_draft());
    let panel = egui::Rect::from_min_max(pos2(980., 100.), pos2(1440., 745.));
    let target = w.text_in("A2", panel).expect("Работа A2 в ответе");
    w.click_at(&mut app, target.center());
    let r = app.chat.review.as_mut().unwrap();
    let page = r.doc.page().unwrap();
    let (a, b) = (page.blocks[0].id, page.blocks[1].id);
    assert_eq!(r.doc.selected(), Some(Selection::Block(b)));
    let at = r
        .canvas
        .screen_point(w.workspace(), page, page.blocks[0].rect.center());
    w.click_at(&mut app, at);
    assert_eq!(
        app.chat.review.as_ref().unwrap().doc.selected(),
        Some(Selection::Block(a))
    );
    assert!(w.text_in("A1", panel).is_some());
    for k in [Key::Delete, Key::F2, Key::B] {
        w.key(&mut app, k, egui::Modifiers::NONE);
    }
    w.key(&mut app, Key::Z, egui::Modifiers::COMMAND);
    assert_eq!(app.doc.page_id(), root);
    assert!(app.doc.selected().is_none() && !app.doc.dirty() && app.doc.can_undo().is_none());
    assert_eq!(app.project().rsf().unwrap(), before);
    w.key(&mut app, Key::W, egui::Modifiers::COMMAND);
    assert!(!app.in_draft() && app.chat.has_draft());
    assert!(!w.shows("Добавить модель"));
    w.click(&mut app, "Открыть черновик");
    assert!(app.in_draft());
    w.click(&mut app, "Добавить модель");
    assert_eq!(app.project().models.len(), 2);
    assert!(app.doc.undo());
    assert_eq!(app.project().rsf().unwrap(), before);
    assert!(app.doc.redo());
    assert_eq!(app.project().models.len(), 2);
}

#[test]
fn draft_f8_cycles_real_issues_in_both_directions_without_touching_project() {
    let temp = tempfile::tempdir().unwrap();
    let mut app = editing(temp.path());
    let mut draft = Workspace::empty();
    draft
        .invoke(
            "create_diagram",
            &json!({
                "notation": "idef0",
                "title": "Проверка документа",
                "blocks": [{"id":"p","name":"Проверить документ"}],
                "flows": [{"from":"@mechanism","to":"p","name":"Специалист"}]
            }),
        )
        .unwrap();
    let issues = draft.issues();
    assert!(issues.len() >= 2);
    app.switch(View::Chat);
    complete_draft(&mut app.chat, "Проверить", draft);
    let mut w = Window::new(&mut app, vec2(1280., 800.));
    for (shift, n) in [(false, 0), (true, issues.len() - 1), (false, 0), (false, 1)] {
        app.board.focus = true;
        w.key(
            &mut app,
            Key::F8,
            egui::Modifiers {
                shift,
                ..Default::default()
            },
        );
        let r = app.chat.review.as_ref().unwrap();
        assert!(!app.board.focus && w.shows(&issues[n].message));
        assert_eq!(r.doc.page_id(), issues[n].page);
        assert_eq!(
            r.doc.selected(),
            checks::target(r.doc.page().unwrap(), &issues[n])
        );
    }
    assert!(app.doc.selected().is_none() && !app.doc.dirty() && app.doc.can_undo().is_none());
}

#[test]
fn refinement_can_return_to_the_reviewed_version_without_resending_discarded_turns() {
    let temp = tempfile::tempdir().unwrap();
    let mut app = editing(temp.path());
    app.switch(View::Chat);
    complete_draft(&mut app.chat, "1", order_draft());
    let mut next = app.chat.review.as_ref().unwrap().draft.clone();
    let page = next.page().unwrap();
    let b = next.project().page(page).unwrap().blocks[1].id;
    next.invoke(
        "update_block",
        &json!({"page":page,"block":b,"name":"Скомплектовать заказ"}),
    )
    .unwrap();
    complete_draft(&mut app.chat, "2", next);
    let mut w = Window::new(&mut app, vec2(1440., 900.));
    assert!(w.shows("Скомплектовать заказ"));
    w.click(&mut app, "Предыдущий вариант");
    assert!(w.shows("Восстановлен предыдущий вариант."));
    assert_eq!(app.chat.active.turns("Дальше").len(), 3);
    assert_eq!(
        app.chat
            .review
            .as_ref()
            .unwrap()
            .doc
            .page()
            .unwrap()
            .block(b)
            .unwrap()
            .name,
        "Собрать заказ"
    );
    assert!(!app.doc.dirty());
    w.click(&mut app, "Добавить модель");
    assert_eq!(app.doc.page().unwrap().blocks[1].name, "Собрать заказ");
    assert!(app.doc.undo() && !app.doc.dirty());
}

#[test]
fn parked_draft_is_not_sent_to_a_different_provider_or_another_source() {
    let mut chat = Chat::default();
    let doc = Session::new(Project::demo(), true);
    let choice = |provider: &str| {
        Some(Choice {
            provider: provider.into(),
            id: "model".into(),
        })
    };
    chat.active.choice = choice("first");
    complete_draft(&mut chat, "1", order_draft());
    chat.switch_provider(choice("second"));
    assert!(!chat.has_draft() && !chat.active.shared());
    assert_eq!(chat.active.turns("Только другой чат").len(), 1);
    chat.change_source(Source::Mcp);
    assert!(!chat.has_draft());
    let index = chat.other.iter().position(|t| t.parked.is_some()).unwrap();
    chat.activate_thread(index);
    chat.resume(&doc);
    assert!(chat.has_draft());
    assert!(chat.active.choice == choice("first"));
    assert_eq!(
        chat.review
            .as_ref()
            .unwrap()
            .doc
            .page()
            .unwrap()
            .blocks
            .len(),
        3
    );
    chat.reject();
    assert!(chat.previous.is_empty() && chat.review.is_none());
}

#[test]
fn a_cancelled_worker_cannot_deliver_over_a_new_draft() {
    let mut chat = Chat::default();
    let (sender, events) = mpsc::channel();
    let stopped = Arc::new(AtomicBool::new(false));
    chat.worker = Some(Worker {
        events,
        stop: stopped.clone(),
        progress: Progress::default(),
        label: "Старый".into(),
    });
    chat.cancel();
    assert!(stopped.load(Ordering::Relaxed));
    complete_draft(&mut chat, "Новый", order_draft());
    let mut old = Workspace::empty();
    old.invoke("create_diagram", &sample_plan()).unwrap();
    assert!(
        sender
            .send(Event::Done(Ok(Box::new(Answer {
                message: "Запоздалый".into(),
                usage: Usage::default(),
                draft: Some(old),
                calls: 1
            }))))
            .is_err()
    );
    chat.poll(&Context::default(), &Session::new(Project::demo(), true));
    assert_eq!(
        chat.review.as_ref().unwrap().doc.page().unwrap().notation,
        Notation::Idef0
    );
}

#[test]
fn mcp_directory_configuration_copies_absolute_paths_and_skips_a_broken_proposal() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = editing(dir.path());
    let original = app.project().rsf().unwrap();
    let inbox = dir.path().join("mcp");
    app.open_ai_settings(Setup::McpInbox);
    let mut w = Window::new(&mut app, vec2(1280., 800.));
    w.click(&mut app, "Показать JSON");
    assert!(w.shows("--output-dir"));
    w.click(&mut app, "Скопировать конфигурацию");
    let config: Value = serde_json::from_str(w.copied.last().unwrap()).unwrap();
    let server = &config["mcpServers"]["tamus"];
    assert_eq!(server["args"], json!(["mcp", "--output-dir", inbox]));
    assert!(Path::new(server["command"].as_str().unwrap()).is_absolute());
    assert!(app.chat.channel.is_none());
    w.accessible_button(&mut app, "Скопировать команду");
    assert!(w.copied.last().unwrap().contains(" mcp --output-dir "));
    w.accessible_button(&mut app, "Скопировать путь к папке");
    assert_eq!(Path::new(w.copied.last().unwrap()), inbox);
    w.click(&mut app, "Инструменты");
    for name in ["preview_diagram", "create_diagram", "propose_diagram"] {
        assert!(w.shows(name));
    }
    w.click(&mut app, "Черновики");
    assert!(w.shows("Черновиков пока нет"));
    let file = agent(&inbox, None, &[("propose_diagram", sample_plan())]);
    let path = inbox.join(file[0]["file"].as_str().unwrap());
    std::fs::write(&path, b"{").unwrap();
    w.click(&mut app, "Обновить список");
    assert!(w.shows("Проверьте файл черновика"));
    w.click(&mut app, "Предпросмотр");
    assert!(w.shows("Ошибка JSON"));
    assert!(w.shows("Не удалось открыть черновик"));
    assert!(!app.chat.has_draft());
    std::fs::write(&path, sample_plan().to_string()).unwrap();
    w.click(&mut app, "Обновить список");
    assert!(w.shows("DFD · Приём заявок"));
    w.click(&mut app, "Предпросмотр");
    assert!(app.in_draft() && app.dialog.is_none());
    std::fs::write(path, b"{}").unwrap();
    assert_eq!(app.project().rsf().unwrap(), original);
    w.click(&mut app, "Добавить модель");
    assert_eq!(app.doc.page().unwrap().arrows.len(), 2);
    app.history(false);
    assert_eq!(app.project().rsf().unwrap(), original);
}

#[test]
fn manual_profile_probe_is_get_only_and_an_address_change_forgets_the_session_key() {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };
    fn server() -> (TcpListener, String) {
        let s = TcpListener::bind("127.0.0.1:0").unwrap();
        s.set_nonblocking(true).unwrap();
        let address = format!("http://{}/v1/chat/completions", s.local_addr().unwrap());
        (s, address)
    }
    fn probe(window: &mut Window, editor: &mut Editor, server: &TcpListener, authorized: bool) {
        assert!(server.accept().is_err(), "Незапрошенное подключение");
        window.click(editor, "Проверить подключение");
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut client = loop {
            if let Ok((c, _)) = server.accept() {
                break c;
            }
            assert!(Instant::now() < deadline, "Нет запроса списка моделей");
            std::thread::yield_now();
        };
        client.set_nonblocking(false).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(&client);
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
        }
        assert!(headers.starts_with("GET /v1/models "));
        assert_eq!(
            headers.to_ascii_lowercase().contains("authorization:"),
            authorized
        );
        client
            .write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
            .unwrap();
        for _ in 0..50 {
            window.redraw(editor);
            if window.shows("Доступно") {
                break;
            }
        }
        assert!(window.shows("Сервер ответил без списка моделей"));
        assert!(!window.shows("Модель ответила в этом сеансе"));
        assert!(
            server.accept().is_err(),
            "Проверка не должна запускать генерацию"
        );
    }

    let dir = tempfile::tempdir().unwrap();
    let mut app = editing(dir.path());
    let rsf = app.project().rsf().unwrap();
    let native = app.project().native_bytes().unwrap();
    let (a, url) = server();
    let (b, second) = server();
    let key = fastrand::u128(..).to_string();
    app.open_ai_settings(Setup::Api);
    let mut w = Window::new(&mut app, vec2(1550., 992.));
    w.click(&mut app, "Добавить");
    w.click(&mut app, "Имя профиля");
    w.text(&mut app, "Рабочий");
    w.click(&mut app, "https://…/v1/chat/completions");
    w.text(&mut app, &url);
    w.click(&mut app, "Необязательно для локальных моделей");
    w.text(&mut app, &key);
    assert!(!w.shows(&key));
    w.click(&mut app, "ID модели вручную");
    w.text(&mut app, "custom-model");
    w.click(&mut app, "JSON без вызова функций");
    probe(&mut w, &mut app, &a, true);
    w.click(&mut app, "Сохранить профиль");
    assert_eq!(app.prefs.providers.len(), 1);
    let provider = &app.prefs.providers[0];
    assert!(provider.json_only && provider.selected("custom-model").is_some());
    assert!(app.chat.key_for(provider).as_str() == key);
    assert_eq!(app.project().rsf().unwrap(), rsf);
    assert_eq!(app.project().native_bytes().unwrap(), native);
    let choice = app.chat.active.choice.clone();
    app.chat.verified = choice;
    app.chat
        .active
        .entries
        .push(Entry::User("Первый узел".into()));
    assert!(
        !std::fs::read_to_string(dir.path().join("preferences.json"))
            .unwrap()
            .contains(&key)
    );
    app.open_ai_settings(Setup::McpInbox);
    w.redraw(&mut app);
    w.click(&mut app, "Скопировать конфигурацию");
    assert!(!w.copied.last().unwrap().contains(&key));
    w.click(&mut app, "Модели API");
    w.click(&mut app, &url);
    w.key(&mut app, Key::A, egui::Modifiers::COMMAND);
    w.text(&mut app, &second);
    assert!(w.shows("Необязательно для локальных моделей"));
    probe(&mut w, &mut app, &b, false);
    w.click(&mut app, "Сохранить профиль");
    assert_eq!(app.prefs.providers[0].base_url, second);
    assert!(app.chat.keys.is_empty());
    assert!(app.chat.verified.is_none());
    assert!(app.chat.active.entries.is_empty() && app.chat.other.is_empty());
    assert!(!app.doc.dirty());
}

#[test]
fn changing_an_endpoint_preserves_active_and_parked_drafts_offline_only() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = editing(dir.path());
    let api = provider::Api::Compatible;
    app.prefs.providers.push(Profile {
        name: "Локальный".into(),
        id: "local".into(),
        api,
        base_url: "http://127.0.0.1:1234/v1".into(),
        models: vec![Model::manual(api, "first").unwrap()],
        json_only: false,
    });
    let choice = Choice::first(&app.prefs.providers);
    app.switch(View::Chat);
    app.chat.active.choice = choice.clone();
    complete_draft(&mut app.chat, "фоновый", order_draft());
    app.chat.fresh(Source::Api, choice);
    complete_draft(&mut app.chat, "активный", order_draft());
    app.chat.active.input = "Не отправлять".into();
    let before = app.project().rsf().unwrap();
    app.open_ai_settings(Setup::Api);
    let mut w = Window::new(&mut app, vec2(1440., 900.));
    w.click(&mut app, "http://127.0.0.1:1234/v1/chat/completions");
    w.key(&mut app, Key::A, egui::Modifiers::COMMAND);
    w.text(&mut app, "http://127.0.0.1:11434/v1");
    w.click(&mut app, "Сохранить профиль");
    assert!(app.dialog.is_none());
    assert_eq!(app.chat.other.len(), 2);
    assert!(
        app.chat
            .other
            .iter()
            .all(|t| t.access == Access::Archived && t.choice.is_none() && t.parked.is_some())
    );
    assert!(app.chat.active.entries.is_empty() && app.chat.active.input.is_empty());
    assert!(!app.chat.active.shared() && !app.chat.has_draft());
    w.accessible_button(&mut app, "Чаты проекта");
    w.click(&mut app, "Архив  ·  Вопрос активный");
    w.redraw(&mut app);
    assert!(app.in_draft() && w.shows("Архив доступен"));
    assert!(!w.shows("Уточнить") && !w.shows("Доступ к проекту"));
    assert!(app.chat.active.choice.is_none() && !app.chat.can_message());
    let ctx = Context::default();
    assert!(app.chat.start(&ctx, &app.doc, &app.prefs).is_err());
    assert_eq!(app.project().rsf().unwrap(), before);
    w.click(&mut app, "Добавить модель");
    assert_eq!(app.doc.page().unwrap().blocks[1].name, "Собрать заказ");
    app.chat.set_access(true);
    assert!(!app.chat.can_message() && !app.chat.active.shared());
    w.click(&mut app, "Новый чат");
    assert!(app.chat.active.input.is_empty() && app.chat.can_message());
    assert_eq!(app.chat.active.turns("Другая задача").len(), 1);
    assert!(app.doc.undo() && !app.doc.dirty());
    assert_eq!(app.project().rsf().unwrap(), before);
}

#[test]
fn failed_save_preserves_previous_profile_key_and_active_conversation() {
    let tmp = tempfile::tempdir().unwrap();
    let prefs = tmp.path().join("preferences.json");
    let mut app = editing(tmp.path());
    let api = provider::Api::Compatible;
    let p = Profile {
        name: "Домашний".into(),
        id: "private".into(),
        api,
        base_url: "http://127.0.0.1:1234/v1".into(),
        models: vec![Model::manual(api, "a").unwrap()],
        json_only: false,
    };
    let secret = fastrand::u128(..).to_string();
    app.chat.keys.insert(
        p.id.clone(),
        Credential::new(&p, Zeroizing::new(secret.clone())),
    );
    app.prefs.providers.push(p);
    app.prefs.try_persist().unwrap();
    app.chat.active.choice = Choice::first(&app.prefs.providers);
    app.chat
        .active
        .entries
        .push(Entry::User("Первый вопрос".into()));
    let before = std::fs::read(&prefs).unwrap();
    app.prefs.dir = Some(prefs.clone());
    app.open_ai_settings(Setup::Api);
    let mut w = Window::new(&mut app, vec2(1440., 900.));
    w.click(&mut app, "http://127.0.0.1:1234/v1/chat/completions");
    w.key(&mut app, Key::A, egui::Modifiers::COMMAND);
    w.text(&mut app, "http://127.0.0.1:11434/v1");
    w.click(&mut app, "Сохранить профиль");
    assert!(w.shows("Не удалось записать настройки"));
    assert!(!w.shows(&secret));
    assert_eq!(std::fs::read(&prefs).unwrap(), before);
    assert_eq!(app.prefs.providers[0].base_url, "http://127.0.0.1:1234/v1");
    assert!(app.chat.key_for(&app.prefs.providers[0]).as_str() == secret);
    assert_eq!(app.chat.active.entries.len(), 1);
    w.click(&mut app, "Отмена");
    assert!(app.dialog.is_none());
}

#[test]
fn start_with_assistant_needs_no_placeholder_sheet_and_import_undo_returns_to_empty() {
    for size in [vec2(1440., 900.), vec2(820., 560.)] {
        let mut app = Editor::new(Preferences::default());
        let mut window = Window::new(&mut app, size);
        window.click(&mut app, "Схема с ИИ…");
        assert!(
            app.board.assistant && app.visible_sides().1 && window.shows("Здесь появится черновик")
        );
        assert!(app.project().models.is_empty() && !app.doc.dirty() && !app.chat.active.shared());
        assert!(app.doc.can_undo().is_none());
        let mut draft = Workspace::empty();
        draft.invoke("create_diagram", &sample_plan()).unwrap();
        complete_draft(&mut app.chat, "Без проекта", draft);
        window.redraw(&mut app);
        assert!(app.in_draft() && app.project().models.is_empty());
        window.click(&mut app, "Добавить модель");
        assert_eq!(app.project().models.len(), 1);
        assert!(app.doc.page().is_some() && app.doc.dirty());
        app.history(false);
        window.redraw(&mut app);
        assert!(app.project().models.is_empty() && !app.doc.dirty());
        assert!(window.shows("Здесь появится черновик") && app.board.assistant);
        app.history(true);
        assert_eq!(app.project().models.len(), 1);
    }
}
