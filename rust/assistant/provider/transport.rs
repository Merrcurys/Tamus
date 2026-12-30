//! Network boundary for model discovery and chat. No redirects, proxy
//! discovery, raw HTTP error bodies, or credentials in persistent settings.
use super::{Api, Profile};
use anyhow::{Result, anyhow, bail, ensure};
use serde_json::Value;
use std::time::Duration;
use ureq::{Agent, http::HeaderValue};
use url::{Host, Url};
use zeroize::Zeroizing;

const MAX_BODY: u64 = 4 * 1024 * 1024;
const REDIRECT: &str = "Сервер ИИ ответил перенаправлением. Укажите конечный адрес API.";

pub(super) fn address(input: &str) -> Result<Url> {
    let bad = "Укажите базовый URL API без пароля, параметров и фрагмента.";
    let raw = input.trim();
    ensure!(
        raw.len() <= 2048
            && !raw
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || c == '\\'),
        bad
    );
    let (_, authority) = raw.split_once("://").ok_or_else(|| anyhow!(bad))?;
    let host = authority.split('/').next().unwrap_or_default();
    ensure!(!host.is_empty() && !host.contains('@'), bad);
    let mut url = Url::parse(raw).map_err(|_| anyhow!(bad))?;
    ensure!(
        url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        bad
    );
    if url.scheme() == "http" {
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
    let path = url.path().trim_end_matches('/');
    let base = ["/chat/completions", "/responses", "/messages", "/models"]
        .into_iter()
        .find_map(|s| path.strip_suffix(s))
        .unwrap_or(path);
    let base = if base.is_empty() {
        "/v1/".to_owned()
    } else {
        format!("{base}/")
    };
    url.set_path(&base);
    Ok(url)
}

fn method(api: Api) -> &'static str {
    match api {
        Api::Compatible => "chat/completions",
        Api::Responses => "responses",
        Api::Anthropic => "messages",
    }
}

pub(super) fn endpoint(input: &str, api: Api) -> Result<Url> {
    Ok(address(input)?.join(method(api))?)
}

fn authorization(api: Api, key: &str) -> Result<HeaderValue> {
    let bad = "Проверьте ключ API. Укажите ключ без пробелов и префикса Bearer.";
    ensure!(
        !key.is_empty() && key.len() <= 4096 && key.bytes().all(|c| c.is_ascii_graphic()),
        bad
    );
    let text = Zeroizing::new(if api == Api::Anthropic {
        key.to_owned()
    } else {
        format!("Bearer {key}")
    });
    let mut header = HeaderValue::from_str(&text).map_err(|_| anyhow!(bad))?;
    header.set_sensitive(true);
    Ok(header)
}

fn transport_error(error: ureq::Error) -> anyhow::Error {
    match error {
        ureq::Error::Timeout(_) => anyhow!("Время ожидания ответа сервера ИИ истекло."),
        ureq::Error::BodyExceedsLimit(_) => anyhow!("Ответ сервера ИИ больше 4 МиБ."),
        ureq::Error::RedirectFailed | ureq::Error::TooManyRedirects => anyhow!(REDIRECT),
        _ => anyhow!(
            "Не удалось получить ответ сервера ИИ. Проверьте адрес, подключение и сертификат HTTPS."
        ),
    }
}

pub(super) struct Client {
    base: Url,
    agent: Agent,
    api: Api,
    header: Option<HeaderValue>,
}

