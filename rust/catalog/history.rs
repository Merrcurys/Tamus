//! Cell history in a Ramus RSF is a system qualifier containing one element
//! per event. The value lives in its original typed table on the event's ID.
//! An absent cell records a blank, not the current value of the item.
use super::{check_branch, scalar};
use crate::{Database, Id, Project, model::timestamp, storage};
use anyhow::{Context, Result, ensure};
use chrono::DateTime;
use std::collections::{BTreeMap, BTreeSet};

const PROPS: &str = "properties/standard.xml";
const KEY: &str = "HISTORY_QUALIFIER_";
const GROUP: &str = "HistoryQualifier";
const ITEM: &str = "HistoryElementAttribute";
const FIELD: &str = "HistoryAttributeAttribute";
const TIME: &str = "HistoryTimeAttribute";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellEvent {
    pub id: Id,
    /// Timestamp exactly as found in the archive, including fractional seconds.
    pub time: String,
    pub value: Option<String>,
    /// Text accepted by the ordinary editor, when the field is scalar.
    pub raw: Option<String>,
}

#[derive(Clone, Copy)]
struct Schema {
    group: Id,
    item: Id,
    field: Id,
    time: Id,
}
impl Schema {
    fn read(db: &Database) -> Option<Self> {
        let s = Self {
            group: db.system(GROUP),
            item: db.attr(ITEM),
            field: db.attr(FIELD),
            time: db.attr(TIME),
        };
        (s.group >= 0 && s.item >= 0 && s.field >= 0 && s.time >= 0).then_some(s)
    }
}

fn settings(db: &Database) -> Result<BTreeMap<String, String>> {
    let Some(raw) = db.file(PROPS) else {
        return Ok(BTreeMap::new());
    };
    ensure!(
        raw.len() <= 4 * 1024 * 1024,
        "Настройки истории больше 4 МиБ"
    );
    storage::properties(std::str::from_utf8(raw)?)
        .context("Не удалось прочитать настройки истории Ramus")
}

fn ids(s: &str) -> Result<BTreeSet<Id>> {
    s.split_whitespace()
        .map(|n| {
            n.parse::<Id>()
                .ok()
                .filter(|&v| v >= 0)
                .context("Некорректный номер атрибута в настройках истории")
        })
        .collect()
}

impl Database {
    pub fn recorded_fields(&self, q: Id) -> Result<BTreeSet<Id>> {
        settings(self)?
            .get(&format!("{KEY}{q}"))
            .map_or_else(|| Ok(BTreeSet::new()), |s| ids(s))
    }
    pub fn can_record_field(&self, attr: Id) -> bool {
        self.attribute(attr).is_some_and(|r| {
            r.live() && !r.flag("ATTRIBUTE_SYSTEM") && r.get("ATTRIBUTE_TYPE_PLUGIN_NAME") == "Core"
        }) && matches!(
            self.kind(attr),
            "Text" | "Long" | "Double" | "Boolean" | "Date" | "Currency"
        )
    }
    /// Look up the actual legacy history, including events on fields which
    /// are no longer being recorded. Broken timestamps remain inspectable.
    pub fn cell_history(&self, item: Id, attr: Id) -> Result<Vec<CellEvent>> {
        let owner = self
            .element(item)
            .filter(|r| r.live())
            .context("Запись не найдена")?;
        ensure!(
            self.columns(owner.qualifier())
                .iter()
                .any(|a| a.attr() == attr),
            "Нет такого поля в таблице"
        );
        let Some(s) = Schema::read(self) else {
            return Ok(vec![]);
        };
        let kind = self.kind(attr);
        let mut events = vec![];
        let mut total = 0usize;
        for row in self
            .rows("longs")
            .iter()
            .filter(|r| r.live() && r.attr() == s.item && r.id("VALUE") == item)
        {
            let id = row.element();
            if !self
                .element(id)
                .is_some_and(|e| e.live() && e.qualifier() == s.group)
                || !self
                    .value("longs", id, s.field)
                    .is_some_and(|r| r.live() && r.id("VALUE") == attr)
            {
                continue;
            }
            check_branch(row, "longs")?;
            ensure!(
                self.cell_rows("longs", id, s.item).len() == 1
                    && self.cell_rows("longs", id, s.field).len() == 1,
                "У события истории несколько полей или владельцев"
            );
            let time = self
                .value("dates", id, s.time)
                .map_or("", |r| r.get("VALUE"))
                .to_owned();
            let present = match scalar(kind) {
                Some(table) if self.can_record_field(attr) => {
                    let cells = self.cell_rows(table, id, attr);
                    ensure!(cells.len() <= 1, "У события истории несколько значений");
                    if let Some(raw) = cells.first() {
                        check_branch(raw, table)?;
                    }
                    !cells.is_empty()
                }
                Some(table) => self.value(table, id, attr).is_some_and(|r| r.live()),
                None if kind == "HTMLText" => self
                    .file(&format!("elements/{id}/{attr}/Core/index.html"))
                    .is_some(),
                None => !self.cell(id, attr).is_empty(),
            };
            let value = present.then(|| self.display_cell(id, attr));
            let raw = (present && self.can_record_field(attr)).then(|| self.cell(id, attr));
            total += value.as_ref().map_or(0, String::len)
                + raw.as_ref().map_or(0, String::len)
                + time.len();
            ensure!(
                events.len() < 100_000 && total <= 32 * 1024 * 1024,
                "Слишком большой журнал одной ячейки"
            );
            events.push(CellEvent {
                id,
                time,
                value,
                raw,
            });
        }
        events.sort_by_cached_key(|e| (DateTime::parse_from_rfc3339(&e.time).ok(), e.id));
        Ok(events)
    }

