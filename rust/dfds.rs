//! Extra process data used by the DFDS notation. Ramus stores the two
//! parts of a name in a typed attribute, and the optional deadline in an
//! ordinary column chosen in the model preferences.
use crate::{Block, Database, Id, Model, Notation, Project};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

const KIND: &str = "DFDSName";
impl Database {
    pub(crate) fn dfds_attribute(&mut self, title: &str) -> Id {
        if let Some(a) = self.rows("attributes").iter().find(|r| {
            r.live()
                && !r.flag("ATTRIBUTE_SYSTEM")
                && r.get("ATTRIBUTE_NAME") == title
                && r.get("ATTRIBUTE_TYPE_PLUGIN_NAME") == "IDEF0"
                && r.get("ATTRIBUTE_TYPE_NAME") == KIND
        }) {
            return a.attr();
        }
        let id = self.next("attributes", "ATTRIBUTE_ID");
        self.push("attributes",row!{
            "ATTRIBUTE_ID":id,"ATTRIBUTE_NAME":title,"ATTRIBUTE_TYPE_PLUGIN_NAME":"IDEF0",
            "ATTRIBUTE_TYPE_NAME":KIND,"ATTRIBUTE_TYPE_COMPARABLE":"TRUE","ATTRIBUTE_SYSTEM":"FALSE"
        });
        id
    }
    pub fn dfds_title(&self, q: Id) -> Option<Id> {
        let a = self.qualifier(q)?.id("ATTRIBUTE_FOR_NAME");
        let row = self.attribute(a)?;
        (row.get("ATTRIBUTE_TYPE_NAME") == KIND && row.get("ATTRIBUTE_TYPE_PLUGIN_NAME") == "IDEF0")
            .then_some(a)
    }

    pub(crate) fn put_primary_name(&mut self, id: Id, attr: Id, name: &str) {
        if self.kind(attr) == KIND {
            // Column-wise upsert retains LONG_NAME, nullability and branch data.
            self.put_value("dfds_names", id, attr, row! {"SHORT_NAME":name});
        } else {
            self.put_value("texts", id, attr, row! {"VALUE":name});
        }
    }

    pub(crate) fn put_long_name(&mut self, id: Id, attr: Id, value: &str) {
        if self
            .value("dfds_names", id, attr)
            .is_some_and(|r| r.get("LONG_NAME") == value)
        {
            return;
        }
        self.put_value("dfds_names", id, attr, row! {"LONG_NAME":value});
    }
}
impl Project {
    /// Ramus stores the process link of a role separately from its stream.
    /// Detaching an imported role must work even when its old owner is gone.
    pub fn set_role_process(&mut self, page: Id, role: Id, process: Option<Id>) -> Result<usize> {
        let d = self.page_mut(page).context("Нет листа")?;
        if let Some(id) = process {
            ensure!(
                d.notation == Notation::Dfds && d.block(id).is_some_and(Block::process),
                "Выберите процесс на этом же листе DFDS"
            );
        }
        let b = d
            .blocks
            .iter_mut()
            .find(|b| b.id == role && b.dfds_role())
            .context("Выберите роль DFDS")?;
        let owner = process.unwrap_or(-1);
        if b.owner == owner {
            return Ok(0);
        }
        b.owner = owner;
        self.refresh_display();
        Ok(1)
    }

    pub fn refresh_display(&mut self) {
        for model in &mut self.models {
            model.refresh_display(&self.db);
        }
    }
    /// Explicitly switch a mixed model to a two-part naming column. Keep
    /// previous values, attribute identity, formulas and references intact.
    pub fn enable_dfds_names(&mut self, page: Id) -> Result<Id> {
        let m = self.model(page).context("Нет модели")?;
        let q = m.qualifier;
        if let Some(attr) = self.db.dfds_title(q) {
            return Ok(attr);
        }
        let mut next = self.clone();
        next.materialize()?;
        next.db.expand_schema()?;
        let mut title = "Название DFDS".to_owned();
        let mut idx = 1;
        while next
            .db
            .columns(q)
            .iter()
            .any(|a| a.get("ATTRIBUTE_NAME") == title)
        {
            idx += 1;
            title = format!("Название DFDS {idx}");
        }
        let attr = next.db.dfds_attribute(&title);
        next.db.associate(q, attr, false);
        for id in next
            .db
            .items(q)
            .into_iter()
            .map(|r| r.element())
            .collect::<Vec<_>>()
        {
            let name = next.db.label(id).to_owned();
            next.db.put_primary_name(id, attr, &name);
        }
        let qualifier = next
            .db
            .edit("qualifiers")
            .iter_mut()
            .find(|r| r.live() && r.qualifier() == q)
            .context("Нет таблицы процессов")?;
        qualifier.set("ATTRIBUTE_FOR_NAME", attr);
        *self = next;
        Ok(attr)
    }

    pub fn set_term_attribute(&mut self, page: Id, attr: Id) -> Result<()> {
        let model = self.model(page).context("Нет модели")?;
        if model.term_attribute == attr {
            return Ok(());
        }
        ensure!(
            attr == -1 || self.term_columns(page).iter().any(|r| r.attr() == attr),
            "Для срока выберите текст, число или дату из таблицы этой модели"
        );
        let m = self
            .models
            .iter_mut()
            .find(|m| m.pages.contains_key(&page))
            .unwrap();
        m.term_attribute = attr;
        m.refresh_display(&self.db);
        Ok(())
    }

