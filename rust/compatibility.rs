//! Read-only compatibility check against the reference Ramus FileDatabaseFactory.
//! RSF interchange with desktop Ramus 2.0.2 and newer versions.
mod ramus202;
mod session;
mod timestamps;
mod trial;
use crate::{
    Database, Project,
    catalog::check_branch,
    formula::Expression,
    script::Library,
    storage::{properties, write_new},
};
use anyhow::{Context, Result, ensure};
use roxmltree::{Document, ParsingOptions};
use serde::Serialize;
use std::{collections::BTreeSet, path::Path};
pub use timestamps::Timestamps;
pub use trial::{MatchCount, Portable, Trial};

const MANIFEST: &str = "data/application_metadata.xml";
const WAY: &str = "Attribute.Doc.Way";
// MemoryDatabase.getEngine(null).getPluginProperty("Core", "PluginFactory")
// from 209dd812c4de75e429e65058ff3479a5eef48c1e. Identifiers are case sensitive.
const REGISTERED: &[&str] = &[
    "Attribute.Chart.Link",
    "Attribute.Chart.TableChart",
    "Attribute.Core.Boolean",
    "Attribute.Core.Currency",
    "Attribute.Core.Date",
    "Attribute.Core.Double",
    "Attribute.Core.ElementList",
    "Attribute.Core.File",
    "Attribute.Core.HTMLText",
    "Attribute.Core.Hierarchical",
    "Attribute.Core.Icon",
    "Attribute.Core.Long",
    "Attribute.Core.OtherElement",
    "Attribute.Core.Price",
    "Attribute.Core.Table",
    "Attribute.Core.Text",
    "Attribute.Core.Variant",
    "Attribute.Eval.Function",
    "Attribute.IDEF0.AnyToAny",
    "Attribute.IDEF0.Color",
    "Attribute.IDEF0.DFDSName",
    "Attribute.IDEF0.DecompositionType",
    "Attribute.IDEF0.FRectangle",
    "Attribute.IDEF0.Font",
    "Attribute.IDEF0.OunerId",
    "Attribute.IDEF0.ProjectPreferences",
    "Attribute.IDEF0.Sector",
    "Attribute.IDEF0.SectorBorder",
    "Attribute.IDEF0.SectorPoint",
    "Attribute.IDEF0.SectorProperties",
    "Attribute.IDEF0.Status",
    "Attribute.IDEF0.TextLabel",
    "Attribute.IDEF0.Type",
    "Attribute.IDEF0.VisualData",
    "Autochange",
    "Chart",
    "Core",
    "Eval",
    "IDEF0",
    "ReportCorePlugin",
];

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Decimals {
    pub rules: usize,
    pub literals: usize,
    pub unchecked_rules: usize,
}

impl Decimals {
    pub fn explanation(&self) -> String {
        let mut lines = Vec::new();
        if self.literals != 0 {
            lines.push(format!("Дробных констант — {}, формул с ними — {}. В зависимости от языка системы Ramus может прочитать 1.25 как 1 или 125.", self.literals, self.rules));
        }
        if self.unchecked_rules != 0 {
            lines.push(format!("Формул с точкой или запятой, которые не удалось проверить, — {}. Копия с заменой дробей недоступна.", self.unchecked_rules));
        }
        lines.join("\n")
    }
}

