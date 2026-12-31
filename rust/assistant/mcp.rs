//! MCP over stdio. One UTF-8 JSON-RPC message per line, no diagnostics on stdout.
//! The 2026 revision is stateless. Earlier clients negotiate once per process.
use super::session::Session;
use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};
use std::path::Path;

const MAX_LINE: usize = 1024 * 1024;
const CURRENT: &str = "2026-07-28";
const SUPPORTED: [&str; 5] = [
    CURRENT,
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];
const VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";

enum Handshake {
    Start,
    Negotiated(&'static str),
    Ready(&'static str),
}

fn server_info() -> Value {
    json!({"name":"tamus","version":env!("CARGO_PKG_VERSION")})
}

fn error(code: i32, message: &str) -> Value {
    json!({"code":code,"message":message})
}

fn invalid(code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":null,"error":error(code, message)})
}

type RpcResult = Result<Value, Value>;

fn call(session: &mut Session<'_>, params: &Value, version: &str) -> RpcResult {
    let Some(name) = params["name"].as_str() else {
        return Err(error(-32602, "Укажите имя инструмента"));
    };
    if !session
        .tools()
        .as_array()
        .is_some_and(|tools| tools.iter().any(|tool| tool["name"] == name))
    {
        return Err(error(-32602, "Неизвестный инструмент"));
    }
    let empty = json!({});
    let arguments = params.get("arguments").unwrap_or(&empty);
    if !arguments.is_object() {
        return Err(error(-32602, "Поле arguments должно быть объектом"));
    }
    // Malformed RPCs fail above. A tool's own validation feedback goes back
    // to the model, so it can correct its arguments and try again.
    match session.call(name, arguments) {
        Ok(data) => {
            let mut result = json!({
                "content":[{"type":"text","text":data.to_string()}],
                "isError":false
            });
            if version >= "2025-06-18" && data.is_object() {
                result["structuredContent"] = data;
            }
            Ok(result)
        }
        Err(e) => Ok(json!({
            "content":[{"type":"text","text":format!("{e:#}")}],
            "isError":true
        })),
    }
}

impl Handshake {
    fn initialize(&mut self, params: &Value) -> RpcResult {
        if !matches!(self, Self::Start) {
            return Err(error(-32600, "Сеанс уже начат"));
        }
        let Some(requested) = params["protocolVersion"].as_str() else {
            return Err(error(-32602, "Укажите protocolVersion"));
        };
        if !params["capabilities"].is_object()
            || !params["clientInfo"]["name"].is_string()
            || !params["clientInfo"]["version"].is_string()
        {
            return Err(error(-32602, "Проверьте capabilities и clientInfo"));
        }
        let version = SUPPORTED[1..]
            .iter()
            .copied()
            .find(|v| *v == requested)
            .unwrap_or(SUPPORTED[1]);
        *self = Self::Negotiated(version);
        Ok(json!({
            "protocolVersion":version,
            "capabilities":{"tools":{}},
            "serverInfo":server_info(), "instructions":super::MODELLING_RULES
        }))
    }

    fn dispatch(&mut self, session: &mut Session<'_>, method: &str, params: &Value) -> RpcResult {
        let meta = &params["_meta"];
        let version = if let Some(requested) = meta.get(VERSION) {
            if !requested.is_string() || !meta[CAPABILITIES].is_object() {
                return Err(error(
                    -32602,
                    "Проверьте версию и возможности клиента в _meta",
                ));
            }
            if requested != CURRENT {
                return Err(json!({
                    "code":-32022,"message":"Версия MCP не поддерживается",
                    "data":{"requested":requested,"supported":SUPPORTED}
                }));
            }
            CURRENT
        } else {
            match method {
                "initialize" => return self.initialize(params),
                "ping" => return Ok(json!({})),
                _ => {}
            }
            let Self::Ready(version) = self else {
                return Err(error(
                    -32602,
                    "Завершите инициализацию MCP или передайте _meta",
                ));
            };
            *version
        };
        let mut result = match method {
            "server/discover" if version == CURRENT => json!({
                "supportedVersions":SUPPORTED,
                "capabilities":{"tools":{}}
            }),
            "tools/list" => {
                if params.get("cursor").is_some() {
                    return Err(error(
                        -32602,
                        "У списка инструментов нет следующей страницы",
                    ));
                }
                json!({"tools":session.tools()})
            }
            "tools/call" => call(session, params, version)?,
            _ => return Err(error(-32601, "Неизвестный метод MCP")),
        };
        if version == CURRENT {
            result["resultType"] = "complete".into();
            result["_meta"]["io.modelcontextprotocol/serverInfo"] = server_info();
        }
        Ok(result)
    }

    fn handle(&mut self, session: &mut Session<'_>, message: &Value) -> Option<Value> {
        let Some(method) = message["method"]
            .as_str()
            .filter(|_| message["jsonrpc"] == "2.0")
        else {
            return Some(invalid(-32600, "Неверный запрос JSON-RPC 2.0"));
        };
        let params = &message["params"];
        let valid = (message.get("params").is_none() || params.is_object())
            && params.get("_meta").is_none_or(Value::is_object)
            && message.get("result").is_none()
            && message.get("error").is_none();
        let Some(id) = message.get("id") else {
            // Never dispatch a tool call from a notification, even after initialization.
            if valid
                && method == "notifications/initialized"
                && let Self::Negotiated(version) = *self
            {
                *self = Self::Ready(version);
            }
            return None;
        };
        if !(id.is_string() || id.is_i64() || id.is_u64()) {
            return Some(invalid(
                -32600,
                "Идентификатор должен быть строкой или целым числом",
            ));
        }
        let mut reply = json!({"jsonrpc":"2.0","id":id});
        if !valid {
            reply["error"] = error(-32602, "Параметры должны быть объектом");
        } else {
            match self.dispatch(session, method, params) {
                Ok(result) => reply["result"] = result,
                Err(e) => reply["error"] = e,
            }
        }
        Some(reply)
    }
}

pub fn serve(input: impl BufRead, output: impl Write, directory: &Path) -> anyhow::Result<()> {
    serve_project(input, output, directory, None, None)
}

pub fn serve_project(
    mut input: impl BufRead,
    mut output: impl Write,
    directory: &Path,
    project: Option<&Path>,
    channel: Option<&Path>,
) -> anyhow::Result<()> {
    let mut session = Session::new(directory, project, channel)?;
    let mut state = Handshake::Start;
    let mut line = Vec::new();
    loop {
        line.clear();
        // Limit the read itself. Do not parse the tail of an oversized line
        // as a second request. Leave room for either LF or CRLF.
        let mut frame = input.by_ref().take((MAX_LINE + 2) as u64);
        if frame.read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        let terminated = line.last() == Some(&b'\n');
        if terminated {
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
        }
        if line.len() > MAX_LINE {
            if !terminated {
                input.skip_until(b'\n')?;
            }
            serde_json::to_writer(&mut output, &invalid(-32600, "Запрос MCP превышает 1 МиБ"))?;
        } else if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        } else {
            match serde_json::from_slice::<Value>(&line) {
                Err(_) => serde_json::to_writer(&mut output, &invalid(-32700, "Неверный JSON"))?,
                // Only the March 2025 revision requires incoming batches.
                // Stream the replies so their combined size need not fit in memory.
                Ok(Value::Array(batch))
                    if !batch.is_empty()
                        && matches!(
                            state,
                            Handshake::Negotiated("2025-03-26") | Handshake::Ready("2025-03-26")
                        ) =>
                {
                    let mut first = true;
                    for message in batch {
                        if let Some(reply) = state.handle(&mut session, &message) {
                            output.write_all(if first { b"[" } else { b"," })?;
                            serde_json::to_writer(&mut output, &reply)?;
                            first = false;
                        }
                    }
                    if first {
                        continue;
                    }
                    output.write_all(b"]")?;
                }
                Ok(message) => {
                    let Some(reply) = state.handle(&mut session, &message) else {
                        continue;
                    };
                    serde_json::to_writer(&mut output, &reply)?;
                }
            }
        }
        output.write_all(b"\n")?;
        output.flush()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(id: i32, method: &str, params: Value) -> Value {
        json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
    }

    fn init(version: &str) -> Value {
        request(
            0,
            "initialize",
            json!({
                "protocolVersion":version,
                "capabilities":{},
                "clientInfo":{"name":"test","version":"1"}
            }),
        )
    }

    fn ready() -> Value {
        json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    }

    fn preview() -> Value {
        json!({
            "name":"preview_diagram",
            "arguments":{
                "notation":"dfd", "title":"Заявки",
                "blocks":[{"id":"p1","kind":"process","name":"Принять заказ"}],
                "flows":[]
            }
        })
    }

    fn exchange(input: &[u8]) -> Vec<Value> {
        let dir = tempfile::tempdir().unwrap();
        let mut bytes = Vec::new();
        let reader = std::io::BufReader::with_capacity(37, input);
        serve(reader, &mut bytes, dir.path()).unwrap();
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
        std::str::from_utf8(&bytes)
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect()
    }

    fn run(messages: &[Value]) -> Vec<Value> {
        let mut bytes = Vec::new();
        for msg in messages {
            writeln!(&mut bytes, "{msg}").unwrap();
        }
        exchange(&bytes)
    }

    #[test]
    fn legacy_tools_require_handshake_and_never_run_as_notifications() {
        let replies = run(&[
            ready(),
            request(1, "tools/list", json!({})),
            init("unknown"),
            request(2, "tools/call", preview()),
            ready(),
            json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":2}}),
            json!({"jsonrpc":"2.0","method":"tools/call","params":{"name":"propose_diagram","arguments":preview()["arguments"]}}),
            json!({"jsonrpc":"2.0","id":"список","method":"tools/list"}),
            request(3, "tools/call", preview()),
        ]);
        assert_eq!(replies.len(), 5);
        assert!(replies[0]["error"].is_object());
        assert_eq!(replies[1]["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(replies[1]["result"]["capabilities"]["tools"], json!({}));
        assert!(replies[2]["error"].is_object());
        assert_eq!(replies[3]["id"], "список");
        assert_eq!(
            replies[3]["result"]["tools"],
            super::super::session::tools(false)
        );
        let result = &replies[4]["result"];
        assert_eq!(result["isError"], false);
        let parsed: Value =
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert!(parsed.is_object());
        assert_eq!(parsed["title"], "Заявки");
        assert_eq!(parsed, result["structuredContent"]);
    }

    #[test]
    fn legacy_versions_negotiate_text_and_structured_responses() {
        for version in &SUPPORTED[1..] {
            let replies = run(&[init(version), ready(), request(1, "tools/call", preview())]);
            assert_eq!(replies[0]["result"]["protocolVersion"], *version);
            let result = &replies[1]["result"];
            assert_eq!(result["isError"], false);
            assert!(result["content"][0]["text"].is_string());
            assert_eq!(
                result.get("structuredContent").is_some(),
                *version >= "2025-06-18"
            );
            assert!(result.get("resultType").is_none());
        }
    }

    #[test]
    fn march_batches_omit_notifications_and_resume_line_framing() {
        let a = request(1, "ping", json!({}));
        let b = request(2, "tools/list", json!({}));
        let replies = run(&[
            init("2025-03-26"),
            json!([ready()]),
            json!([a, ready(), b]),
            request(3, "ping", json!({})),
        ]);
        assert_eq!(replies.len(), 3);
        assert_eq!(replies[1].as_array().unwrap().len(), 2);
        assert_eq!(replies[1][0]["result"], json!({}));
        assert!(replies[1][1]["result"]["tools"].is_array());
        assert_eq!(replies[2]["id"], 3);
    }

    #[test]
    fn stateless_calls_negotiate_independently_without_initialize() {
        let meta = json!({(VERSION):CURRENT,(CAPABILITIES):{}});
        let mut tool = preview();
        tool["_meta"] = meta.clone();
        let replies = run(&[
            request(1, "tools/call", tool),
            request(2, "server/discover", json!({"_meta":meta})),
            request(
                3,
                "tools/list",
                json!({"_meta":{(VERSION):"unknown",(CAPABILITIES):{}}}),
            ),
            request(4, "tools/list", json!({"_meta":{(VERSION):CURRENT}})),
            request(5, "tools/list", json!({"_meta":meta})),
        ]);
        assert_eq!(replies[0]["result"]["resultType"], "complete");
        assert!(replies[0]["result"]["structuredContent"].is_object());
        assert_eq!(replies[1]["result"]["supportedVersions"], json!(SUPPORTED));
        assert_eq!(
            replies[1]["result"]["_meta"]["io.modelcontextprotocol/serverInfo"],
            server_info()
        );
        assert_eq!(replies[2]["error"]["code"], -32022);
        assert_eq!(replies[2]["error"]["data"]["supported"], json!(SUPPORTED));
        assert_eq!(replies[3]["error"]["code"], -32602);
        assert!(replies[4]["result"]["tools"].is_array());
    }

    #[test]
    fn distinguish_protocol_and_model_errors_then_keep_serving() {
        let replies = run(&[
            request(0, "initialize", json!({})),
            init("2025-11-25"),
            ready(),
            request(1, "unknown", json!({})),
            request(2, "tools/call", json!({"name":"unknown"})),
            request(
                3,
                "tools/call",
                json!({"name":"preview_diagram","arguments":[]}),
            ),
            request(
                4,
                "tools/call",
                json!({"name":"preview_diagram","arguments":{"notation":"unknown"}}),
            ),
            request(5, "ping", json!({})),
        ]);
        assert_eq!(replies[0]["error"]["code"], -32602);
        assert_eq!(replies[2]["error"]["code"], -32601);
        assert_eq!(replies[3]["error"]["code"], -32602);
        assert_eq!(replies[4]["error"]["code"], -32602);
        assert_eq!(replies[5]["result"]["isError"], true);
        assert!(replies[5]["result"]["content"][0]["text"].is_string());
        assert_eq!(replies[6]["result"], json!({}));
    }

    #[test]
    fn recover_from_bad_utf8_invalid_ids_and_oversized_lines() {
        let mut bytes = b"\xff\n{\"jsonrpc\":\"2.0\",\"id\":null,\"method\":\"ping\"}\n".to_vec();
        bytes.extend(std::iter::repeat_n(b' ', MAX_LINE + 32));
        writeln!(&mut bytes, "{}", request(7, "ping", json!({}))).unwrap();
        let valid = request(8, "ping", json!({})).to_string();
        bytes.extend(std::iter::repeat_n(b' ', MAX_LINE - valid.len()));
        bytes.extend(valid.as_bytes());
        bytes.extend(b"\r\n");
        let replies = exchange(&bytes);
        assert_eq!(replies.len(), 4);
        assert_eq!(replies[0]["error"]["code"], -32700);
        assert_eq!(replies[1]["error"]["code"], -32600);
        assert_eq!(replies[2]["error"]["code"], -32600);
        assert_eq!(replies[3]["id"], 8);
    }
}
