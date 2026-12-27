//! Preserve the report referenced by a call, even when the file and the
//! report name come from different authors. Never execute templates here.
use super::{Context, Database, Id, Map, Result, bail, ensure};
use crate::{
    catalog::check_branch,
    report::{self, Report},
    script::references,
};

fn editable(db: &Database, id: Id, path: &str) -> Result<()> {
    check_branch(db.element(id).context("Нет отчёта")?, "elements")?;
    let mut streams = db
        .rows("streams")
        .iter()
        .filter(|r| r.get("STREAM_ID").trim_start_matches('/') == path);
    let r = streams.next().context("Нет записи файла шаблона")?;
    check_branch(r, "streams")?;
    ensure!(
        streams.next().is_none(),
        "Неоднозначная запись шаблона «{path}»"
    );
    Ok(())
}

fn numeric(name: &str) -> Option<Id> {
    name.strip_prefix('#')?.parse().ok()
}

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

#[derive(PartialEq)]
struct Index {
    names: Map<Id, String>,
    unique: Map<String, Option<Id>>,
}
impl Index {
    fn new(db: &Database) -> Self {
        let mut names = Map::new();
        let mut unique = Map::new();
        for r in db.reports() {
            unique
                .entry(r.name.clone())
                .and_modify(|v| *v = None)
                .or_insert(Some(r.id));
            names.insert(r.id, r.name);
        }
        Self { names, unique }
    }
    fn find(&self, key: &str) -> Option<Id> {
        self.unique.get(key).copied().flatten()
    }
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
