//! A reusable drawing is a projection onto a **fresh** project, never a
//! filtered copy of a customer's database. Keep only the selected sheet.
use crate::{
    Database, End, Id, Page, Project,
    catalog::stream_status,
    transfer::{Options, Summary},
};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug)]
pub struct Sheet {
    project: Project,
}

impl Sheet {
    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn page(&self) -> &Page {
        let model = &self.project.models[0];
        &model.pages[&model.root]
    }

    pub fn apply(
        &self,
        destination: &mut Project,
        under: Option<Id>,
        reuse: bool,
    ) -> Result<Summary> {
        destination.import_model(
            &self.project,
            self.page().id,
            under,
            Options {
                reuse,
                omit_files: true,
                all_catalogs: false,
            },
        )
    }

    pub(super) fn restore(bytes: &[u8], name: &str) -> Result<Self> {
        let saved = Project::from_rsf(bytes)?;
        let id = saved.models.first().context("В шаблоне нет модели")?.root;
        // Project again on read. Even a modified local library cannot sneak
        // in arbitrary database columns, actions, attachments or subpages.
        saved.sheet_template(id, name, true)
    }
}

impl Project {
    /// Preserve visible labels even without the optional classifier rows.
    /// No source project attributes, history, reports or attachments survive.
    pub fn sheet_template(&self, id: Id, name: &str, records: bool) -> Result<Sheet> {
        let src = self.page(id).context("Нет листа для шаблона")?;
        ensure!(src.has_content(), "На листе пока нет объектов");
        let mut out = Project::empty();
        let root = out.add_model(name, src.notation)?;
        if src.blocks.iter().any(|b| !b.long_name.is_empty()) {
            out.enable_dfds_names(root)?;
        }
        let mut page = Page::new(root, src.notation);
        page.size.clone_from(&src.size);
        page.notes.clone_from(&src.notes);
        let mut blocks = BTreeMap::new();
        for b in &src.blocks {
            ensure!(
                blocks.insert(b.id, out.allocate()).is_none(),
                "Номер блока повторяется"
            );
        }
        let mut links = Links::new(&self.db, records);
        for b in &src.blocks {
            let mut next = b.clone();
            next.id = blocks[&b.id];
            next.owner = if b.dfds_role() {
                blocks.get(&b.owner).copied().unwrap_or(-1)
            } else {
                links.record(&mut out, b.owner)?
            };
            next.link = if b.link >= 0
                && self
                    .db
                    .element(b.link)
                    .is_some_and(|r| r.qualifier() == self.db.system("F_STREAMS"))
            {
                if !records && b.dfds_role() && b.name.is_empty() {
                    next.name = self.model(id).unwrap().role_title(b).to_owned();
                }
                if records {
                    links.stream(&mut out, b.link)?
                } else {
                    -1
                }
            } else {
                links.record(&mut out, b.link)?
            };
            page.blocks.push(next);
        }
        let mut joints = BTreeMap::new();
        for arrow in &src.arrows {
            let mut next = arrow.clone();
            next.id = out.allocate();
            next.cross = [-1; 2];
            next.stream = links.stream(&mut out, arrow.stream)?;
            if !records {
                next.derived = false;
            }
            for end in [&mut next.a, &mut next.b] {
                match end {
                    End::Block(i, ..) => {
                        *i = *blocks.get(i).context("Стрелка ведёт на другой лист")?
                    }
                    End::Joint(i, _) => *i = *joints.entry(*i).or_insert_with(|| out.new_joint()),
                    _ => {}
                }
            }
            page.arrows.push(next);
        }
        out.models[0].pages.insert(root, page);
        out.models[0].ensure_consistent()?;
        out.refresh_titles();
        out.materialize()?;
        out.refresh_display();
        Ok(Sheet { project: out })
    }
}

/// Map just the paths of referenced items. Do not copy siblings, cells,
/// pictures, formulas or fields from the source classifier.
struct Links<'a> {
    db: &'a Database,
    enabled: bool,
    streams: BTreeMap<Id, Id>,
    groups: BTreeMap<Id, Id>,
    items: BTreeMap<Id, Id>,
}
impl<'a> Links<'a> {
    fn new(db: &'a Database, enabled: bool) -> Self {
        Self {
            db,
            enabled,
            streams: BTreeMap::new(),
            groups: BTreeMap::new(),
            items: BTreeMap::new(),
        }
    }

    fn group(&mut self, out: &mut Project, q: Id) -> Result<Id> {
        if let Some(&v) = self.groups.get(&q) {
            return Ok(v);
        }
        let src = self
            .db
            .qualifier(q)
            .context("Не найден классификатор записи")?;
        ensure!(
            !src.flag("QUALIFIER_SYSTEM"),
            "В шаблон нельзя включить системную запись"
        );
        let name = src.get("QUALIFIER_NAME");
        let id = out.add_catalog(name).with_context(|| {
            format!(
                "Классификатор «{name}». Попробуйте другое имя шаблона или отключите состав потоков"
            )
        })?;
        self.groups.insert(q, id);
        Ok(id)
    }

    fn record(&mut self, out: &mut Project, id: Id) -> Result<Id> {
        if id < 0 || !self.enabled {
            return Ok(-1);
        }
        if let Some(&v) = self.items.get(&id) {
            return Ok(v);
        }
        if let Some(q) = self.db.stream_catalog(id) {
            let q = self.group(out, q)?;
            let node = out.stream_catalog_node(q)?;
            self.items.insert(id, node);
            return Ok(node);
        }
        let q = self
            .db
            .element(id)
            .with_context(|| format!("Не найдена запись №{id}"))?
            .qualifier();
        let catalog = self.group(out, q)?;
        let mut chain = Vec::new();
        let mut seen = BTreeSet::new();
        let mut current = id;
        while current >= 0 && !self.items.contains_key(&current) {
            ensure!(seen.insert(current), "Цикл в пути записи №{id}");
            ensure!(
                self.db.element(current).is_some_and(|r| r.qualifier() == q),
                "Неверный родитель записи №{id}"
            );
            chain.push(current);
            current = self.db.parent(current);
        }
        let mut parent = self.items.get(&current).copied().unwrap_or(-1);
        for i in chain.into_iter().rev() {
            parent = out.add_item(catalog, parent, self.db.label(i))?;
            self.items.insert(i, parent);
        }
        Ok(parent)
    }

    fn stream(&mut self, out: &mut Project, id: Id) -> Result<Id> {
        if id < 0 {
            return Ok(-1);
        }
        if let Some(&v) = self.streams.get(&id) {
            return Ok(v);
        }
        let dst = out.allocate();
        self.streams.insert(id, dst);
        let name = if self.enabled { self.db.label(id) } else { "" };
        out.db
            .put_element(dst, out.db.system("F_STREAMS"), name, -1, -1);
        if self.enabled {
            let attr = out.db.attr("F_STREAM_ADDED");
            for (record, raw) in self.db.stream_items(id) {
                let item = self.record(out, record)?;
                // Legacy sector keys belong to another drawing.
                out.db.add_stream_link(dst, attr, item, stream_status(&raw));
            }
        }
        Ok(dst)
    }
}
