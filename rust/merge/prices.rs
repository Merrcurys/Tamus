//! Match changes to a price cell by their effective instants. POSITION
//! changes when another author inserts an earlier step. It isn't a key.
use super::{Conflict, Map, Pick, Resolver, Row, Set, automatic, short};
use crate::{
    catalog::{check_branch, numeric},
    dates,
};
use chrono::{DateTime, FixedOffset, NaiveTime};

type Time = DateTime<FixedOffset>;
type Series<'a> = Map<Time, &'a Row>;

fn index<'a>(rows: &[&'a Row]) -> Option<Series<'a>> {
    let mut result = Series::new();
    for &r in rows {
        check_branch(r, "prices").ok()?;
        let t = dates::instant(r.get("START_DATE"))?;
        if result.insert(t, r).is_some() {
            return None;
        }
    }
    Some(result)
}

fn comparable(r: &Row) -> Row {
    let mut key = r.clone();
    key.clear("POSITION");
    key.clear("START_DATE");
    if key.contains("VALUE") {
        key.set("VALUE", numeric::comparable(r.get("VALUE")));
    }
    key
}

fn label(t: Time) -> String {
    if t.time() == NaiveTime::MIN {
        t.format("%d.%m.%Y").to_string()
    } else {
        t.format("%d.%m.%Y %T%.f %:z").to_string()
    }
}
fn preview(r: Option<&Row>) -> String {
    r.map_or_else(|| "Отсутствует".into(), |r| short(r.get("VALUE")))
}

fn review_full(
    id: String,
    title: String,
    rows: [&[&Row]; 3],
    resolver: &mut Resolver<'_>,
) -> Vec<Row> {
    // Show the first differing steps, even if they are deep in a long list.
    let mut sorted = rows.map(|list| list.to_vec());
    for list in &mut sorted {
        list.sort_by_cached_key(|r| (dates::instant(r.get("START_DATE")), r.id("POSITION")));
    }
    let start = (0..sorted.iter().map(Vec::len).max().unwrap_or(0))
        .find(|&idx| {
            let [b, l, s] = sorted.each_ref().map(|list| list.get(idx));
            b != l || b != s
        })
        .unwrap_or(0);
    let [original, local, remote] = sorted.each_ref().map(|list| {
        if list.is_empty() {
            return preview(None);
        }
        let from = start.min(list.len() - 1);
        let mut text = format!("Записей {}  ·  ", list.len());
        if from > 0 {
            text.push_str("…  ");
        }
        for (i, r) in list.iter().skip(from).take(3).enumerate() {
            if i > 0 {
                text.push_str("  ·  ");
            }
            let raw = r.get("START_DATE");
            let when = dates::instant(raw).map_or_else(
                || {
                    if raw.is_empty() {
                        "без даты".into()
                    } else {
                        short(raw)
                    }
                },
                label,
            );
            text.push_str(&format!("{when} = {}", preview(Some(r))));
        }
        if list.len() > from + 3 {
            text.push_str("  …");
        }
        short(&text)
    });
    let pick = resolver.choose(Conflict {
        key: id,
        title: format!("{title} · вся история цен"),
        original,
        local,
        remote,
        order: None,
    });
    let picked = if pick == Pick::Local {
        rows[1]
    } else {
        rows[2]
    };
    picked.iter().copied().cloned().collect()
}

pub(super) fn combine(
    (id, title): (String, String),
    rows: [&[&Row]; 3],
    resolver: &mut Resolver<'_>,
) -> Vec<Row> {
    let [Some(base), Some(local), Some(remote)] = rows.map(index) else {
        return review_full(id, title, rows, resolver);
    };
    // A deletion accompanied by an addition could be a moved step.
    // Taking both destinations would silently duplicate the original.
    if [&local, &remote].iter().any(|side| {
        base.keys().any(|t| !side.contains_key(t)) && side.keys().any(|t| !base.contains_key(t))
    }) {
        return review_full(id, title, rows, resolver);
    }
    let keys = base
        .keys()
        .chain(local.keys())
        .chain(remote.keys())
        .collect::<Set<_>>();
    let mut merged = Vec::new();
    for t in keys {
        let [b, l, s] = [&base, &local, &remote].map(|list| list.get(t).copied());
        let pick = automatic(b.map(comparable), l.map(comparable), s.map(comparable))
            .unwrap_or_else(|| {
                resolver.choose(Conflict {
                    key: format!("{id}/{}", t.to_utc().to_rfc3339()),
                    title: format!("{title} · {}", label(*t)),
                    original: preview(b),
                    local: preview(l),
                    remote: preview(s),
                    order: None,
                })
            });
        if let Some(r) = if pick == Pick::Local { l } else { s } {
            let mut value = r.clone();
            value.set("POSITION", merged.len());
            merged.push(value);
        }
    }
    merged
}
