//! Ramus stores folders and model shortcuts in a common classifier.
//! Public model keys are the root diagram IDs, so legacy files without a
//! shortcut can still be browsed and moved before their first modern save.
use crate::{Database, Id, Model, Project};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

const TREE: &str = "F_MODEL_TREE";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelEntry {
    pub key: Id,
    pub parent: Id,
    pub depth: usize,
    pub name: String,
    /// None is a folder. A model's key is also its root diagram ID.
    pub qualifier: Option<Id>,
}

impl Database {
    fn model_target(&self, node: Id) -> Option<Id> {
        self.value("longs", node, self.attr("QualifierId"))
            .map(|r| r.id("VALUE"))
            .filter(|id| *id >= 0)
    }

    pub(crate) fn model_entries(&self, models: &[Model]) -> Vec<ModelEntry> {
        let q = self.system(TREE);
        let mut out = vec![];
        let mut missing = models
            .iter()
            .map(|m| (m.qualifier, m))
            .collect::<BTreeMap<_, _>>();
        if let Some(tree) = self.qualifier(q) {
            let name = tree.id("ATTRIBUTE_FOR_NAME");
            for (id, depth) in self.item_tree(q) {
                let target = self.model_target(id);
                let (key, title) = if let Some(qualifier) = target {
                    let Some(m) = missing.remove(&qualifier) else {
                        continue;
                    };
                    (m.root, m.name.clone())
                } else {
                    let mut text = self.cell(id, name);
                    if text.is_empty() {
                        text = self.label(id).to_string();
                    }
                    (id, text)
                };
                out.push(ModelEntry {
                    key,
                    parent: self.parent(id).max(-1),
                    depth,
                    name: title,
                    qualifier: target,
                });
            }
        }
        for m in models.iter().filter(|m| missing.contains_key(&m.qualifier)) {
            out.push(ModelEntry {
                key: m.root,
                parent: -1,
                depth: 0,
                name: m.name.clone(),
                qualifier: Some(m.qualifier),
            });
        }
        out
    }

    pub(crate) fn sort_models(&self, models: &mut [Model]) {
        if models.len() < 2 {
            return;
        }
        let order = self
            .model_entries(models)
            .into_iter()
            .enumerate()
            .map(|(i, e)| (e.key, i))
            .collect::<BTreeMap<_, _>>();
        models.sort_by_key(|m| order.get(&m.root).copied().unwrap_or(usize::MAX));
    }

    // Expand only when the project already uses a modern tree. Java creates
    // these rows only the first time its plugin adds the tree to the schema.
    pub(crate) fn fill_model_tree(&mut self, models: &[Model], next: &mut Id) -> Result<()> {
        let tree = self.system(TREE);
        if tree < 0 || models.is_empty() {
            return Ok(());
        }
        let mut prev = None;
        for m in models {
            if self.qualifier_node(TREE, m.qualifier).is_some() {
                continue;
            }
            let last =
                *prev.get_or_insert_with(|| self.children(tree, -1).last().copied().unwrap_or(-1));
            let id = *next;
            *next = next
                .checked_add(1)
                .context("Слишком большой номер модели")?;
            self.put_element(id, tree, &m.name, -1, last);
            self.set_simple("longs", id, "QualifierId", m.qualifier);
            prev = Some(id);
        }
        Ok(())
    }

    fn folder(&self, id: Id) -> bool {
        id > 0
            && self
                .element(id)
                .is_some_and(|r| r.qualifier() == self.system(TREE))
            && self.model_target(id).is_none()
    }
    fn detach_node(&mut self, node: Id) {
        let q = self.system(TREE);
        let parent = self.parent(node);
        let mut rest = self.children(q, parent);
        rest.retain(|&n| n != node);
        self.reorder(parent, &rest);
    }
}

impl Project {
    pub fn model_tree(&self) -> Vec<ModelEntry> {
        self.db.model_entries(&self.models)
    }

    pub(crate) fn prepare_tree(&mut self) -> Result<()> {
        self.db.expand_schema()?;
        self.db.fill_model_tree(&self.models, &mut self.next_id)
    }

