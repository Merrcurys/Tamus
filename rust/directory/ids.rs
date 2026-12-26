//! File-name and ID interoperability with Ramus StableIds.java (GPL v3).
//! These are reversible, type-specific keys for the directory format.
use crate::Id;
use anyhow::{Context, Result, ensure};
use unicode_normalization::UnicodeNormalization;

const LETTERS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
const WIDE: &[u8; 32] = b"0123456789abcdefghijklmnopqrstuv";

fn step(half: u32, kind: &str, i: u32) -> u32 {
    let key = kind.encode_utf16().fold(0x811c9dc5u32, |h, c| {
        (h ^ u32::from(c)).wrapping_mul(0x01000193)
    });
    let x = half
        .wrapping_mul(0x9e3779b1)
        .wrapping_add(key)
        .wrapping_add(i.wrapping_mul(0x7f4a7c15));
    let x = (x ^ (x >> 15)).wrapping_mul(0x85ebca6b);
    (x ^ (x >> 13)) & 32767
}

pub(super) fn token(kind: &str, id: Id) -> String {
    debug_assert!(id >= 0);
    if id >= 1 << 30 {
        let mut v = id;
        let mut chars = Vec::new();
        while v != 0 {
            chars.push(WIDE[(v & 31) as usize] as char);
            v >>= 5;
        }
        return std::iter::once('_')
            .chain(chars.into_iter().rev())
            .collect();
    }
    let (mut a, mut b) = (id as u32 >> 15, id as u32 & 32767);
    for i in 0..4 {
        (a, b) = (b, a ^ step(b, kind, i));
    }
    let n = (a << 15) | b;
    (0..6)
        .rev()
        .map(|i| LETTERS[((n >> (i * 5)) & 31) as usize] as char)
        .collect()
}
pub(super) fn numeric(kind: &str, s: &str) -> Result<Id> {
    if let Some(wide) = s.strip_prefix('_') {
        let id = i64::from_str_radix(wide, 32).context("Неверный длинный ключ")?;
        ensure!(id >= 0, "Отрицательный идентификатор");
        return Ok(id);
    }
    ensure!(s.len() == 6, "Неверная длина идентификатора {s}");
    let mut n = 0u32;
    for c in s.bytes() {
        let value = LETTERS
            .iter()
            .position(|v| *v == c)
            .with_context(|| format!("Некорректный ключ {s}"))?;
        n = (n << 5) | (value as u32);
    }
    let (mut a, mut b) = (n >> 15, n & 32767);
    for i in (0..4).rev() {
        (a, b) = (b ^ step(a, kind, i), a);
    }
    Ok(i64::from((a << 15) | b))
}
pub(super) fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.nfc().collect::<String>().to_lowercase().chars() {
        if c.is_alphanumeric() && c.len_utf16() == 1 {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if out.chars().count() == 48 {
            break;
        }
    }
    if out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "unnamed".into()
    } else {
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn java_fixture_ids() {
        for (kind, num, key) in [
            ("attribute", 1, "bpfjz8"),
            ("qualifier", 14, "qpbcdd"),
            ("qualifier", 11, "wwhf3f"),
            ("element", 1, "t58cyc"),
        ] {
            assert_eq!(token(kind, num), key);
            assert_eq!(numeric(kind, key).unwrap(), num);
        }
        for id in [0, 7, (1 << 30) - 1, 1 << 30, 1 << 50, i64::MAX] {
            assert_eq!(numeric("element", &token("element", id)).unwrap(), id);
        }
        assert_eq!(slug("  Мои  задачи № 1 "), "мои-задачи-1");
    }
}
