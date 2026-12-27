use super::*;
use crate::formula::{Reference, Target};

type Selection<'a> = BTreeMap<Slot, &'a MergeValue>;

impl ItemMerge {
    pub(super) fn commit(&self, p: &mut Project, choices: &[usize]) -> Result<()> {
        let mut decisions = choices.iter();
        let mut selected = Selection::new();
        for field in &self.fields {
            let at = if field.needs_decision() {
                *decisions.next().context("Не выбран вариант объединения")?
            } else {
                0
            };
            selected.insert(field.slot.clone(), &field.options[at]);
        }
        let mut dirty = BTreeSet::new();
        self.replace_values(&mut p.db, &selected)?;
        self.rewrite_edges(&mut p.db, &selected, &mut dirty)?;
        self.rewrite_links(&mut p.db, &mut dirty)?;
        self.rewrite_charts(&mut p.db)?;
        self.rewrite_formulas(p)?;
        self.reparent(&mut p.db)?;
        p.db.merge_cell_history(self.keep, &self.retired)?;
        p.db.remove_elements(&self.retired);
        for b in p
            .models
            .iter_mut()
            .flat_map(|m| m.pages.values_mut())
            .flat_map(|d| &mut d.blocks)
        {
            b.owner = self.map(b.owner);
            b.link = self.map(b.link);
        }
        dirty.extend(
            p.db.columns(self.q)
                .into_iter()
                .map(|a| (self.keep, a.attr())),
        );
        p.db.recalculate_merged(self.keep, &dirty.into_iter().collect::<Vec<_>>())?;
        p.refresh_titles();
        Ok(())
    }

    fn replace_values(&self, db: &mut Database, selected: &Selection<'_>) -> Result<()> {
        let name = db
            .qualifier(self.q)
            .context("Нет классификатора")?
            .id("ATTRIBUTE_FOR_NAME");
        let mut changed = BTreeSet::new();
        let mut prices = BTreeSet::new();
        for (slot, value) in selected.iter().filter(|(_, v)| v.item != self.keep) {
            match *slot {
                Slot::Name => {
                    changed.insert(name);
                }
                Slot::Field(a) => {
                    changed.insert(a);
                }
                Slot::Price(a, _) => {
                    prices.insert(a);
                }
                Slot::Icon => {
                    let attr = db.attr("HierarchicalAttribute");
                    db.put_value(
                        "hierarchicals",
                        self.keep,
                        attr,
                        row! {"ICON_ID":&value.data.label},
                    );
                }
                _ => {}
            }
        }
        // Replace the entire selected cell, including all of its files and
        // formula data. Unrelated cells keep their original bytes and types.
        let tables = db.tables.keys().cloned().collect::<Vec<_>>();
        for table in tables {
            if table == "prices" {
                continue;
            }
            let relevant = |r: &Row| {
                r.element() == self.keep
                    && changed.contains(&r.attr())
                    && (scalar(db.kind(r.attr())) == Some(&table)
                        || matches!(table.as_str(), "formulas" | "formula_dependences")
                        || META.contains(&table.as_str()))
            };
            if db.rows(&table).iter().any(relevant) {
                db.edit(&table)
                    .retain(|r| r.element() != self.keep || !changed.contains(&r.attr()));
            }
        }
        let prefix = format!("elements/{}/", self.keep);
        let files = db
            .files()
            .filter_map(|(path, _)| {
                let (field, _) = path.strip_prefix(&prefix)?.split_once('/')?;
                changed
                    .contains(&field.parse::<Id>().ok()?)
                    .then(|| path.to_owned())
            })
            .collect::<Vec<_>>();
        for path in files {
            db.remove_file(&path)?;
        }
        for (slot, value) in selected.iter().filter(|(_, v)| v.item != self.keep) {
            if !matches!(slot, Slot::Name | Slot::Field(_)) {
                continue;
            }
            for (key, row) in &value.data.rows {
                db.push(key, row.clone());
            }
            if matches!(slot, Slot::Name) {
                db.rename_element(self.keep, &value.data.label);
            }
            for (tail, bytes) in &value.data.files {
                db.put_file(&format!("{prefix}{tail}"), bytes.to_vec())?;
            }
        }
        // Prices have an independent history, not a single scalar value.
        for a in prices {
            let mut merged = BTreeMap::new();
            for r in db
                .rows("prices")
                .iter()
                .filter(|r| r.element() == self.keep && r.attr() == a)
            {
                merged.insert(crate::dates::comparable(r.get("START_DATE")), r.clone());
            }
            for (slot, val) in selected {
                if let Slot::Price(attr, date) = slot
                    && *attr == a
                {
                    merged.insert(date.clone(), val.data.rows[0].1.clone());
                }
            }
            db.edit("prices")
                .retain(|r| r.element() != self.keep || r.attr() != a);
            let mut rows = merged.into_values().collect::<Vec<_>>();
            rows.sort_by_cached_key(|r| crate::dates::instant(r.get("START_DATE")));
            for (i, mut row) in rows.into_iter().enumerate() {
                row.set("POSITION", i);
                db.push("prices", row);
            }
        }
        Ok(())
    }

