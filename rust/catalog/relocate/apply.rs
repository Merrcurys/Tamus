use super::fields::split_file;
use super::*;

impl ItemMove {
    pub(super) fn prepare_rules(&mut self, db: &Database) -> Result<()> {
        if !db.contains_formulas() {
            return Ok(());
        }
        let library = crate::script::Library::load(db);
        for (target, text, automatic) in db.stored_rules() {
            if let Target::Column {
                qualifier,
                attribute,
            } = target
                && qualifier == self.to
                && automatic
            {
                if let Some(field) = self
                    .fields
                    .iter()
                    .find(|f| f.target() == Some(attribute) && f.count > 0)
                {
                    bail!(
                        "В целевом поле «{}» есть автоматическая формула. Сначала проверьте её, чтобы не заменить данные.",
                        field.name
                    );
                }
                self.automatic += 1;
            }
            let mut out = target;
            if let Target::Cell { element, attribute } = target
                && self.items.contains(&element)
            {
                let Some(attribute) = self.map(attribute) else {
                    continue;
                };
                out = Target::Cell { element, attribute };
            }
            let expr = library.parse(text).with_context(|| {
                format!(
                    "Проверьте формулу поля #{} перед переносом",
                    target.attribute()
                )
            })?;
            let mut rewrite = out != target;
            for r in expr.references() {
                if let Reference::Cell(id, a) = r
                    && self.items.contains(&id)
                {
                    let mapped=self.map(a).with_context(||format!(
                        "Формула использует значение поля #{a} у записи #{id}. Сохраните поле или измените формулу."))?;
                    rewrite |= mapped != a;
                }
            }
            if rewrite {
                let code = expr.names(|r| match r {
                    Reference::Cell(id, a) if self.items.contains(&id) => {
                        Reference::Cell(id, self.map(a).unwrap_or(a)).code()
                    }
                    _ => r.code(),
                });
                self.formulas.push((out, code, automatic));
            }
        }
        Ok(())
    }

    /// Relink roots and the two sibling chains. Inner branches and icons
    /// retain their hierarchy rows and attributes.
    fn reparent(&self, db: &mut Database) -> Result<()> {
        let parents = self
            .roots
            .iter()
            .map(|&id| db.parent(id))
            .collect::<BTreeSet<_>>();
        let hierarchy = db.attr("HierarchicalAttribute");
        let mut source = db.levels(self.from);
        for parent in parents {
            let Some(siblings) = source.remove(&parent) else {
                continue;
            };
            let mut last = -1;
            for id in crate::project::sibling_order(siblings) {
                if self.items.contains(&id) {
                    continue;
                }
                if let Some(row) = db.value("hierarchicals", id, hierarchy) {
                    if row.id("PREVIOUS_ELEMENT_ID") == last {
                        last = id;
                        continue;
                    }
                    check_branch(row, "hierarchicals")?;
                }
                db.put_value(
                    "hierarchicals",
                    id,
                    hierarchy,
                    row! {"PARENT_ELEMENT_ID":parent,"PREVIOUS_ELEMENT_ID":last},
                );
                last = id;
            }
        }
        let mut last = db
            .children(self.to, self.parent)
            .last()
            .copied()
            .unwrap_or(-1);
        for &id in &self.roots {
            db.put_value(
                "hierarchicals",
                id,
                hierarchy,
                row! {"PARENT_ELEMENT_ID":self.parent,"PREVIOUS_ELEMENT_ID":last},
            );
            last = id;
        }
        for r in db
            .edit("elements")
            .iter_mut()
            .filter(|r| self.items.contains(&r.element()))
        {
            r.set("QUALIFIER_ID", self.to);
        }
        let name = db
            .qualifier(self.to)
            .context("Не найден классификатор")?
            .id("ATTRIBUTE_FOR_NAME");
        for &id in &self.items {
            if scalar(db.kind(name)).is_some_and(|table| db.value(table, id, name).is_none()) {
                let label = db.label(id).to_owned();
                db.put_primary_name(id, name, &label);
            }
        }
        Ok(())
    }

    fn migrate_values(&self, db: &mut Database) -> Result<()> {
        let map = self
            .fields
            .iter()
            .filter(|f| f.target() != Some(f.id))
            .map(|f| (f.id, f.target()))
            .collect::<BTreeMap<_, _>>();
        if map.is_empty() {
            return Ok(());
        }
        let tables = self
            .snapshot
            .iter()
            .filter_map(|(table, row)| map.contains_key(&row.attr()).then_some(table))
            .collect::<BTreeSet<_>>();
        for table in tables {
            db.edit(table).retain_mut(|r| {
                if !self.items.contains(&r.element()) {
                    return true;
                }
                let Some(next) = map.get(&r.attr()) else {
                    return true;
                };
                if let Some(a) = next {
                    r.set("ATTRIBUTE_ID", a);
                    true
                } else {
                    false
                }
            });
        }
        for (path, bytes) in &self.blobs {
            let (id, attr, tail) = split_file(path).context("Недопустимый путь вложения")?;
            if let Some(next) = map.get(&attr) {
                if let Some(a) = next {
                    let new = format!("elements/{id}/{a}/{tail}");
                    ensure!(
                        db.file(&new).is_none(),
                        "У записи #{id} уже есть вложение в этом поле"
                    );
                    db.put_file(&new, bytes.to_vec())?;
                }
                db.remove_file(path)?;
            }
        }
        Ok(())
    }
    pub(super) fn commit(&self, p: &mut Project) -> Result<()> {
        let attach = self
            .fields
            .iter()
            .filter(|f| f.action == FieldAction::Attach)
            .map(|f| f.id)
            .collect::<Vec<_>>();
        if !attach.is_empty() {
            p.db.share_attributes(&attach, &[self.to])?;
        }
        self.migrate_values(&mut p.db)?;
        self.reparent(&mut p.db)?;
        for (target, source, automatic) in &self.formulas {
            p.put_formula(*target, source, *automatic, false)?;
        }
        p.db.recalculate_moved(&self.items, &[])?;
        p.refresh_titles();
        Ok(())
    }
}