// Use the original rows for parsing and a separate, disposable snapshot for
// changes. Never calculate an expression or run a module as part of export.
fn scan_decimals(db: &Database, mut destination: Option<&mut Database>) -> Result<Decimals> {
    let mut counts = Decimals::default();
    let mut library = None;
    for (table, field) in [("functions", "FUNCTION"), ("formulas", "FORMULA")] {
        for (index, row) in db
            .rows(table)
            .iter()
            .enumerate()
            .filter(|(_, row)| row.live())
        {
            let code = row.get(field);
            if !code.contains(['.', ',']) {
                continue;
            }
            let lib = library.get_or_insert_with(|| Library::load(db));
            let replacement = Expression::protect_decimals(code, lib).and_then(|result| {
                if result.is_some() {
                    check_branch(row, table)?;
                }
                Ok(result)
            });
            match replacement {
                Ok(None) => {}
                Ok(Some((value, count))) => {
                    counts.rules += 1;
                    counts.literals += count;
                    if let Some(copy) = &mut destination {
                        copy.edit(table)[index].set(field, value);
                    }
                }
                Err(_) if destination.is_none() => counts.unchecked_rules += 1,
                Err(err) => {
                    return Err(err).with_context(|| {
                        format!(
                            "Не удалось проверить формулу в {table}, строка {}",
                            index + 1
                        )
                    });
                }
            }
        }
    }
    Ok(counts)
}

/// A type may be absent from the reference engine even when the file
/// declares no missing plugin. Java's findType compares both names exactly.
#[derive(Debug, Clone, Serialize)]
pub struct UnknownType {
    pub plugin: String,
    pub kind: String,
    pub fields: usize,
}

fn unknown_types(db: &Database) -> Vec<UnknownType> {
    let known = REGISTERED
        .iter()
        .filter_map(|s| s.strip_prefix("Attribute.")?.split_once('.'))
        .collect::<BTreeSet<_>>();
    let mut groups = std::collections::BTreeMap::new();
    for row in db.rows("attributes").iter().filter(|r| r.live()) {
        let pair = (
            row.get("ATTRIBUTE_TYPE_PLUGIN_NAME"),
            row.get("ATTRIBUTE_TYPE_NAME"),
        );
        if !known.contains(&pair) {
            *groups.entry(pair).or_default() += 1;
        }
    }
    groups
        .into_iter()
        .map(|((plugin, kind), fields)| UnknownType {
            plugin: plugin.into(),
            kind: kind.into(),
            fields,
        })
        .collect()
}

