//! Import a *text snapshot* of the standard Ramus 2.0.2 schema from H2.
//! Never open live database files or run SQL. The table inventory and
//! column types come from the bundled schema, not paths in the dump.
//! FileIEngineImpl writes streams separately. ServerIEngineImpl puts
//! those bytes into binary_data. In either case all names must match.
mod access;
mod sql;
pub use access::{AccessReview, Plan as AccessPlan, SourceGroup};

use crate::{
    Database, Project,
    storage::{self, BASE, MAX_BYTES, MAX_ENTRIES, escape},
};
use anyhow::{Context, Result, bail, ensure};
use chrono::FixedOffset;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    io::{Cursor, Read},
    path::Path,
    sync::Arc,
};

use sql::{Dump, Table};

// Ordered by MemoryDatabase.getPluginProperty("Core", "PluginFactory").
// FileIEngineImpl.getPluginNames filters the attribute plugins by the
// types present in this particular project, then applies isCriticatToOpenFile.
const CRITICAL: &[&str] = &[
    "Attribute.Core.Hierarchical",
    "Core",
    "Attribute.Core.Icon",
    "Attribute.Eval.Function",
    "Attribute.Core.Text",
    "Attribute.Core.Double",
    "Attribute.Core.Long",
    "Attribute.Core.Date",
    "Attribute.Core.Boolean",
    "Attribute.Core.OtherElement",
    "Attribute.Core.ElementList",
    "Attribute.Core.Variant",
    "Attribute.Core.File",
    "Attribute.Core.HTMLText",
    "Attribute.Core.Table",
    "Attribute.Core.Currency",
    "Attribute.Core.Price",
    "Autochange",
    "Eval",
    "Chart",
    "Attribute.Chart.Link",
    "Attribute.Chart.TableChart",
    "Attribute.IDEF0.FRectangle",
    "Attribute.IDEF0.Status",
    "Attribute.IDEF0.Font",
    "Attribute.IDEF0.OunerId",
    "Attribute.IDEF0.Type",
    "Attribute.IDEF0.VisualData",
    "Attribute.IDEF0.Color",
    "Attribute.IDEF0.AnyToAny",
    "Attribute.IDEF0.Sector",
    "Attribute.IDEF0.SectorBorder",
    "Attribute.IDEF0.ProjectPreferences",
    "Attribute.IDEF0.DecompositionType",
    "Attribute.IDEF0.SectorPoint",
    "Attribute.IDEF0.SectorProperties",
    "Attribute.IDEF0.DFDSName",
    "Attribute.IDEF0.TextLabel",
    "IDEF0",
];

fn required_modules(dump: &Dump) -> Result<Vec<&'static str>> {
    let attributes = dump.table("ramus_attributes")?;
    let plugin = attributes.index("ATTRIBUTE_TYPE_PLUGIN_NAME")?;
    let kind = attributes.index("ATTRIBUTE_TYPE_NAME")?;
    let mut used = BTreeSet::new();
    for row in &attributes.rows {
        let plugin = row[plugin]
            .as_deref()
            .context("Нет модуля атрибута")?
            .trim();
        let kind = row[kind].as_deref().context("Нет типа атрибута")?.trim();
        ensure!(
            plugin.len() <= 1024 && kind.len() <= 1024,
            "Слишком длинное имя модуля или типа"
        );
        used.insert(format!("Attribute.{plugin}.{kind}"));
    }
    Ok(CRITICAL
        .iter()
        .copied()
        .filter(|name| !name.starts_with("Attribute.") || used.contains(*name))
        .collect())
}

#[derive(serde::Serialize, Debug)]
pub struct Review {
    pub tables: usize,
    pub records: usize,
    pub files: usize,
    pub file_bytes: usize,
    pub models: usize,
    pub sheets: usize,
    pub blocks: usize,
    pub arrows: usize,
    pub reports: usize,
    pub utc_offset: String,
    pub personal_files: usize,
    pub access: Option<AccessReview>,
}
impl Review {
    pub fn summary(&self) -> String {
        let mut text = format!(
            "Моделей {} · листов {} · блоков {} · стрелок {} · отчётов {}\nТаблиц {} · записей {} · файлов {} · байт {} · UTC{}",
            self.models,
            self.sheets,
            self.blocks,
            self.arrows,
            self.reports,
            self.tables,
            self.records,
            self.files,
            self.file_bytes,
            self.utc_offset
        );
        if let Some(a) = &self.access {
            write!(text,"\nПрофилей без доступа {} · групп с правами {} · администраторов Ramus {}\nГрупп без применимых прав {} · пропущено назначений {}",a.profiles,a.groups,a.administrators,a.without_scope,a.skipped_grants).unwrap();
        }
        if self.personal_files > 0 {
            write!(
                text,
                "\nЛичных файлов {} · остаются только в локальном RSF",
                self.personal_files
            )
            .unwrap();
        }
        text
    }
}
pub struct Snapshot {
    pub review: Review,
    data: Vec<u8>,
    plan: Option<access::Plan>,
}
impl Snapshot {
    /// Visible only when the caller explicitly requests a named access review.
    pub fn access_plan(&self) -> Option<&AccessPlan> {
        self.plan.as_ref()
    }
    pub fn bytes(&self) -> &[u8] {
        &self.data
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        ensure!(
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("rsf")),
            "Для новой копии укажите расширение .rsf"
        );
        storage::write_new(path, &self.data)
    }
}

