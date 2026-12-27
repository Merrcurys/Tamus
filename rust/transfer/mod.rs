//! Copy diagrams between independent Ramus projects. Allocate fresh keys
//! for every kind of object before writing links. A failed transfer never
//! publishes a half-written page or replaces a user's existing data.
mod catalogs;
mod charts;
pub use catalogs::{CatalogBatch, CatalogChoice, CatalogResult, ChartChoice, MatchMode};
mod diagrams;
mod plan;
mod schema;
mod values;
use crate::formula::{Reference, Target};
use crate::{Database, End, Id, Model, Page, Project, Row};
use anyhow::{Context, Result, ensure};
use plan::Plan;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Copy the entire user catalog subsystem, even unreferenced items.
    pub all_catalogs: bool,
    /// Reuse existing entries only on exact hierarchical matches.
    pub reuse: bool,
    /// Exclude binary files, retaining textual descriptions.
    pub omit_files: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub root: Id,
    pub sheets: usize,
    pub blocks: usize,
    pub arrows: usize,
    pub items: usize,
    pub reused: usize,
    pub files: usize,
    pub formulas: usize,
    pub pairs: usize,
    pub stubs: usize,
    pub external: usize,
}
impl std::fmt::Display for Summary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Листов {} · блоков {} · стрелок {} · элементов {} · файлов {} · формул {}",
            self.sheets, self.blocks, self.arrows, self.items, self.files, self.formulas
        )?;
        for (label, n) in [
            ("совпадений", self.reused),
            ("соединено", self.pairs),
            ("свободных концов", self.stubs),
            ("внешних ссылок без цели", self.external),
        ] {
            if n > 0 {
                write!(f, " · {label} {n}")?;
            }
        }
        Ok(())
    }
}

struct Copy<'a> {
    src: &'a Database,
    dst: &'a mut Project,
    plan: Plan,
    options: Options,
    ids: BTreeMap<Id, Id>,
    attrs: BTreeMap<Id, Id>,
    groups: BTreeMap<Id, Id>,
    existing: BTreeSet<Id>,
    existing_groups: BTreeSet<Id>,
    /// Allocated chart shells are private to the pending transfer until all sources resolve.
    charts: Option<BTreeMap<Id, Id>>,
    stats: Summary,
}

fn unique(base: &str, mut used: impl FnMut(&str) -> bool) -> String {
    let mut name = base.to_owned();
    for i in 2.. {
        if !used(&name) {
            break;
        }
        name = format!("{base} ({i})");
    }
    name
}

impl Project {
    /// The new file is built from an empty schema, never by serializing
    /// the entire project and hiding unwanted pages in the UI.
    pub fn copy_branch(&self, id: Id, options: Options) -> Result<(Project, Summary)> {
        let selected = diagrams::branch(self, id)?;
        let mut out = Project::empty();
        let db = self.to_database()?;
        let mut stats = out.transfer(&db, selected, None, options)?;
        if !self.models.iter().any(|m| m.root == id) {
            diagrams::complete_branch(&mut out, stats.root, &mut stats)?;
        }
        out.materialize()?;
        Ok((out, stats))
    }
    /// Insert a source model as a new model or as the decomposition of a
    /// leaf in this project. The caller chooses one source model explicitly.
    pub fn import_model(
        &mut self,
        source: &Project,
        source_root: Id,
        under: Option<Id>,
        options: Options,
    ) -> Result<Summary> {
        let model = source
            .models
            .iter()
            .find(|m| m.root == source_root)
            .context("Укажите модель из файла")?;
        let mut next = self.clone();
        let stats = next.transfer(&source.to_database()?, model.clone(), under, options)?;
        *self = next;
        Ok(stats)
    }
    fn transfer(
        &mut self,
        db: &Database,
        model: Model,
        under: Option<Id>,
        options: Options,
    ) -> Result<Summary> {
        model.ensure_consistent()?;
        self.materialize()?;
        self.prepare_tree()?;
        let plan = Plan::new(db, &model, options)?;
        let mut parent = None;
        let new_model = under.is_none();
        let (root, q) = if let Some(id) = under {
            ensure!(
                self.page(id).is_none_or(|d| !d.has_content()),
                "Вставка возможна на пустой лист. Существующую схему можно сохранить отдельно"
            );
            let destination = self
                .models
                .iter()
                .find_map(|m| {
                    if m.root == id {
                        return Some((None, m.qualifier));
                    }
                    m.pages
                        .values()
                        .find(|d| d.block(id).is_some_and(|b| b.process()))
                        .map(|d| (Some(d.id), m.qualifier))
                })
                .context("Укажите процесс или пустую модель")?;
            parent = destination.0;
            (id, destination.1)
        } else {
            let title = if model.name.trim().is_empty() {
                "Новая модель"
            } else {
                model.name.trim()
            };
            let name = unique(title, |s| {
                self.model_tree().iter().any(|n| n.name == s)
                    || self.catalogs().iter().any(|r| r.get("QUALIFIER_NAME") == s)
            });
            let root = self.add_model(&name, model.pages[&model.root].notation)?;
            (root, self.model(root).unwrap().qualifier)
        };
        if !new_model && db.dfds_title(model.qualifier).is_some() && self.db.dfds_title(q).is_none()
        {
            let target = self
                .models
                .iter()
                .find(|m| m.qualifier == q)
                .context("Нет модели назначения")?
                .root;
            self.enable_dfds_names(target)?;
        }
        let mut copy = Copy {
            src: db,
            dst: self,
            options,
            plan,
            ids: BTreeMap::new(),
            attrs: BTreeMap::new(),
            groups: BTreeMap::from([(model.qualifier, q)]),
            existing: BTreeSet::new(),
            existing_groups: BTreeSet::new(),
            charts: None,
            stats: Summary {
                root,
                ..Default::default()
            },
        };
        if !new_model {
            copy.existing_groups.insert(model.qualifier);
        }
        copy.allocate_diagram(&model, root);
        copy.schema(Some(model.qualifier))?;
        copy.catalog_elements()?;
        copy.diagrams(model, root, new_model)?;
        copy.dst.materialize()?;
        copy.nested()?;
        copy.values()?;
        copy.rules()?;
        copy.dst.refresh_titles();
        if let Some(parent) = parent {
            diagrams::join(copy.dst, parent, root, &mut copy.stats)?;
        }
        copy.dst.materialize()?;
        Ok(copy.stats)
    }
}