/// Counts only. A copy check must not disclose names or executable text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ReportChecks {
    pub numeric_links: usize,
    pub warnings: usize,
}
impl ReportChecks {
    pub fn explanation(&self) -> Option<String> {
        (self.numeric_links + self.warnings > 0).then(|| format!(
            "Отчёты · ссылок по номеру {} · предупреждений {}. Перед передачей откройте «Отчёты → Дерево → Ссылки для Ramus…» или выполните tamus report-links. Копия сохраняет исходные шаблоны.",
            self.numeric_links, self.warnings
        ))
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Review {
    pub models: usize,
    pub sheets: usize,
    pub blocks: usize,
    pub arrows: usize,
    pub reports: usize,
    pub report_checks: ReportChecks,
    pub manual_owners: usize,
    pub required: usize,
    pub missing: Vec<String>,
    pub unknown_types: Vec<UnknownType>,
    pub unused_doc_way: bool,
    pub decimals: Decimals,
    pub timestamps: Timestamps,
}
impl Review {
    pub fn type_warning(&self) -> String {
        let total = self.unknown_types.len();
        if total == 0 {
            return String::new();
        }
        let show = |s: &str| {
            let mut short = String::new();
            let mut chars = s.chars();
            for c in chars.by_ref().take(80) {
                short.push(if c.is_control() { '�' } else { c });
            }
            if chars.next().is_some() {
                short.push('…');
            }
            if short.is_empty() {
                short.push('?');
            }
            short
        };
        let mut lines = vec![format!(
            "В проверенной версии Java Ramus отсутствуют типы полей · {total}"
        )];
        for item in self.unknown_types.iter().take(8) {
            lines.push(format!(
                "{}.{} · полей {}",
                show(&item.plugin),
                show(&item.kind),
                item.fields
            ));
        }
        if total > 8 {
            lines.push(format!("Ещё типов · {}", total - 8));
        }
        lines.push("Сохраните исходный RSF. Проверьте эти поля в программе с нужным модулем перед повторной записью.".into());
        lines.join("\n")
    }
    pub fn can_export(&self) -> bool {
        self.missing.is_empty() && self.timestamps.blocked == 0
    }
    pub fn summary(&self) -> String {
        let mut lines = vec![
            format!(
                "Моделей {} · Листов {} · Блоков {} · Стрелок {}",
                self.models, self.sheets, self.blocks, self.arrows
            ),
            format!(
                "Отчётов {} · Требуемых модулей {}",
                self.reports, self.required
            ),
        ];
        if self.unused_doc_way {
            lines.push("Tamus сохранит обе пустые таблицы Doc.Way и уберёт требование модуля в копии. При пересохранении проверенная версия Java Ramus удаляет эти таблицы. Сохраните исходный RSF.".into());
        }
        if self.missing.is_empty() {
            lines.push("Список модулей для копии проверен. Проверьте результат и отчёты в своей версии Ramus.".into());
        } else {
            lines.push(format!("В проверенной версии Java Ramus отсутствуют модули {}. Копия заблокирована, чтобы сохранить их данные.", self.missing.join(", ")));
        }
        if !self.unknown_types.is_empty() {
            lines.push(self.type_warning());
        }
        if let Some(message) = self.report_checks.explanation() {
            lines.push(message);
        }
        let dates = self.timestamps.explanation();
        if !dates.is_empty() {
            lines.push(dates);
        }
        let decimals = self.decimals.explanation();
        if !decimals.is_empty() {
            lines.push(decimals);
        }
        if self.manual_owners != 0 {
            lines.push(format!("Проверьте ответственных в XML-отчётах. Ручных назначений, отличающихся от механизмов, — {}.", self.manual_owners));
        }
        lines.join("\n")
    }
}

fn requirements(db: &Database) -> Result<Vec<&str>> {
    let count = db
        .metadata
        .get("PluginCount")
        .context("Нет списка модулей Ramus")?
        .parse::<usize>()
        .context("Не удалось прочитать число модулей Ramus")?;
    ensure!(
        count
            == db
                .metadata
                .keys()
                .filter(|k| k.starts_with("Plugin_"))
                .count(),
        "Число модулей Ramus не совпадает с перечнем"
    );
    let mut ids = BTreeSet::new();
    (0..count)
        .map(|i| {
            let key = format!("Plugin_{i}");
            let name = db
                .metadata
                .get(&key)
                .with_context(|| format!("Нет записи {key}"))?
                .as_str();
            ensure!(
                !name.trim().is_empty()
                    && name.len() <= 512
                    && !name.chars().any(char::is_control)
                    && ids.insert(name),
                "Некорректная запись {key}"
            );
            Ok(name)
        })
        .collect()
}

const EMPTY_TABLES: [(&str, &str); 2] = [
    ("document_ways", "data/Doc/attribute_document_ways.xml"),
    ("doc_preferences", "data/Doc/attribute_doc_preferences.xml"),
];

fn definitely_empty(db: &Database, key: &str, path: &str) -> bool {
    if !db
        .tables
        .get(key)
        .is_some_and(|t| t.path == path && t.rows().is_empty())
    {
        return false;
    }
    let Some(xml) = db.file(path).and_then(|b| std::str::from_utf8(b).ok()) else {
        return false;
    };
    // Unknown or repeated data sections count as data, even if the table
    // reader did not recognize a row. Do not rely on the live-row filter.
    let Ok(doc) = Document::parse_with_options(
        xml,
        ParsingOptions {
            nodes_limit: 4096,
            ..Default::default()
        },
    ) else {
        return false;
    };
    let root = doc.root_element();
    let mut children = root.children().filter(|n| n.is_element());
    if !children.next().is_some_and(|n| n.has_tag_name("fields")) {
        return false;
    }
    let Some(data) = children.next().filter(|n| n.has_tag_name("data")) else {
        return false;
    };
    children.next().is_none()
        && data
            .children()
            .all(|n| n.is_comment() || (n.is_text() && n.text().unwrap_or("").trim().is_empty()))
}

fn unused_doc_way(db: &Database) -> bool {
    if db.rows("attributes").iter().any(|a| {
        a.get("ATTRIBUTE_TYPE_PLUGIN_NAME")
            .eq_ignore_ascii_case("Doc")
    }) || !EMPTY_TABLES
        .iter()
        .all(|&(key, path)| definitely_empty(db, key, path))
    {
        return false;
    }
    let doc_path = |s: &str| s.split('/').any(|p| p.eq_ignore_ascii_case("Doc"));
    if db
        .streams
        .keys()
        .any(|s| doc_path(s) && !EMPTY_TABLES.iter().any(|&(_, path)| path == s))
        || db
            .rows("streams")
            .iter()
            .any(|r| doc_path(r.get("STREAM_ID")))
    {
        return false;
    }
    let mut names = BTreeSet::new();
    for row in db.rows("persistents") {
        let name = row.get("TABLE_NAME");
        let plugin = row.get("PLUGIN_NAME");
        let kind = row.get("TYPE_NAME");
        let class = row.get("CLASS_NAME");
        if !plugin.eq_ignore_ascii_case("Doc")
            && !class.starts_with("com.dsoft.ds.pb.Doc")
            && !matches!(
                name,
                "ramus_attribute_document_ways" | "ramus_attribute_doc_preferences"
            )
        {
            continue;
        }
        if plugin != "Doc"
            || kind != "Way"
            || !names.insert(name)
            || !matches!(
                (name, class),
                (
                    "ramus_attribute_document_ways",
                    "com.dsoft.ds.pb.DocPersistent"
                ) | (
                    "ramus_attribute_doc_preferences",
                    "com.dsoft.ds.pb.DocPreferencesPersistent"
                )
            )
        {
            return false;
        }
    }
    names.len() == 2
}

// Preserve comments, extra properties and ordering. Change only the count,
// the obsolete entry and subsequent numbered keys. Never rebuild unknown XML.
fn remove_requirement(db: &mut Database, plugin: &str) -> Result<()> {
    let names = requirements(db)?;
    let index = names
        .iter()
        .position(|&s| s == plugin)
        .context("Нет указанного модуля")?;
    let count = names.len();
    let xml = std::str::from_utf8(db.file(MANIFEST).context("Нет исходного перечня модулей")?)?;
    let start = xml.find("<properties").context("Нет элемента properties")?;
    let doc = Document::parse_with_options(
        &xml[start..],
        ParsingOptions {
            nodes_limit: 65536,
            ..Default::default()
        },
    )?;
    let mut keys = BTreeSet::new();
    let mut edits = Vec::new();
    let mut expected = db.metadata.clone();
    for entry in doc
        .root_element()
        .children()
        .filter(|n| n.has_tag_name("entry"))
    {
        let attr = entry.attribute_node("key").context("У записи нет ключа")?;
        let key = attr.value();
        ensure!(keys.insert(key), "В перечне модулей повторяется ключ");
        if key == "PluginCount" || key.starts_with("Plugin_") {
            ensure!(
                entry.children().count() == 1 && entry.first_child().is_some_and(|c| c.is_text()),
                "Нестандартная запись модуля"
            );
            if key == "PluginCount" {
                let value = (count - 1).to_string();
                edits.push((entry.first_child().unwrap().range(), value.clone()));
                expected.insert("PluginCount".into(), value);
            } else {
                let i = key["Plugin_".len()..].parse::<usize>()?;
                if i == index {
                    edits.push((entry.range(), String::new()));
                } else if i > index {
                    edits.push((attr.range_value(), format!("Plugin_{}", i - 1)));
                }
            }
        }
    }
    for (i, &name) in names.iter().enumerate().skip(index + 1) {
        expected.insert(format!("Plugin_{}", i - 1), name.to_owned());
    }
    expected.remove(&format!("Plugin_{}", count - 1));
    let mut copy = xml.to_owned();
    let mut at = start;
    copy.truncate(start);
    for (range, value) in edits {
        copy.push_str(&xml[at..start + range.start]);
        copy.push_str(&value);
        at = start + range.end;
    }
    copy.push_str(&xml[at..]);
    ensure!(
        properties(&copy)? == expected,
        "Не удалось проверить изменённый перечень модулей"
    );
    db.metadata = expected;
    db.streams.insert(MANIFEST.into(), copy.into_bytes().into());
    Ok(())
}

impl Project {
    /// Summarise the current in-memory project. No script is executed and
    /// no connection is made to an external application or network.
    pub fn ramus_review(&self) -> Result<Review> {
        self.prepare_ramus_copy().map(|(_, review)| review)
    }

    fn prepare_ramus_copy(&self) -> Result<(Database, Review)> {
        let names = requirements(&self.db)?;
        let unused_doc_way = names.contains(&WAY) && unused_doc_way(&self.db);
        let missing = names
            .iter()
            .copied()
            .filter(|s| !(REGISTERED.contains(s) || unused_doc_way && *s == WAY))
            .map(str::to_owned)
            .collect();
        let owners = self.responsibilities()?;
        let mut db = self.to_database()?;
        let reports = self.review_report_links()?;
        let mut review = Review {
            models: self.models.len(),
            sheets: 0,
            blocks: 0,
            arrows: 0,
            reports: self.db.reports().len(),
            report_checks: ReportChecks {
                numeric_links: reports.replacements,
                warnings: reports.warnings,
            },
            manual_owners: 0,
            required: names.len(),
            missing,
            unknown_types: unknown_types(&db),
            unused_doc_way,
            decimals: scan_decimals(&self.db, None)?,
            timestamps: timestamps::prepare(&mut db),
        };
        for page in self.models.iter().flat_map(|m| m.pages.values()) {
            review.sheets += 1;
            review.blocks += page.blocks.len();
            review.arrows += page.arrows.len();
            review.manual_owners += page
                .blocks
                .iter()
                .filter(|b| owners.review_manual_owner(self, b))
                .count();
        }
        Ok((db, review))
    }

    /// Write portable Eval numeric constants only on explicit request. This
    /// leaves the editor, saved cell values and their dependencies untouched.
    pub fn write_ramus_decimal_copy(&self, path: &Path) -> Result<()> {
        let mut project = self.clone();
        scan_decimals(&self.db, Some(&mut project.db))?;
        project.write_ramus_copy(path)
    }

    /// Build in memory, reopen and compare the logical records before the
    /// atomic create-only publication. Do not advance the editor baseline.
    pub fn write_ramus_copy(&self, path: &Path) -> Result<()> {
        ensure!(
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("rsf")),
            "Для копии требуется расширение .rsf"
        );
        ensure!(
            !path.exists(),
            "Выберите новое имя. Копия не заменяет существующий файл."
        );
        let (db, review) = self.prepare_ramus_copy()?;
        let bytes = self.verified_ramus_bytes(db, &review)?;
        write_new(path, &bytes)
    }

    fn verified_ramus_bytes(&self, mut db: Database, review: &Review) -> Result<Vec<u8>> {
        ensure!(
            review.missing.is_empty(),
            "В Java Ramus отсутствуют модули {}. Данные не изменены.",
            review.missing.join(", ")
        );
        ensure!(
            review.timestamps.blocked == 0,
            "{}",
            review.timestamps.explanation()
        );
        if review.unused_doc_way {
            ensure!(unused_doc_way(&db), "Модуль Doc.Way содержит данные");
            remove_requirement(&mut db, WAY)?;
        }
        db.ramus202()?;
        self.initial_tab(&mut db)?;
        let bytes = db.encode()?;
        let reopened = Self::from_rsf(&bytes)?;
        let changed = self.compare(&reopened)?;
        ensure!(
            changed.changes.is_empty(),
            "Копия отличается от модели. {}",
            changed.summary()
        );
        let verified = reopened.ramus_review()?;
        ensure!(
            verified.can_export() && verified.timestamps.converted == 0,
            "Не удалось подтвердить перечень модулей и формат дат копии"
        );
        for (name, data) in db.files() {
            ensure!(
                Some(data) == reopened.db.file(name),
                "Содержимое вложения не совпадает"
            );
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Notation, storage::properties_xml};
    use std::fs;

    #[test]
    fn undeclared_field_types_are_grouped_without_confusing_equal_names_in_different_plugins() {
        let mut p = Project::demo();
        let q = p.add_catalog("Магазины").unwrap();
        let first = p.add_column(q, "Секрет", "Text", -1).unwrap();
        let second = p.add_column(q, "Внутреннее", "Text", -1).unwrap();
        let third = p.add_column(q, "Комментарий", "Text", -1).unwrap();
        assert!(unknown_types(&p.db).is_empty());
        for r in p.db.edit("attributes") {
            if [first, second].contains(&r.attr()) {
                r.set("ATTRIBUTE_TYPE_PLUGIN_NAME", "External");
            } else if r.attr() == third {
                r.set("ATTRIBUTE_TYPE_PLUGIN_NAME", "external");
            }
        }
        let review = p.ramus_review().unwrap();
        assert!(review.missing.is_empty() && review.can_export());
        let warning = review.type_warning();
        assert!(warning.contains("External.Text · полей 2"));
        assert!(warning.contains("external.Text · полей 1"));
        assert!(!warning.contains("Секрет"));
        let trial = p.check_copy().unwrap();
        assert_eq!(trial.unknown_types, 2);
        assert!(trial.intact() && !trial.summary().contains("External"));
        assert!(!serde_json::to_string(&trial).unwrap().contains("External"));
        let attr =
            p.db.edit("attributes")
                .iter_mut()
                .find(|r| r.attr() == third)
                .unwrap();
        attr.set("REMOVED_BRANCH_ID", "7");
        assert_eq!(unknown_types(&p.db).len(), 1);
    }

    #[test]
    fn decimal_copy_targets_only_atoms_and_respects_the_parser_limits() {
        let lib = Library::default();
        let protect = |text: &str| Expression::protect_decimals(text, &lib);
        for (src, expected, count) in [
            (
                " \t= - .25 ^ 2 + 3.  ",
                " \t= - N('.25';'.') ^ 2 + N('3.';'.')  ",
                2,
            ),
            (
                "=A1 + E2A3 * .002 + A4A5 - 1,20",
                "=A1 + E2A3 * N('.002';'.') + A4A5 - N('1.20';'.')",
                2,
            ),
            (
                r#""🍋 4.2 \#{8.25} / #{ .03 + '1,2' }""#,
                r#""🍋 4.2 \#{8.25} / #{ N('.03';'.') + '1,2' }""#,
                1,
            ),
            ("0.1+N('0.2';'.')", "N('0.1';'.')+N('0.2';'.')", 1),
        ] {
            let (result, n) = protect(src).unwrap().unwrap();
            assert_eq!(result, expected);
            assert_eq!(n, count);
            assert!(protect(&result).unwrap().is_none());
        }
        for text in [
            "'#{3.5}'",
            "'Цена 1,28'",
            "N('1.25';'.')",
            "A12+E1A3",
            r#""Уже #{N('2.25';'.')}""#,
        ] {
            assert!(protect(text).unwrap().is_none());
        }
        let large = format!("'{}'+1.5", "x".repeat(16 * 1024 - 7));
        assert!(Expression::parse(&large).is_ok());
        assert!(protect(&large).is_err());
        let points = (0..172).map(|_| "#{1.25}").collect::<String>();
        let too_many = format!("\"{points}\"");
        assert!(Expression::parse(&too_many).is_ok());
        assert!(protect(&too_many).is_err());
    }

    #[test]
    fn decimal_copy_refuses_branch_history_and_unsupported_or_malformed_rules_atomically() {
        use crate::formula::Target;
        let mut p = Project::empty();
        let q = p.add_catalog("Заказы").unwrap();
        let a = p.add_column(q, "Стоимость", "Double", -1).unwrap();
        for title in ["Первая", "Вторая"] {
            let element = p.add_item(q, -1, title).unwrap();
            p.set_formula(
                Target::Cell {
                    element,
                    attribute: a,
                },
                "1.25",
                true,
            )
            .unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        for (key, bad) in [
            ("VALUE_BRANCH_ID", "7"),
            ("FORMULA", "Неизвестная(4.5)"),
            ("FORMULA", "1.2.3"),
        ] {
            let mut damaged = p.clone();
            damaged.db.edit("formulas")[1].set(key, bad);
            let report = damaged.ramus_review().unwrap();
            assert_eq!(
                (report.decimals.rules, report.decimals.unchecked_rules),
                (1, 1)
            );
            assert!(report.summary().contains("недоступна"));
            let out = dir.path().join("Запрещено.rsf");
            assert!(damaged.write_ramus_decimal_copy(&out).is_err());
            assert!(!out.exists());
            assert_eq!(damaged.db.rows("formulas")[0].get("FORMULA"), "1.25");
            assert_eq!(damaged.db.rows("formulas")[1].get(key), bad);
        }
    }

    fn legacy() -> Project {
        let p = Project::new("Секретное название", Notation::Idef0);
        let mut db = p.to_database().unwrap();
        db.ramus202().unwrap();
        p.initial_tab(&mut db).unwrap();
        let mut db = Database::decode(&db.encode().unwrap()).unwrap();
        let count = requirements(&db).unwrap().len();
        let original = db.metadata.insert("Plugin_1".into(), WAY.into()).unwrap();
        db.metadata.insert(format!("Plugin_{count}"), original);
        db.metadata
            .insert("PluginCount".into(), (count + 1).to_string());
        db.metadata
            .insert("Особое поле".into(), "Текст & ещё".into());
        let meta = String::from_utf8(properties_xml(&db.metadata))
            .unwrap()
            .replace(
                "<properties>",
                "<properties>\n<comment>Старое пояснение</comment>",
            );
        db.streams.insert(MANIFEST.into(), meta.into_bytes().into());
        for (i, (key, path)) in EMPTY_TABLES.iter().enumerate() {
            let name = format!("ramus_attribute_{key}");
            let class = if i == 0 {
                "com.dsoft.ds.pb.DocPersistent"
            } else {
                "com.dsoft.ds.pb.DocPreferencesPersistent"
            };
            db.edit("persistents").push(row!{"PERSISTENT_ID":2000+i,"TABLE_NAME":name,"TABLE_TYPE":0,"CLASS_NAME":class,"PLUGIN_NAME":"Doc","TYPE_NAME":"Way","PERSISTENT_EXISTS":"TRUE"});
            let xml = r#"<table><fields><field id="0" name="ELEMENT_ID" type="BIGINT"/></fields><data/></table>"#;
            db.streams.insert((*path).into(), xml.as_bytes().into());
        }
        db.put_file("other/document.bin", vec![2, 0, 9]).unwrap();
        Project::from_rsf(&db.encode().unwrap()).unwrap()
    }

    #[test]
    fn only_manifest_changes_and_subsequent_numbering_and_comment_survive() {
        let p = legacy();
        let before = p.rsf().unwrap();
        let review = p.ramus_review().unwrap();
        assert!(review.unused_doc_way && review.can_export());
        assert!(!review.summary().contains("Секретное"));
        let names = requirements(&p.db)
            .unwrap()
            .into_iter()
            .filter(|&n| n != WAY)
            .collect::<Vec<_>>();
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("Для коллег.RSF");
        p.write_ramus_copy(&out).unwrap();
        let copy = Project::open(&out).unwrap();
        assert_eq!(names, requirements(&copy.db).unwrap());
        assert_eq!(before, p.rsf().unwrap());
        assert!(p.compare(&copy).unwrap().changes.is_empty());
        assert_eq!(p.db.streams.len(), copy.db.streams.len());
        for (path, bytes) in &p.db.streams {
            if path != MANIFEST {
                assert_eq!(copy.db.file(path), Some(bytes.as_ref()), "{path}");
            }
        }
        let xml = std::str::from_utf8(copy.db.file(MANIFEST).unwrap()).unwrap();
        assert!(xml.contains("<comment>Старое пояснение</comment>"));
        assert!(!xml.contains(WAY));
        assert_eq!(copy.db.metadata["Особое поле"], "Текст & ещё");
        assert!(p.write_ramus_copy(&out).is_err());
    }

    #[test]
    fn legacy_table_with_data_unknown_child_or_unrecognized_file_is_never_detached() {
        let mut p = legacy();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("не создавать.rsf");
        let assert_blocked = |p: &Project| {
            let review = p.ramus_review().unwrap();
            assert!(!review.can_export() && !review.unused_doc_way);
            assert_eq!(review.missing, [WAY]);
            assert!(p.write_ramus_copy(&path).is_err());
            assert!(!path.exists());
        };
        for &(key, file) in &EMPTY_TABLES {
            let mut active = p.clone();
            active.db.edit(key).push(row! {"ELEMENT_ID":17});
            assert_blocked(&active);
            let mut raw = p.clone();
            let xml = std::str::from_utf8(p.db.file(file).unwrap())
                .unwrap()
                .replace("<data/>", "<data><opaque/></data>");
            raw.db.streams.insert(file.into(), xml.into_bytes().into());
            assert_blocked(&raw);
            raw.db.streams.remove(file);
            assert_blocked(&raw);
        }
        let mut field = p.clone();
        field.db.edit("attributes")[0].set("ATTRIBUTE_TYPE_PLUGIN_NAME", "Doc");
        assert_blocked(&field);
        let mut schema = p.clone();
        schema
            .db
            .edit("persistents")
            .retain(|r| r.get("TYPE_NAME") != "Way");
        assert_blocked(&schema);
        p.db.put_file("elements/123/7/Doc/rules.xml", vec![71])
            .unwrap();
        assert_blocked(&p);
    }

    #[test]
    fn extra_dependency_and_invalid_lists_are_not_silently_removed() {
        let mut p = legacy();
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("Копия.rsf");
        p.db.metadata
            .insert("Plugin_0".into(), "CustomSuite".into());
        assert_eq!(p.ramus_review().unwrap().missing, ["CustomSuite"]);
        assert!(p.write_ramus_copy(&dest).is_err());
        assert!(!dest.exists());
        p.db.metadata.insert("Plugin_0".into(), WAY.into());
        assert!(p.ramus_review().is_err());
        p.db.metadata
            .insert("PluginCount".into(), usize::MAX.to_string());
        assert!(p.ramus_review().is_err());
        let mut p = legacy();
        let xml = std::str::from_utf8(p.db.file(MANIFEST).unwrap())
            .unwrap()
            .replace(
                "</properties>",
                r#"<entry key="Plugin_1">Attribute.Doc.Way</entry></properties>"#,
            );
        p.db.streams
            .insert(MANIFEST.into(), xml.into_bytes().into());
        assert!(p.write_ramus_copy(&dest).is_err());
        assert!(!dest.exists());
    }

    #[test]
    fn ordinary_copy_preserves_pending_changes_cannot_destroy_existing_file() {
        let p = Project::new("Основная модель", Notation::Dfd);
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("Копия.rsf");
        p.write_ramus_copy(&out).unwrap();
        let data = fs::read(&out).unwrap();
        assert_eq!(data, p.desktop_rsf().unwrap());
        assert!(!p.ramus_review().unwrap().unused_doc_way);
        let other = Project::new("Другой файл", Notation::Idef0);
        assert!(other.write_ramus_copy(&out).is_err());
        assert_eq!(fs::read(&out).unwrap(), data);
        assert!(p.write_ramus_copy(&dir.path().join("Проект.zip")).is_err());
    }
}
