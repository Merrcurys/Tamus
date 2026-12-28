//! Re-open a real in-memory RSF. The result is deliberately limited to
//! counts and fixed states. Do not copy source names or errors into it.
use super::{Database, Project, ReportChecks, Result, Serialize};
use crate::build_info::{self, Build};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct MatchCount {
    pub matched: usize,
    pub total: usize,
}

impl MatchCount {
    fn check(&mut self, same: bool) {
        self.total += 1;
        self.matched += usize::from(same);
    }

    fn complete(self) -> bool {
        self.matched == self.total
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Portable {
    Skipped,
    MissingModule,
    Timestamp,
    Unverified,
    Verified,
}

impl Portable {
    fn label(self) -> &'static str {
        match self {
            Self::Skipped => "не проверяли из-за отличий в RSF",
            Self::MissingModule => "есть неизвестные модули",
            Self::Timestamp => "нужно проверить формат дат",
            Self::Unverified => "не удалось подтвердить копию",
            Self::Verified => "копия повторно открыта в Tamus",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Trial {
    pub version: &'static str,
    pub build: Option<Build<'static>>,
    pub system: &'static str,
    pub architecture: &'static str,
    pub tables: MatchCount,
    pub rows: MatchCount,
    pub streams: MatchCount,
    pub sequences: bool,
    pub metadata: bool,
    pub changes: usize,
    pub portable: Portable,
    pub unknown_types: usize,
    pub report_checks: Option<ReportChecks>,
    pub unused_doc_way: bool,
}

impl Trial {
    pub fn intact(&self) -> bool {
        self.tables.complete()
            && self.rows.complete()
            && self.streams.complete()
            && self.sequences
            && self.metadata
            && self.changes == 0
    }

    pub fn summary(&self) -> String {
        let version = self.version;
        let platform = self.system;
        let cpu = self.architecture;
        let count = |c: MatchCount| format!("{} из {}", c.matched, c.total);
        let same = |ok| {
            if ok {
                "совпали"
            } else {
                "есть отличия"
            }
        };
        let status = if self.intact() {
            "проверенные данные совпали"
        } else {
            "найдены отличия"
        };
        let mut lines = vec![
            format!("Tamus {version} · {platform} · {cpu}"),
            build_info::label(self.build),
            format!("Пробное сохранение RSF · {status}"),
            format!("Схемы таблиц · {}", count(self.tables)),
            format!("Записи на своих местах · {}", count(self.rows)),
            format!("Файлы и вложения · {}", count(self.streams)),
            format!("Счётчики · {}", same(self.sequences)),
            format!("Метаданные · {}", same(self.metadata)),
            format!("Изменений объектов · {}", self.changes),
            format!("Копия для Java Ramus · {}", self.portable.label()),
        ];
        if self.unknown_types > 0 {
            lines.push(format!(
                "Типов полей вне реестра Java · {}. Проверьте их перед передачей.",
                self.unknown_types
            ));
        }
        if let Some(checks) = self.report_checks
            && let Some(message) = checks.explanation()
        {
            lines.push(message);
        }
        if self.unused_doc_way {
            lines.push("При пересохранении Java Ramus удаляет две пустые таблицы Doc.Way.".into());
        }
        lines.join("\n")
    }
}

fn check_rows(left: &Database, right: &Database) -> Trial {
    let names = left.table_names().chain(right.table_names());
    let mut tables = MatchCount::default();
    let mut rows = MatchCount::default();
    for key in names.collect::<BTreeSet<_>>() {
        let a = left.tables.get(key);
        let b = right.tables.get(key);
        tables.check(a.zip(b).is_some_and(|(x, y)| x.same_layout(y)));
        let old = left.rows(key);
        let new = right.rows(key);
        rows.total += old.len().max(new.len());
        rows.matched += old.iter().zip(new).filter(|(x, y)| x == y).count();
    }

    // Entries that are not model tables include both known files and
    // opaque plugin streams. Check those by path and by full content.
    let mut files = left
        .streams
        .keys()
        .chain(right.streams.keys())
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    files.remove("data/application_metadata.xml");
    files.remove("data/sequences.xml");
    for table in left.tables.values().chain(right.tables.values()) {
        files.remove(table.path.as_str());
    }
    let mut streams = MatchCount::default();
    for path in files {
        streams.check(left.streams.get(path) == right.streams.get(path));
    }
    Trial {
        version: env!("CARGO_PKG_VERSION"),
        build: build_info::current(),
        system: std::env::consts::OS,
        architecture: std::env::consts::ARCH,
        tables,
        rows,
        streams,
        sequences: left.sequences == right.sequences,
        metadata: left.metadata == right.metadata,
        changes: 0,
        portable: Portable::Skipped,
        unknown_types: 0,
        report_checks: None,
        unused_doc_way: false,
    }
}

impl Project {
    /// Exercise both serialization paths against the current snapshot.
    /// The check stays in memory. It does not launch Java.
    pub fn check_copy(&self) -> Result<Trial> {
        let mut trial = self.native_trial()?;
        if trial.intact() {
            trial.portable = self.portable_trial(&mut trial);
        }
        Ok(trial)
    }

    fn native_trial(&self) -> Result<Trial> {
        let source = self.to_database().map_err(|_| {
            anyhow::anyhow!("Не удалось подготовить таблицы для пробного сохранения")
        })?;
        let data = source
            .encode()
            .map_err(|_| anyhow::anyhow!("Не удалось собрать пробную копию RSF"))?;
        let decoded = Database::decode(&data)
            .map_err(|_| anyhow::anyhow!("Не удалось прочитать пробную копию RSF"))?;
        drop(data);
        // Project::from_database fills empty element name caches from their
        // naming attributes without dirtying the XML. Compare the same state
        // on both sides, including these derived names.
        let reopened = Self::from_database(decoded)
            .map_err(|_| anyhow::anyhow!("Не удалось открыть модель после сохранения"))?;
        let mut trial = check_rows(&source, &reopened.db);
        drop(source);
        let diff = self
            .compare(&reopened)
            .map_err(|_| anyhow::anyhow!("Не удалось сравнить модели"))?;
        trial.changes = diff.changes.len();
        Ok(trial)
    }

    fn portable_trial(&self, trial: &mut Trial) -> Portable {
        let Ok((db, review)) = self.prepare_ramus_copy() else {
            return Portable::Unverified;
        };
        trial.unknown_types = review.unknown_types.len();
        trial.report_checks = Some(review.report_checks);
        trial.unused_doc_way = review.unused_doc_way;
        if !review.missing.is_empty() {
            return Portable::MissingModule;
        }
        if review.timestamps.blocked > 0 {
            return Portable::Timestamp;
        }
        if self.verified_ramus_bytes(db, &review).is_ok() {
            Portable::Verified
        } else {
            Portable::Unverified
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Notation;

    #[test]
    fn in_memory_trial_checks_pending_edits_and_omits_all_source_strings() {
        let mut p = Project::demo();
        let top = p.models[0].root;
        p.page_mut(top).unwrap().blocks[0].name = "Секретная сделка".into();
        let file = "folder/конфиденциально.txt";
        p.db.put_file(file, b"private-document".to_vec()).unwrap();
        let original = p.rsf().unwrap();
        let check = p.check_copy().unwrap();
        assert!(check.intact() && check.rows.total > 0);
        assert!(check.tables.total > 0 && check.streams.total > 0);
        assert_eq!(check.portable, Portable::Verified);
        let text = check.summary();
        let json = serde_json::to_string(&check).unwrap();
        for token in ["Секретная", "конфиденциально", "private-document"] {
            assert!(!text.contains(token) && !json.contains(token));
        }
        assert_eq!(p.rsf().unwrap(), original);
    }

    #[test]
    fn a_foreign_module_prevents_only_the_portable_check_without_disclosing_its_name() {
        let mut p = Project::new("Секрет", Notation::Idef0);
        let name = "AddonPrivateFactory";
        p.db.metadata.insert("Plugin_0".into(), name.into());
        let current = p.rsf().unwrap();
        let check = p.check_copy().unwrap();
        assert!(check.intact());
        assert_eq!(check.portable, Portable::MissingModule);
        assert!(!check.summary().contains(name));
        assert!(!serde_json::to_string(&check).unwrap().contains(name));
        assert_eq!(p.rsf().unwrap(), current);
    }

    #[test]
    fn matching_counts_cannot_hide_swapped_rows_or_replaced_streams() {
        let mut db = Project::demo().to_database().unwrap();
        let path = "other/module/download";
        db.put_file(path, b"aaa".to_vec()).unwrap();
        let mut other = db.clone();
        let original = check_rows(&db, &other);
        assert!(original.intact());
        other.edit("elements").swap(0, 1);
        other.put_file(path, b"bbb".to_vec()).unwrap();
        let diff = check_rows(&db, &other);
        assert!(!diff.intact());
        assert_eq!(diff.rows.total, original.rows.total);
        assert_eq!(diff.rows.matched + 2, original.rows.total);
        assert_eq!(diff.streams.total, original.streams.total);
        assert_eq!(diff.streams.matched + 1, original.streams.total);
        let reverse = check_rows(&other, &db);
        assert_eq!(diff.rows, reverse.rows);
        assert_eq!(diff.streams, reverse.streams);
        other.tables.remove("elements");
        other.sequences.insert("test".into(), "999".into());
        other.metadata.insert("Extra".into(), "1".into());
        let partial = check_rows(&db, &other);
        assert!(!partial.sequences && !partial.metadata);
        assert!(!partial.tables.complete() && !partial.rows.complete());
    }

    #[test]
    fn trial_matches_prepared_rows_and_all_files_of_the_three_reference_models() {
        fn record_count(db: &Database) -> usize {
            db.table_names().map(|key| db.rows(key).len()).sum()
        }

        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let root = base.join("tests/data/models");
        for (name, tables, rows, streams, size) in [
            ("ru/Model example.rsf", 38, 4641, 32, 43306),
            ("ru/Пример модели.rsf", 36, 4584, 8, 16880),
            ("en/Enterprise activity.rsf", 38, 4524, 25, 27598),
        ] {
            let input = std::fs::read(root.join(name)).unwrap();
            let raw = Database::decode(&input).unwrap();
            assert_eq!(raw.table_names().count(), tables);
            assert_eq!(record_count(&raw), rows);
            assert_eq!(raw.files().count(), streams);
            assert_eq!(raw.files().map(|(_, f)| f.len()).sum::<usize>(), size);
            let project = Project::from_database(raw.clone()).unwrap();
            let trial = project.check_copy().unwrap();
            assert!(trial.intact(), "{name} · {}", trial.summary());
            assert_eq!(trial.portable, Portable::Verified, "{name}");
            assert_eq!(trial.unknown_types, usize::from(name.starts_with("en/")));
            assert_eq!(trial.unused_doc_way, name == "ru/Пример модели.rsf");
            assert!(!trial.summary().contains("Season"));
            let saved = Database::decode(&project.rsf().unwrap()).unwrap();
            assert_eq!(trial.tables.total, saved.table_names().count());
            assert_eq!(trial.rows.total, record_count(&saved));
            assert_eq!(trial.streams.total, streams);
            for (file, data) in raw.files() {
                assert_eq!(saved.file(file), Some(data), "{name} · {file}");
            }
            assert_eq!(std::fs::read(root.join(name)).unwrap(), input);
        }
    }
}
