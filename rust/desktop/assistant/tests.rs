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
    w.click(&mut app, "Чат с ИИ");
    assert!(app.view == View::Diagram && app.board.assistant);
    w.click(&mut app, "Агент MCP");
    w.click(&mut app, "Подключение MCP");
    w.click(&mut app, "Скопировать конфигурацию");
    let json: Value = serde_json::from_str(w.copied.last().unwrap()).unwrap();
    let config = &json["mcpServers"]["tamus"];
    let channel = PathBuf::from(config["args"][2].as_str().unwrap());
    assert_eq!(config["args"], json!(["mcp", "--channel", channel]));
    assert!(Path::new(config["command"].as_str().unwrap()).is_absolute());
    assert!(channel.starts_with(&dir));
    w.click(&mut app, "Перейти в чат");
    w.click(&mut app, "Доступ к проекту");
    assert!(app.chat.active.share);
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
    w.click(&mut app, "Обновить список");
    w.click(&mut app, "Предпросмотр");
    assert!(w.shows("Приём заявок"));
    w.click(&mut app, "Отклонить");
    assert_eq!(app.project().models.len(), count);
    w.click(&mut app, "Подключение MCP");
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
fn provider_profiles_keep_keys_and_conversations_out_of_preferences() {
    let temp = tempfile::tempdir().unwrap();
    let mut app = editing(temp.path());
    let mut w = Window::new(&mut app, vec2(1290., 905.));
    w.click(&mut app, "Чат с ИИ");
    w.click(&mut app, "Подключить провайдера");
    w.click(&mut app, "Ollama");
    w.click(&mut app, "Можно оставить пустым для локальных моделей");
    w.text(&mut app, "local-private-key");
    w.click(&mut app, "ID модели вручную");
    w.text(&mut app, "qwen-local");
    w.click(&mut app, "Добавить");
    w.click(&mut app, "Сохранить провайдера");
    assert_eq!(app.prefs.providers[0].name, "Ollama");
    assert_eq!(app.prefs.providers[0].models[0].id, "qwen-local");
    assert_eq!(app.chat.keys["ollama"].as_str(), "local-private-key");
    w.click(&mut app, "Новая IDEF0");
    assert!(app.chat.active.input.contains("Построй"));
    let saved = std::fs::read_to_string(temp.path().join("preferences.json")).unwrap();
    assert!(!saved.contains("local-private-key") && !saved.contains("Построй"));
    let prefs = Preferences::from_dir(temp.path().to_owned());
    assert!(prefs.providers[0].selected("qwen-local").is_some());
    w.click(&mut app, "Провайдеры");
    w.click(&mut app, "Удалить");
    w.click(&mut app, "Подтвердить удаление");
    assert!(app.prefs.providers.is_empty() && app.chat.keys.is_empty());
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
    chat.active.share = true;
    chat.active.input = "Новый вопрос".into();
    chat.switch_provider(choice("second"));
    assert_eq!(chat.active.turns(&chat.active.input).len(), 1);
    assert!(!chat.active.share);
    assert_eq!(chat.active.input, "Новый вопрос");
    assert_eq!(chat.other.len(), 1);
    chat.change_source(Source::Mcp);
    chat.connect(&app.prefs);
    let channel = chat.channel.as_mut().unwrap();
    let path = channel.path().to_owned();
    channel
        .send("Декомпозируй", Some(app.project()), None)
        .unwrap();
    chat.keys
        .insert("test".into(), Zeroizing::new("memory-only".into()));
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
            assert!(body.to_string().contains("Создать схему"));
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
    w.click(&mut app, "Подключение MCP");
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
    assert!(!chat.has_draft() && !chat.active.share);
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
