use super::{
    Y,
    codec::Decoder,
    ids::numeric,
    yaml::{list, parse, text},
};
use crate::{
    Database, Id, Project,
    storage::{BASE, MAX_BYTES, MAX_ENTRIES, safe_path},
};
use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

pub(super) struct Source {
    root: PathBuf,
    remaining: u64,
    count: usize,
    files: Option<super::Snapshot>,
}

pub(super) fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Reject directory junctions too.
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}
impl Source {
    pub(super) fn new(root: PathBuf, tracked: bool) -> Self {
        Self {
            root,
            remaining: MAX_BYTES,
            count: 0,
            files: tracked.then(super::Snapshot::new),
        }
    }
    pub(super) fn checked(&self, name: &str, dir: bool) -> Result<Option<PathBuf>> {
        ensure!(safe_path(name), "Недопустимый путь «{name}»");
        let mut path = self.root.clone();
        let mut parts = name.split('/').peekable();
        while let Some(part) = parts.next() {
            path.push(part);
            let meta = match fs::symlink_metadata(&path) {
                Ok(meta) => meta,
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(e.into()),
            };
            ensure!(!linked(&meta), "Ссылка в пути {name}");
            let ok = if dir || parts.peek().is_some() {
                meta.is_dir()
            } else {
                meta.is_file()
            };
            ensure!(ok, "Неверный тип файла {name}");
        }
        let final_path = path.canonicalize()?;
        ensure!(
            final_path.starts_with(&self.root),
            "Файл за пределами проекта"
        );
        Ok(Some(final_path))
    }
    pub(super) fn read(&mut self, name: &str) -> Result<Vec<u8>> {
        let path = self
            .checked(name, false)?
            .with_context(|| format!("Файл {name} не найден"))?;
        self.count += 1;
        ensure!(self.count <= MAX_ENTRIES, "Слишком много файлов в проекте");
        let mut buf = Vec::new();
        fs::File::open(&path)?
            .take(self.remaining + 1)
            .read_to_end(&mut buf)?;
        self.remaining = self
            .remaining
            .checked_sub(buf.len() as u64)
            .context("Слишком большой объём данных проекта")?;
        if let Some(files) = &mut self.files {
            files.insert(name.to_string(), super::digest(&buf));
        }
        Ok(buf)
    }
    fn document(&mut self, name: &str) -> Result<Y> {
        parse(&self.read(name)?).with_context(|| format!("Ошибка в {name}"))
    }
    fn qualifiers(&mut self) -> Result<BTreeMap<Id, Y>> {
        let mut results = BTreeMap::new();
        let dir = self
            .checked("qualifiers", true)?
            .context("Нет каталога qualifiers")?;
        for entry in fs::read_dir(dir)? {
            let filename = entry?
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("Имя файла не в UTF-8"))?;
            if !filename.ends_with(".yaml") {
                continue;
            }
            let doc = self.document(&format!("qualifiers/{filename}"))?;
            let id = read_id("qualifier", &doc)?;
            ensure!(
                results.insert(id, doc).is_none(),
                "Повторяется классификатор {id}"
            );
        }
        Ok(results)
    }
}

fn read_id(kind: &str, doc: &Y) -> Result<Id> {
    let id = numeric(kind, text(doc, "id")?)?;
    ensure!(id < i64::MAX - 1_000_000, "Недопустимый идентификатор {id}");
    Ok(id)
}
fn flag(doc: &Y, key: &str) -> Result<&'static str> {
    match doc.get(key) {
        None | Some(Y::Bool(false)) => Ok("FALSE"),
        Some(Y::Bool(true)) => Ok("TRUE"),
        _ => bail!("Ожидалось логическое значение «{key}»"),
    }
}
fn manifest(doc: &Y, db: &mut Database) -> Result<()> {
    for (field, key, default) in [
        ("ApplicationName", "application", "Ramus"),
        ("ApplicationVersion", "application-version", "2.0.2"),
        ("FileOpenMinimumVersion", "minimum-version", "2.0"),
    ] {
        db.metadata.insert(
            field.into(),
            doc[key].as_str().unwrap_or(default).to_owned(),
        );
    }
    let plugins = list(doc, "plugins")?;
    db.metadata
        .insert("PluginCount".into(), plugins.len().to_string());
    for (n, item) in plugins.iter().enumerate() {
        db.metadata.insert(
            format!("Plugin_{n}"),
            item.as_str().context("Нет названия модуля")?.into(),
        );
    }
    if let Some(seq) = doc.get("sequences") {
        for (k, v) in seq.as_mapping().context("Ожидалась карта sequences")? {
            let id = v.as_i64().context("Неверное значение счётчика")?;
            ensure!(
                (0..i64::MAX - 1_000_000).contains(&id),
                "Счётчик за пределами диапазона"
            );
            db.sequences.insert(
                k.as_str().context("Нет названия счётчика")?.to_owned(),
                id.to_string(),
            );
        }
    }
    Ok(())
}

