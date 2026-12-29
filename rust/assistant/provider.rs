//! One explicit Chat Completions request. No project, history or credentials
//! in the messages. The caller validates the returned plan before using it.
use crate::Notation;
use anyhow::{Result, anyhow, bail, ensure};
use serde_json::{Value, json};
use std::time::Duration;
use ureq::{Agent, http::HeaderValue, tls::TlsConfig};
use url::{Host, Url};
use zeroize::Zeroizing;

const TOOL: &str = "create_diagram";
const MAX_BODY: u64 = 1024 * 1024;
const REDIRECT: &str = "Сервер ИИ ответил перенаправлением. Укажите конечный адрес API.";

#[derive(Clone, Copy)]
enum Mode {
    Tool,
    Json,
}

/// Request exactly one call to the diagram creation tool.
pub fn generate(
    endpoint: &str,
    model: &str,
    key: &str,
    prompt: &str,
    notation: Notation,
) -> Result<Value> {
    request(endpoint, model, key, prompt, notation, Mode::Tool)
}

/// Explicit compatibility mode for servers without function calling.
/// Never retry a failed tool request automatically.
pub fn generate_json(
    endpoint: &str,
    model: &str,
    key: &str,
    prompt: &str,
    notation: Notation,
) -> Result<Value> {
    request(endpoint, model, key, prompt, notation, Mode::Json)
}

fn address(input: &str) -> Result<Url> {
    let bad =
        "Введите полный адрес API с путём /v1/chat/completions без пароля, параметров и фрагмента.";
    let raw = input.trim();
    ensure!(
        raw.len() <= 2048
            && !raw
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || c == '\\'),
        bad
    );
    // The URL parser accepts missing slashes and discards an empty userinfo.
    let (_, authority) = raw.split_once("://").ok_or_else(|| anyhow!(bad))?;
    let host = authority.split('/').next().unwrap_or_default();
    ensure!(!host.is_empty() && !host.contains('@'), bad);
    let mut url = Url::parse(raw).map_err(|_| anyhow!(bad))?;
    ensure!(
        url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url
                .path()
                .trim_end_matches('/')
                .ends_with("/chat/completions"),
        bad
    );
    if url.scheme() == "http" {
        // Resolve localhost here so even a modified hosts file cannot send
        // an unencrypted request to a non-loopback address.
        if url.host_str() == Some("localhost") {
            url.set_host(Some("127.0.0.1")).map_err(|_| anyhow!(bad))?;
        }
        let local = match url.host() {
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            _ => false,
        };
        ensure!(local, "Для удалённого сервера ИИ нужен HTTPS.");
    } else {
        ensure!(url.scheme() == "https", bad);
    }
    Ok(url)
}

fn authorization(key: &str) -> Result<HeaderValue> {
    let bad = "Проверьте ключ API. Укажите только ключ без пробелов и префикса Bearer.";
    ensure!(
        key.len() <= 4096 && key.bytes().all(|c| c.is_ascii_graphic()),
        bad
    );
    let text = Zeroizing::new(format!("Bearer {key}"));
    let mut header = HeaderValue::from_str(&text).map_err(|_| anyhow!(bad))?;
    header.set_sensitive(true);
    Ok(header)
}