fn timezone(value: &str) -> Result<FixedOffset> {
    if matches!(value, "UTC" | "Z") {
        return Ok(FixedOffset::east_opt(0).unwrap());
    }
    let bytes = value.as_bytes();
    ensure!(
        bytes.len() == 6
            && matches!(bytes[0], b'+' | b'-')
            && bytes[3] == b':'
            && bytes[1..3]
                .iter()
                .chain(&bytes[4..])
                .all(u8::is_ascii_digit),
        "Укажите часовой пояс выгрузки в виде +03:00 или UTC"
    );
    let h = value[1..3].parse::<i32>()?;
    let m = value[4..].parse::<i32>()?;
    ensure!(m < 60 && h * 60 + m <= 14 * 60, "Неверное смещение от UTC");
    let sign = if bytes[0] == b'-' { -1 } else { 1 };
    FixedOffset::east_opt(sign * (h * 3600 + m * 60)).context("Неверное смещение от UTC")
}

fn file_key(s: &str) -> Result<&str> {
    let s = s.strip_prefix('/').unwrap_or(s);
    ensure!(
        storage::safe_path(s) && !s.starts_with("data/") && !s.starts_with("branches/"),
        "Некорректное имя файла проекта или поток другой ветки"
    );
    Ok(s)
}
type Files = BTreeMap<String, Arc<[u8]>>;
fn zip_files(bytes: &[u8], expected: &BTreeSet<String>) -> Result<Files> {
    ensure!(
        bytes.len() as u64 <= MAX_BYTES,
        "Архив с файлами слишком большой"
    );
    let mut zip =
        zip::ZipArchive::new(Cursor::new(bytes)).context("Ожидается ZIP с файлами проекта")?;
    ensure!(zip.len() <= MAX_ENTRIES, "В ZIP слишком много файлов");
    let mut files = Files::new();
    let mut left = MAX_BYTES;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        ensure!(
            !f.is_symlink() && !f.name().starts_with('/'),
            "Недопустимый путь в ZIP"
        );
        if f.is_dir() {
            continue;
        }
        let key = file_key(f.name())?.to_owned();
        ensure!(
            expected.contains(&key) && !files.contains_key(&key),
            "Лишнее или повторное вложение в ZIP"
        );
        ensure!(f.size() <= left, "Превышен размер вложений");
        let mut body = vec![];
        (&mut f).take(left + 1).read_to_end(&mut body)?;
        ensure!(body.len() as u64 == f.size(), "Неверный размер вложения");
        left -= f.size();
        files.insert(key, body.into());
    }
    Ok(files)
}

