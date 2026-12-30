//! Ramus 2.0.2 reads notes from the v2 page stream and styles from
//! SectorPersistent.visualAttributes. Newer Ramus reads both formats.
//! Project only the outgoing database, never the undo or merge snapshots.
use super::{Database, Project, remove_requirement};
use crate::{
    Row,
    legacy::encode_hex,
    line::{Kind, Stroke},
    persist::MODERN_VISUAL_DATA,
};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

const LABEL: &str = "Attribute.IDEF0.TextLabel";
const STYLE: [&str; 12] = [
    "STROKE_KIND",
    "STROKE_TYPE",
    "STROKE_WIDTH",
    "STROKE_END_CAP",
    "STROKE_LINE_JOIN",
    "STROKE_DASH",
    "STROKE_DASH_PHASE",
    "STROKE_MITER_LIMIT",
    "FONT_NAME",
    "FONT_SIZE",
    "FONT_STYLE",
    "COLOR",
];

#[derive(Default)]
struct Stream(Vec<u8>);
impl Stream {
    fn int(&mut self, n: i32) {
        self.0.extend(n.to_le_bytes());
    }
    fn number(&mut self, n: f64) {
        self.0.extend(n.to_le_bytes());
    }
    fn text(&mut self, s: &str) -> Result<()> {
        self.int(s.len().try_into()?);
        self.0.extend(s.as_bytes());
        Ok(())
    }
    fn appearance(&mut self, row: &Row) -> Result<()> {
        // Non-null font, inline value. No back references are needed.
        self.0.extend([0, 1]);
        self.text(row.get("FONT_NAME"))?;
        self.int(row.id("FONT_SIZE").try_into()?);
        self.int(row.id("FONT_STYLE").try_into()?);
        self.0.push(1);
        for shift in [16, 8, 0] {
            self.int(((row.id("COLOR") >> shift) & 255) as i32);
        }
        Ok(())
    }
}

fn notes(labels: &[&Row]) -> Result<String> {
    let mut out = Stream::default();
    out.int(2);
    out.int(labels.len().try_into()?);
    for row in labels {
        out.appearance(row)?;
        for k in ["X", "Y", "WIDTH", "HEIGHT"] {
            out.number(row.get(k).parse()?);
        }
        out.text(row.get("TEXT"))?;
    }
    Ok(encode_hex(&out.0))
}

fn appearance(row: &Row) -> Result<String> {
    let mut out = Stream::default();
    let stroke = Stroke::read(row);
    match stroke.kind {
        Kind::Basic => {
            out.0.push(1);
            out.number(row.get("STROKE_WIDTH").parse()?);
            out.int(stroke.cap);
            out.int(stroke.join);
            out.number(stroke.phase);
            out.number(stroke.miter);
            let dash = row
                .get("STROKE_DASH")
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|s| !s.is_empty())
                .map(str::parse::<f64>)
                .collect::<Result<Vec<_>, _>>()?;
            ensure!(dash.len() <= 1_000_000, "Слишком длинная штриховка");
            out.int(if dash.is_empty() {
                -1
            } else {
                dash.len() as i32
            });
            for n in dash {
                out.number(n);
            }
        }
        Kind::Way | Kind::Arrowed => {
            ensure!(
                (0..=2).contains(&stroke.variant),
                "Неизвестный вариант линии"
            );
            out.0.push(0);
            out.int(if stroke.kind == Kind::Way { -10 } else { -20 } - stroke.variant);
        }
        Kind::Other(name) => anyhow::bail!("Ramus 2.0.2 не поддерживает линию «{name}»"),
    }
    out.appearance(row)?;
    Ok(encode_hex(&out.0))
}