fn payload(model: &str, prompt: &str, notation: Notation, mode: Mode) -> Result<Value> {
    ensure!(
        !model.is_empty() && model.len() <= 256 && !model.chars().any(char::is_control),
        "Укажите имя модели ИИ длиной до 256 байт."
    );
    ensure!(
        !prompt.is_empty() && prompt.chars().count() <= 16_000,
        "Введите описание диаграммы длиной до 16 000 символов."
    );
    let rules = match notation {
        Notation::Idef0 => {
            "notation = idef0. От 1 до 6 блоков, все kind = process. \
            Один блок даёт контекст A-0. Для декомпозиции выбери по возможности 3–6 работ на A0, \
            Tamus сам создаст A-0 с названием title. Назови title глагольной фразой. \
            from — id блока, @input (что обрабатывают), @control (правило или регламент) либо @mechanism (исполнитель или средство). \
            to — id блока либо @output (результат). Для каждой работы укажи управление @control и результат. \
            Укажи вход и итоговый выход диаграммы."
        }
        Notation::Dfd => {
            "notation = dfd. DFD Гейна — Сарсона. От 1 до 12 блоков. \
            kind = process для процесса, external для внешней сущности, store для хранилища. \
            Для from и to используй только id блоков. Каждый поток связан как минимум с одним процессом. \
            У каждого процесса есть входящий и исходящий потоки данных. Свяжи все объекты. \
            Сущности, хранилища и потоки назови существительными."
        }
        Notation::Dfds => bail!("Выберите IDEF0 или DFD для создания диаграммы."),
    };
    let schema = super::plan::schema();
    let output = match mode {
        Mode::Tool => format!("Один раз вызови функцию {TOOL} с готовым планом."),
        Mode::Json => format!("Верни только объект JSON без Markdown по схеме {schema}."),
    };
    let instructions = format!(
        "Составь черновик диаграммы по описанию пользователя на русском языке. \
         Придерживайся выбранной нотации. Дай блокам уникальные короткие id p1, p2 и т. д. \
         Процессы назови глаголом с предметом действия («Принять заявку»), стрелки — именной группой («Заявка»). \
         Не более 40 потоков. Не соединяй блок с собой. {rules} {output}"
    );
    let mut body = json!({
        "model": model, "stream": false,
        "messages": [
            {"role":"system", "content":instructions},
            {"role":"user", "content":prompt}
        ]
    });
    match mode {
        Mode::Tool => {
            body["tools"] = json!([{"type":"function","function":{
                "name":TOOL, "description":"Подготовить черновик диаграммы Tamus.", "parameters":schema
            }}]);
            body["tool_choice"] = json!({"type":"function", "function":{"name":TOOL}});
        }
        Mode::Json => body["response_format"] = json!({"type":"json_object"}),
    }
    Ok(body)
}

// Do not retain the original error in an anyhow chain. The HTTP client,
// diagnostics and model responses can contain the URL, prompt or a secret.
fn transport_error(error: ureq::Error) -> anyhow::Error {
    match error {
        ureq::Error::Timeout(_) => anyhow!("Время ожидания ответа сервера ИИ истекло."),
        ureq::Error::BodyExceedsLimit(_) => anyhow!("Ответ сервера ИИ больше 1 МиБ."),
        ureq::Error::RedirectFailed | ureq::Error::TooManyRedirects => anyhow!(REDIRECT),
        _ => anyhow!(
            "Не удалось получить ответ сервера ИИ. Проверьте адрес, подключение и сертификат HTTPS."
        ),
    }
}

fn request(
    endpoint: &str,
    model: &str,
    key: &str,
    prompt: &str,
    notation: Notation,
    mode: Mode,
) -> Result<Value> {
    let url = address(endpoint)?;
    let body = payload(model.trim(), prompt.trim(), notation, mode)?;
    let tls = TlsConfig::builder();
    #[cfg(any(windows, target_os = "macos"))]
    let tls = tls
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier);
    let config = Agent::config_builder()
        .tls_config(tls.build())
        .http_status_as_error(false)
        .proxy(None)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_global(Some(Duration::from_secs(120)))
        .user_agent(concat!("Tamus/", env!("CARGO_PKG_VERSION")))
        .build();
    let agent = Agent::new_with_config(config);
    let mut req = agent
        .post(url.as_str())
        .header("content-type", "application/json");
    if !key.is_empty() {
        req = req.header("authorization", authorization(key)?);
    }
    let mut response = req
        .send(body.to_string().as_bytes())
        .map_err(transport_error)?;
    match response.status().as_u16() {
        200 => {}
        300..=399 => bail!(REDIRECT),
        400 | 422 if matches!(mode, Mode::Tool) => bail!(
            "Проверьте имя модели. Если сервер не поддерживает вызов функций, выберите режим JSON."
        ),
        401 | 403 => bail!("Сервер ИИ отклонил доступ. Проверьте ключ API и права на модель."),
        404 => bail!("Проверьте адрес Chat Completions и имя модели ИИ."),
        429 => bail!("Сервер ИИ ограничил запросы. Проверьте квоту или повторите позже."),
        status => bail!("Запрос к серверу ИИ завершился ошибкой HTTP {status}."),
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_vec()
        .map_err(transport_error)?;
    let reply: Value = serde_json::from_slice(&bytes)
        .map_err(|_| anyhow!("Сервер ИИ не вернул корректный ответ Chat Completions."))?;
    decode(&reply, mode, notation)
}