#[derive(Default)]
struct Reader {
    db: Database,
    refs: BTreeMap<String, Id>,
    items: BTreeSet<Id>,
    decoder: Decoder,
}
impl Reader {
    fn resolve(&self, key: &str) -> Result<Id> {
        self.refs
            .get(key)
            .copied()
            .with_context(|| format!("Неизвестный атрибут «{key}»"))
    }
    fn attributes(&mut self, doc: &Y) -> Result<()> {
        let mut ids = BTreeSet::new();
        for row in list(doc, "attributes")? {
            let id = read_id("attribute", row)?;
            let key = text(row, "ref")?;
            ensure!(
                ids.insert(id) && self.refs.insert(key.to_owned(), id).is_none(),
                "Повторяется атрибут «{key}»"
            );
            let (plugin, ty) = text(row, "type")?
                .split_once('.')
                .context("Тип должен содержать имя модуля")?;
            ensure!(
                !plugin.is_empty() && !ty.is_empty(),
                "Отсутствует модуль или тип"
            );
            self.db.push("attributes",row!{"ATTRIBUTE_ID":id,"ATTRIBUTE_NAME":text(row,"name")?,
                "ATTRIBUTE_TYPE_PLUGIN_NAME":plugin,"ATTRIBUTE_TYPE_NAME":ty,
                "ATTRIBUTE_TYPE_COMPARABLE":flag(row,"comparable")?,"ATTRIBUTE_SYSTEM":flag(row,"system")?});
            if let Some(value) = row.get("properties") {
                self.decoder
                    .apply(&mut self.db, -1, id, value)
                    .with_context(|| format!("Свойства «{key}»"))?;
            }
        }
        Ok(())
    }
    fn qualifier(&mut self, id: Id, doc: &Y) -> Result<()> {
        let name = text(doc, "name")?;
        let title = doc
            .get("name-attribute")
            .map(|v| self.resolve(v.as_str().context("Неверная ссылка на название")?))
            .transpose()?
            .unwrap_or(-1);
        self.db.push("qualifiers",row!{"QUALIFIER_ID":id,"QUALIFIER_NAME":name,"QUALIFIER_SYSTEM":flag(doc,"system")?,"ATTRIBUTE_FOR_NAME":title});
        for (system, key) in [(false, "attributes"), (true, "system-attributes")] {
            for attr in list(doc, key)? {
                self.db.associate(
                    id,
                    self.resolve(attr.as_str().context("Нет ключа атрибута")?)?,
                    system,
                );
            }
        }
        for item in list(doc, "elements")? {
            let eid = read_id("element", item)?;
            ensure!(self.items.insert(eid), "Повторяется элемент {eid}");
            self.db.push("elements",row!{"ELEMENT_ID":eid,"QUALIFIER_ID":id,"ELEMENT_NAME":item["name"].as_str().unwrap_or_default()});
            if let Some(map) = item.get("values") {
                for (key, value) in map.as_mapping().context("Ожидалась карта атрибутов")?
                {
                    let key = key.as_str().context("Нет ключа атрибута")?;
                    let aid = self.resolve(key)?;
                    self.decoder
                        .apply(&mut self.db, eid, aid, value)
                        .with_context(|| format!("«{name}», элемент {eid}, атрибут «{key}»"))?;
                }
            }
        }
        Ok(())
    }
    fn streams(&mut self, src: &mut Source, filename: &str) -> Result<()> {
        if src.checked(filename, false)?.is_none() {
            return Ok(());
        }
        let doc = src.document(filename)?;
        for key in ["properties", "attachments", "other", "streams"] {
            for row in list(&doc, key)? {
                let path = match key {
                    "properties" => format!("properties/{}", text(row, "path")?),
                    "attachments" => {
                        let element = numeric("element", text(row, "element")?)?;
                        ensure!(
                            self.items.contains(&element),
                            "Вложение неизвестного элемента {element}"
                        );
                        let attr = self.resolve(text(row, "attribute")?)?;
                        format!("elements/{element}/{attr}/{}", text(row, "name")?)
                    }
                    _ => text(row, "path")?.trim_start_matches('/').to_owned(),
                };
                ensure!(self.db.file(&path).is_none(), "Повторяется поток «{path}»");
                self.db.put_file(&path, src.read(text(row, "file")?)?)?;
            }
        }
        Ok(())
    }
}

impl Project {
    /// Accept either the directory itself or its project.ramus manifest.
    pub fn open_directory(path: &Path) -> Result<Self> {
        Ok(Self::read_directory(path, false)?.0)
    }
    pub(super) fn read_directory(
        path: &Path,
        tracked: bool,
    ) -> Result<(Self, PathBuf, super::Snapshot)> {
        let dir = if path.is_dir() {
            path
        } else {
            ensure!(
                path.file_name().is_some_and(|s| s == "project.ramus"),
                "Выберите project.ramus"
            );
            path.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."))
        };
        let mut src = Source::new(dir.canonicalize()?, tracked);
        let mut db = BASE.clone();
        db.streams.clear();
        db.sequences.clear();
        db.metadata.clear();
        for name in db.table_names().map(str::to_owned).collect::<Vec<_>>() {
            if !matches!(name.as_str(), "persistents" | "persistent_fields") {
                db.edit(&name).clear();
            }
        }
        manifest(&src.document("project.ramus")?, &mut db)?;
        let mut reader = Reader {
            db,
            ..Default::default()
        };
        reader.attributes(&src.document("attributes.yaml")?)?;
        for (id, doc) in src.qualifiers()? {
            reader.qualifier(id, &doc)?;
        }
        reader.streams(&mut src, "streams.yaml")?;
        reader.streams(&mut src, ".local/streams.yaml")?;
        Ok((
            Self::from_database(reader.db)?,
            src.root,
            src.files.unwrap_or_default(),
        ))
    }
}
