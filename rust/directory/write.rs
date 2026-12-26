use super::{
    Mapping, Y,
    codec::{self, Encoder},
    ids::{slug, token},
    yaml::{document, emit, put},
};
use crate::{Database, Id, Project, Row, storage::safe_path};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

fn segment(s: &str) -> String {
    let value = s
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect::<String>();
    if matches!(value.as_str(), "" | "." | "..") {
        "unnamed".into()
    } else {
        value
    }
}
fn safe(s: &str) -> String {
    s.split('/')
        .filter(|s| !s.is_empty())
        .map(segment)
        .collect::<Vec<_>>()
        .join("/")
}
fn sorted(rows: &[Row], key: fn(&Row) -> Id) -> Vec<&Row> {
    let mut list = rows.iter().filter(|r| r.live()).collect::<Vec<_>>();
    list.sort_by_key(|r| key(r));
    list
}

struct Writer<'a> {
    root: Option<&'a Path>,
    stamps: super::Snapshot,
    db: &'a Database,
    codec: Encoder<'a>,
    attrs: BTreeMap<Id, String>,
    written: BTreeSet<String>,
}

impl<'a> Writer<'a> {
    fn new(root: Option<&'a Path>, db: &'a Database) -> Self {
        let mut counts = BTreeMap::new();
        let all = sorted(db.rows("attributes"), Row::attr);
        for attr in &all {
            *counts.entry(attr.get("ATTRIBUTE_NAME")).or_insert(0) += 1;
        }
        let attrs = all
            .iter()
            .map(|r| {
                let name = r.get("ATTRIBUTE_NAME");
                let id = r.attr();
                let key = if counts[name] == 1 && !name.is_empty() {
                    name.to_owned()
                } else {
                    format!("{name}#{}", token("attribute", id))
                };
                (id, key)
            })
            .collect();
        Self {
            root,
            stamps: Default::default(),
            db,
            attrs,
            codec: Encoder::new(db),
            written: BTreeSet::new(),
        }
    }
    fn save(&mut self, relative: &str, data: &[u8]) -> Result<()> {
        ensure!(
            safe_path(relative) && self.written.insert(relative.to_lowercase()),
            "Недопустимый или повторный путь {relative}"
        );
        if relative != ".gitignore" {
            self.stamps.insert(relative.to_owned(), super::digest(data));
        }
        let Some(root) = self.root else { return Ok(()) };
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap())?;
        let mut file =
            fs::File::create_new(&path).with_context(|| format!("Создание {}", path.display()))?;
        std::io::Write::write_all(&mut file, data)?;
        Ok(())
    }
    fn manifest(&self) -> Mapping {
        let mut doc = document();
        let meta = &self.db.metadata;
        let field =
            |name: &str, default: &str| meta.get(name).cloned().unwrap_or_else(|| default.into());
        put(&mut doc, "application", field("ApplicationName", "Ramus"));
        put(
            &mut doc,
            "application-version",
            field("ApplicationVersion", "2.0.2"),
        );
        if let Some(min) = meta.get("FileOpenMinimumVersion") {
            put(&mut doc, "minimum-version", min.clone());
        }
        let mut plugins = meta
            .iter()
            .filter(|(k, _)| k.starts_with("Plugin_"))
            .map(|(_, v)| v.clone())
            .collect::<BTreeSet<_>>();
        for row in self.db.rows("attributes").iter().filter(|r| r.live()) {
            plugins.insert(format!("Attribute.{}", codec::type_name(row)));
        }
        if !plugins.is_empty() {
            put(
                &mut doc,
                "plugins",
                Y::Sequence(plugins.into_iter().map(Y::String).collect()),
            );
        }
        let mut seq = Mapping::new();
        for (k, v) in &self.db.sequences {
            if let Ok(n) = v.parse::<i64>() {
                put(&mut seq, k, n);
            }
        }
        if !seq.is_empty() {
            put(&mut doc, "sequences", Y::Mapping(seq));
        }
        doc
    }
    fn attributes(&self) -> Result<Mapping> {
        let mut doc = document();
        let mut attrs = vec![];
        let mut seen = BTreeSet::new();
        for a in sorted(self.db.rows("attributes"), Row::attr) {
            let mut item = Mapping::new();
            let id = a.attr();
            let key = &self.attrs[&id];
            ensure!(seen.insert(key), "Атрибут с неоднозначным ключом «{key}»");
            put(&mut item, "ref", key.clone());
            put(&mut item, "id", token("attribute", id));
            put(&mut item, "name", a.get("ATTRIBUTE_NAME"));
            put(&mut item, "type", codec::type_name(a));
            if a.flag("ATTRIBUTE_TYPE_COMPARABLE") {
                put(&mut item, "comparable", true);
            }
            if a.flag("ATTRIBUTE_SYSTEM") {
                put(&mut item, "system", true);
            }
            if let Some(value) = self.codec.value(-1, id)? {
                put(&mut item, "properties", value);
            }
            attrs.push(Y::Mapping(item));
        }
        put(&mut doc, "attributes", Y::Sequence(attrs));
        Ok(doc)
    }
    fn qualifier(&self, q: &Row) -> Result<Mapping> {
        let id = q.qualifier();
        let mut doc = document();
        put(&mut doc, "id", token("qualifier", id));
        put(&mut doc, "name", q.get("QUALIFIER_NAME"));
        if q.flag("QUALIFIER_SYSTEM") {
            put(&mut doc, "system", true);
        }
        if let Some(name) = self.attrs.get(&q.id("ATTRIBUTE_FOR_NAME")) {
            put(&mut doc, "name-attribute", name.clone());
        }
        let mut all = BTreeMap::new();
        for (system, key) in [(false, "attributes"), (true, "system-attributes")] {
            let mut entries = Vec::new();
            for entry in
                self.db.rows("qualifiers_attributes").iter().filter(|r| {
                    r.qualifier() == id && r.flag("ATTRIBUTE_SYSTEM") == system && r.live()
                })
            {
                let Some(name) = self.attrs.get(&entry.attr()) else {
                    continue;
                };
                entries.push((
                    if system {
                        0
                    } else {
                        entry.id("ATTRIBUTE_POSITION")
                    },
                    name.clone(),
                ));
                all.insert(name, entry.attr());
            }
            entries.sort();
            if !entries.is_empty() || !system {
                put(
                    &mut doc,
                    key,
                    Y::Sequence(entries.into_iter().map(|(_, v)| Y::String(v)).collect()),
                );
            }
        }
        let mut elements = vec![];
        let mut rows = self.db.items(id);
        rows.sort_by_key(|e| e.element());
        for e in rows {
            let mut item = Mapping::new();
            put(&mut item, "id", token("element", e.element()));
            if !e.get("ELEMENT_NAME").is_empty() {
                put(&mut item, "name", e.get("ELEMENT_NAME"));
            }
            let mut values = Mapping::new();
            for (&name, &a) in &all {
                if let Some(value) = self.codec.value(e.element(), a)? {
                    put(&mut values, name, value);
                }
            }
            if !values.is_empty() {
                put(&mut item, "values", Y::Mapping(values));
            }
            elements.push(Y::Mapping(item));
        }
        put(&mut doc, "elements", Y::Sequence(elements));
        Ok(doc)
    }

    fn attachment(&self, name: &str) -> Option<(Mapping, String)> {
        let mut fields = name.strip_prefix("elements/")?.splitn(3, '/');
        let id = fields.next()?.parse().ok()?;
        let a = fields.next()?.parse::<Id>().ok()?;
        let part = fields.next()?;
        self.db.element(id)?;
        let attr = self.attrs.get(&a)?;
        let element = token("element", id);
        let path = format!("attachments/{element}/{}/{}", segment(attr), segment(part));
        let mut row = Mapping::new();
        put(&mut row, "element", element);
        put(&mut row, "attribute", attr.clone());
        put(&mut row, "name", part);
        Some((row, path))
    }
    fn streams(&mut self) -> Result<()> {
        let mut groups: [Vec<Y>; 4] = std::array::from_fn(|_| vec![]);
        for (name, data) in self.db.files() {
            let (mut row, file, idx) = if let Some((r, path)) = self.attachment(name) {
                (r, path, 1)
            } else {
                let mut row = Mapping::new();
                if let Some(s) = name.strip_prefix("user/") {
                    put(&mut row, "path", format!("/{name}"));
                    (row, format!(".local/user/{}", safe(s)), 3)
                } else if let Some(s) = name.strip_prefix("properties/") {
                    put(&mut row, "path", s);
                    (row, format!("properties/{}", safe(s)), 0)
                } else {
                    put(&mut row, "path", format!("/{name}"));
                    (row, format!("streams/{}", safe(name)), 2)
                }
            };
            let mut path = file.clone();
            for i in 2.. {
                if !self.written.contains(&path.to_lowercase()) {
                    break;
                }
                path = format!("{file}-{i}");
            }
            self.save(&path, data)?;
            put(&mut row, "file", path);
            groups[idx].push(Y::Mapping(row));
        }
        let mut doc = document();
        let mut local = document();
        let [properties, attachments, other, user] = groups;
        for (name, list) in [
            ("properties", properties),
            ("attachments", attachments),
            ("other", other),
        ] {
            if !list.is_empty() {
                put(&mut doc, name, Y::Sequence(list));
            }
        }
        put(&mut local, "streams", Y::Sequence(user));
        self.save("streams.yaml", &emit(doc))?;
        self.save(".local/streams.yaml", &emit(local))?;
        Ok(())
    }
    fn write(mut self) -> Result<super::Snapshot> {
        self.save("project.ramus", &emit(self.manifest()))?;
        self.save("attributes.yaml", &emit(self.attributes()?))?;
        self.streams()?;
        for q in sorted(self.db.rows("qualifiers"), Row::qualifier) {
            let path = format!(
                "qualifiers/{}--{}.yaml",
                slug(q.get("QUALIFIER_NAME")),
                token("qualifier", q.qualifier())
            );
            self.save(&path, &emit(self.qualifier(q)?))?;
        }
        self.save(".gitignore", b".local/\n")?;
        Ok(self.stamps)
    }
}
impl Project {
    pub(super) fn render_directory(&self, root: Option<&Path>) -> Result<super::Snapshot> {
        let mut db = self.to_database()?;
        db.expand_schema()?;
        db.retain_cell_rules()?;
        Writer::new(root, &db).write()
    }
    /// Publish only a complete tree. Existing directories (including Git
    /// working copies) are never recursively replaced or cleaned.
    pub fn write_directory(&self, path: &Path) -> Result<()> {
        ensure!(
            !path.try_exists()?,
            "Каталог {} уже существует",
            path.display()
        );
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let stage = tempfile::Builder::new()
            .prefix(".tamus-")
            .tempdir_in(parent)?;
        self.render_directory(Some(stage.path()))?;
        ensure!(!path.try_exists()?, "Каталог уже существует");
        fs::rename(stage.path(), path).context("Не удалось сохранить каталог проекта")?;
        Ok(())
    }
}
