//! Preserve the report referenced by a call, even when the file and the
//! report name come from different authors. Never execute templates here.
use super::{Context, Database, Id, Map, Result, bail, ensure};
use crate::{
    report::{
        self, Report, ReportIndex as Index, check_report_stream as editable,
        report_number as numeric,
    },
    script::references,
};

// Run before the hierarchy rows are relabelled. Map only known streams.
// The general file pass will still reject any supplementary plugin data.
pub(super) fn separate(
    base: &Database,
    local: &mut Database,
    remote: &Database,
    mapping: &Map<Id, Id>,
) -> Result<Map<String, String>> {
    let reports = local.reports();
    let moved = reports
        .iter()
        .filter_map(|r| mapping.get(&r.id).map(|&v| (r.id, v)))
        .collect::<Map<_, _>>();
    let mut paths = Map::new();
    if moved.is_empty() {
        return Ok(paths);
    }
    let numbers = moved
        .iter()
        .map(|(&id, n)| (id, format!("#{n}")))
        .collect::<Map<_, _>>();
    for Report { id, name, kind, .. } in reports {
        let new = moved.get(&id).copied();
        let scripted = matches!(kind.as_str(), "JSSP" | "DOC_BOOK");
        let path = if scripted {
            local.jssp_path(id)
        } else {
            local.report_path(id)
        };
        if scripted {
            let code = local.jssp(id)?;
            let scan = references::calls(code)
                .with_context(|| format!("Проверьте ссылки в отчёте «{name}» (#{id})"))?;
            ensure!(
                scan.dynamic == 0,
                "В отчёте «{name}» (#{id}) вычисляется ссылка на другой отчёт. Проверьте номера вручную."
            );
            let changes = scan
                .literal
                .iter()
                .filter_map(|c| {
                    let selector = numbers.get(&numeric(&c.selector)?)?;
                    Some((&c.range, selector.as_str()))
                })
                .collect::<Vec<_>>();
            if !changes.is_empty() {
                editable(local, id, &path)?;
                let updated = report::rewrite_calls(code, changes)?;
                local.put_file(&path, updated.into_bytes())?;
            }
        }
        let changed = base.file(&path) != local.file(&path);
        if new.is_none() && !changed {
            continue;
        }
        // An arbitrary expression could use other kinds of identifiers.
        // Leave mixed allocation conflicts to explicit comparison.
        ensure!(
            moved.len() == mapping.len(),
            "Номера отчётов изменились вместе с другими объектами. Проверьте шаблон «{name}» вручную."
        );
        if !scripted {
            local
                .report_template(id)
                .with_context(|| format!("Проверьте шаблон «{name}» (#{id})"))?;
        }
        editable(local, id, &path)?;
        let mut target = path.clone();
        if let Some(new) = new {
            target = if scripted {
                local.jssp_path(new)
            } else {
                local.report_path(new)
            };
            ensure!(
                changed
                    && base.file(&path).is_none()
                    && [base, &*local, remote]
                        .iter()
                        .all(|db| db.file(&target).is_none()),
                "Не удалось безопасно перенести шаблон «{name}»"
            );
        }
        paths.insert(path, target);
    }
    Ok(paths)
}

// Read the *chosen* file against the report names from its own source.
// After renumbering, numeric callers already refer to the correct IDs.
pub(super) fn reconnect(local: &Database, remote: &Database, out: &mut Database) -> Result<()> {
    let mine = Index::new(local);
    let theirs = Index::new(remote);
    let combined = Index::new(out);
    let local_matches = mine == combined;
    let remote_matches = theirs == combined;
    if local_matches && remote_matches {
        return Ok(());
    }
    for row in out.reports() {
        if !matches!(row.kind.as_str(), "JSSP" | "DOC_BOOK") {
            continue;
        }
        let id = row.id;
        let name = row.name;
        let path = out.jssp_path(id);
        let Ok(code) = out.jssp(id) else { continue };
        let left = local.file(&path) == Some(code.as_bytes());
        let right = remote.file(&path) == Some(code.as_bytes());
        if (!left || local_matches) && (!right || remote_matches) {
            continue;
        }
        let Ok(scan) = references::calls(code) else {
            continue;
        };
        let mut changes = Vec::new();
        for c in &scan.literal {
            let key = &c.selector;
            if numeric(key).is_some() {
                continue;
            }
            let target = match (
                mine.find(key).filter(|_| left),
                theirs.find(key).filter(|_| right),
            ) {
                (Some(a), Some(b)) if a != b => bail!(
                    "В «{name}» ссылка «{key}» указывает на разные отчёты #{a} и #{b}. Укажите номер в шаблоне."
                ),
                (Some(id), _) | (_, Some(id)) => id,
                (None, None) => continue, // Existing unresolved or ambiguous literal.
            };
            if combined.find(key) == Some(target) {
                continue;
            }
            let updated = combined
                .names
                .get(&target)
                .with_context(|| format!("Из шаблона «{name}» недоступен отчёт #{target}"))?;
            ensure!(
                numeric(updated).is_none() && combined.find(updated) == Some(target),
                "В шаблоне «{name}» неоднозначная ссылка «{updated}». Укажите #{target} или задайте уникальное имя."
            );
            changes.push((&c.range, updated.as_str()));
        }
        if !changes.is_empty() {
            editable(out, id, &path)?;
            let next = report::rewrite_calls(code, changes)?;
            out.put_file(&path, next.into_bytes())?;
        }
    }
    Ok(())
}

