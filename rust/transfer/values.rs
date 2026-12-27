use super::*;

impl Copy<'_> {
    pub(super) fn values(&mut self) -> Result<()> {
        // A whole classifier link only needs the schema and the catalog node.
        // Do not implicitly export all its records with the selected branch.
        for (&node, q) in &self.plan.catalog_nodes {
            let dest = *self
                .groups
                .get(q)
                .context("Не перенесён связанный классификатор")?;
            self.ids.insert(node, self.dst.stream_catalog_node(dest)?);
        }
        for &stream in &self.plan.streams {
            let id = self.ids[&stream];
            if self.dst.db.element(id).is_none() {
                self.dst.db.put_element(
                    id,
                    self.dst.db.system("F_STREAMS"),
                    self.src.label(stream),
                    -1,
                    -1,
                );
            }
            let added = self.dst.db.attr("F_STREAM_ADDED");
            for (item, status) in self.src.stream_items(stream) {
                if let Some(&other) = self.ids.get(&item) {
                    self.dst.db.add_stream_link(id, added, other, &status);
                } else {
                    self.stats.external += 1;
                }
            }
        }
        // Copy typed scalar rows rather than formatting and parsing their
        // display strings. This preserves price history, UTC dates and nulls.
        for table in [
            "texts",
            "dfds_names",
            "longs",
            "doubles",
            "dates",
            "booleans",
            "currencies",
            "prices",
            "variants",
            "attached_files",
            "other_elements",
        ] {
            for src in self.src.rows(table).iter().filter(|r| r.live()) {
                let element = src.element();
                if self.existing.contains(&element) || !self.plan.rows.contains(&element) {
                    continue;
                }
                let (Some(&id), Some(&a)) = (self.ids.get(&element), self.attrs.get(&src.attr()))
                else {
                    continue;
                };
                // The diagram store has already written each block's title
                // using the naming convention of the destination model.
                if self.plan.blocks.contains(&element)
                    && self
                        .src
                        .element(element)
                        .and_then(|r| self.src.qualifier(r.qualifier()))
                        .is_some_and(|q| q.id("ATTRIBUTE_FOR_NAME") == src.attr())
                {
                    continue;
                }
                if table == "attached_files" && self.options.omit_files {
                    continue;
                }
                let mut row = src.clone();
                row.set("ELEMENT_ID", id);
                row.set("ATTRIBUTE_ID", a);
                row.set("VALUE_BRANCH_ID", 0);
                if table == "attached_files" {
                    // A source machine's original path is private metadata.
                    let name = src
                        .get("NAME")
                        .rsplit(['/', '\\'])
                        .next()
                        .unwrap_or_default();
                    row.set("NAME", name);
                    row.set("PATH", "");
                }
                if table == "other_elements" {
                    let Some(&other) = self.ids.get(&src.id("OTHER_ELEMENT")) else {
                        self.stats.external += 1;
                        continue;
                    };
                    row.set("OTHER_ELEMENT", other);
                }
                if table == "variants" {
                    let value = self.src.cell(element, src.attr());
                    self.dst.db.set_cell_raw(id, a, &value)?;
                    continue;
                }
                if table == "prices" {
                    self.dst
                        .db
                        .upsert(table, &["ELEMENT_ID", "ATTRIBUTE_ID", "START_DATE"], row);
                } else {
                    self.dst
                        .db
                        .upsert(table, &["ELEMENT_ID", "ATTRIBUTE_ID"], row);
                }
            }
        }
        for r in self.src.rows("element_lists") {
            let (left, right) = (r.id("ELEMENT1_ID"), r.id("ELEMENT2_ID"));
            let Some(&a) = self.attrs.get(&r.attr()) else {
                continue;
            };
            if self.existing.contains(&left) && self.existing.contains(&right) {
                continue;
            }
            if let (Some(&l), Some(&r_id)) = (self.ids.get(&left), self.ids.get(&right)) {
                self.dst.db.upsert("element_lists",&["ATTRIBUTE_ID","ELEMENT1_ID","ELEMENT2_ID"],
                    row!{"ATTRIBUTE_ID":a,"ELEMENT1_ID":l,"ELEMENT2_ID":r_id,"CONNECTION_TYPE":r.get("CONNECTION_TYPE")});
            }
        }
        for (src, data) in self.src.files() {
            let Some(path) = src.trim_start_matches('/').strip_prefix("elements/") else {
                continue;
            };
            let mut parts = path.splitn(3, '/');
            let (Some(e), Some(a), Some(suffix)) = (
                parts.next().and_then(|v| v.parse::<Id>().ok()),
                parts.next().and_then(|v| v.parse::<Id>().ok()),
                parts.next(),
            ) else {
                continue;
            };
            if self.existing.contains(&e) || !self.plan.rows.contains(&e) {
                continue;
            }
            let (Some(&id), Some(&attr)) = (self.ids.get(&e), self.attrs.get(&a)) else {
                continue;
            };
            match self.src.kind(a) {
                "File" if !self.options.omit_files && suffix == "Core/file" => {
                    self.stats.files += 1
                }
                "HTMLText" if suffix == "Core/index.html" => {}
                "HTMLText" if !self.options.omit_files && suffix.starts_with("Core/") => {
                    self.stats.files += 1
                }
                _ => continue,
            }
            self.dst
                .db
                .put_file(&format!("elements/{id}/{attr}/{suffix}"), data.to_vec())?;
        }
        Ok(())
    }

    fn mapped_target(&self, target: Target, new: &BTreeSet<(Id, Id)>) -> Option<Target> {
        let attr = *self.attrs.get(&target.attribute())?;
        Some(match target {
            Target::Cell { element, .. } => {
                if self.existing.contains(&element) {
                    return None;
                }
                Target::Cell {
                    element: *self.ids.get(&element)?,
                    attribute: attr,
                }
            }
            Target::Column { qualifier, .. } => {
                if self.existing_groups.contains(&qualifier)
                    && !new.contains(&(qualifier, target.attribute()))
                {
                    return None;
                }
                Target::Column {
                    qualifier: *self.groups.get(&qualifier)?,
                    attribute: attr,
                }
            }
            Target::Table {
                qualifier, table, ..
            } => {
                if self.existing_groups.contains(&qualifier) && !new.contains(&(qualifier, table)) {
                    return None;
                }
                Target::Table {
                    qualifier: *self.groups.get(&qualifier)?,
                    table: *self.attrs.get(&table)?,
                    attribute: attr,
                }
            }
        })
    }

    pub(super) fn rules(&mut self) -> Result<()> {
        self.rules_for(&BTreeSet::new())
    }
    pub(super) fn rules_for(&mut self, new: &BTreeSet<(Id, Id)>) -> Result<()> {
        let library = crate::script::Library::load(self.src);
        for (target, source, automatic) in self.src.stored_rules() {
            let Some(dest) = self.mapped_target(target, new) else {
                continue;
            };
            let expr = library
                .parse(source)
                .context("Неподдерживаемая формула в переносимых данных")?;
            for path in expr.modules() {
                let original = self.src.file(path).context("Утерян модуль формулы")?;
                if let Some(known) = self.dst.db.file(path) {
                    ensure!(
                        known == original,
                        "В проекте есть другая версия модуля {path}"
                    );
                } else {
                    self.dst.db.put_file(path, original.to_vec())?;
                    if let Some(issue) = self
                        .dst
                        .db
                        .modules()
                        .into_iter()
                        .find(|m| path.ends_with(&format!("/{}", m.name)))
                        .and_then(|m| m.issue)
                    {
                        anyhow::bail!("Не удалось перенести {path} · {issue}")
                    }
                }
            }
            let mut replacements = BTreeMap::new();
            for r in expr.references() {
                let field = |a| {
                    self.attrs
                        .get(&a)
                        .copied()
                        .context("Формула ссылается на отсутствующее поле")
                };
                let replacement = match r {
                    Reference::Attribute(a) => Reference::Attribute(field(a)?),
                    Reference::Cell(id, a) => Reference::Cell(
                        *self
                            .ids
                            .get(&id)
                            .context("Формула ссылается на элемент за пределами ветки")?,
                        field(a)?,
                    ),
                    Reference::Table(t, a) => Reference::Table(field(t)?, field(a)?),
                    Reference::Element => Reference::Element,
                };
                replacements.insert(r, replacement);
            }
            let source = expr.names(|r| replacements[&r].code());
            self.dst.put_formula(dest, &source, automatic, false)?;
            self.stats.formulas += 1;
        }
        Ok(())
    }
}