    pub(super) fn check_field_history(&self, q: Id, attr: Id) -> Result<()> {
        if self.file(PROPS).is_some() {
            ensure!(
                !self.recorded_fields(q)?.contains(&attr),
                "Сначала отключите запись истории этого поля"
            );
        }
        let field = self.attr(FIELD);
        ensure!(
            !self.history_owners().any(|(event, owner)| {
                self.element(owner).is_some_and(|r| r.qualifier() == q)
                    && self
                        .value("longs", event, field)
                        .is_some_and(|r| r.id("VALUE") == attr)
            }),
            "У поля есть история изменений. Скройте столбец, чтобы сохранить доступ к ней."
        );
        Ok(())
    }

    // When duplicate entries are merged they keep their original events.
    pub(crate) fn merge_cell_history(&mut self, keep: Id, retired: &BTreeSet<Id>) -> Result<()> {
        let field = self.attr(ITEM);
        let events: Vec<_> = self
            .history_owners()
            .filter_map(|(id, owner)| retired.contains(&owner).then_some(id))
            .collect();
        for id in events {
            let refs = self.cell_rows("longs", id, field);
            ensure!(refs.len() == 1, "У записи истории несколько владельцев");
            check_branch(refs[0], "longs")?;
            self.put_value("longs", id, field, row! {"VALUE":keep});
        }
        Ok(())
    }

    pub(crate) fn clear_history_settings(&mut self, removed: &BTreeSet<Id>) -> Result<()> {
        if self.file(PROPS).is_none() {
            return Ok(());
        }
        let mut props = settings(self)?;
        let n = props.len();
        for q in removed {
            props.remove(&format!("{KEY}{q}"));
        }
        if n != props.len() {
            self.put_file(PROPS, storage::properties_xml(&props))?;
        }
        Ok(())
    }

    /// Only actual system records count. A coincidentally equal integer in
    /// another classifier must never be treated as an ownership edge.
    pub(crate) fn history_owners(&self) -> impl Iterator<Item = (Id, Id)> + '_ {
        let q = self.system(GROUP);
        let a = self.attr(ITEM);
        self.rows("longs")
            .iter()
            .filter(move |r| {
                q >= 0
                    && a >= 0
                    && r.live()
                    && r.attr() == a
                    && self
                        .element(r.element())
                        .is_some_and(|e| e.live() && e.qualifier() == q)
            })
            .map(|r| (r.element(), r.id("VALUE")))
    }
}

impl Project {
    /// Disabling recording keeps every prior event, including unsupported
    /// types which some versions of Ramus put in the same qualifier.
    pub fn set_cell_history(&mut self, q: Id, attr: Id, enabled: bool) -> Result<bool> {
        ensure!(
            self.catalogs().iter().any(|r| r.qualifier() == q)
                && self.db.columns(q).iter().any(|r| r.attr() == attr)
                && self.db.can_record_field(attr),
            "Для этого поля доступен только просмотр истории"
        );
        let mut props = settings(&self.db)?;
        let key = format!("{KEY}{q}");
        let mut fields = ids(props.get(&key).map_or("", String::as_str))?;
        let changed = if enabled {
            fields.insert(attr)
        } else {
            fields.remove(&attr)
        };
        if !changed {
            return Ok(false);
        }
        if fields.is_empty() {
            props.remove(&key);
        } else {
            props.insert(
                key,
                fields
                    .iter()
                    .map(Id::to_string)
                    .collect::<Vec<_>>()
                    .join(" "),
            );
        }
        let mut db = self.db.clone();
        if enabled {
            if Schema::read(&db).is_none() {
                db.expand_schema()?
            }
            let s = Schema::read(&db).context("Нет системного классификатора истории")?;
            db.associate(s.group, attr, false);
        }
        db.put_file(PROPS, storage::properties_xml(&props))?;
        self.db = db;
        Ok(true)
    }
}

