//! Exact decimal spelling for comparison, never written back into RSF.
//! Java writes e.g. 1780.0 or 1.0E7, whereas Rust may emit an integer.
pub(crate) fn comparable(raw: &str) -> String {
    fn decimal(raw: &str) -> Option<String> {
        // Bound both parsing and expansion of exponents from untrusted files.
        if raw.len() > 512 {
            return None;
        }
        let s = raw.trim();
        let negative = s.starts_with('-');
        let s = s.strip_prefix(['+', '-']).unwrap_or(s);
        let (mantissa, exponent) = match s.split_once(['e', 'E']) {
            Some((m, e)) => (m, e.parse::<i32>().ok()?),
            None => (s, 0),
        };
        if !(-400..=400).contains(&exponent) {
            return None;
        }
        let (a, b) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let digits = format!("{a}{b}");
        if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let nonzero = digits.trim_start_matches('0');
        let digits_before = a.len() as i32 + exponent - (digits.len() - nonzero.len()) as i32;
        let sig = nonzero.trim_end_matches('0');
        if sig.is_empty() {
            return Some("0".to_owned());
        }
        let mut out = String::new();
        if negative {
            out.push('-');
        }
        if digits_before <= 0 {
            out.push_str("0.");
            out.extend(std::iter::repeat_n('0', (-digits_before) as usize));
            out.push_str(sig);
        } else if digits_before as usize >= sig.len() {
            out.push_str(sig);
            out.extend(std::iter::repeat_n('0', digits_before as usize - sig.len()));
        } else {
            let (whole, frac) = sig.split_at(digits_before as usize);
            out.push_str(whole);
            out.push('.');
            out.push_str(frac);
        }
        Some(out)
    }
    decimal(raw).unwrap_or_else(|| raw.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Project, Row};

    #[test]
    fn exact_decimals_ignore_spelling_but_keep_every_significant_digit() {
        for (src, want) in [
            ("1780.0", "1780"),
            ("-00000.00", "0"),
            ("001.0500e2", "105"),
            ("+0100E-5", "0.001"),
            (".100", "0.1"),
            ("-1.98700e-2", "-0.01987"),
            ("1.0E7", "10000000"),
            ("9007199254740993.0", "9007199254740993"),
            ("0.30000000000000004", "0.30000000000000004"),
            ("", ""),
            ("1.0.0", "1.0.0"),
            ("1e400000000", "1e400000000"),
            ("1e-500", "1e-500"),
            ("NaN", "NaN"),
        ] {
            assert_eq!(comparable(src), want);
        }
    }

    #[test]
    fn compare_ramus_values_without_mutating_xml_or_coercing_text_codes() {
        let mut p = Project::empty();
        let q = p.add_catalog("Участки").unwrap();
        let a = p.add_item(q, -1, "Участок").unwrap();
        let b = p.add_item(q, -1, "Участок").unwrap();
        let text = p.add_column(q, "Индекс", "Text", -1).unwrap();
        p.db.set_cell(a, text, "1780").unwrap();
        let mut numeric = vec![];
        for (kind, table) in [
            ("Price", "prices"),
            ("Double", "doubles"),
            ("Currency", "currencies"),
        ] {
            let attr = p.add_column(q, kind, kind, -1).unwrap();
            for id in [a, b] {
                p.db.set_cell(id, attr, "1780").unwrap();
            }
            numeric.push((attr, table));
        }
        let mut other = p.clone();
        for (attr, table) in numeric {
            let r = other
                .db
                .edit(table)
                .iter_mut()
                .find(|r| r.element() == b && r.attr() == attr)
                .unwrap();
            r.set("VALUE", "1.7800E3");
        }
        let before = other.rsf().unwrap();
        assert!(p.compare(&other).unwrap().changes.is_empty());
        assert_eq!(
            other.plan_item_merge(a, &[b]).unwrap().conflicts().count(),
            0
        );
        assert_eq!(other.rsf().unwrap(), before);
        other.db.set_cell(a, text, "1780.0").unwrap();
        assert_eq!(p.compare(&other).unwrap().changes.len(), 1);
        let col = other
            .db
            .columns(q)
            .into_iter()
            .find(|a| other.db.kind(a.attr()) == "Double")
            .map(Row::attr)
            .unwrap();
        other.db.set_cell(b, col, "1780.0000000000002").unwrap();
        assert_eq!(p.compare(&other).unwrap().changes.len(), 2);
        assert_eq!(
            other.plan_item_merge(a, &[b]).unwrap().conflicts().count(),
            1
        );
    }
}