impl Table {
    fn index(&self, name: &str) -> Result<usize> {
        self.columns
            .iter()
            .position(|c| c.name == name)
            .with_context(|| format!("Нет поля {name}"))
    }
    fn check(&self, path: &str) -> Result<()> {
        let schema = BASE
            .streams
            .get(path)
            .context("Нет описания в схеме Ramus")?;
        let doc = roxmltree::Document::parse(std::str::from_utf8(schema)?)?;
        let mut fields = doc
            .descendants()
            .filter(|n| n.has_tag_name("field"))
            .map(|n| {
                (
                    n.attribute("name").unwrap_or(""),
                    n.attribute("type").unwrap_or(""),
                )
            })
            .collect::<Vec<_>>();
        if path == "data/Core/attribute_element_lists.xml" && self.columns.len() == fields.len() + 1
        {
            fields.push(("REMOVED_BRANCH_ID", "BIGINT"));
        }
        ensure!(
            self.columns.len() == fields.len()
                && self
                    .columns
                    .iter()
                    .zip(fields)
                    .all(|(c, (name, kind))| c.name == name && c.kind == kind),
            "Порядок, типы или набор полей отличаются от стандартных в {path}"
        );
        for (i, c) in self.columns.iter().enumerate() {
            let allowed = match c.name.as_str() {
                "BRANCH_ID" | "CREATED_BRANCH_ID" | "VALUE_BRANCH_ID" => Some("0"),
                "REMOVED_BRANCH_ID" => Some("2147483647"),
                _ => None,
            };
            if let Some(ok) = allowed {
                ensure!(
                    self.rows
                        .iter()
                        .all(|r| r[i].as_deref().is_none_or(|v| v == ok)),
                    "В {path} есть данные разных веток. Выгрузите нужную версию в RSF через Ramus."
                );
            }
        }
        Ok(())
    }
    fn xml(&self, name: &str, left: &mut usize) -> Result<Vec<u8>> {
        let mut out = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><table generate-from-table="{name}" prefix="ramus_"><fields>"#
        );
        for (i, c) in self.columns.iter().enumerate() {
            write!(
                out,
                r#"<field id="{i}" name="{}" type="{}"/>"#,
                c.name, c.kind
            )?;
        }
        out.push_str("</fields><data>");
        // FileIEngineImpl.saveBranches omits branch zero. Ramus creates it
        // locally when loading the project into a fresh database.
        if name != "branches" {
            for row in &self.rows {
                out.push_str("<row>");
                for (i, v) in row.iter().enumerate() {
                    if let Some(raw) = v {
                        ensure!(raw.len() <= *left, "Слишком большое поле H2");
                        write!(out, r#"<f id="{i}">{}</f>"#, escape(raw))?;
                        ensure!(out.len() <= *left, "Слишком большой объём XML");
                    }
                }
                out.push_str("</row>");
            }
        }
        out.push_str("</data></table>");
        *left = left
            .checked_sub(out.len())
            .context("Превышен максимальный объём RSF")?;
        Ok(out.into_bytes())
    }
    fn binary_files(&self, expected: &BTreeSet<String>) -> Result<Files> {
        let name = self.index("NAME")?;
        let data = self.index("DATA")?;
        ensure!(
            self.columns[data].kind == "VARBINARY",
            "Нужны двоичные потоки H2"
        );
        let mut files = Files::new();
        for row in &self.rows {
            for c in ["CREATED_BRANCH_ID", "REMOVED_BRANCH_ID"] {
                if let Ok(i) = self.index(c)
                    && let Some(n) = &row[i]
                {
                    let ok = if c == "CREATED_BRANCH_ID" {
                        "0"
                    } else {
                        "2147483647"
                    };
                    ensure!(n == ok, "В таблице вложений есть несколько версий");
                }
            }
            let key = file_key(row[name].as_deref().context("Нет имени вложения")?)?;
            let bytes =
                crate::legacy::decode_hex(row[data].as_deref().context("Нет данных вложения")?)?;
            ensure!(
                expected.contains(key) && files.insert(key.to_owned(), bytes.into()).is_none(),
                "Лишний или повторный файл в binary_data"
            );
        }
        Ok(files)
    }
}

impl Dump {
    fn table(&self, key: &str) -> Result<&Table> {
        self.tables
            .get(key)
            .with_context(|| format!("В выгрузке H2 нет таблицы {key}"))
    }
    fn streams(&self, source: Option<&[u8]>) -> Result<Files> {
        let streams = self.table("ramus_streams")?;
        let col = streams.index("STREAM_ID")?;
        let mut expected = BTreeSet::new();
        for row in &streams.rows {
            let key = file_key(row[col].as_deref().context("Пропущено имя потока")?)?;
            ensure!(expected.insert(key.to_owned()), "Повторяется имя потока");
        }
        ensure!(expected.len() <= MAX_ENTRIES, "Слишком много потоков");
        let files = if let Some(binary) = self.tables.get("binary_data") {
            ensure!(
                source.is_none(),
                "Выгрузка уже содержит binary_data. Отдельный ZIP не нужен."
            );
            binary.binary_files(&expected)?
        } else if let Some(bytes) = source {
            zip_files(bytes, &expected)?
        } else {
            ensure!(
                expected.is_empty(),
                "Отдельно нужны вложения и потоки проекта в ZIP · файлов {}",
                expected.len()
            );
            Files::new()
        };
        ensure!(
            files.len() == expected.len(),
            "В архиве отсутствуют вложения · найдено {} из {}",
            files.len(),
            expected.len()
        );
        Ok(files)
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.sequences.len() == 2,
            "Не найдены оба счётчика геометрии"
        );
        let paths = BASE
            .tables
            .values()
            .map(|t| t.path.as_str())
            .collect::<BTreeSet<_>>();
        let mut required = BTreeSet::new();
        for path in &paths {
            let name = table_name(path)?;
            let id = format!("ramus_{name}");
            let t = self.table(&id)?;
            t.check(path)?;
            if name == "branches" {
                ensure!(t.rows.len() <= 1, "Нужна выгрузка без параллельных веток");
            }
            if name.starts_with("attribute_") {
                required.insert(*path);
            }
        }
        ensure!(
            self.tables.len() == paths.len() + usize::from(self.tables.contains_key("binary_data")),
            "В выгрузке есть неизвестные таблицы. Используйте экспорт RSF в Ramus."
        );
        let links = self.table("ramus_persistents")?;
        let name = links.index("TABLE_NAME")?;
        let plugin = links.index("PLUGIN_NAME")?;
        for row in &links.rows {
            let plugin = row[plugin].as_deref().context("Нет имени модуля")?.trim();
            let name = row[name]
                .as_deref()
                .context("Нет имени таблицы")?
                .trim()
                .strip_prefix("ramus_")
                .context("Неизвестный префикс таблицы")?;
            ensure!(
                required.remove(format!("data/{plugin}/{name}.xml").as_str()),
                "Имя или модуль таблицы отсутствует в стандартном составе Ramus"
            );
        }
        ensure!(
            required.is_empty(),
            "В каталоге H2 нет описания таблицы модуля"
        );
        Ok(())
    }
}