const TYPED: &[&str] = &[
    "texts",
    "longs",
    "doubles",
    "dates",
    "booleans",
    "currencies",
];

// Collect after recalculation. A paste produces at most one event per changed
// cell, including cleared values, even if a formula touched it several times.
fn changed(before: &Project, after: &Project) -> Result<BTreeSet<(Id, Id, &'static str)>> {
    let old = &before.db;
    let db = &after.db;
    let mut keys = BTreeSet::new();
    if db.file(PROPS).is_none() || TYPED.iter().all(|t| std::ptr::eq(db.rows(t), old.rows(t))) {
        return Ok(keys);
    }
    // A settings-only update never backfills current values. Keep opaque
    // plugin streams intact when opening an old file with unknown settings.
    if db.file(PROPS) != old.file(PROPS) {
        return Ok(keys);
    }
    let Ok(props) = settings(db) else {
        return Ok(keys);
    };
    let mut fields = BTreeSet::new();
    for q in after.catalogs() {
        let q = q.qualifier();
        if let Some(v) = props.get(&format!("{KEY}{q}"))
            && let Ok(attrs) = ids(v)
        {
            fields.extend(attrs.into_iter().map(|a| (q, a)));
        }
    }
    if fields.is_empty() {
        return Ok(keys);
    }
    let mut enabled = BTreeMap::new();
    for r in db.rows("qualifiers_attributes") {
        let pair = (r.qualifier(), r.attr());
        if r.live()
            && !r.flag("ATTRIBUTE_SYSTEM")
            && fields.contains(&pair)
            && db.can_record_field(r.attr())
            && let Some(table) = scalar(db.kind(r.attr()))
        {
            enabled.insert(pair, table);
        }
    }
    for &table in TYPED {
        if std::ptr::eq(db.rows(table), old.rows(table)) || !enabled.values().any(|&v| v == table) {
            continue;
        }
        for row in old.rows(table).iter().chain(db.rows(table)) {
            let (item, a) = (row.element(), row.attr());
            let Some(owner) = db.element(item).filter(|r| r.live()) else {
                continue;
            };
            if enabled.get(&(owner.qualifier(), a)) != Some(&table) {
                continue;
            }
            let start = old.value(table, item, a);
            let end = db.value(table, item, a);
            if start.map(|r| r.get("VALUE")) == end.map(|r| r.get("VALUE")) {
                continue;
            }
            check_branch(owner, "elements")?;
            for r in start.into_iter().chain(end) {
                check_branch(r, table)?;
            }
            ensure!(
                old.cell_rows(table, item, a).len() <= 1 && db.cell_rows(table, item, a).len() <= 1,
                "У ячейки несколько значений. Нельзя записать её историю."
            );
            keys.insert((item, a, table));
            ensure!(
                keys.len() <= 100_000,
                "Слишком много изменений с историей. Разделите операцию."
            );
        }
    }
    Ok(keys)
}

impl Project {
    // All generated rows share the same undo snapshot, timestamp and ID
    // allocator as the actual edit, including unsaved diagram objects.
    pub(crate) fn record_edits_from(
        &mut self,
        before: &Self,
        replay: Option<&Database>,
    ) -> Result<()> {
        let edits = changed(before, self)?;
        if edits.is_empty() {
            return Ok(());
        }
        let schema = Schema::read(&self.db).context("Нет системного классификатора истории")?;
        let when = if let Some(source) = replay {
            // A restricted publication supplies only the time of this edit.
            // Regenerate every ID, cell and reference from trusted state. The
            // server still compares the entire result with the uploaded RSF.
            let v = source
                .value("dates", self.next_id, schema.time)
                .context("Нет даты изменения")?
                .get("VALUE");
            ensure!(
                v.len() == 24
                    && DateTime::parse_from_rfc3339(v)?
                        .to_utc()
                        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                        == v,
                "Неверная дата изменения"
            );
            v.to_owned()
        } else {
            timestamp()
        };
        let mut attached = BTreeSet::new();
        for (item, a, table) in edits {
            if attached.insert(a) {
                self.db.associate(schema.group, a, false)
            }
            let id = self.allocate();
            ensure!(self.db.element(id).is_none(), "Номер записи истории занят");
            self.db.push(
                "elements",
                row! {"ELEMENT_ID":id,"ELEMENT_NAME":"","QUALIFIER_ID":schema.group},
            );
            self.db
                .put_value("longs", id, schema.item, row! {"VALUE":item});
            self.db
                .put_value("longs", id, schema.field, row! {"VALUE":a});
            self.db
                .put_value("dates", id, schema.time, row! {"VALUE":&when});
            if let Some(mut raw) = self.db.value(table, item, a).cloned() {
                raw.set("ELEMENT_ID", id);
                self.db.push(table, raw);
            }
        }
        Ok(())
    }
}
