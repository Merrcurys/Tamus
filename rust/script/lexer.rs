//! Tokenise the supported expression and report language. Identifiers remain
//! case-sensitive, including Cyrillic names used in existing Ramus models.
use anyhow::{Context, Result, bail, ensure};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Name,
    Number,
    Text,
    Op,
    End,
}
#[derive(Debug)]
pub(super) struct Token {
    pub kind: Kind,
    pub text: String,
    pub line: usize,
    /// Byte range in the original UTF-8 input, including quotes for Text.
    pub range: std::ops::Range<usize>,
}
pub(super) fn tokens(mut s: &str) -> Result<Vec<Token>> {
    ensure!(
        s.len() <= super::MAX_SOURCE,
        "Размер модуля превышает 256 КиБ"
    );
    let len = s.len();
    let mut list = Vec::new();
    let mut line = 1;
    s = s.trim_start_matches('\u{feff}');
    while !s.is_empty() {
        let c = s.chars().next().unwrap();
        if c.is_whitespace() {
            line += usize::from(c == '\n');
            s = &s[c.len_utf8()..];
            continue;
        }
        if s.starts_with("//") {
            s = s.find(['\r', '\n']).map_or("", |i| &s[i..]);
            continue;
        }
        if let Some(after) = s.strip_prefix("/*") {
            let (comment, tail) = after
                .split_once("*/")
                .with_context(|| format!("Строка {line} · не закрыт комментарий"))?;
            line += comment.matches('\n').count();
            s = tail;
            continue;
        }
        ensure!(list.len() < 65536, "Слишком большой модуль");
        let start = s;
        let number = |c: char| c.is_ascii_digit();
        let kind = if matches!(c, '\'' | '"') {
            let v = quoted(&mut s, c)
                .with_context(|| format!("Строка {line} · строковая константа"))?;
            list.push(Token {
                kind: Kind::Text,
                text: v,
                line,
                range: len - start.len()..len - s.len(),
            });
            continue;
        } else if c == '_' || c == '$' || c.is_alphabetic() {
            s = s.trim_start_matches(|c: char| c.is_alphanumeric() || matches!(c, '_' | '$'));
            ensure!(
                start.len() - s.len() <= 256,
                "Строка {line} · слишком длинное имя"
            );
            Kind::Name
        } else if number(c) || (c == '.' && s[1..].starts_with(number)) {
            if s.starts_with("0x") || s.starts_with("0X") {
                s = s[2..].trim_start_matches(|c: char| c.is_ascii_hexdigit());
            } else {
                s = s.trim_start_matches(number);
                if let Some(t) = s.strip_prefix('.') {
                    s = t.trim_start_matches(number);
                }
                if let Some(t) = s.strip_prefix(['e', 'E']) {
                    s = t
                        .strip_prefix(['+', '-'])
                        .unwrap_or(t)
                        .trim_start_matches(number);
                }
            }
            Kind::Number
        } else {
            ensure!(
                "+-*/%&|!=<>()[]{}?:,;.".contains(c),
                "Строка {line} · недопустимый символ {c}"
            );
            let op = [
                "===", "!==", "<=", ">=", "==", "!=", "&&", "||", "++", "--", "+=", "-=", "*=",
                "/=", "%=", "**",
            ]
            .into_iter()
            .find(|x| s.starts_with(x));
            s = &s[op.map_or(1, str::len)..];
            Kind::Op
        };
        list.push(Token {
            kind,
            text: start[..start.len() - s.len()].into(),
            line,
            range: len - start.len()..len - s.len(),
        });
    }
    list.push(Token {
        kind: Kind::End,
        text: String::new(),
        line,
        range: len..len,
    });
    Ok(list)
}

fn quoted(s: &mut &str, quote: char) -> Result<String> {
    *s = &s[1..];
    let mut result = Vec::<u16>::new();
    while let Some(c) = s.chars().next() {
        *s = &s[c.len_utf8()..];
        ensure!(!matches!(c, '\n' | '\r'), "Не закрыты кавычки");
        if c == quote {
            return String::from_utf16(&result).context("Неполная последовательность UTF-16");
        }
        if c == '\\' {
            let code = s
                .chars()
                .next()
                .context("Нет символа после обратной косой черты")?;
            *s = &s[code.len_utf8()..];
            let literal = match code {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'b' => '\u{8}',
                'f' => '\u{c}',
                'v' => '\u{b}',
                '\\' | '"' | '\'' | '/' => code,
                'u' | 'x' => {
                    let n = if code == 'u' { 4 } else { 2 };
                    let digits = s.get(..n).context("Неверная запись символа")?;
                    ensure!(
                        digits.chars().all(|c| c.is_ascii_hexdigit()),
                        "Неверная запись символа"
                    );
                    result.push(u16::from_str_radix(digits, 16)?);
                    *s = &s[n..];
                    continue;
                }
                _ => bail!("Не поддерживается последовательность \\{code}"),
            };
            result.push(literal as u16);
        } else {
            result.extend_from_slice(c.encode_utf16(&mut [0; 2]));
        }
    }
    bail!("Не закрыты кавычки")
}