// A report rename also writes the files of its callers. Only discount
// those edits if the complete byte sequence is exactly what a rename
// alone would have produced. A single additional code edit still counts.
fn caller(db: &Database, path: &str) -> Option<Id> {
    let id = path
        .strip_prefix("elements/")?
        .split_once('/')?
        .0
        .parse()
        .ok()?;
    (path == db.jssp_path(id)).then_some(id)
}

pub(super) fn prefer_edits<'a>(
    base: &'a Database,
    local: &'a Database,
    remote: &'a Database,
) -> impl FnMut(&str) -> Option<super::Pick> + 'a {
    let mut names = None;
    move |path| {
        let id = caller(base, path)?;
        let before = base.jssp(id).ok()?;
        let left = local.jssp(id).ok()?;
        let right = remote.jssp(id).ok()?;
        let calls = references::calls(before).ok()?;
        if calls.literal.is_empty() {
            return None;
        }
        let [original, mine, theirs] =
            &*names.get_or_insert_with(|| [base, local, remote].map(Index::new));
        let just_renamed = |source: &str, index: &Index| {
            let changes = calls
                .literal
                .iter()
                .filter_map(|c| {
                    if numeric(&c.selector).is_some() {
                        return None;
                    }
                    let target = original.find(&c.selector)?;
                    let updated = index.names.get(&target)?;
                    (updated != &c.selector
                        && numeric(updated).is_none()
                        && index.find(updated) == Some(target))
                    .then_some((&c.range, updated.as_str()))
                })
                .collect::<Vec<_>>();
            !changes.is_empty() && report::rewrite_calls(before, changes).is_ok_and(|s| s == source)
        };
        let direct = |source: &str| references::calls(source).is_ok_and(|calls| calls.dynamic == 0);
        if just_renamed(left, mine) && direct(right) {
            Some(super::Pick::Remote)
        } else if just_renamed(right, theirs) && direct(left) {
            Some(super::Pick::Local)
        } else {
            None
        }
    }
}

fn excerpt(code: &str, at: usize) -> String {
    let line = code[..at].bytes().filter(|b| *b == b'\n').count() + 1;
    let offset = code[..at].rfind('\n').map_or(0, |i| i + 1);
    let start = code[offset..at]
        .char_indices()
        .rev()
        .nth(44)
        .map_or(offset, |(i, _)| i + offset);
    let prefix = if start > offset { "…" } else { "" };
    let snippet = code[start..]
        .chars()
        .take(154)
        .collect::<String>()
        .replace(['\r', '\n', '\t'], " ");
    let suffix = if start + snippet.len() < code.len() {
        "…"
    } else {
        ""
    };
    format!("Строка {line} · {prefix}{snippet}{suffix}")
}

/// Show the first real difference in the selected template. Opaque files
/// keep their standard size and digest labels.
pub(super) fn conflict(
    base: &Database,
    local: &Database,
    remote: &Database,
    path: &str,
) -> Option<super::Conflict> {
    let id = caller(base, path)?;
    let [old, mine, theirs] = [base, local, remote].map(|db| db.jssp(id).ok());
    let (old, mine, theirs) = (old?, mine?, theirs?);
    let common = old
        .bytes()
        .zip(mine.bytes())
        .zip(theirs.bytes())
        .take_while(|((a, b), c)| a == b && b == c)
        .count();
    let at = old.floor_char_boundary(common);
    Some(super::Conflict {
        key: format!("file/{path}"),
        title: format!("Шаблон «{}» (#{id})", super::short(base.label(id))),
        original: excerpt(old, at),
        local: excerpt(mine, at),
        remote: excerpt(theirs, at),
        order: None,
    })
}
