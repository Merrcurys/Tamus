//! The Ramus dialect quotes string values and uses literal text blocks
//! to keep multiline text easy to review in a version-control diff.
use super::{Mapping, Y};
use anyhow::{Context, Result, bail, ensure};

pub(super) fn parse(b: &[u8]) -> Result<Y> {
    let s = std::str::from_utf8(b)?.trim_start_matches('\u{feff}');
    // Reject aliases, anchors and tags before the deserializer can
    // expand them. Their indicators are ordinary text inside a literal.
    let mut block = None;
    for line in s.lines() {
        let start = line.trim_start_matches(' ');
        let indent = line.len() - start.len();
        if block.is_some_and(|depth| start.is_empty() || indent > depth) {
            continue;
        }
        block = None;
        let mut quote = None;
        let mut escape = false;
        let mut previous = ' ';
        for c in line.chars() {
            if escape {
                escape = false;
                continue;
            }
            if let Some(q) = quote {
                if q == '"' && c == '\\' {
                    escape = true;
                }
                if c == q {
                    quote = None;
                }
            } else if c == '#' && previous.is_whitespace() {
                break;
            } else if c == '\'' || c == '"' {
                quote = Some(c);
            } else if matches!(c, '|' | '>') && previous.is_whitespace() {
                let tail = start.split(" #").next().unwrap_or_default().trim_end();
                if tail
                    .trim_end_matches(['-', '+', '1', '2', '3', '4', '5', '6', '7', '8', '9'])
                    .ends_with(c)
                {
                    block = Some(
                        indent
                            + if start.starts_with("- ") && start.contains(": ") {
                                2
                            } else {
                                0
                            },
                    );
                }
            } else if matches!(c, '!' | '&' | '*')
                && (previous.is_whitespace() || matches!(previous, '[' | ',' | '{' | ':'))
            {
                bail!("Якоря, теги и ссылки YAML не поддерживаются");
            }
            previous = c;
        }
    }
    let doc: Y = serde_yaml_ng::from_str(s).context("Ошибка чтения YAML")?;
    ensure!(
        doc["schema"].as_i64() == Some(4),
        "Ожидался проект Ramus версии 4"
    );
    Ok(doc)
}

pub(super) fn text<'a>(v: &'a Y, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .with_context(|| format!("Нет строкового поля «{key}»"))
}
pub(super) fn list<'a>(v: &'a Y, key: &str) -> Result<&'a [Y]> {
    if v[key].is_null() {
        return Ok(&[]);
    }
    v[key]
        .as_sequence()
        .map(Vec::as_slice)
        .with_context(|| format!("Ожидался список в поле {key}"))
}
pub(super) fn put(map: &mut Mapping, k: &str, v: impl Into<Y>) {
    map.insert(Y::String(k.into()), v.into());
}
pub(super) fn document() -> Mapping {
    let mut map = Mapping::new();
    put(&mut map, "schema", 4);
    map
}
fn quote(s: &str) -> String {
    if s.chars()
        .any(|c| c.is_control() || matches!(c, '\u{85}' | '\u{2028}' | '\u{2029}' | '\u{feff}'))
    {
        serde_json::to_string(s)
            .unwrap()
            .replace('\u{85}', "\\u0085")
            .replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029")
    } else {
        format!("'{}'", s.replace('\'', "''"))
    }
}
fn key(s: &str) -> String {
    let needs_quotes = s.is_empty()
        || !s
            .chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_')
        || !s
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
        || matches!(
            s.to_ascii_lowercase().as_str(),
            "true" | "false" | "null" | "yes" | "no" | "on" | "off"
        );
    if needs_quotes { quote(s) } else { s.to_owned() }
}
fn lines(value: &Y, indent: usize, out: &mut String) {
    match value {
        Y::Mapping(map) if !map.is_empty() => {
            for (i, (k, v)) in map.iter().enumerate() {
                if i > 0 {
                    out.push('\n');
                    out.push_str(&" ".repeat(indent));
                }
                out.push_str(&key(k.as_str().unwrap()));
                out.push(':');
                if v.as_mapping().is_some_and(|m| !m.is_empty())
                    || v.as_sequence().is_some_and(|m| !m.is_empty())
                {
                    let depth = if v.is_sequence() { indent } else { indent + 2 };
                    out.push('\n');
                    out.push_str(&" ".repeat(depth));
                    lines(v, depth, out);
                } else {
                    out.push(' ');
                    lines(v, indent + 2, out);
                }
            }
        }
        Y::Sequence(seq) if !seq.is_empty() => {
            for (i, item) in seq.iter().enumerate() {
                if i > 0 {
                    out.push('\n');
                    out.push_str(&" ".repeat(indent));
                }
                out.push_str("- ");
                lines(item, indent + 2, out);
            }
        }
        Y::Sequence(_) => out.push_str("[]"),
        Y::Mapping(_) => out.push_str("{}"),
        Y::String(s)
            if s.contains('\n')
                && s.chars().all(|c| {
                    c == '\n'
                        || (!c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}'))
                }) =>
        {
            out.push('|');
            if s.starts_with([' ', '\n']) {
                out.push('2');
            }
            let content = if let Some(rest) = s.strip_suffix('\n') {
                if rest.ends_with('\n') || rest.is_empty() {
                    out.push('+');
                }
                rest
            } else {
                out.push('-');
                s
            };
            for line in content.split('\n') {
                out.push('\n');
                if !line.is_empty() {
                    out.push_str(&" ".repeat(indent));
                    out.push_str(line);
                }
            }
        }
        Y::String(s) => out.push_str(&quote(s)),
        Y::Number(n) => out.push_str(&n.to_string()),
        Y::Bool(v) => out.push_str(if *v { "true" } else { "false" }),
        Y::Null => out.push_str("null"),
        Y::Tagged(_) => unreachable!("no tags in generated documents"),
    }
}
pub(super) fn emit(map: Mapping) -> Vec<u8> {
    let mut text = String::new();
    lines(&Y::Mapping(map), 0, &mut text);
    text.push('\n');
    text.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn literal_blocks() {
        for value in [
            "Один\nДва",
            "Первая\n\n  Вторая\n\n",
            "\n",
            "\n  два",
            "  два\n!tag\n#\n*1\n&1\n",
            "a\r\nb\tc",
            "'a' b: c",
            "Foo\n#\n\n\n",
        ] {
            let mut item = Mapping::new();
            put(&mut item, "name", value);
            put(&mut item, "id", "next");
            let mut doc = document();
            put(
                &mut doc,
                "items",
                Y::Sequence(vec![Y::Mapping(item), Y::String(value.into())]),
            );
            let encoded = emit(doc.clone());
            assert_eq!(
                parse(&encoded).unwrap(),
                Y::Mapping(doc),
                "{}",
                String::from_utf8_lossy(&encoded)
            );
        }
    }
}