    fn rewrite_edges(
        &self,
        db: &mut Database,
        selected: &Selection<'_>,
        dirty: &mut BTreeSet<(Id, Id)>,
    ) -> Result<()> {
        for (table, left, right) in [
            ("element_lists", "ELEMENT1_ID", "ELEMENT2_ID"),
            ("any_to_any_elements", "ELEMENT_ID", "OTHER_ELEMENT"),
        ] {
            let key = |r: &Row| {
                let x = self.map(r.id(left));
                let y = self.map(r.id(right));
                if table == "element_lists" {
                    Slot::Matrix(r.attr(), x, y)
                } else {
                    Slot::Relation(r.attr(), x, y)
                }
            };
            let mut moved = db
                .rows(table)
                .iter()
                .filter(|r| {
                    self.retired.contains(&r.id(left)) || self.retired.contains(&r.id(right))
                })
                .map(key)
                .collect::<BTreeSet<_>>();
            if moved.is_empty() {
                continue;
            }
            let mut seen = BTreeSet::new();
            db.edit(table).retain_mut(|r| {
                let slot = key(r);
                if !moved.contains(&slot) {
                    return true;
                }
                if !seen.insert(slot.clone()) {
                    return false;
                }
                if let Some(value) = selected.get(&slot) {
                    *r = value.data.rows[0].1.clone();
                } else {
                    r.set(left, self.map(r.id(left)));
                    r.set(right, self.map(r.id(right)));
                }
                dirty.extend([(r.id(left), r.attr()), (r.id(right), r.attr())]);
                true
            });
            moved.retain(|k| !seen.contains(k));
            ensure!(moved.is_empty(), "Не удалось перенести связь");
        }
        Ok(())
    }

    fn rewrite_links(&self, db: &mut Database, dirty: &mut BTreeSet<(Id, Id)>) -> Result<()> {
        // A regular Long may contain the same number as a retired item.
        // Only the two typed references below are record IDs.
        let typed = [db.attr("F_LINK"), db.attr("TableElementIdAttribute")];
        for (table, field) in [
            ("other_elements", "OTHER_ELEMENT"),
            ("function_ouners", "OUNER_ID"),
            ("chart_links", "OTHER_ELEMENT_ID"),
            ("table_charts", "OTHER_ELEMENT_ID"),
            ("longs", "VALUE"),
        ] {
            let target = |r: &Row| {
                self.retired.contains(&r.id(field))
                    && (table != "longs" || (r.attr() >= 0 && typed.contains(&r.attr())))
            };
            if !db.rows(table).iter().any(target) {
                continue;
            }
            for r in db.edit(table).iter_mut().filter(|r| target(r)) {
                check_branch(r, table)?;
                r.set(field, self.keep);
                dirty.insert((r.element(), r.attr()));
            }
        }
        Ok(())
    }

    fn rewrite_charts(&self, db: &mut Database) -> Result<()> {
        let table = db.attr("TableElementIdAttribute");
        for entry in db.charts().into_iter().filter(|c| !c.set) {
            let mut chart = db
                .chart(entry.id)
                .with_context(|| format!("Проверьте источник графика «{}»", entry.name))?;
            let mut changed = false;
            for source in &mut chart.sources {
                if source.elements.iter().any(|id| self.retired.contains(id)) {
                    let mut seen = false;
                    source.elements.retain_mut(|id| {
                        *id = self.map(*id);
                        if *id == self.keep {
                            if seen {
                                return false;
                            }
                            seen = true;
                        }
                        true
                    });
                    changed = true;
                }
                for (a, value) in &mut source.filters {
                    if *a == table
                        && value
                            .parse::<Id>()
                            .is_ok_and(|id| self.retired.contains(&id))
                    {
                        *value = self.keep.to_string();
                        changed = true;
                    }
                }
            }
            if changed {
                db.put_file(&db.chart_path(entry.id), chart.xml()?)?;
            }
        }
        Ok(())
    }

    fn rewrite_formulas(&self, p: &mut Project) -> Result<()> {
        if !p.db.contains_formulas() {
            return Ok(());
        }
        let mut updates = vec![];
        let library = crate::script::Library::load(&p.db);
        for (target, text, automatic) in p.db.stored_rules() {
            if matches!(target,Target::Cell{element,..} if self.retired.contains(&element)) {
                continue;
            }
            let expr = library.parse(text).with_context(|| {
                format!("Невозможно проверить формулу поля #{}", target.attribute())
            })?;
            if !expr
                .references()
                .any(|r| matches!(r,Reference::Cell(id,_) if self.retired.contains(&id)))
            {
                continue;
            }
            let code = expr.names(|r| match r {
                Reference::Cell(id, a) => Reference::Cell(self.map(id), a).code(),
                _ => r.code(),
            });
            updates.push((target, code, automatic));
        }
        for (target, code, automatic) in updates {
            // Regenerate the dependency records, including Ramus automatic
            // column links. Literal text such as 'E42A12' stays unchanged.
            p.put_formula(target, &code, automatic, false)?;
        }
        Ok(())
    }

    fn reparent(&self, db: &mut Database) -> Result<()> {
        let mut parents = self
            .retired
            .iter()
            .map(|&id| db.parent(id))
            .collect::<BTreeSet<_>>();
        if !self.children.is_empty() {
            parents.insert(self.keep);
        }
        for parent in parents {
            if self.retired.contains(&parent) {
                continue;
            }
            let mut ids = db.children(self.q, parent);
            ids.retain(|id| !self.retired.contains(id));
            if parent == self.keep {
                ids.extend(&self.children);
            }
            db.reorder(parent, &ids);
        }
        Ok(())
    }
}
