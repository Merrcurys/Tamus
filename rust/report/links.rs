//! Direct references from JSSP and DocBook templates. Looking for a
//! dependency must never evaluate a report or execute a user function.
use super::*;
use crate::{
    catalog::check_branch,
    script::{self, references},
};
use std::ops::Range;

#[derive(Clone, Debug)]
pub struct Caller {
    pub id: Id,
    pub name: String,
    pub by_name: usize,
    pub by_id: usize,
    pub dynamic: usize,
    pub unreadable: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ReportUsage {
    /// Direct callers and templates where a dependency cannot be excluded.
    pub callers: Vec<Caller>,
    pub children: usize,
    pub ambiguous: bool,
}

impl ReportUsage {
    pub fn allow_delete(&self, id: Id) -> Result<()> {
        ensure!(self.children == 0, "Сначала переместите дочерние отчёты");
        if let Some(c) = self
            .callers
            .iter()
            .find(|c| c.id != id && c.by_name + c.by_id > 0)
        {
            anyhow::bail!(
                "На отчёт ссылается «{}» (#{}) через data.getReport. Сначала измените этот шаблон.",
                c.name,
                c.id
            );
        }
        Ok(())
    }
}

pub(crate) fn number(selector: &str) -> Option<Id> {
    selector.strip_prefix('#')?.parse().ok()
}

/// Only replace quoted arguments which the interpreter has mapped to an
/// actual call. Multiple targets can change in one merge. Replacements
/// use the original byte offsets so swaps cannot cascade.
pub(crate) fn rewrite_calls<'a>(
    source: &str,
    changes: impl IntoIterator<Item = (&'a Range<usize>, &'a str)>,
) -> Result<String> {
    let mut next = String::new();
    let mut start = 0;
    for (r, selector) in changes {
        ensure!(
            start <= r.start && r.start < r.end && source.get(r.clone()).is_some(),
            "Некорректные границы ссылки в отчёте"
        );
        ensure!(
            selector.len() <= script::MAX_SOURCE,
            "Название слишком длинное для шаблона"
        );
        let text = references::literal(selector, source[r.clone()].starts_with('\''))?;
        next.push_str(&source[start..r.start]);
        ensure!(
            next.len() + text.len() <= script::MAX_SOURCE,
            "После переименования шаблон превысит 256 КиБ"
        );
        next.push_str(&text);
        start = r.end;
    }
    next.push_str(&source[start..]);
    script::validate_template(&next)?;
    Ok(next)
}

impl Database {
    fn scan_reports(
        &self,
        id: Id,
        mut visit: impl FnMut(Id, &[Range<usize>]),
    ) -> Result<ReportUsage> {
        self.check_report(id)?;
        let name = self.label(id);
        let reports = self.reports();
        let mut usage = ReportUsage {
            children: reports.iter().filter(|r| r.parent == id).count(),
            ambiguous: reports.iter().any(|r| r.name == name && r.id != id),
            ..Default::default()
        };
        for report in reports {
            if !matches!(report.kind.as_str(), "JSSP" | "DOC_BOOK") {
                continue;
            }
            let mut item = Caller {
                id: report.id,
                name: report.name,
                by_name: 0,
                by_id: 0,
                dynamic: 0,
                unreadable: false,
            };
            let mut ranges = Vec::new();
            match self.jssp(report.id).and_then(references::calls) {
                Ok(calls) => {
                    item.dynamic = calls.dynamic;
                    for found in calls.literal {
                        match number(&found.selector) {
                            Some(n) if n == id => item.by_id += 1,
                            None if found.selector == name => ranges.push(found.range),
                            _ => {}
                        }
                    }
                    item.by_name = ranges.len();
                }
                Err(_) => item.unreadable = true,
            }
            if !ranges.is_empty() {
                visit(report.id, &ranges);
            }
            if item.unreadable || item.dynamic + item.by_id + item.by_name > 0 {
                usage.callers.push(item);
            }
        }
        Ok(usage)
    }

    pub fn report_usage(&self, id: Id) -> Result<ReportUsage> {
        self.scan_reports(id, |_, _| {})
    }

    /// Keep support for legacy duplicate labels. Only reject a new
    /// duplicate if an existing direct reference would become ambiguous.
    pub(super) fn check_new_report_name(&self, name: &str, exclude: Option<Id>) -> Result<()> {
        if number(name).is_some() {
            return Ok(());
        }
        if let Some(existing) = self
            .reports()
            .into_iter()
            .find(|r| Some(r.id) != exclude && r.name == name)
            && let Some(c) = self
                .report_usage(existing.id)?
                .callers
                .into_iter()
                .find(|c| c.by_name > 0)
        {
            anyhow::bail!(
                "Имя «{name}» уже используется в отчёте «{}» (#{}). Выберите другое, чтобы сохранить ссылку.",
                c.name,
                c.id
            );
        }
        Ok(())
    }

    /// The caller owns a private database snapshot. Publish only after all
    /// affected templates have been checked and rewritten successfully.
    pub(super) fn rename_with_links(&mut self, id: Id, name: &str) -> Result<()> {
        if self.label(id) == name {
            return Ok(());
        }
        self.check_new_report_name(name, Some(id))?;
        let mut changes = Vec::new();
        let usage = self.scan_reports(id, |report, ranges| {
            changes.push((report, ranges.to_owned()))
        })?;
        if !changes.is_empty() {
            ensure!(
                !usage.ambiguous,
                "По этому имени найдено несколько отчётов. Сначала замените неоднозначные ссылки на номера."
            );
            ensure!(
                number(name).is_none(),
                "Ссылка на имя вида #123 читается как номер отчёта. Выберите другое имя."
            );
            ensure!(
                !self.reports().iter().any(|r| r.id != id && r.name == name),
                "Имя «{name}» уже занято. Выберите уникальное имя, чтобы ссылки не стали неоднозначными."
            );
        }
        check_branch(self.element(id).context("Нет отчёта")?, "elements")?;
        for (report, ranges) in changes {
            let path = self.jssp_path(report);
            editable(self, report, &path)?;
            let updated = rewrite_calls(self.jssp(report)?, ranges.iter().map(|r| (r, name)))
                .with_context(|| {
                    format!(
                        "Не удалось обновить ссылки в «{}» (#{report})",
                        self.label(report)
                    )
                })?;
            self.put_file(&path, updated.into_bytes())?;
        }
        self.rename_element(id, name);
        Ok(())
    }
}

pub(crate) fn editable(db: &Database, id: Id, path: &str) -> Result<()> {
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
