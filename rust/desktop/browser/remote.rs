//! Fetch exactly one address entered by the user or accepted in a link
//! prompt. The project, team client and browser history never enter an HTTP
//! request. In particular there is no ambient auth, Referer or cookie jar.
use super::article::Document;
use anyhow::{Context, Result, bail, ensure};
use encoding_rs::{Encoding, UTF_8};
use std::time::Duration;
use ureq::{Agent, http::header, tls::TlsConfig};
use url::Url;

const LIMIT: usize = 4 * 1024 * 1024;
const ADDRESS_LIMIT: usize = 8192;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Address(Url);

impl Address {
    pub fn parse(text: &str) -> Result<Self> {
        Self::from_text(None, text)
    }

    pub fn resolve(&self, text: &str) -> Result<Self> {
        Self::from_text(Some(&self.0), text)
    }
    fn from_text(base: Option<&Url>, text: &str) -> Result<Self> {
        let text = text.trim();
        ensure!(
            !text.is_empty()
                && text.len() <= ADDRESS_LIMIT
                && !text.chars().any(|c| c.is_control()
                    || matches!(c,'\\'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')),
            "Нужен корректный адрес до 8192 байт"
        );
        let u = Url::options()
            .base_url(base)
            .parse(text)
            .context("Проверьте адрес страницы")?;
        ensure!(
            matches!(u.scheme(), "http" | "https") && u.host().is_some(),
            "Поддерживаются только http:// и https://"
        );
        ensure!(
            u.username().is_empty() && u.password().is_none(),
            "Ссылки с именем пользователя или паролем недоступны"
        );
        ensure!(u.as_str().len() <= ADDRESS_LIMIT, "Слишком длинный адрес");
        Ok(Self(u))
    }
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
    pub fn fragment(&self) -> Option<&str> {
        self.0.fragment()
    }
    pub fn same_document(&self, other: &Self) -> bool {
        self.0[..url::Position::AfterQuery] == other.0[..url::Position::AfterQuery]
    }
    pub fn origin(&self) -> String {
        self.0.origin().ascii_serialization()
    }
}

pub(super) enum Response {
    View(Document),
    Redirect(Address),
}

pub(super) fn fetch(address: &Address) -> Result<Response> {
    let tls = TlsConfig::builder();
    #[cfg(any(windows, target_os = "macos"))]
    let tls = tls
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier);
    let agent = Agent::new_with_config(
        Agent::config_builder()
            .tls_config(tls.build())
            .http_status_as_error(false)
            .proxy(None)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(6)))
            .timeout_global(Some(Duration::from_secs(16)))
            .user_agent(concat!("Tamus/", env!("CARGO_PKG_VERSION")))
            .build(),
    );
    let mut url = address.0.clone();
    url.set_fragment(None);
    let mut response = agent
        .get(url.as_str())
        .header("Accept", "text/html, text/plain, application/xhtml+xml")
        .header("Accept-Encoding", "identity")
        .call()
        .map_err(|e| {
            if matches!(e, ureq::Error::Timeout(_)) {
                anyhow::anyhow!("Сервер не ответил вовремя")
            } else {
                anyhow::anyhow!(
                    "Не удалось открыть страницу. Проверьте адрес, подключение и сертификат сайта"
                )
            }
        })?;
    let status = response.status();
    if status.is_redirection() {
        let target = response
            .headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .context("Сервер не указал адрес перенаправления")?;
        return Ok(Response::Redirect(address.resolve(target)?));
    }
    ensure!(status.is_success(), "Ошибка HTTP {}", status.as_u16());
    let content = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("text/plain")
        .to_owned();
    ensure!(
        response
            .headers()
            .get(header::CONTENT_ENCODING)
            .is_none_or(|v| v.as_bytes().eq_ignore_ascii_case(b"identity")),
        "Сервер прислал сжатую страницу. Попробуйте открыть её в системном браузере"
    );
    let plain = match content
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "text/html" | "application/xhtml+xml" => false,
        "text/plain" => true,
        _ => bail!("Для чтения поддерживаются HTML и обычный текст"),
    };
    let bytes = response
        .body_mut()
        .with_config()
        .limit((LIMIT + 1) as u64)
        .read_to_vec()
        .map_err(|_| anyhow::anyhow!("Не удалось прочитать страницу. Ограничение размера 4 МиБ"))?;
    ensure!(bytes.len() <= LIMIT, "Размер страницы превышает 4 МиБ");
    let text = decode(&bytes, &content, plain)?;
    let document = if plain {
        Document::plain(&text)?
    } else {
        Document::html(&text, false)?
    };
    Ok(Response::View(document))
}

fn decode(bytes: &[u8], content: &str, plain: bool) -> Result<String> {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_ascii_lowercase();
    let declared = content
        .split(';')
        .skip(1)
        .filter_map(|s| s.split_once('='))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("charset"))
        .map(|(_, v)| v.trim().trim_matches(['"', '\'']));
    let meta = (!plain)
        .then(|| {
            head.split('<')
                .filter_map(|s| s.strip_prefix("meta"))
                .filter_map(|s| s.split('>').next()?.split_once("charset"))
                .find_map(|(_, v)| {
                    let value = v
                        .trim_start()
                        .strip_prefix('=')?
                        .trim_start()
                        .trim_start_matches(['"', '\'']);
                    value.split(['"', '\'', ';', ' ', '\t', '/']).next()
                })
        })
        .flatten();
    let (encoding, offset) = if let Some(bom) = Encoding::for_bom(bytes) {
        bom
    } else if let Some(label) = declared.or(meta) {
        (
            Encoding::for_label(label.as_bytes())
                .context("Страница использует неизвестную кодировку")?,
            0,
        )
    } else {
        (UTF_8, 0)
    };
    let (text, _) = encoding.decode_without_bom_handling(&bytes[offset..]);
    ensure!(
        !text.contains('\0'),
        "Вместо текста получены двоичные данные"
    );
    Ok(text.into_owned())
}