    fn target_node(&self, key: Id) -> Result<Id> {
        if self.db.folder(key) {
            return Ok(key);
        }
        let m = self
            .models
            .iter()
            .find(|m| m.root == key)
            .context("Нет модели или папки")?;
        self.db
            .qualifier_node(TREE, m.qualifier)
            .context("У модели нет записи в дереве")
    }

    pub fn add_model_folder(&mut self, parent: Id, name: &str) -> Result<Id> {
        let name = name.trim();
        self.check_tree_name(-1, name)?;
        ensure!(parent == -1 || self.db.folder(parent), "Укажите папку");
        self.prepare_tree()?;
        let tree = self.db.system(TREE);
        let prev = self.db.children(tree, parent).last().copied().unwrap_or(-1);
        let id = self.allocate();
        self.db.put_element(id, tree, name, parent, prev);
        Ok(id)
    }

    pub fn move_model_entry(&mut self, key: Id, folder: Id, index: usize) -> Result<()> {
        ensure!(folder == -1 || self.db.folder(folder), "Укажите папку");
        self.prepare_tree()?;
        let node = self.target_node(key)?;
        self.db.move_item(node, folder, index)?;
        self.db.sort_models(&mut self.models);
        Ok(())
    }

    pub(crate) fn check_tree_name(&self, key: Id, name: &str) -> Result<()> {
        ensure!(!name.trim().is_empty(), "Укажите название");
        ensure!(
            !self
                .model_tree()
                .iter()
                .any(|e| e.key != key && e.name == name),
            "Модель или папка с таким названием уже есть"
        );
        Ok(())
    }

    pub fn rename_model_entry(&mut self, key: Id, name: &str) -> Result<()> {
        let name = name.trim();
        self.check_tree_name(key, name)?;
        let mut copy = self.clone();
        let old = self
            .model_tree()
            .into_iter()
            .find(|e| e.key == key)
            .context("Нет модели или папки")?
            .name;
        if old == name {
            return Ok(());
        }
        // A legacy model may have no shortcut or even no tree classifier.
        // Its title already lives on the qualifier. Adding a tree would
        // upgrade unrelated tables and change how Java reads this project.
        if let Some(m) = copy.models.iter_mut().find(|m| m.root == key) {
            m.name = name.to_owned();
            let q = m.qualifier;
            copy.db
                .edit("qualifiers")
                .iter_mut()
                .find(|r| r.qualifier() == q && r.live())
                .context("Нет классификатора модели")?
                .set("QUALIFIER_NAME", name);
            if let Some(node) = copy.db.qualifier_node(TREE, q) {
                copy.db.rename_element(node, name);
            }
        } else {
            let node = copy.target_node(key)?;
            copy.db.rename_element(node, name);
        }
        // Standard forms address model groups by literal name, including
        // lists of groups. Keep selectors up to date, leaving scripts alone.
        if !old.is_empty() {
            for report in copy.db.reports() {
                let Ok(mut template) = copy.db.report_template(report.id) else {
                    continue;
                };
                let old_value = template.props.get("ReportFunction");
                let new_value = if old_value == old {
                    name.to_string()
                } else {
                    old_value
                        .split_inclusive(['|', ';', '\n'])
                        .map(|s| {
                            let head = s.trim_end_matches(['|', ';', '\n']).trim();
                            if head == old {
                                s.replacen(head, name, 1)
                            } else {
                                s.to_owned()
                            }
                        })
                        .collect::<String>()
                };
                let selector_changed = old_value != new_value;
                let path_changed = copy.model(key).is_some()
                    && crate::report::rename_qualifier(&mut template, &old, name);
                if selector_changed || path_changed {
                    if selector_changed {
                        template.props.set("ReportFunction", new_value);
                    }
                    copy.db.update_report_bindings(report.id, &template)?;
                }
            }
        }
        *self = copy;
        Ok(())
    }

