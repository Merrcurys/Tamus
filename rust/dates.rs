//! Dates in the title block. RSF can mix the four old XmlDates spellings
//! and ISO timestamps. Read the original calendar day in the sheet's zone.
//! Zone-less values must be deterministic on clients in different zones.
use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, NaiveDateTime, SecondsFormat};

/// Strict input for the date editors, including year and leap day checks.
pub fn day(value: &str) -> Option<NaiveDate> {
    let v = value.trim();
    if v.len() != 10 || v.bytes().filter(u8::is_ascii_digit).count() != 8 {
        return None;
    }
    let date = match (v.as_bytes()[2], v.as_bytes()[4]) {
        (b'.', _) if v.as_bytes()[5] == b'.' => NaiveDate::parse_from_str(v, "%d.%m.%Y"),
        (_, b'-') if v.as_bytes()[7] == b'-' => NaiveDate::parse_from_str(v, "%Y-%m-%d"),
        _ => return None,
    };
    date.ok().filter(|d| d.year() > 0)
}

/// The original Java TIMESTAMP reader has millisecond resolution. Check
/// the text before chrono can truncate a fraction longer than nine digits.
pub(crate) fn exact_millis(value: &str) -> bool {
    let fraction = value.trim().get(19..).and_then(|s| s.strip_prefix('.'));
    !fraction.is_some_and(|s| {
        s.bytes()
            .take_while(u8::is_ascii_digit)
            .skip(3)
            .any(|b| b != b'0')
    })
}

/// Timestamp for chronological sorting, including older Ramus spellings.
pub fn instant(value: &str) -> Option<DateTime<FixedOffset>> {
    let v = value.trim();
    if let Ok(iso) = DateTime::parse_from_rfc3339(v) {
        return Some(iso);
    }
    if let Some(d) = day(v) {
        return Some(d.and_hms_opt(0, 0, 0)?.and_utc().fixed_offset());
    }
    // Java SimpleDateFormat also accepts four-digit years for "yy".
    let s = v.replacen(", ", " ", 1);
    let pattern = if s.contains('/') {
        ["%m/%d/%y %I:%M %p", "%m/%d/%Y %I:%M %p"]
    } else {
        ["%d.%m.%y %H:%M", "%d.%m.%Y %H:%M"]
    };
    pattern
        .iter()
        .find_map(|fmt| NaiveDateTime::parse_from_str(&s, fmt).ok())
        .filter(|t| t.year() > 0)
        .map(|t| t.and_utc().fixed_offset())
}

pub fn calendar(value: &str) -> Option<NaiveDate> {
    instant(value).map(|d| d.date_naive())
}

pub fn display(value: &str) -> String {
    calendar(value).map_or_else(|| value.to_owned(), |d| d.format("%d.%m.%Y").to_string())
}

pub(crate) fn comparable(value: &str) -> String {
    instant(value).map_or_else(
        || value.to_owned(),
        |t| t.to_utc().to_rfc3339_opts(SecondsFormat::AutoSi, true),
    )
}

/// Updating just the day keeps the time and UTC offset. Choosing the same
/// day preserves the source text, including legacy punctuation and precision.
pub fn with_day(previous: &str, d: NaiveDate) -> String {
    if let Some(t) = instant(previous) {
        if t.date_naive() == d {
            return previous.to_owned();
        }
        let base = previous.trim();
        if DateTime::parse_from_rfc3339(base).is_ok() && base.get(10..).is_some() {
            return format!("{d}{}", &base[10..]);
        }
        return d
            .and_time(t.time())
            .and_utc()
            .to_rfc3339_opts(SecondsFormat::Millis, true);
    }
    format!("{d}T00:00:00.000Z")
}

/// Defaults before overriding a field on this sheet. None means that the
/// editor can change the default in the model properties directly.
#[derive(Clone, Copy, Default)]
pub struct Inherited<'a> {
    pub author: Option<&'a str>,
    pub created: Option<&'a str>,
    pub revised: Option<&'a str>,
    system: Option<&'a str>,
}

fn present(v: &str) -> Option<&str> {
    (!v.is_empty()).then_some(v)
}

/// Parent-first traversal. NFunction.getRevDate uses the nearest system
/// revision *before* walking up to a parent's explicitly authored revision.
/// Keep one entry per level, not a copy of the model per page.
pub fn inherited<'a, 'b>(
    model: &'a crate::Model,
    nodes: &'b [crate::model::TreeNode],
) -> impl Iterator<Item = (&'b crate::model::TreeNode, Inherited<'a>)> {
    nodes
        .iter()
        .scan(Vec::<Inherited<'a>>::new(), move |stack, n| {
            stack.truncate(n.depth);
            let mut defaults = stack.last().copied().unwrap_or_default();
            let sheet = model.pages.get(&n.id);
            defaults.system = sheet
                .and_then(|p| present(&p.system_revised))
                .or(defaults.system);
            defaults.revised = defaults.system.or(defaults.revised);
            let mut current = defaults;
            if let Some(p) = sheet {
                current.created = present(&p.created).or(current.created);
                current.revised = present(&p.revised).or(current.revised);
                current.author = present(&p.author).or(current.author);
            }
            stack.push(current);
            Some((n, defaults))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_xml_dates_preserve_the_clock_and_fractional_seconds() {
        let next = day("29.02.2024").unwrap();
        for v in [
            "9/3/09 5:23 PM",
            "9/3/09, 5:23 PM",
            "03.09.09 17:23",
            "03.09.09, 17:23",
            "03.09.2009 17:23",
            "9/3/2009, 05:23 PM",
        ] {
            assert_eq!(display(v), "03.09.2009", "{v}");
            assert_eq!(comparable(v), comparable("2009-09-03T17:23:00.000Z"));
            assert_eq!(with_day(v, calendar(v).unwrap()), v);
            assert_eq!(with_day(v, next), "2024-02-29T17:23:00.000Z");
        }
        assert_eq!(
            with_day("2009-10-17T00:05:06.012345+03:30", next),
            "2024-02-29T00:05:06.012345+03:30"
        );
        assert_eq!(display("2009-10-17T00:05:06.012345+03:30"), "17.10.2009");
        assert_eq!(with_day("", next), "2024-02-29T00:00:00.000Z");
        assert_eq!(comparable("полдень"), "полдень");
        assert_eq!(display("октябрь 09"), "октябрь 09");
    }

    #[test]
    fn calendar_input_rejects_bad_days_and_partial_years() {
        for value in [
            "2026-02-29",
            "2025-11-31",
            "0000-01-01",
            "01.01.01",
            "12.12.202",
            "2026-2-04",
            "а-е",
            "12/12/2026",
            "2009-09-03T17:23:00.000Z",
        ] {
            assert!(day(value).is_none(), "{value}");
        }
        assert_eq!(day("  2024-02-29 "), day("29.02.2024"));
    }
}