impl Project {
    /// A Java 8 copy also needs the old English SHORT date spelling. Do
    /// this only for an explicit export. Normal saves retain milliseconds.
    pub fn write_ramus202_copy(&self, path: &std::path::Path) -> Result<()> {
        ensure!(
            path.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("rsf")),
            "Для копии требуется расширение .rsf"
        );
        let (db, review) = self.prepare_ramus_copy()?;
        let mut copy = Database::decode(&self.verified_ramus_bytes(db, &review)?)?;
        let mut fields = Vec::new();
        for (table, data) in &copy.tables {
            for field in data.timestamps() {
                fields.push((table.clone(), field.clone()));
            }
        }
        for (key, field) in fields {
            let mut keys = BTreeSet::new();
            for i in 0..copy.rows(&key).len() {
                let row = &copy.rows(&key)[i];
                if !row.contains(&field) {
                    continue;
                }
                let t = crate::dates::instant(row.get(&field))
                    .context("Дата не читается в Ramus 2.0.2")?;
                let minute = t.format("%-m/%-d/%Y %-I:%M %p").to_string();
                if matches!(key.as_str(), "readers" | "prices") {
                    ensure!(
                        keys.insert((row.element(), row.attr(), minute.clone())),
                        "Ramus 2.0.2 не различает две записи за одну минуту. Используйте обычную копию."
                    );
                }
                if row.get(&field) != minute {
                    copy.edit(&key)[i].set(&field, minute);
                }
            }
        }
        let bytes = copy.encode()?;
        Self::from_rsf(&bytes)?;
        crate::storage::write_new(path, &bytes)
    }

    pub fn desktop_rsf(&self) -> Result<Vec<u8>> {
        let mut db = self.to_database()?;
        db.ramus202()?;
        self.initial_tab(&mut db)?;
        db.encode()
    }
}

impl Database {
    pub(super) fn ramus202(&mut self) -> Result<()> {
        let attr = self.attr("F_TEXT_LABELS");
        if attr >= 0 {
            let def = self
                .attribute(attr)
                .context("Не найдено описание надписей")?;
            ensure!(
                def.get("ATTRIBUTE_TYPE_PLUGIN_NAME") == "IDEF0"
                    && def.get("ATTRIBUTE_TYPE_NAME") == "TextLabel"
                    && def.flag("ATTRIBUTE_SYSTEM"),
                "Нестандартное поле F_TEXT_LABELS. Преобразование отменено."
            );
            let mut labels = BTreeMap::<_, Vec<_>>::new();
            for row in self.rows("text_labels") {
                ensure!(
                    row.attr() == attr && row.id("VALUE_BRANCH_ID") <= 0,
                    "У надписей есть дополнительные данные или история ветвей"
                );
                labels.entry(row.element()).or_default().push(row);
            }
            let mut pages = BTreeMap::new();
            for row in self.rows("visual_datas") {
                if row.get("DATA") == MODERN_VISUAL_DATA {
                    let mut group = labels.remove(&row.element()).unwrap_or_default();
                    group.sort_by_key(|r| r.id("POSITION"));
                    pages.insert(row.element(), notes(&group)?);
                }
            }
            ensure!(
                labels.is_empty(),
                "Невозможно сопоставить надписи с листами Ramus"
            );
            if !pages.is_empty() {
                for row in self.edit("visual_datas") {
                    if let Some(data) = pages.get(&row.element()) {
                        row.set("DATA", data);
                    }
                }
            }
            self.edit("qualifiers_attributes")
                .retain(|r| r.attr() != attr);
            self.edit("attributes").retain(|r| r.attr() != attr);
            let mut removed = BTreeSet::new();
            self.edit("persistents").retain(|r| {
                if r.get("TABLE_NAME") == "ramus_attribute_text_labels" {
                    removed.insert(r.id("PERSISTENT_ID"));
                    false
                } else {
                    true
                }
            });
            self.edit("persistent_fields")
                .retain(|r| !removed.contains(&r.id("PERSISTENT_ID")));
            if let Some(table) = self.tables.remove("text_labels") {
                self.streams.remove(&table.path);
            }
            if self.metadata.values().any(|name| name == LABEL) {
                // Folder projects reconstruct their manifest from YAML.
                if self.file(super::MANIFEST).is_none() {
                    self.streams.insert(
                        super::MANIFEST.into(),
                        crate::storage::properties_xml(&self.metadata).into(),
                    );
                }
                remove_requirement(self, LABEL)?;
            }
        }
        if self
            .rows("sectors")
            .iter()
            .any(|r| !r.get("STROKE_KIND").is_empty())
        {
            for row in self.edit("sectors") {
                if row.get("STROKE_KIND").is_empty() {
                    continue;
                }
                row.set("VISUAL_ATTRIBUTES", appearance(row)?);
                for k in STYLE {
                    row.clear(k);
                }
            }
        }
        Ok(())
    }
}