fn table_name(path: &str) -> Result<&str> {
    path.rsplit('/')
        .next()
        .and_then(|s| s.strip_suffix(".xml"))
        .context("Ошибка встроенной схемы")
}

pub fn convert(sql: &str, files: Option<&[u8]>, utc_offset: &str) -> Result<Snapshot> {
    let offset = timezone(utc_offset)?;
    let mut dump = sql::read(sql, offset)?;
    let access = access::Source::take(&mut dump)?;
    dump.validate()?;
    let modules = required_modules(&dump)?;
    let streams = dump.streams(files)?;
    let files = streams.len();
    let personal_files = streams
        .keys()
        .filter(|path| path.starts_with("user/"))
        .count();
    let file_bytes = streams.values().map(|bytes| bytes.len()).sum::<usize>();
    let mut db = Database {
        streams,
        sequences: dump.sequences,
        ..Default::default()
    };
    db.metadata.insert("ApplicationName".into(), "Ramus".into());
    db.metadata
        .insert("ApplicationVersion".into(), "2.0.2".into());
    db.metadata
        .insert("FileOpenMinimumVersion".into(), "2.0".into());
    db.metadata
        .insert("PluginCount".into(), modules.len().to_string());
    for (i, name) in modules.iter().enumerate() {
        db.metadata.insert(format!("Plugin_{i}"), (*name).into());
    }
    let mut left = (MAX_BYTES as usize)
        .checked_sub(file_bytes)
        .context("Слишком много вложений")?;
    let mut records = 0;
    for schema in BASE.tables.values() {
        let name = table_name(&schema.path)?;
        let t = dump
            .tables
            .remove(&format!("ramus_{name}"))
            .context("Отсутствует таблица H2")?;
        if name != "branches" {
            records += t.rows.len();
        }
        db.streams
            .insert(schema.path.clone(), t.xml(name, &mut left)?.into());
    }
    let data = db.encode()?;
    let reopened = Project::from_rsf(&data)?;
    let review = reopened.ramus_review()?;
    let (plan, access) = match access {
        Some(server) => {
            let (plan, summary) = server.map(&reopened)?;
            (Some(plan), Some(summary))
        }
        None => (None, None),
    };
    Ok(Snapshot {
        data,
        plan,
        review: Review {
            tables: reopened.db.table_names().count(),
            records,
            files,
            file_bytes,
            models: review.models,
            sheets: review.sheets,
            blocks: review.blocks,
            arrows: review.arrows,
            reports: review.reports,
            utc_offset: offset.to_string(),
            personal_files,
            access,
        },
    })
}

pub fn load(sql: &Path, files: Option<&Path>, utc_offset: &str) -> Result<Snapshot> {
    ensure!(
        sql.is_file() && files.is_none_or(Path::is_file),
        "Выберите обычные файлы для переноса"
    );
    let data = zeroize::Zeroizing::new(storage::read_file(sql)?);
    let text =
        std::str::from_utf8(&data).context("Ожидается текстовый файл выгрузки H2 в UTF-8")?;
    let archive = files.map(storage::read_file).transpose()?;
    convert(text, archive.as_deref(), utc_offset)
}

#[cfg(test)]
mod tests;
