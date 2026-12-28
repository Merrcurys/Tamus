//! Native equivalents of the Ramus Pie and Bar chart plugins. A chart
//! stores references to project data and chart sets store layout only.
mod draw;
mod fields;
mod source;
use crate::{Database, Id, Project, Rect, render, tabular::Grid};
use anyhow::{Context, Result, bail, ensure};
pub use source::{Chart, Kind, Source};
use std::collections::{BTreeMap, BTreeSet};

const CHARTS: &str = "QUALIFIER_CHARTS";
const SETS: &str = "QUALIFIER_CHART_SETS";
const LINKS: &str = "QUALIFIER_CHART_LINKS";
const CHART: &str = "ATTRIBUTE_CHART";
const SET: &str = "ATTRIBUTE_CHART_SET";
const BOUNDS: [&str; 4] = [
    "ATTRIBUTE_CHART_SET_X",
    "ATTRIBUTE_CHART_SET_Y",
    "ATTRIBUTE_CHART_SET_WIDTH",
    "ATTRIBUTE_CHART_SET_HEIGHT",
];
const NAME: &str = "AttributeName";

#[derive(Clone, Debug)]
pub struct Entry {
    pub id: Id,
    pub name: String,
    pub depth: usize,
    pub set: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub chart: Id,
    pub rect: Rect,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Data {
    pub key: String,
    pub series: Vec<String>,
    pub categories: Vec<String>,
    pub values: Vec<Vec<Option<f64>>>,
}

pub fn numeric(kind: &str) -> bool {
    matches!(kind, "Long" | "Double" | "Price" | "Currency")
}
impl Chart {
    pub fn data(&self, db: &Database) -> Result<Data> {
        self.check()?;
        let label = |a: Id| {
            db.attribute(a)
                .map(|r| r.get("ATTRIBUTE_NAME").to_string())
                .with_context(|| format!("Поле #{a} отсутствует"))
        };
        let mut data = Data {
            key: label(self.key)?,
            series: self
                .values
                .iter()
                .map(|&a| label(a))
                .collect::<Result<_>>()?,
            categories: vec![],
            values: vec![],
        };
        let mut index = BTreeMap::<String, usize>::new();
        let mut count = 0usize;
        for src in &self.sources {
            let ids = src.items(db)?;
            count = count.saturating_add(ids.len().saturating_mul(self.values.len()));
            ensure!(count <= 1_000_000, "У графика более миллиона значений");
            for id in ids {
                let key = db.display_cell(id, self.key);
                if key.trim().is_empty() {
                    continue;
                }
                let mut row = vec![None; self.values.len()];
                for (j, &attr) in self.values.iter().enumerate() {
                    let v = db.cell(id, attr);
                    if v.trim().is_empty() {
                        continue;
                    }
                    let n = v
                        .trim()
                        .replace(',', ".")
                        .parse::<f64>()
                        .ok()
                        .filter(|n| n.is_finite())
                        .with_context(|| {
                            format!("У «{key}» в поле «{}» ожидалось число", data.series[j])
                        })?;
                    row[j] = Some(n);
                }
                if row.iter().all(Option::is_none) {
                    continue;
                }
                // Like DefaultCategoryDataset, keep the last nonempty value
                // for each category and series, using first occurrence order.
                if let Some(&i) = index.get(&key) {
                    for (dst, value) in data.values[i].iter_mut().zip(row) {
                        if value.is_some() {
                            *dst = value;
                        }
                    }
                } else {
                    index.insert(key.clone(), data.categories.len());
                    data.categories.push(key);
                    data.values.push(row);
                }
            }
        }
        ensure!(
            !data.categories.is_empty(),
            "Нет строк с категорией и числовым значением"
        );
        Ok(data)
    }
}
impl Data {
    pub fn grid(&self, name: &str) -> Grid {
        let mut headers = vec![self.key.clone()];
        headers.extend(self.series.iter().cloned());
        let mut kinds = vec!["Text".to_string()];
        kinds.resize(headers.len(), "Double".to_string());
        let rows = self
            .categories
            .iter()
            .zip(&self.values)
            .map(|(label, row)| {
                std::iter::once(label.clone())
                    .chain(
                        row.iter()
                            .map(|v| v.map_or_else(String::new, |v| v.to_string())),
                    )
                    .collect()
            })
            .collect();
        Grid {
            title: name.into(),
            headers,
            kinds,
            rows,
        }
    }
}
impl Database {
    fn check_chart_kind(&self, id: Id, group: &str) -> Result<()> {
        let q = self.system(group);
        ensure!(
            q >= 0 && self.element(id).is_some_and(|r| r.qualifier() == q),
            "Нет графика или набора #{id}"
        );
        Ok(())
    }
    pub(crate) fn chart_path(&self, id: Id) -> String {
        format!("elements/{id}/{}/chart.xml", self.attr(NAME))
    }
    pub fn chart_name(&self, id: Id) -> &str {
        self.value("texts", id, self.attr(NAME))
            .map_or_else(|| self.label(id), |r| r.get("VALUE"))
    }
    pub fn charts(&self) -> Vec<Entry> {
        let mut list = Vec::new();
        for (group, set) in [(CHARTS, false), (SETS, true)] {
            let q = self.system(group);
            if q >= 0 {
                list.extend(self.item_tree(q).into_iter().map(|(id, depth)| Entry {
                    id,
                    name: self.chart_name(id).to_string(),
                    depth,
                    set,
                }));
            }
        }
        list
    }
    pub fn chart_id(&self, name: &str) -> Result<Id> {
        let id = name.strip_prefix('#').and_then(|n| n.parse::<Id>().ok());
        let mut rows = self
            .charts()
            .into_iter()
            .filter(|e| id.map_or_else(|| name == e.name, |n| n == e.id));
        let found = rows
            .next()
            .with_context(|| format!("Нет графика «{name}»"))?;
        ensure!(rows.next().is_none(), "Задайте номер графика в виде #123");
        Ok(found.id)
    }
    pub fn chart(&self, id: Id) -> Result<Chart> {
        self.check_chart_kind(id, CHARTS)?;
        Chart::parse(
            self.file(&self.chart_path(id))
                .context("Нет файла chart.xml")?,
        )
    }
    pub(crate) fn chart_for_transfer(&self, id: Id) -> Result<Chart> {
        self.check_chart_ref(id)?;
        let path = self.chart_path(id);
        let bytes = self.file(&path).context("Нет файла chart.xml")?;
        Chart::parse_xml(bytes, true)
    }
    pub fn is_chart_set(&self, id: Id) -> bool {
        self.check_chart_kind(id, SETS).is_ok()
    }
    fn chart_links(&self, key: &str, id: Id) -> Vec<Id> {
        let group = self.system(LINKS);
        let a = self.attr(key);
        self.rows("longs")
            .iter()
            .filter(|r| {
                r.attr() == a
                    && r.id("VALUE") == id
                    && self
                        .element(r.element())
                        .is_some_and(|r| r.qualifier() == group)
            })
            .map(|r| r.element())
            .collect()
    }
    pub fn placements(&self, id: Id) -> Result<Vec<Placement>> {
        self.check_chart_kind(id, SETS)?;
        let mut placements = Vec::new();
        for link in self.chart_links(SET, id) {
            let read = |field| {
                self.value("doubles", link, self.attr(field))
                    .map_or(f64::NAN, |r| r.num("VALUE"))
            };
            let chart = self
                .value("longs", link, self.attr(CHART))
                .context("Нет ссылки на график")?
                .id("VALUE");
            let [x, y, w, h] = BOUNDS.map(read);
            let rect = Rect::new(x, y, w, h);
            ensure!(rect.valid(), "Проверьте положение графика #{chart}");
            placements.push(Placement { chart, rect });
        }
        Ok(placements)
    }
    pub fn chart_svg(&self, id: Id) -> Result<String> {
        if self.is_chart_set(id) {
            draw::set(self, &self.placements(id)?)
        } else {
            let chart = self.chart(id)?;
            let data = chart.data(self)?;
            draw::svg(self.chart_name(id), &chart, &data)
        }
    }
    pub fn export_chart(&self, id: Id, ext: &str) -> Result<Vec<u8>> {
        match ext {
            "xml" => {
                self.check_chart_kind(id, CHARTS)?;
                Ok(self
                    .file(&self.chart_path(id))
                    .context("Нет файла chart.xml")?
                    .to_owned())
            }
            "xlsx" | "csv" | "tsv" => {
                let tables = if self.is_chart_set(id) {
                    ensure!(ext == "xlsx", "Для набора выберите XLSX");
                    self.placements(id)?.into_iter().map(|p| p.chart).collect()
                } else {
                    vec![id]
                };
                let grids = tables
                    .into_iter()
                    .map(|chart| Ok(self.chart(chart)?.data(self)?.grid(self.chart_name(chart))))
                    .collect::<Result<Vec<_>>>()?;
                if ext == "xlsx" {
                    Grid::xlsx(&grids)
                } else {
                    grids[0].bytes(ext)
                }
            }
            "pdf" => render::pdf_pages(1, |_| Ok((self.chart_svg(id)?, 841.89, 595.28))),
            "svg" | "png" | "jpeg" | "jpg" => render::export_svg(self.chart_svg(id)?, ext, 2.),
            _ => bail!("Выберите .svg, .png, .jpg, .pdf, .xml, .xlsx, .csv или .tsv"),
        }
    }
}

impl Project {
    fn new_chart_element(&mut self, group: &str, name: &str) -> Result<Id> {
        self.db.expand_schema()?;
        ensure!(!name.trim().is_empty(), "Укажите название");
        let q = self.db.system(group);
        ensure!(q >= 0, "Нет системного классификатора графиков");
        let id = self.allocate();
        let prev = self.db.children(q, -1).last().copied().unwrap_or(-1);
        self.db.put_element(id, q, name.trim(), -1, prev);
        Ok(id)
    }
    pub(crate) fn chart_shell(&mut self, name: &str) -> Result<Id> {
        self.new_chart_element(CHARTS, name)
    }
    pub fn add_chart(&mut self, name: &str, c: &Chart) -> Result<Id> {
        let mut next = self.clone();
        let id = next.chart_shell(name)?;
        next.update_chart(id, name, c)?;
        *self = next;
        Ok(id)
    }
    pub fn update_chart(&mut self, id: Id, name: &str, c: &Chart) -> Result<()> {
        self.db.check_chart_kind(id, CHARTS)?;
        ensure!(!name.trim().is_empty(), "Укажите название графика");
        let xml = c.xml()?;
        self.db.put_file(&self.db.chart_path(id), xml)?;
        self.db.rename_element(id, name.trim());
        Ok(())
    }
    pub fn add_chart_set(&mut self, name: &str, entries: &[Placement]) -> Result<Id> {
        let mut next = self.clone();
        let id = next.new_chart_element(SETS, name)?;
        next.update_chart_set(id, name, entries)?;
        *self = next;
        Ok(id)
    }
    pub fn update_chart_set(&mut self, id: Id, name: &str, entries: &[Placement]) -> Result<()> {
        self.db.check_chart_kind(id, SETS)?;
        ensure!(!name.trim().is_empty(), "Укажите название набора");
        ensure!(entries.len() <= 128, "В наборе более 128 графиков");
        let mut checked = BTreeSet::new();
        for p in entries {
            self.db.check_chart_kind(p.chart, CHARTS)?;
            ensure!(checked.insert(p.chart), "График уже входит в набор");
            ensure!(p.rect.valid(), "Некорректное положение графика");
        }
        self.db.rename_element(id, name.trim());
        let mut old = self
            .db
            .chart_links(SET, id)
            .into_iter()
            .map(|link| {
                (
                    self.db
                        .value("longs", link, self.db.attr(CHART))
                        .map_or(-1, |r| r.id("VALUE")),
                    link,
                )
            })
            .collect::<BTreeMap<_, _>>();
        for placement in entries {
            let link = old.remove(&placement.chart).unwrap_or_else(|| {
                let link = self.allocate();
                self.db.push(
                    "elements",
                    row! {"ELEMENT_ID":link,"ELEMENT_NAME":"","QUALIFIER_ID":self.db.system(LINKS)},
                );
                link
            });
            let Rect { x, y, w, h } = placement.rect;
            for (field, val) in BOUNDS.into_iter().zip([x, y, w, h]) {
                self.db.set_simple("doubles", link, field, val);
            }
            self.db.set_simple("longs", link, CHART, placement.chart);
            self.db.set_simple("longs", link, SET, id);
        }
        self.db.remove_elements(&old.into_values().collect());
        Ok(())
    }
    pub fn delete_chart(&mut self, id: Id) -> Result<()> {
        let (group, field) = if self.db.is_chart_set(id) {
            (SETS, SET)
        } else {
            (CHARTS, CHART)
        };
        self.db.check_chart_kind(id, group)?;
        self.db.ensure_chart_unused(id)?;
        ensure!(
            self.db.children(self.db.system(group), id).is_empty(),
            "Переместите дочерние графики"
        );
        let mut deletion = self
            .db
            .chart_links(field, id)
            .into_iter()
            .collect::<BTreeSet<_>>();
        deletion.insert(id);
        self.db.move_item(id, -1, usize::MAX)?;
        self.db.remove_elements(&deletion);
        Ok(())
    }
}

/// A regular default grid. All dimensions remain editable after creation.
pub fn layout(ids: &[Id]) -> Vec<Placement> {
    let columns = (ids.len() as f64).sqrt().ceil().max(1.) as usize;
    ids.iter()
        .enumerate()
        .map(|(i, &chart)| Placement {
            chart,
            rect: Rect::new(
                (i % columns) as f64 * 820.,
                (i / columns) as f64 * 540.,
                800.,
                520.,
            ),
        })
        .collect()
}
