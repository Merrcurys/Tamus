//! Evaluate each affected cell at most once in dependency order. A cell
//! rule overrides a classifier rule. Writes take place on a COW snapshot
//! so cycles, bad input and expression failures leave the project intact.
use super::{
    Expression, Formula, Reference, Target,
    references::{Cell, Instance},
};
use crate::{Database, Id, Project, Row};
use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

const FUNCTION: &str = "FunctionAttribute";
const DEP_GROUP: &str = "QUALIFIER_EVAL_FUNCTION_DEPENDENCES";
const SOURCE: &str = "ATTRIBUTE_EVAL_FUNCTION_DEPENDENCE";
const SOURCE_ATTR: &str = "ATTRIBUTE_EVAL_FUNCTION_DEPENDENCE_SOURCE_ATTRIBUTE";
const OWNER: &str = "ATTRIBUTE_EVAL_DEPENDENCE_QUALIFIER";
const DEST_ATTR: &str = "ATTRIBUTE_EVAL_DEPENDENCE_ATTRIBUTE";

fn target_row(target: Target, owner: Id, row: &Row) -> bool {
    let (a, t) = target.columns();
    row.element() == owner
        && row.id("QUALIFIER_ATTRIBUTE_ID") == a
        && row.id("QUALIFIER_TABLE_ATTRIBUTE_ID") == t
}