fn decode(reply: &Value, mode: Mode, notation: Notation) -> Result<Value> {
    let Some([choice]) = reply["choices"].as_array().map(Vec::as_slice) else {
        bail!("Сервер ИИ должен вернуть один вариант диаграммы.");
    };
    let message = &choice["message"];
    ensure!(
        message["role"] == "assistant" && message["refusal"].is_null(),
        "Модель не предоставила диаграмму. Уточните описание."
    );
    ensure!(
        matches!(
            choice["finish_reason"].as_str(),
            None | Some("stop" | "tool_calls")
        ),
        "Модель не завершила ответ. Попробуйте упростить диаграмму."
    );
    ensure!(
        message["function_call"].is_null(),
        "Нужен ответ в формате tools или JSON."
    );
    let text = match mode {
        Mode::Tool => {
            let Some([call]) = message["tool_calls"].as_array().map(Vec::as_slice) else {
                bail!(
                    "Нужен один вызов create_diagram. Для модели без функций выберите режим JSON."
                );
            };
            let function = &call["function"];
            ensure!(
                call["type"] == "function" && function["name"] == TOOL,
                "Модель выбрала неизвестный инструмент. Ожидался create_diagram."
            );
            function["arguments"].as_str()
        }
        Mode::Json => {
            let calls = &message["tool_calls"];
            ensure!(
                calls.is_null() || calls.as_array().is_some_and(Vec::is_empty),
                "В режиме JSON вызовы инструментов недопустимы."
            );
            message["content"].as_str()
        }
    };
    let invalid = "Модель должна вернуть описание диаграммы в формате JSON.";
    let text = text.ok_or_else(|| anyhow!(invalid))?;
    ensure!(
        text.len() <= super::LIMIT as usize,
        "План диаграммы больше 128 КиБ."
    );
    let plan: Value = serde_json::from_str(text).map_err(|_| anyhow!(invalid))?;
    ensure!(
        plan["notation"] == notation.title().to_ascii_lowercase(),
        "Ответ модели не соответствует выбранной нотации."
    );
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::thread::{self, JoinHandle};

    fn mock(status: &str, content: String) -> (String, JoinHandle<(String, Value)>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://{}/v1/chat/completions",
            server.local_addr().unwrap()
        );
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{content}",
            content.len()
        );
        let received = thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            drop(server);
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
                .unwrap()
                .1
                .trim()
                .parse()
                .unwrap();
            let mut body = vec![0u8; length];
            input.read_exact(&mut body).unwrap();
            // The client may close as soon as the response exceeds its limit.
            let _ = socket.write_all(response.as_bytes());
            (head, serde_json::from_slice(&body).unwrap())
        });
        (url, received)
    }

    fn plan() -> Value {
        json!({
            "notation":"idef0","title":"Принять заказ",
            "blocks":[{"id":"p1","name":"Принять заказ","kind":"process"}],
            "flows":[
                {"from":"@input","to":"p1","name":"Заказ"},
                {"from":"@control","to":"p1","name":"Правила"},
                {"from":"p1","to":"@output","name":"Подтверждение"}
            ]
        })
    }

    fn tool_reply() -> Value {
        json!({"choices":[{"finish_reason":"tool_calls","message":{
            "role":"assistant", "tool_calls":[{"type":"function","function":{
                "name":"create_diagram","arguments":plan().to_string()
            }}]
        }}]})
    }

    #[test]
    fn sends_only_the_chosen_tool_and_user_prompt_to_the_configured_server() {
        let (url, received) = mock("200 OK", tool_reply().to_string());
        let result = generate(&url, "mini", "test-token", "Мой заказ", Notation::Idef0).unwrap();
        assert_eq!(result, plan());
        let (head, body) = received.join().unwrap();
        assert!(head.starts_with("POST /v1/chat/completions "));
        assert!(
            head.to_ascii_lowercase()
                .contains("authorization: bearer test-token\r\n")
        );
        assert!(!body.to_string().contains("test-token"));
        assert_eq!(body["model"], "mini");
        assert_eq!(body["messages"].as_array().unwrap().len(), 2);
        assert_eq!(
            body["messages"][1],
            json!({"role":"user","content":"Мой заказ"})
        );
        assert_eq!(body["tool_choice"]["function"]["name"], TOOL);
        assert_eq!(body["tools"].as_array().unwrap().len(), 1);
        assert_eq!(
            body["tools"][0]["function"]["parameters"],
            super::super::plan::schema()
        );
        assert!(
            body["messages"][0]["content"]
                .as_str()
                .unwrap()
                .contains("@control")
        );
    }

    #[test]
    fn json_mode_is_explicit_and_keyless_local_requests_have_no_authorization() {
        let data = json!({
            "notation":"dfd","title":"Обработать вопрос",
            "blocks":[
                {"id":"p1","name":"Подготовить ответ","kind":"process"},
                {"id":"e1","name":"Клиент","kind":"external"}
            ],
            "flows":[
                {"from":"e1","to":"p1","name":"Вопрос"},
                {"from":"p1","to":"e1","name":"Ответ"}
            ]
        });
        let reply =
            json!({"choices":[{"message":{"role":"assistant","content":data.to_string()}}]});
        assert!(decode(&reply, Mode::Tool, Notation::Dfd).is_err());
        let (url, received) = mock("200 OK", reply.to_string());
        assert_eq!(
            generate_json(&url, "local", "", "Вопрос клиента", Notation::Dfd).unwrap(),
            data
        );
        let (head, body) = received.join().unwrap();
        assert!(!head.to_ascii_lowercase().contains("authorization:"));
        assert!(body.get("tools").is_none() && body.get("tool_choice").is_none());
        assert_eq!(body["response_format"]["type"], "json_object");
        assert!(
            body["messages"][0]["content"]
                .as_str()
                .unwrap()
                .contains("Гейна")
        );
    }

    #[test]
    fn rejects_untrusted_calls_and_mismatched_notation() {
        let mut reply = tool_reply();
        let mode = Mode::Tool;
        let notation = Notation::Idef0;
        assert!(decode(&reply, Mode::Json, notation).is_err());
        assert!(decode(&reply, mode, Notation::Dfd).is_err());
        reply["choices"][0]["finish_reason"] = json!("length");
        assert!(decode(&reply, mode, notation).is_err());
        let mut reply = tool_reply();
        let call = reply["choices"][0]["message"]["tool_calls"][0].clone();
        for bad in [
            json!([]),
            json!([call, call]),
            json!([{"type":"function","function":{"name":"delete","arguments":plan().to_string()}}]),
            json!([{"type":"function","function":{"name":TOOL,"arguments":"not-json"}}]),
        ] {
            reply["choices"][0]["message"]["tool_calls"] = bad;
            assert!(decode(&reply, mode, notation).is_err());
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
            ("200 OK", "secret-content".into(), "Chat Completions"),
            ("200 OK", "x".repeat(MAX_BODY as usize + 1), "1 МиБ"),
        ] {
            let (url, received) = mock(status, body);
            let failure = generate(
                &url,
                "local",
                "test-token",
                "private-prompt",
                Notation::Idef0,
            )
            .unwrap_err();
            let _ = received.join().unwrap();
            let detail = format!("{failure:#}");
            assert!(detail.contains(expected), "{detail}");
            for value in ["test-token", "secret-content", "private-prompt", &url] {
                assert!(!detail.contains(value));
            }
        }
    }

    #[test]
    fn only_loopback_accepts_http_and_keys_are_sensitive() {
        assert_eq!(
            address("http://localhost:11434/v1/chat/completions")
                .unwrap()
                .host_str(),
            Some("127.0.0.1")
        );
        assert!(address("http://[::1]:8080/v1/chat/completions").is_ok());
        assert!(address("https://example.org/api/v1/chat/completions").is_ok());
        for url in [
            "http://localhost.example.org/v1/chat/completions",
            "http://192.168.1.2/v1/chat/completions",
            "http://[::]/v1/chat/completions",
            "https://user:password@example.org/v1/chat/completions",
            "https://@example.org/v1/chat/completions",
            "https://example.org/v1/chat/completions?x=secret",
            "https://example.org/v1/chat/completions#private",
            "https://example.org/v1",
            "file:///v1/chat/completions",
        ] {
            assert!(address(url).is_err());
        }
        assert!(authorization("test-token").unwrap().is_sensitive());
        assert!(authorization("key\r\nother: injected").is_err());
        assert!(payload("local", "", Notation::Dfd, Mode::Tool).is_err());
        assert!(payload("local", "тест", Notation::Dfds, Mode::Tool).is_err());
        assert!(payload("local", &"я".repeat(16_001), Notation::Idef0, Mode::Json).is_err());
    }
}
