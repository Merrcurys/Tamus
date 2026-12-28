//! Automatic classifier hierarchies. Only the view definition is persisted,
//! in the user properties stream used by Ramus TableViewProperties. Virtual
//! group rows never have element IDs and never alter the base hierarchy.
use super::{
    BTreeMap, BTreeSet, Context, Database, Id, Result, Row, check_branch, ensure, numeric,
};
use crate::storage;

mod build;
pub use build::{GroupRow, Grouped};

const MAX_LEVELS: usize = 32;
const MAX_VIEWS: usize = 512;
const MAX_PROPERTIES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hierarchy {
    pub fields: Vec<Id>,
    pub show_base: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hierarchies {
    pub views: Vec<Hierarchy>,
    pub active: Option<usize>,
}
impl Hierarchies {
    pub fn current(&self) -> Option<&Hierarchy> {
        self.active.and_then(|i| self.views.get(i))
    }
    pub fn validate(&self, db: &Database, q: Id) -> Result<()> {
        ensure!(
            self.views.len() <= MAX_VIEWS,
            "Слишком много сохранённых видов"
        );
        ensure!(
            self.active.is_none_or(|i| i < self.views.len()),
            "Нет выбранной иерархии"
        );
        for h in &self.views {
            h.validate(db, q)?;
        }
        Ok(())
    }
}
impl Hierarchy {
    pub fn title(&self, db: &Database) -> String {
        self.fields
            .iter()
            .map(|&a| {
                db.attribute(a)
                    .map_or_else(|| format!("#{a}"), |r| r.get("ATTRIBUTE_NAME").to_string())
            })
            .collect::<Vec<_>>()
            .join(" → ")
    }
    pub fn validate(&self, db: &Database, q: Id) -> Result<()> {
        ensure!(!self.fields.is_empty(), "Добавьте хотя бы одно поле");
        ensure!(
            self.fields.len() <= MAX_LEVELS,
            "В иерархии допускается до {MAX_LEVELS} уровней"
        );
        let available = db
            .columns(q)
            .into_iter()
            .map(Row::attr)
            .collect::<BTreeSet<_>>();
        let mut seen = BTreeSet::new();
        for &a in &self.fields {
            ensure!(
                available.contains(&a),
                "В этом классификаторе нет поля #{a}"
            );
            ensure!(seen.insert(a), "Поле #{a} указано несколько раз");
        }
        Ok(())
    }
}

pub(super) fn path(q: Id) -> String {
    format!("user/gui/table/view/com.ramussoft.gui.qualifier.QualifierPlugin$1$2.{q}.xml")
}
type Settings = BTreeMap<String, String>;
fn read(db: &Database, q: Id) -> Result<Settings> {
    db.qualifier(q).context("Классификатор не найден")?;
    let Some(data) = db.table_view_bytes(q) else {
        return Ok(Settings::new());
    };
    ensure!(
        data.len() <= MAX_PROPERTIES,
        "Настройки таблицы слишком велики"
    );
    storage::properties(std::str::from_utf8(data)?)
        .context("Не удалось прочитать настройки таблицы Ramus")
}
fn parse(properties: &Settings) -> Result<Hierarchies> {
    let n = properties
        .get("hierarchyCount")
        .map(|v| v.trim().parse::<usize>())
        .transpose()
        .context("Неверное число иерархий")?
        .unwrap_or_default();
    ensure!(n <= MAX_VIEWS, "Слишком много сохранённых видов");
    let active = properties
        .get("activeHierarchy")
        .map(|v| v.trim().parse::<i64>())
        .transpose()
        .context("Неверный номер иерархии")?
        .unwrap_or(-1);
    ensure!(
        active >= -1 && active < n as i64,
        "Номер иерархии за пределами списка"
    );
    let mut views = Vec::with_capacity(n);
    for i in 0..n {
        let text = properties
            .get(&format!("hierarchicalAttributes_{i}"))
            .context("Отсутствует список полей иерархии")?;
        let mut fields = Vec::new();
        for value in text
            .split(|c: char| matches!(c, '[' | ']' | ',') || c.is_whitespace())
            .filter(|v| !v.is_empty())
        {
            ensure!(fields.len() < MAX_LEVELS, "Слишком много уровней иерархии");
            fields.push(
                value
                    .parse::<Id>()
                    .context("Неверный номер поля иерархии")?,
            );
        }
        let show_base = properties
            .get(&format!("showBaseHierarchy_{i}"))
            .is_some_and(|s| s.eq_ignore_ascii_case("true"));
        views.push(Hierarchy { fields, show_base });
    }
    Ok(Hierarchies {
        views,
        active: usize::try_from(active).ok(),
    })
}
impl Database {
    pub(crate) fn table_view_bytes(&self, q: Id) -> Option<&[u8]> {
        self.file(&path(q))
    }
    pub fn table_hierarchies(&self, q: Id) -> Result<Hierarchies> {
        parse(&read(self, q)?)
    }
    pub fn set_table_hierarchies(&mut self, q: Id, value: &Hierarchies) -> Result<()> {
        let mut props = read(self, q)?;
        let original = parse(&props)?;
        if *value == original {
            return Ok(());
        }
        value.validate(self, q)?;
        let name = path(q);
        for r in self
            .rows("streams")
            .iter()
            .filter(|r| r.get("STREAM_ID").trim_start_matches('/') == name)
        {
            check_branch(r, "streams")?;
        }
        for i in 0..original.views.len() {
            props.remove(&format!("hierarchicalAttributes_{i}"));
            props.remove(&format!("showBaseHierarchy_{i}"));
        }
        props.insert("hierarchyCount".into(), value.views.len().to_string());
        props.insert(
            "activeHierarchy".into(),
            value.active.map_or_else(|| "-1".into(), |i| i.to_string()),
        );
        for (i, h) in value.views.iter().enumerate() {
            props.insert(
                format!("hierarchicalAttributes_{i}"),
                format!("{:?}", h.fields),
            );
            props.insert(format!("showBaseHierarchy_{i}"), h.show_base.to_string());
        }
        let bytes = storage::properties_xml(&props);
        ensure!(
            bytes.len() <= MAX_PROPERTIES,
            "Настройки таблицы слишком велики"
        );
        self.put_file(&name, bytes)
    }
}