    pub fn check_model_removal(&self, key: Id) -> Result<()> {
        let entry = self
            .model_tree()
            .into_iter()
            .find(|e| e.key == key)
            .context("Нет модели или папки")?;
        if let Some(q) = entry.qualifier {
            let model = self.model(key).context("Нет модели")?;
            ensure!(
                model.pages.values().all(|d| d.blocks.is_empty()),
                "Сначала удалите блоки и декомпозицию модели"
            );
            ensure!(
                !self
                    .db
                    .rows("other_element_properties")
                    .iter()
                    .any(|r| r.id("QUALIFIER") == q)
                    && !self
                        .db
                        .rows("element_list_properties")
                        .iter()
                        .any(|r| r.id("QUALIFIER1") == q || r.id("QUALIFIER2") == q),
                "На модель ссылается атрибут или матричная проекция"
            );
        } else {
            ensure!(
                self.db.children(self.db.system(TREE), key).is_empty(),
                "Папка не пуста"
            );
        }
        for r in self.db.reports() {
            if let Ok(t) = self.db.report_template(r.id) {
                let by_id = entry.qualifier.is_some() && t.qualifier() == entry.qualifier;
                let by_name = !entry.name.is_empty()
                    && t.props
                        .get("ReportFunction")
                        .split(['|', ';', '\n'])
                        .any(|s| s.trim() == entry.name);
                ensure!(
                    !by_id && !by_name,
                    "На этот раздел ссылается отчёт «{}»",
                    r.name
                );
            }
        }
        Ok(())
    }

    pub fn delete_model_entry(&mut self, key: Id) -> Result<()> {
        self.check_model_removal(key)?;
        let mut copy = self.clone();
        // Materialize newly created models before retiring them. This lets
        // the delta writer remove the root and unattached sectors as well.
        copy.prepare_tree()?;
        copy.materialize()?;
        let node = copy.target_node(key)?;
        copy.db.detach_node(node);
        if copy.db.folder(node) {
            copy.db.remove_elements(&BTreeSet::from([node]));
        } else {
            let q = copy.model(key).context("Нет модели")?.qualifier;
            ensure!(
                copy.db.items(q).is_empty(),
                "В классификаторе модели остались элементы"
            );
            copy.models.retain(|m| m.root != key);
            copy.materialize()?;
        }
        *self = copy;
        Ok(())
    }

    /// The original report engine accepts the name of a folder, a single
    /// model or a list of either separated by '|'.
    pub fn selected_models(&self, selector: &str) -> Result<BTreeSet<Id>> {
        let selector = selector.trim();
        if selector.is_empty() || selector == "[ALL MODELS]" {
            return Ok(self.models.iter().map(|m| m.root).collect());
        }
        let names = selector
            .split(['|', ';', '\n'])
            .map(str::trim)
            .collect::<BTreeSet<_>>();
        let mut roots = BTreeSet::new();
        let mut selected_depth = usize::MAX;
        let mut found = false;
        for e in self.model_tree() {
            if e.depth <= selected_depth {
                selected_depth = usize::MAX;
                if names.contains(e.name.as_str()) || selector == e.name {
                    selected_depth = e.depth;
                    found = true;
                }
            }
            if selected_depth != usize::MAX && e.qualifier.is_some() {
                roots.insert(e.key);
            }
        }
        ensure!(found, "Не найдена модель или папка «{selector}»");
        Ok(roots)
    }

    /// Attribute edits made in a table and edits made on a diagram must
    /// share a title, including across undo/redo and subsequent saves.
    pub fn set_user_cell(&mut self, id: Id, attr: Id, text: &str) -> Result<()> {
        let q = self.db.element(id).context("Нет элемента")?.qualifier();
        self.db.set_cell(id, attr, text)?;
        if self
            .db
            .qualifier(q)
            .is_some_and(|r| r.id("ATTRIBUTE_FOR_NAME") == attr)
            && let Some(m) = self.models.iter_mut().find(|m| m.qualifier == q)
            && let Some(block) = m
                .pages
                .values_mut()
                .flat_map(|d| &mut d.blocks)
                .find(|b| b.id == id)
        {
            block.name = text.to_owned();
        }
        self.refresh_titles();
        Ok(())
    }
}
