//! Interchange with the browser edition (Tamus JSON, version 1).
use crate::{
    Id, Project,
    model::*,
    storage::{MAX_BYTES, read_file},
};
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, SecondsFormat};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    version: i32,
    meta: [String; 10],
    date: i64,
    updated: Option<i64>,
    #[serde(default)]
    status: i32,
    #[serde(default)]
    other_status: String,
    #[serde(default)]
    readers: Vec<Reader>,
    pages: BTreeMap<String, Sheet>,
}
#[derive(Deserialize)]
struct Sheet {
    blocks: Vec<BoxData>,
    arrows: Vec<Line>,
}
#[derive(Deserialize)]
struct BoxData {
    id: String,
    name: String,
    #[serde(flatten)]
    rect: Rect,
    color: Option<String>,
}
#[derive(Deserialize)]
struct Line {
    id: String,
    name: String,
    a: Pin,
    b: Pin,
    color: Option<String>,
    points: Option<Vec<Point>>,
    label: Option<Point>,
    #[serde(default)]
    hidden: bool,
    mx: Option<f64>,
    my: Option<f64>,
}
#[derive(Deserialize)]
struct Pin {
    id: Option<String>,
    s: Option<Id>,
    t: Option<f64>,
    x: Option<f64>,
    y: Option<f64>,
    junction: Option<String>,
}

impl Pin {
    fn end(
        &self,
        ids: &BTreeMap<String, Id>,
        joints: &mut BTreeMap<String, Id>,
        p: &mut Project,
    ) -> Result<End> {
        if let (Some(x), Some(y)) = (self.x, self.y) {
            let at = Point::new(x, y);
            return Ok(if let Some(k) = &self.junction {
                End::Joint(
                    *joints.entry(k.clone()).or_insert_with(|| p.new_joint()),
                    at,
                )
            } else {
                End::Free(at)
            });
        }
        let side = self
            .s
            .and_then(Side::from_code)
            .context("Неверная сторона")?;
        let t = self.t.context("Не задана позиция привязки")?;
        ensure!((0.0..=1.0).contains(&t), "Привязка вне блока");
        Ok(if let Some(key) = &self.id {
            End::Block(*ids.get(key).context("Отсутствует блок")?, side, t)
        } else {
            End::Border(side, t)
        })
    }
}
fn pin(e: End) -> Value {
    match e {
        End::Block(id, s, t) => json!({"id":id.to_string(),"s":s as u8,"t":t}),
        End::Border(s, t) => json!({"s":s as u8,"t":t}),
        End::Free(p) => json!(p),
        End::Joint(n, p) => json!({"x":p.x,"y":p.y,"junction":n.to_string()}),
    }
}
fn date(ms: i64) -> Result<String> {
    Ok(DateTime::from_timestamp_millis(ms)
        .context("Неверная дата")?
        .to_rfc3339_opts(SecondsFormat::Millis, true))
}
fn color(s: Option<&str>, default: u32) -> Result<u32> {
    let Some(s) = s else { return Ok(default) };
    ensure!(s.len() == 7 && s.starts_with('#'), "Неверный цвет");
    Ok(u32::from_str_radix(&s[1..], 16)?)
}