impl Client {
    pub fn new(profile: &Profile, key: &str) -> Result<Self> {
        let base = address(&profile.base_url)?;
        let config = Agent::config_builder()
            .tls_config(crate::https::client_tls())
            .http_status_as_error(false)
            .proxy(None)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_global(Some(Duration::from_secs(150)))
            .user_agent(concat!("Tamus/", env!("CARGO_PKG_VERSION")))
            .build();
        let header = if key.is_empty() {
            None
        } else {
            Some(authorization(profile.api, key)?)
        };
        Ok(Self {
            base,
            api: profile.api,
            agent: Agent::new_with_config(config),
            header,
        })
    }
    pub fn models(&self, after: Option<&str>) -> Result<Option<Value>> {
        let mut url = self.base.join("models")?;
        if self.api == Api::Anthropic {
            url.query_pairs_mut().append_pair("limit", "1000");
        }
        if let Some(after) = after {
            url.query_pairs_mut().append_pair("after_id", after);
        }
        self.send(url, None)
    }
    pub fn chat(&self, body: &Value) -> Result<Value> {
        let url = self.base.join(method(self.api))?;
        let bytes = serde_json::to_vec(body)?;
        ensure!(
            bytes.len() <= MAX_BODY as usize,
            "Чат слишком большой для одного запроса. Начните новый чат."
        );
        self.send(url, Some(&bytes))?
            .ok_or_else(|| anyhow!("Пустой ответ API."))
    }
    fn send(&self, url: Url, body: Option<&[u8]>) -> Result<Option<Value>> {
        let mut req = ureq::http::Request::builder()
            .method(if body.is_some() { "POST" } else { "GET" })
            .uri(url.as_str())
            .header("Accept", "application/json");
        if let Some(value) = &self.header {
            req = req.header(
                if self.api == Api::Anthropic {
                    "x-api-key"
                } else {
                    "authorization"
                },
                value.clone(),
            );
        }
        if self.api == Api::Anthropic {
            req = req.header("anthropic-version", "2023-06-01");
        }
        if body.is_some() {
            req = req.header("Content-Type", "application/json");
        }
        let mut response = if let Some(bytes) = body {
            self.agent.run(req.body(bytes)?)
        } else {
            self.agent.run(req.body(ureq::SendBody::none())?)
        }
        .map_err(transport_error)?;
        match response.status().as_u16() {
            200 => {}
            300..=399 => bail!(REDIRECT),
            400 | 422 if body.is_some() => bail!(
                "Сервер отклонил запрос. Проверьте имя модели, поддержку вызова функций и режим рассуждения."
            ),
            401 | 403 => bail!("Сервер ИИ отклонил доступ. Проверьте ключ API и права на модель."),
            204 | 404 | 405 | 501 if body.is_none() => return Ok(None),
            404 => bail!("Модель или метод API недоступны. Проверьте адрес, тип API и имя модели."),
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
            .map_err(|_| anyhow!("Сервер ИИ не вернул корректный ответ JSON."))?;
        // Never put echoed credentials into model IDs, history or tool data.
        if let Some(header) = &self.header
            && let Ok(value) = header.to_str()
        {
            let key = value.strip_prefix("Bearer ").unwrap_or(value);
            ensure!(
                !echoes(&reply, key),
                "Сервер вернул ключ API в ответе. Ответ отброшен."
            );
        }
        Ok(Some(reply))
    }
}

fn echoes(v: &Value, key: &str) -> bool {
    let matches = |s: &str| s == key || key.len() >= 6 && s.contains(key);
    match v {
        Value::String(s) => matches(s),
        Value::Object(o) => o.iter().any(|(k, v)| matches(k) || echoes(v, key)),
        Value::Array(a) => a.iter().any(|v| echoes(v, key)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_loopback_accepts_http_and_keys_are_sensitive() {
        assert_eq!(
            address("http://localhost:11434/v1/chat/completions")
                .unwrap()
                .as_str(),
            "http://127.0.0.1:11434/v1/"
        );
        assert!(address("http://[::1]:8080/v1").is_ok());
        assert_eq!(
            address("https://example.org/api/v1/responses")
                .unwrap()
                .as_str(),
            "https://example.org/api/v1/"
        );
        assert_eq!(
            address("https://example.org").unwrap().as_str(),
            "https://example.org/v1/"
        );
        for url in [
            "http://localhost.example.org/v1/chat/completions",
            "http://192.168.1.2/v1",
            "http://[::]/v1",
            "https://user:password@example.org/v1",
            "https://@example.org/v1",
            "https://example.org/v1?x=secret",
            "https://example.org/v1#private",
            "file:///v1/chat/completions",
        ] {
            assert!(address(url).is_err());
        }
        for api in Api::ALL {
            assert!(authorization(api, "test-token").unwrap().is_sensitive());
            assert!(authorization(api, "key\r\nother: injected").is_err());
        }
    }
}
