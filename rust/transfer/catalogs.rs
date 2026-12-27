//! A standalone classifier file is a real project with no models. Selection
//! starts at ordinary user records; the shared transfer plan follows parents,
//! links, matrices and calculation dependencies. A preview is the exact copy
//! that will be committed, including matches and implicit dependencies.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum MatchMode {
    #[default]
    Separate,
    Keep,
    Update,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogBatch {
    /// None selects the entire classifier. An explicit set selects only
    /// these records, their ancestors and any required dependencies.
    pub selected: BTreeMap<Id, Option<BTreeSet<Id>>>,
    pub mode: MatchMode,
    pub tables: bool,
    pub files: bool,
    /// Include linked charts without selecting any additional records.
    pub charts: bool,
}
impl Default for CatalogBatch {
    fn default() -> Self {
        Self {
            selected: BTreeMap::new(),
            mode: MatchMode::Separate,
            tables: true,
            files: false,
            charts: false,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogChoice {
    pub source: Id,
    pub destination: Id,
    pub name: String,
    pub requested: bool,
    pub explicit: usize,
    pub linked: usize,
    pub matched: usize,
    pub updated: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChartChoice {
    pub source: Id,
    pub destination: Id,
    pub original: String,
    pub name: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogResult {
    pub catalogs: Vec<CatalogChoice>,
    pub rows: usize,
    pub charts: Vec<ChartChoice>,
    pub kept_rows: usize,
    pub stats: Summary,
}
impl std::fmt::Display for CatalogResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Классификаторов {} · новых записей {} · совпадений {} · строк таблиц {} · файлов {} · формул {}",
            self.catalogs.len(),
            self.stats.items,
            self.stats.reused,
            self.rows,
            self.stats.files,
            self.stats.formulas
        )?;
        for (caption, value) in [
            (
                "к обновлению",
                self.catalogs.iter().map(|q| q.updated).sum(),
            ),
            ("пропущено строк в заполненных таблицах", self.kept_rows),
            ("графиков", self.charts.len()),
            ("ссылок без цели", self.stats.external),
        ] {
            if value > 0 {
                write!(f, " · {caption} {value}")?;
            }
        }
        Ok(())
    }
}
impl CatalogBatch {
    fn roots(&self, source: &Project) -> Result<BTreeSet<Id>> {
        ensure!(
            !self.selected.is_empty(),
            "Отметьте хотя бы один классификатор"
        );
        let choices = source
            .catalogs()
            .into_iter()
            .map(Row::qualifier)
            .collect::<BTreeSet<_>>();
        let mut roots = BTreeSet::new();
        for (&q, selection) in &self.selected {
            ensure!(
                choices.contains(&q),
                "Нет пользовательского классификатора №{q}"
            );
            if let Some(selected) = selection {
                ensure!(
                    !selected.is_empty(),
                    "Для классификатора №{q} не выбраны записи"
                );
                for &id in selected {
                    ensure!(
                        source
                            .db
                            .element(id)
                            .is_some_and(|r| r.qualifier() == q && r.live()),
                        "Запись №{id} не относится к классификатору №{q}"
                    );
                    roots.insert(id);
                }
            } else {
                roots.extend(source.db.items(q).into_iter().map(Row::element));
            }
        }
        Ok(roots)
    }
}
impl Project {
    /// No reports, model properties, or unrelated streams are serialized.
    pub fn copy_catalogs(&self, batch: &CatalogBatch) -> Result<(Project, CatalogResult)> {
        let mut project = Project::empty();
        let stats = project.receive_catalogs(self, batch)?;
        Ok((project, stats))
    }
    pub fn import_catalogs(
        &mut self,
        source: &Project,
        batch: &CatalogBatch,
    ) -> Result<CatalogResult> {
        let mut project = self.clone();
        let stats = project.receive_catalogs(source, batch)?;
        *self = project;
        Ok(stats)
    }
    fn receive_catalogs(
        &mut self,
        source: &Project,
        batch: &CatalogBatch,
    ) -> Result<CatalogResult> {
        let roots = batch.roots(source)?;
        ensure!(
            !batch.charts || batch.mode == MatchMode::Separate,
            "Для переноса графиков выберите «Создать отдельно»."
        );
        let db = source.to_database()?;
        let mut plan = Plan::catalogs(
            &db,
            batch.selected.keys().copied().collect(),
            roots.iter().copied().collect(),
            !batch.tables,
        )?;
        ensure!(
            plan.streams.is_empty(),
            "Связанные потоки можно перенести только вместе с моделью"
        );
        let tree = source.catalog_tree();
        // Bring along the folder path, without selecting siblings.
        for node in tree.iter().rev() {
            if node.parent >= 0 && plan.groups.contains(&node.qualifier) {
                plan.groups.insert(node.parent);
            }
        }
        self.materialize()?;
        self.prepare_tree()?;
        let old_fields = self
            .db
            .rows("qualifiers_attributes")
            .iter()
            .filter(|r| r.live())
            .map(|r| (r.qualifier(), r.attr()))
            .collect::<BTreeSet<_>>();
        let mut copy = Copy {
            src: &db,
            dst: self,
            plan,
            options: Options {
                all_catalogs: false,
                reuse: batch.mode != MatchMode::Separate,
                omit_files: !batch.files,
            },
            ids: BTreeMap::new(),
            attrs: BTreeMap::new(),
            groups: BTreeMap::new(),
            existing: BTreeSet::new(),
            existing_groups: BTreeSet::new(),
            charts: batch.charts.then(BTreeMap::new),
            stats: Summary::default(),
        };
        copy.schema(None)?;
        let mut added = BTreeSet::new();
        for entry in &tree {
            let q = entry.qualifier;
            let Some(&dest) = copy.groups.get(&q) else {
                continue;
            };
            if copy.existing_groups.contains(&q) {
                ensure!(
                    !(copy.dst.db.is_catalog_group(dest) && entry.records > 0),
                    "Вместо классификатора «{}» в проекте папка. Выберите отдельную копию",
                    entry.name
                );
                for field in db.columns(q) {
                    if let Some(&new) = copy.attrs.get(&field.attr())
                        && !old_fields.contains(&(dest, new))
                    {
                        added.insert((q, field.attr()));
                    }
                }
            } else if entry.parent >= 0 {
                let parent = copy
                    .groups
                    .get(&entry.parent)
                    .copied()
                    .context("Не перенесена папка классификатора")?;
                copy.dst
                    .move_catalog(dest, crate::catalog::CatalogDrop::Inside(parent))?;
            }
        }
        copy.catalog_elements()?;
        ensure!(
            roots.iter().all(|id| copy.ids.contains_key(id)),
            "Нарушена иерархия выбранных записей"
        );
        let update = if batch.mode == MatchMode::Update {
            copy.existing.intersection(&roots).copied().collect()
        } else {
            BTreeSet::new()
        };
        let mut catalogs = BTreeMap::new();
        for (&q, &dest) in &copy.groups {
            if db.qualifier(q).is_none_or(|r| r.flag("QUALIFIER_SYSTEM")) {
                continue;
            }
            let name = copy
                .dst
                .db
                .qualifier(dest)
                .context("Нет классификатора назначения")?
                .get("QUALIFIER_NAME")
                .to_string();
            catalogs.insert(
                q,
                CatalogChoice {
                    source: q,
                    destination: dest,
                    name,
                    requested: batch.selected.contains_key(&q),
                    explicit: 0,
                    linked: 0,
                    matched: 0,
                    updated: 0,
                },
            );
        }
        let mut moved = BTreeSet::new();
        let mut changed = Vec::new();
        for r in db.rows("elements").iter().filter(|r| r.live()) {
            let id = r.element();
            let Some(&mapped) = copy.ids.get(&id) else {
                continue;
            };
            let Some(c) = catalogs.get_mut(&r.qualifier()) else {
                continue;
            };
            if roots.contains(&id) {
                c.explicit += 1;
            } else {
                c.linked += 1;
            }
            c.matched += usize::from(copy.existing.contains(&id));
            c.updated += usize::from(update.contains(&id));
            if update.contains(&id) || !copy.existing.contains(&id) {
                moved.insert(mapped);
            }
            if update.contains(&id) {
                for attr in copy.dst.db.columns(c.destination) {
                    changed.push((mapped, attr.attr()));
                }
            }
        }
        // Never overwrite dependencies reached only by following a link. A
        // repeated update also must not append all table rows a second time.
        for id in &update {
            copy.existing.remove(id);
        }
        let mut keep = BTreeSet::new();
        for (parent, attr) in copy.plan.nested.values().copied().collect::<BTreeSet<_>>() {
            if update.contains(&parent)
                && let (Some(&owner), Some(&a)) = (copy.ids.get(&parent), copy.attrs.get(&attr))
                && !copy.dst.db.table_rows(owner, a).is_empty()
            {
                keep.insert((parent, attr));
            }
        }
        let mut kept_rows = 0;
        copy.plan.nested.retain(|_, pair| {
            if keep.contains(pair) {
                kept_rows += 1;
                false
            } else {
                true
            }
        });
        copy.nested()?;
        let rows = copy
            .plan
            .nested
            .keys()
            .filter(|r| copy.ids.contains_key(*r))
            .count();
        moved.extend(
            copy.plan
                .nested
                .keys()
                .filter_map(|r| copy.ids.get(r).copied()),
        );
        copy.clean_resources(&update)?;
        copy.values()?;
        // Keep destination rules for matched records and fields. Bring over
        // rules belonging to brand-new fields in an existing classifier.
        copy.existing.extend(update);
        copy.rules_for(&added)?;
        if batch.mode != MatchMode::Separate && !moved.is_empty() {
            copy.dst.db.recalculate_moved(&moved, &changed)?;
        }
        copy.dst.refresh_titles();
        let charts = copy.chart_values(batch, &roots)?;
        copy.dst.materialize()?;
        Ok(CatalogResult {
            catalogs: catalogs.into_values().collect(),
            rows,
            kept_rows,
            charts,
            stats: copy.stats,
        })
    }
}
impl Copy<'_> {
    fn clean_resources(&mut self, update: &BTreeSet<Id>) -> Result<()> {
        if update.is_empty() {
            return Ok(());
        }
        let mut replace = BTreeSet::new();
        for (path, _) in self.src.files() {
            let Some(id) = path
                .strip_prefix("elements/")
                .and_then(|path| path.strip_suffix("/Core/index.html"))
            else {
                continue;
            };
            let Some((e, a)) = id.split_once('/') else {
                continue;
            };
            let (Ok(e), Ok(a)) = (e.parse::<Id>(), a.parse::<Id>()) else {
                continue;
            };
            if update.contains(&e)
                && self.src.kind(a) == "HTMLText"
                && let Some(&dest) = self.attrs.get(&a)
            {
                replace.insert(format!("elements/{}/{dest}/Core", self.ids[&e]));
            }
        }
        let obsolete = self
            .dst
            .db
            .files()
            .filter_map(|(path, _)| {
                let (prefix, _) = path.split_once("/Core/")?;
                replace
                    .contains(&format!("{prefix}/Core"))
                    .then(|| path.to_owned())
            })
            .collect::<Vec<_>>();
        for path in obsolete {
            self.dst.db.remove_file(&path)?;
        }
        Ok(())
    }
}