impl Project {
    pub fn open(path: &Path) -> Result<Self> {
        if path.is_dir() || path.file_name().is_some_and(|s| s == "project.ramus") {
            return Self::open_directory(path);
        }
        let bytes = read_file(path)?;
        if bytes.starts_with(crate::native::MAGIC) {
            Self::from_tamus(&bytes)
        } else if bytes.starts_with(b"PK") {
            Self::from_rsf(&bytes)
        } else if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("idl"))
            || crate::idl::looks_like(&bytes)
        {
            Self::from_idl(&bytes, None)
        } else {
            Self::from_tamus(&bytes)
        }
    }
    pub fn from_tamus(bytes: &[u8]) -> Result<Self> {
        if bytes.starts_with(crate::native::MAGIC) {
            return Self::from_rsf(crate::native::snapshot(bytes)?);
        }
        ensure!(bytes.len() as u64 <= MAX_BYTES, "Слишком большой файл");
        let f: File = serde_json::from_slice(bytes).context("Неверный проект Tamus")?;
        ensure!(
            f.version == 1 && f.pages.contains_key("root"),
            "Ожидался Tamus версии 1"
        );
        let mut p = Self::new(&f.meta[2], Notation::Idef0);
        let m = &mut p.models[0];
        let root = m.root;
        m.author = f.meta[0].clone();
        m.project = f.meta[1].clone();
        m.used_at = f.meta[3].clone();
        m.description = f.meta[4].clone();
        m.created = date(f.date)?;
        m.updated = date(f.updated.unwrap_or(f.date))?;
        let mut ids = BTreeMap::from([("root".to_string(), root)]);
        let mut used = BTreeSet::from(["root".to_string()]);
        for sheet in f.pages.values() {
            for b in &sheet.blocks {
                ensure!(
                    !b.id.is_empty() && used.insert(b.id.clone()) && b.rect.valid(),
                    "Повреждён блок"
                );
                ids.insert(b.id.clone(), p.allocate());
            }
        }
        for (key, sheet) in f.pages {
            let id = *ids.get(&key).context("Неизвестный лист")?;
            let mut d = Page::new(id, Notation::Idef0);
            let mut joints = BTreeMap::new();
            for b in sheet.blocks {
                let mut block = Block::new(ids[&b.id], b.name, b.rect.center());
                block.rect = b.rect;
                block.fill = color(b.color.as_deref(), WHITE)?;
                d.blocks.push(block);
            }
            for l in sheet.arrows {
                ensure!(
                    !l.id.is_empty() && used.insert(l.id),
                    "Повтор номера стрелки"
                );
                let a = l.a.end(&ids, &mut joints, &mut p)?;
                let b = l.b.end(&ids, &mut joints, &mut p)?;
                let mut e = Arrow::new(p.allocate(), p.allocate(), a, b, l.name);
                e.color = color(l.color.as_deref(), 0)?;
                e.hidden = l.hidden;
                if let Some(points) = l.points {
                    ensure!(points.len() >= 2, "В линии меньше двух точек");
                    e.points = points;
                } else if l.mx.is_some() || l.my.is_some() {
                    let (u, v) = (d.pos(a), d.pos(b));
                    if let Some(x) = l.mx {
                        e.points = vec![u, Point::new(x, u.y), Point::new(x, v.y), v];
                    } else if let Some(y) = l.my {
                        e.points = vec![u, Point::new(u.x, y), Point::new(v.x, y), v];
                    }
                }
                if let Some(pt) = l.label {
                    ensure!(pt.valid(), "Некорректная подпись");
                    let width = (e.name.chars().count() as f64 * 7. + 6.).max(40.);
                    e.label = Some(Rect::new(pt.x - width / 2., pt.y - 12., width, 16.));
                }
                d.arrows.push(e);
            }
            d.status = f.status.clamp(0, 4);
            d.other_status = f.other_status.clone();
            d.readers = f.readers.clone();
            p.models[0].pages.insert(id, d);
        }
        p.models[0].ensure_consistent()?;
        ensure!(p.models[0].tree().len() == ids.len(), "Несвязное дерево");
        for name in &f.meta[5..] {
            if !name.trim().is_empty() {
                p.add_catalog(name)?;
            }
        }
        Ok(p)
    }

    /// The browser format represents one IDEF0 model and up to five catalog
    /// names. It is an export; never use it as the primary save format for RSF.
    pub fn tamus(&self, model: usize) -> Result<Vec<u8>> {
        let m = self.models.get(model).context("Нет модели")?;
        m.ensure_consistent()?;
        let mut meta = vec![
            &m.author[..],
            &m.project,
            &m.name,
            &m.used_at,
            &m.description,
        ];
        meta.extend(
            self.catalogs()
                .into_iter()
                .take(5)
                .map(|r| r.get("QUALIFIER_NAME")),
        );
        meta.resize(10, "");
        let mut pages = serde_json::Map::new();
        for (id, d) in &m.pages {
            if d.notation != Notation::Idef0 || d.size != "A4" {
                bail!("Tamus 1 поддерживает только IDEF0 на A4")
            }
            let blocks = d
                .blocks
                .iter()
                .map(|b| {
                    json!({
                        "id":b.id.to_string(),"name":b.name,"color":format!("#{:06x}",b.fill),
                        "x":b.rect.x,"y":b.rect.y,"w":b.rect.w,"h":b.rect.h
                    })
                })
                .collect::<Vec<_>>();
            let arrows=d.arrows.iter().map(|a|{
                let mut result=json!({"id":a.id.to_string(),"name":a.name,"a":pin(a.a),"b":pin(a.b),
                    "color":format!("#{:06x}",a.color),"hidden":a.hidden,"points":d.route(a)});
                if let Some(label)=a.label { result["label"]=json!({"x":label.center().x,"y":label.y+12.}); }
                result
            }).collect::<Vec<_>>();
            pages.insert(
                if *id == m.root {
                    "root".into()
                } else {
                    id.to_string()
                },
                json!({"blocks":blocks,"arrows":arrows}),
            );
        }
        let root = &m.pages[&m.root];
        let ms = |s: &str| crate::dates::instant(s).map_or(0, |t| t.timestamp_millis());
        Ok(serde_json::to_vec_pretty(
            &json!({"version":1,"id":m.root.to_string(),"meta":meta,
            "status":root.status,"otherStatus":root.other_status,"readers":root.readers,
            "current":"root","pages":pages,"date":ms(&m.created),"updated":ms(&m.updated)}),
        )?)
    }
}
