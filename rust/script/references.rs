//! Locate literal data.getReport calls without evaluating user code.
//! Use the interpreter's actual tokenizer, including comments and escapes,
//! and map only tokens from <% ... %> back into the original template.
use super::{syntax, template_code};
use anyhow::Result;
use std::ops::Range;

/// Catalog references occur in executable template fragments. Font sizes,
/// percentages, ordinary HTML and comments don't select data. Keep decoded
/// strings as well as numbers, since a name can use Unicode escapes.
pub(crate) fn catalog_literals(source: &str) -> Result<String> {
    use super::lexer::{self, Kind};
    let mut spans = Vec::new();
    let program = template_code(source, |start, _, len| spans.push(start..start + len))?;
    let mut out = String::new();
    for token in lexer::tokens(&program)? {
        if !matches!(token.kind, Kind::Name | Kind::Text | Kind::Number) {
            continue;
        }
        let k = spans.partition_point(|s| s.end <= token.range.start);
        if let Some(span) = spans.get(k)
            && span.contains(&token.range.start)
        {
            anyhow::ensure!(
                token.range.end <= span.end,
                "Ссылка пересекает границу фрагмента"
            );
            out.push_str(&token.text);
            out.push('\n');
        }
    }
    Ok(out)
}

pub(crate) struct Call {
    pub selector: String,
    pub range: Range<usize>,
}

#[derive(Default)]
pub(crate) struct Calls {
    pub literal: Vec<Call>,
    pub dynamic: usize,
    pub indices: Vec<Range<usize>>,
    pub row_expressions: usize,
    pub possible_row_ids: usize,
}

pub(crate) fn calls(source: &str) -> Result<Calls> {
    let mut map = Vec::new();
    let program = template_code(source, |start, original, len| {
        map.push((start, original, len))
    })?;
    let mut result = syntax::report_calls(&program)?;
    result.literal.sort_by_key(|c| c.range.start);
    result.indices.sort_by_key(|r| r.start);
    for range in result
        .literal
        .iter_mut()
        .map(|c| &mut c.range)
        .chain(&mut result.indices)
    {
        let k = map.partition_point(|(start, _, _)| *start <= range.start);
        anyhow::ensure!(k > 0, "Вызов вне кода шаблона");
        let (start, original, len) = map[k - 1];
        anyhow::ensure!(
            range.end <= start + len,
            "Ссылка выходит за границы фрагмента"
        );
        let from = original + (range.start - start);
        *range = from..from + range.len();
    }
    Ok(result)
}

/// Static hints for the editor. Never executes code or copies the template.
#[derive(Clone, Copy, Default)]
pub struct RowAccess {
    pub indices: usize,
    pub expressions: usize,
    /// Receivers are dynamic. An id on a local variable may belong to a row.
    pub possible_row_ids: usize,
}

pub fn row_access(source: &str) -> Result<RowAccess> {
    let calls = calls(source)?;
    Ok(RowAccess {
        indices: calls.indices.len(),
        expressions: calls.row_expressions,
        possible_row_ids: calls.possible_row_ids,
    })
}

/// Proposed change to a draft only. Neither a name, an expression, nor a
/// value returned by getElementId is a known zero-based row index.
pub struct PortableRows {
    pub source: String,
    pub replaced: usize,
    pub expressions: usize,
}

pub fn portable_row_indices(source: &str) -> Result<PortableRows> {
    let calls = calls(source)?;
    let mut result = String::with_capacity(source.len());
    let mut start = 0;
    for range in &calls.indices {
        anyhow::ensure!(
            range.start >= start && source.get(range.clone()) == Some("getRow"),
            "Проверьте границы вызова getRow"
        );
        result.push_str(&source[start..range.start]);
        result.push_str("get");
        start = range.end;
    }
    result.push_str(&source[start..]);
    Ok(PortableRows {
        source: result,
        replaced: calls.indices.len(),
        expressions: calls.row_expressions,
    })
}

pub(crate) fn literal(value: &str, single: bool) -> Result<String> {
    // Escape the template delimiters as well as JavaScript punctuation.
    let encoded = serde_json::to_string(value)?
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    Ok(if single {
        format!("'{}'", encoded[1..encoded.len() - 1].replace('\'', "\\'"))
    } else {
        encoded
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_actual_calls_have_source_positions() {
        let text = r#"Код data.getReport("Статья")
<%-- data.getReport("Сноска") --%>
<%// data.getReport("Ложный")
  var n=1; doc.print("data.getReport('Нет')");
  doc.print(data /* пояснение */ . getReport('Те\u0441т'));%>
<%= data.getReport("Раздел") %>
<%= data.getReport("Раздел" + n) %>
<%var a=data;doc.print(a.getReport('Тест'));%>"#;
        let c = calls(text).unwrap();
        assert_eq!(c.dynamic, 2);
        assert_eq!(c.literal.len(), 2);
        assert_eq!(c.literal[0].selector, "Тест");
        assert_eq!(&text[c.literal[0].range.clone()], r#"'Те\u0441т'"#);
        assert_eq!(&text[c.literal[1].range.clone()], r#""Раздел""#);
        assert!(calls("<%data.getReport(%>").is_err());
    }
    #[test]
    fn a_shadowing_parameter_is_not_the_builtin_object() {
        let c=calls(r#"<%function render(data){return data.getReport("Другое");}%><%= (data).getReport(("Сводка")) %>"#).unwrap();
        assert_eq!(c.dynamic, 1);
        assert_eq!(c.literal.len(), 1);
        assert_eq!(c.literal[0].selector, "Сводка");
    }
    #[test]
    fn quote_style_and_all_template_delimiters_roundtrip() {
        let name = "А'Б\"В\\С\n<% %> 🌔\u{2028}";
        for single in [true, false] {
            let value = literal(name, single).unwrap();
            let text = format!("<%=data.getReport({value})%>");
            super::super::validate_template(&text).unwrap();
            let c = calls(&text).unwrap();
            assert_eq!(c.literal[0].selector, name);
            assert_eq!(value.starts_with('\''), single);
        }
    }
}