    pub fn term_columns(&self, page: Id) -> Vec<&crate::Row> {
        let Some(m) = self.model(page) else {
            return vec![];
        };
        let primary = self
            .db
            .qualifier(m.qualifier)
            .map_or(-1, |r| r.id("ATTRIBUTE_FOR_NAME"));
        self.db
            .columns(m.qualifier)
            .into_iter()
            .filter(|a| {
                a.attr() != primary
                    && matches!(self.db.kind(a.attr()), "Text" | "Date" | "Double" | "Long")
            })
            .collect()
    }

    /// Create a regular text column to allow durations like "три рабочих дня".
    pub fn create_term_column(&mut self, page: Id) -> Result<Id> {
        let q = self.model(page).context("Нет модели")?.qualifier;
        let mut title = "Срок".to_owned();
        let mut idx = 1;
        while self
            .db
            .columns(q)
            .iter()
            .any(|r| r.get("ATTRIBUTE_NAME") == title)
        {
            idx += 1;
            title = format!("Срок {idx}");
        }
        let a = self.add_column(q, &title, "Text", -1)?;
        self.set_term_attribute(page, a)?;
        Ok(a)
    }
}

/// Read-only display values for the standalone Model used by all exporters.
/// Raw values remain in the classifier, even if a different column is selected.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Labels {
    terms: BTreeMap<Id, String>,
    roles: BTreeMap<Id, String>,
    assigned: BTreeMap<Id, Id>,
    role_titles: BTreeMap<Id, String>,
}
impl Model {
    pub(crate) fn refresh_display(&mut self, db: &Database) {
        let mut labels = Labels::default();
        // A single member in one attached role supplies \\role. Multiple
        // candidates remain ambiguous even when their labels coincide.
        let mut members = BTreeMap::<Id, Id>::new();
        let mut titles = None;
        if self.pages.values().any(|d| {
            d.notation == Notation::Dfds && d.blocks.iter().any(|b| b.dfds_role() && b.link >= 0)
        }) {
            let a = db.attr("F_STREAM_ADDED");
            for r in db
                .rows("any_to_any_elements")
                .iter()
                .filter(|r| r.live() && r.attr() == a)
            {
                members
                    .entry(r.element())
                    .and_modify(|id| *id = -1)
                    .or_insert(r.id("OTHER_ELEMENT"));
            }
        }
        for p in self.pages.values().filter(|p| p.notation == Notation::Dfds) {
            for b in &p.blocks {
                if self.term_attribute >= 0 {
                    let term = db.display_cell(b.id, self.term_attribute);
                    if !term.trim().is_empty() {
                        labels.terms.insert(b.id, term);
                    }
                }
                if b.dfds_role() {
                    if b.link >= 0 && b.name.trim().is_empty() {
                        let name = db.label(b.link);
                        let title = if name.trim().is_empty() {
                            titles
                                .get_or_insert_with(|| db.stream_titles())
                                .get(&b.link)
                                .cloned()
                                .unwrap_or_default()
                        } else {
                            name.to_owned()
                        };
                        labels.role_titles.insert(b.id, title);
                    }
                    if b.owner >= 0
                        && let Some(&member) = members.get(&b.link)
                    {
                        labels
                            .assigned
                            .entry(b.owner)
                            .and_modify(|id| *id = -1)
                            .or_insert(member);
                        if member >= 0 {
                            labels
                                .roles
                                .entry(member)
                                .or_insert_with(|| db.label(member).to_owned());
                        }
                    }
                } else if b.owner >= 0 {
                    labels
                        .roles
                        .entry(b.owner)
                        .or_insert_with(|| db.label(b.owner).to_owned());
                }
            }
        }
        if *self.display != labels {
            self.display = labels.into();
        }
    }

    pub fn role_title<'a>(&'a self, block: &'a Block) -> &'a str {
        self.display
            .role_titles
            .get(&block.id)
            .map_or(&block.name, String::as_str)
    }

    pub fn term(&self, block: Id) -> &str {
        self.display.terms.get(&block).map_or("", String::as_str)
    }

    pub fn dfds_text<'a>(&self, b: &Block, source: &'a str) -> std::borrow::Cow<'a, str> {
        let term = self.term(b.id);
        let owner = if b.owner >= 0 {
            b.owner
        } else {
            self.display.assigned.get(&b.id).copied().unwrap_or(-1)
        };
        let role = self.display.roles.get(&owner).map_or("", String::as_str);
        if !source.contains('\\') {
            return source.into();
        }
        // Substitutions are single-pass. A value from a classifier is never
        // evaluated as another template. Bound expansion of imported input.
        let mut remaining = source;
        let mut out = String::new();
        while let Some((before, after)) = remaining.split_once('\\') {
            let (value, rest) = if let Some(rest) = after.strip_prefix("role") {
                (role, rest)
            } else if let Some(rest) = after.strip_prefix("term").filter(|_| !term.is_empty()) {
                (term, rest)
            } else {
                ("\\", after)
            };
            if out.len() + before.len() + value.len() > 65_536 {
                return source.into();
            }
            out.push_str(before);
            out.push_str(value);
            remaining = rest;
        }
        out.push_str(remaining);
        out.into()
    }
}
