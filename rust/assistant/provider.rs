//! Model discovery and function calling. Persisted profiles deliberately
//! have no credential field. Secrets are supplied only for explicit requests.
mod conversation;
#[cfg(test)]
mod tests;
mod transport;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub use conversation::{Answer, Progress, Turn, Usage, ask};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Api {
    #[default]
    Compatible,
    Responses,
    Anthropic,
}

impl Api {
    pub const ALL: [Api; 3] = [Self::Compatible, Self::Responses, Self::Anthropic];
    pub fn label(self) -> &'static str {
        match self {
            Self::Compatible => "OpenAI Compatible",
            Self::Responses => "OpenAI Responses",
            Self::Anthropic => "Anthropic Messages",
        }
    }
    pub fn example(self) -> &'static str {
        match self {
            Self::Compatible | Self::Responses => "https://api.openai.com/v1",
            Self::Anthropic => "https://api.anthropic.com/v1",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
enum Thinking {
    #[default]
    Unknown,
    Effort,
    Reasoning,
    Extended,
    Adaptive,
    Template,
}

fn supports(value: &Value) -> Option<bool> {
    value.as_bool().or_else(|| value["supported"].as_bool())
}

impl Thinking {
    fn detect(api: Api, id: &str, entry: &Value) -> Self {
        let caps = &entry["capabilities"];
        let reasoning = supports(&caps["reasoning"]).or_else(|| supports(&entry["reasoning"]));
        let thinking = supports(&caps["thinking"]).or_else(|| supports(&caps["extended_thinking"]));
        let param = |name: &str| {
            entry["supported_parameters"]
                .as_array()
                .is_some_and(|params| params.iter().any(|v| v == name))
        };
        let lower = id.rsplit('/').next().unwrap_or(id).to_ascii_lowercase();
        let family = |s: &str| {
            lower == s
                || lower
                    .strip_prefix(s)
                    .is_some_and(|tail| tail.starts_with(['-', '.']))
        };
        if api == Api::Anthropic {
            if thinking == Some(false) {
                return Self::Unknown;
            }
            if supports(&caps["thinking"]["types"]["adaptive"]) == Some(true)
                || [
                    "claude-opus-4-6",
                    "claude-sonnet-4-6",
                    "claude-opus-4-7",
                    "claude-opus-4-8",
                    "claude-sonnet-4-8",
                ]
                .iter()
                .any(|v| family(v))
            {
                return Self::Adaptive;
            }
            if thinking == Some(true)
                || [
                    "claude-3-7",
                    "claude-sonnet-4",
                    "claude-opus-4",
                    "claude-haiku-4",
                ]
                .iter()
                .any(|v| family(v))
            {
                return Self::Extended;
            }
            return Self::Unknown;
        }
        if reasoning == Some(false) {
            return Self::Unknown;
        }
        if api == Api::Compatible
            && param("chat_template_kwargs")
            && (thinking == Some(true) || family("qwen3"))
        {
            return Self::Template;
        }
        if api == Api::Compatible && param("reasoning") && !param("reasoning_effort") {
            return Self::Reasoning;
        }
        if reasoning == Some(true)
            || thinking == Some(true)
            || param("reasoning_effort")
            || param("reasoning")
            || (["o1", "o3", "o4", "gpt-5"].iter().any(|v| family(v))
                && !lower.contains("chat")
                && !lower.contains("preview")
                && !lower.starts_with("o1-mini"))
        {
            return Self::Effort;
        }
        Self::Unknown
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Model {
    pub id: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub reasoning: bool,
    #[serde(default)]
    capability: Thinking,
}

fn valid_name(s: &str, len: usize) -> bool {
    !s.is_empty() && s.trim() == s && s.len() <= len && !s.chars().any(char::is_control)
}
impl Model {
    pub fn manual(api: Api, id: &str) -> Result<Self> {
        let id = id.trim();
        ensure!(
            valid_name(id, 256),
            "Укажите идентификатор модели до 256 байт"
        );
        Ok(Self {
            id: id.to_owned(),
            enabled: true,
            reasoning: false,
            capability: Thinking::detect(api, id, &Value::Null),
        })
    }
    pub fn reasoning_available(&self) -> bool {
        self.capability != Thinking::Unknown
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub api: Api,
    pub base_url: String,
    #[serde(default)]
    pub models: Vec<Model>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub json_only: bool,
}

impl Profile {
    pub fn endpoint(&self) -> Result<String> {
        Ok(transport::endpoint(&self.base_url, self.api)?.to_string())
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.json_only || self.api == Api::Compatible,
            "Режим JSON без функций доступен для Chat Completions."
        );
        ensure!(
            !self.id.is_empty()
                && self.id.len() <= 64
                && self
                    .id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_')),
            "Для ID провайдера используйте латинские буквы, цифры, дефис, точку или подчёркивание."
        );
        ensure!(
            valid_name(&self.name, 256),
            "Введите отображаемое имя провайдера."
        );
        transport::address(&self.base_url)?;
        let mut ids = BTreeSet::new();
        ensure!(
            self.models.len() <= 4096
                && self.models.iter().all(|m| valid_name(&m.id, 256)
                    && ids.insert(&m.id)
                    && (!m.reasoning || m.reasoning_available())),
            "Проверьте список моделей и доступность рассуждения."
        );
        Ok(())
    }
    pub fn selected(&self, id: &str) -> Option<&Model> {
        self.models.iter().find(|m| m.enabled && m.id == id)
    }
}

/// Preserve selections for known models only. A server may return many
/// endpoints including embedding and image models. Never enable all of them.
pub fn discover(profile: &Profile, key: &str) -> Result<Vec<Model>> {
    probe(profile, key)?.context(
        "Сервер не предоставил список моделей. Проверьте адрес или добавьте модель вручную.",
    )
}

/// A GET only. None means the server responded without an optional
/// catalogue. Neither outcome demonstrates that inference is available.
pub fn probe(profile: &Profile, key: &str) -> Result<Option<Vec<Model>>> {
    let client = transport::Client::new(profile, key)?;
    let mut found = BTreeMap::new();
    let mut cursors = BTreeSet::new();
    let mut after = None::<String>;
    for _ in 0..32 {
        let Some(json) = client.models(after.as_deref())? else {
            return Ok(None);
        };
        let Some(rows) = json["data"]
            .as_array()
            .or_else(|| json["models"].as_array())
            .or_else(|| json.as_array())
        else {
            return Ok(None);
        };
        for entry in rows {
            let Some(id) = entry["id"]
                .as_str()
                .or_else(|| entry["name"].as_str())
                .or_else(|| entry.as_str())
                .filter(|s| valid_name(s, 256))
            else {
                continue;
            };
            let capability = Thinking::detect(profile.api, id, entry);
            let old = profile.models.iter().find(|m| m.id == id);
            let model = Model {
                id: id.to_owned(),
                enabled: old.is_some_and(|m| m.enabled),
                reasoning: capability != Thinking::Unknown && old.is_some_and(|m| m.reasoning),
                capability,
            };
            found.insert(id.to_owned(), model);
            ensure!(
                found.len() <= 4096,
                "В списке больше 4096 моделей. Добавьте нужную модель вручную."
            );
        }
        if json["has_more"] != true {
            return Ok((!found.is_empty()).then(|| found.into_values().collect()));
        }
        let cursor = json["last_id"]
            .as_str()
            .or_else(|| rows.last().and_then(|row| row["id"].as_str()))
            .filter(|s| valid_name(s, 256))
            .context("Сервер не указал следующую страницу моделей.")?;
        ensure!(
            cursors.insert(cursor.to_owned()),
            "Сервер повторяет страницы моделей."
        );
        after = Some(cursor.to_owned());
    }
    anyhow::bail!("Слишком много страниц моделей. Добавьте модель вручную.")
}