#[derive(Clone, Copy)]
enum Mode<'a> {
    All,
    Set(Target),
    Modules(&'a BTreeSet<Target>),
    Changed(&'a [Cell]),
    Moved(&'a BTreeSet<Id>, &'a [Cell]),
    New(Id),
}
struct Binding {
    expr: Arc<Expression>,
    instance: Instance,
    target: Target,
    automatic: bool,
    inputs: BTreeSet<Cell>,
}
type Rules = BTreeMap<Cell, Binding>;

fn sorted<K: Ord + Copy>(deps: &BTreeMap<K, BTreeSet<K>>) -> Result<Vec<K>> {
    let mut listeners = BTreeMap::<K, Vec<K>>::new();
    let mut pending = BTreeMap::new();
    let mut queue = VecDeque::new();
    for (&dest, sources) in deps {
        let mut count = 0usize;
        for &src in sources {
            if deps.contains_key(&src) {
                listeners.entry(src).or_default().push(dest);
                count += 1;
            }
        }
        if count == 0 {
            queue.push_back(dest);
        }
        pending.insert(dest, count);
    }
    let mut result = Vec::with_capacity(deps.len());
    while let Some(cell) = queue.pop_front() {
        result.push(cell);
        for &next in listeners.get(&cell).into_iter().flatten() {
            let n = pending.get_mut(&next).unwrap();
            *n -= 1;
            if *n == 0 {
                queue.push_back(next);
            }
        }
    }
    ensure!(result.len() == deps.len(), "Циклическая зависимость формул");
    Ok(result)
}

impl Database {
    pub(crate) fn contains_formulas(&self) -> bool {
        !self.rows("functions").is_empty() || !self.rows("formulas").is_empty()
    }
    pub fn formula(&self, target: Target) -> Option<Formula> {
        let (source, automatic) = match target {
            Target::Cell { element, attribute } => {
                let row = self.value("formulas", element, attribute)?;
                (row.get("FORMULA"), row.flag("AUTORECALCULATE"))
            }
            _ => {
                let node = self.qualifier_node("QualifiersQualifier", target.group(self).ok()?)?;
                let row = self
                    .rows("functions")
                    .iter()
                    .find(|r| target_row(target, node, r))?;
                (row.get("FUNCTION"), row.flag("AUTOCHANGE"))
            }
        };
        let source = self
            .parse_stored(source)
            .map(|e| e.names(|r| self.reference_label(target, r)))
            .unwrap_or_else(|_| source.to_string());
        Some(Formula { source, automatic })
    }

    pub(crate) fn stored_rules(&self) -> Vec<(Target, &str, bool)> {
        let mut out = Vec::new();
        let q_id = self.attr("QualifierId");
        for row in self.rows("functions").iter().filter(|r| r.live()) {
            let Some(v) = self.value("longs", row.element(), q_id) else {
                continue;
            };
            let qualifier = v.id("VALUE");
            let a = row.id("QUALIFIER_ATTRIBUTE_ID");
            let sub = row.id("QUALIFIER_TABLE_ATTRIBUTE_ID");
            let target = if sub < 0 {
                Target::Column {
                    qualifier,
                    attribute: a,
                }
            } else {
                Target::Table {
                    qualifier,
                    table: a,
                    attribute: sub,
                }
            };
            out.push((target, row.get("FUNCTION"), row.flag("AUTOCHANGE")));
        }
        for r in self.rows("formulas") {
            out.push((
                Target::Cell {
                    element: r.element(),
                    attribute: r.attr(),
                },
                r.get("FORMULA"),
                r.flag("AUTORECALCULATE"),
            ));
        }
        out
    }
    pub fn formula_targets(&self) -> Vec<Target> {
        self.stored_rules()
            .into_iter()
            .map(|(target, _, _)| target)
            .collect()
    }
    fn rules(&self, strict: bool) -> Result<Rules> {
        let mut rules = Rules::new();
        let library = crate::script::Library::load(self);
        let mut templates = BTreeMap::<Target, BTreeSet<Target>>::new();
        let mut count = 0;
        for (target, source, automatic) in self.stored_rules() {
            let expr = match library.parse(source) {
                Ok(expr) => Arc::new(expr),
                Err(e) if strict => {
                    return Err(e.context(format!(
                        "Невозможно пересчитать поле #{}",
                        target.attribute()
                    )));
                }
                Err(_) => continue, // Preserve legacy scripts on unrelated edits.
            };
            if !matches!(target, Target::Cell { .. }) {
                let qualifier = target.group(self)?;
                let deps = templates.entry(target).or_default();
                for r in expr.references() {
                    match r {
                        Reference::Attribute(attribute) => {
                            deps.insert(Target::Column {
                                qualifier,
                                attribute,
                            });
                        }
                        Reference::Table(table, attribute) => {
                            deps.insert(Target::Table {
                                qualifier,
                                table,
                                attribute,
                            });
                        }
                        _ => {}
                    }
                }
            }
            let mut add = |parent, element| -> Result<()> {
                let instance = Instance { parent, element };
                let inputs: BTreeSet<_> =
                    expr.references().map(|r| instance.cell(r, self)).collect();
                count += inputs.len() + 1;
                ensure!(count <= 1_000_000, "Слишком много зависимостей формул");
                rules.insert(
                    (element, target.attribute()),
                    Binding {
                        expr: expr.clone(),
                        instance,
                        target,
                        automatic,
                        inputs,
                    },
                );
                Ok(())
            };
            match target {
                Target::Cell { element, .. } => add(element, element)?,
                Target::Column { qualifier, .. } => {
                    for row in self.items(qualifier) {
                        add(row.element(), row.element())?;
                    }
                }
                Target::Table {
                    qualifier, table, ..
                } => {
                    for owner in self.items(qualifier) {
                        for row in self.table_rows(owner.element(), table) {
                            add(owner.element(), row)?;
                        }
                    }
                }
            }
        }
        sorted(&templates)?;
        Ok(rules)
    }
    fn calculate(&mut self, mode: Mode<'_>) -> Result<usize> {
        if !self.contains_formulas() {
            return Ok(0);
        }
        let rules = self.rules(matches!(mode, Mode::All))?;
        let cells = rules
            .iter()
            .map(|(&cell, b)| (cell, b.inputs.clone()))
            .collect::<BTreeMap<_, _>>();
        let mut dirty: BTreeSet<_> = if let Mode::Changed(sources) | Mode::Moved(_, sources) = mode
        {
            sources.iter().copied().collect()
        } else {
            BTreeSet::new()
        };
        let mut count = 0;
        let budget = std::cell::Cell::new(crate::script::TOTAL);
        for cell @ (id, a) in sorted(&cells)? {
            let rule = &rules[&cell];
            let explicit = match mode {
                Mode::All => true,
                Mode::Modules(targets) => targets.contains(&rule.target),
                Mode::Set(target) => rule.target == target,
                Mode::New(e) => id == e && rule.automatic,
                Mode::Moved(ids, _) => rule.automatic && ids.contains(&id),
                Mode::Changed(_) => false,
            };
            if !explicit && (!rule.automatic || rule.inputs.is_disjoint(&dirty)) {
                continue;
            }
            // References in an imported expression must stay within the
            // original set of editable columns.
            rule.target.check(self)?;
            let result = rule
                .expr
                .limited(|r| rule.instance.value(self, r), &budget)
                .and_then(|v| v.cell(self.kind(a)))
                .with_context(|| format!("Формула E{id}A{a}"))?;
            if self.cell(id, a) != result {
                self.set_cell_raw(id, a, &result)?;
            }
            dirty.insert(cell);
            count += 1;
        }
        Ok(count)
    }

    pub(crate) fn update_modules(&mut self, targets: &BTreeSet<Target>) -> Result<usize> {
        self.calculate(Mode::Modules(targets))
    }
    pub(crate) fn automatic_cells(&self) -> Result<BTreeSet<(Id, Id)>> {
        Ok(self
            .rules(false)?
            .into_iter()
            .filter(|(_, r)| r.automatic)
            .map(|(key, _)| key)
            .collect())
    }

    /// Re-evaluate manual and automatic rules in one transaction.
    pub fn recalculate(&mut self) -> Result<usize> {
        let mut next = self.clone();
        let count = next.calculate(Mode::All)?;
        *self = next;
        Ok(count)
    }
    pub(crate) fn update_sources(
        &mut self,
        sources: &[Cell],
        edit: impl FnOnce(&mut Database) -> Result<()>,
    ) -> Result<()> {
        if !self.contains_formulas() {
            return edit(self);
        }
        let mut next = self.clone();
        edit(&mut next)?;
        next.calculate(Mode::Changed(sources))?;
        *self = next;
        Ok(())
    }
    pub(crate) fn recalculate_merged(&mut self, keep: Id, sources: &[Cell]) -> Result<()> {
        self.recalculate_moved(&BTreeSet::from([keep]), sources)
    }
    pub(crate) fn recalculate_moved(
        &mut self,
        moved: &BTreeSet<Id>,
        sources: &[Cell],
    ) -> Result<()> {
        self.calculate(Mode::Moved(moved, sources))?;
        Ok(())
    }
    pub(crate) fn init_formulas(&mut self, id: Id) -> Result<()> {
        if self.contains_formulas() {
            let mut next = self.clone();
            next.calculate(Mode::New(id))?;
            *self = next;
        }
        Ok(())
    }
    fn clear_cell_formula(&mut self, e: Id, a: Id) {
        for table in [
            "formulas",
            "formula_dependences",
            "formulas_data_metadata",
            "formula_dependences_data_metadata",
        ] {
            self.edit(table)
                .retain(|r| r.element() != e || r.attr() != a);
        }
    }
    pub(crate) fn insert_cell_formula(
        &mut self,
        e: Id,
        a: Id,
        code: &str,
        automatic: bool,
        refs: &BTreeSet<Cell>,
    ) {
        self.push("formulas",row!{"ELEMENT_ID":e,"ATTRIBUTE_ID":a,"FORMULA":code,"AUTORECALCULATE":if automatic{"TRUE"}else{"FALSE"}});
        for &(src, attr) in refs {
            self.push("formula_dependences",row!{"ELEMENT_ID":e,"ATTRIBUTE_ID":a,"SOURCE_ELEMENT_ID":src,"SOURCE_ATTRIBUTE_ID":attr});
        }
    }
}

impl Project {
    /// Empty input removes the rule and retains its latest value.
    pub fn set_formula(&mut self, target: Target, source: &str, automatic: bool) -> Result<usize> {
        self.put_formula(target, source, automatic, true)
    }
    // Imported rules carry their stored results. Do not evaluate a rule
    // while copying rows from another project.
    pub(crate) fn put_formula(
        &mut self,
        target: Target,
        source: &str,
        automatic: bool,
        calculate: bool,
    ) -> Result<usize> {
        let mut next = self.clone();
        next.db.expand_schema()?;
        target.check(&next.db)?;
        let expression = if source.trim().is_empty() {
            None
        } else {
            Some(next.db.compile_formula(target, source)?)
        };
        match target {
            Target::Cell { element, attribute } => {
                next.db.clear_cell_formula(element, attribute);
                if let Some(expr) = &expression {
                    let mut refs = BTreeSet::new();
                    for r in expr.references() {
                        let Reference::Cell(id, a) = r else {
                            bail!("Недопустимая ссылка в формуле ячейки")
                        };
                        refs.insert((id, a));
                    }
                    next.db
                        .insert_cell_formula(element, attribute, &expr.code, automatic, &refs);
                }
            }
            Target::Column { qualifier, .. } | Target::Table { qualifier, .. } => {
                let owner = next
                    .db
                    .qualifier_node("QualifiersQualifier", qualifier)
                    .context("Нет записи классификатора")?;
                let (attr, sub) = target.columns();
                next.db
                    .edit("functions")
                    .retain(|r| !target_row(target, owner, r));
                if let Some(expr) = &expression {
                    let key = next.db.attr(FUNCTION);
                    next.db.push("functions",row!{"ELEMENT_ID":owner,"ATTRIBUTE_ID":key,"FUNCTION":&expr.code,
                        "AUTOCHANGE":i32::from(automatic),"QUALIFIER_ATTRIBUTE_ID":attr,"QUALIFIER_TABLE_ATTRIBUTE_ID":sub});
                }
                next.sync_dependencies(qualifier, owner, attr);
            }
        }
        let count = if calculate {
            next.db.calculate(Mode::Set(target))?
        } else {
            0
        };
        next.refresh_titles();
        *self = next;
        Ok(count)
    }
    fn sync_dependencies(&mut self, q: Id, owner: Id, dest: Id) {
        let dir = self.db.system(DEP_GROUP);
        let matches = |id, key: &str, v| {
            self.db
                .value("longs", id, self.db.attr(key))
                .is_some_and(|r| r.id("VALUE") == v)
        };
        let retired = self
            .db
            .items(dir)
            .into_iter()
            .map(Row::element)
            .filter(|&id| matches(id, OWNER, q) && matches(id, DEST_ATTR, dest))
            .collect::<BTreeSet<_>>();
        let mut links = BTreeSet::new();
        for r in self.db.rows("functions").iter().filter(|r| {
            r.element() == owner && r.id("QUALIFIER_ATTRIBUTE_ID") == dest && r.flag("AUTOCHANGE")
        }) {
            if let Ok(expr) = self.db.parse_stored(r.get("FUNCTION")) {
                for reference in expr.references() {
                    if let Reference::Cell(e, a) = reference {
                        links.insert((e, a));
                    }
                }
            }
        }
        self.db.remove_elements(&retired);
        for (e, a) in links {
            let id = self.allocate();
            self.db.put_element(id, dir, "", -1, -1);
            for (key, value) in [(OWNER, q), (DEST_ATTR, dest), (SOURCE, e), (SOURCE_ATTR, a)] {
                self.db.set_simple("longs", id, key, value);
            }
        }
    }
    pub fn recalculate(&mut self) -> Result<usize> {
        let n = self.db.recalculate()?;
        self.refresh_titles();
        Ok(n)
    }
}
