use super::{Expression, Reference, Target, Value};
use crate::{Database, Id, Row};
use anyhow::{Context, Result, bail, ensure};

pub(super) type Cell = (Id, Id);

/// Names with punctuation stay unambiguous in the editable representation.
fn escaped(name: &str) -> String {
    name.replace('\\', "\\\\")
        .replace(']', "\\]")
        .replace('.', "\\.")
}
fn names(name: &str) -> Result<Vec<String>> {
    let name = name
        .strip_prefix('[')
        .and_then(|n| n.strip_suffix(']'))
        .with_context(|| format!("Укажите название в скобках [{name}]"))?;
    let mut parts = vec![];
    let mut next = String::new();
    let mut chars = name.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => next.push(
                chars
                    .next()
                    .context("Нет символа после обратной косой черты")?,
            ),
            '.' => parts.push(std::mem::take(&mut next)),
            _ => next.push(c),
        }
    }
    parts.push(next);
    Ok(parts)
}

pub fn supports(kind: &str) -> bool {
    matches!(
        kind,
        "Text" | "Long" | "Double" | "Boolean" | "Date" | "Currency" | "Price" | "HTMLText"
    )
}

fn single(mut options: impl Iterator<Item = Id>, name: &str) -> Result<Id> {
    let id = options
        .next()
        .with_context(|| format!("Не найдено «{name}»"))?;
    ensure!(
        options.next().is_none(),
        "Неоднозначное имя «{name}». Укажите ссылку с номером элемента"
    );
    Ok(id)
}

impl Target {
    pub(super) fn group(self, db: &Database) -> Result<Id> {
        Ok(match self {
            Self::Cell { element, .. } => db.element(element).context("Нет элемента")?.qualifier(),
            Self::Column { qualifier, .. } | Self::Table { qualifier, .. } => qualifier,
        })
    }

    pub(super) fn check(self, db: &Database) -> Result<()> {
        let q = self.group(db)?;
        let a = self.attribute();
        let owner = if let Self::Table { table, .. } = self {
            ensure!(
                db.kind(table) == "Table" && db.has_column(q, table),
                "Нет такой таблицы"
            );
            db.table_group(table)
        } else {
            q
        };
        ensure!(
            db.has_column(owner, a) && supports(db.kind(a)),
            "Формула недоступна для этого поля"
        );
        Ok(())
    }
    pub(super) fn columns(self) -> (Id, Id) {
        if let Self::Table {
            table, attribute, ..
        } = self
        {
            (table, attribute)
        } else {
            (self.attribute(), -1)
        }
    }
}

impl Database {
    fn has_column(&self, q: Id, a: Id) -> bool {
        self.columns(q).into_iter().any(|r| r.attr() == a)
    }
    fn named_attr(&self, q: Id, name: &str) -> Result<Id> {
        single(
            self.columns(q)
                .into_iter()
                .filter(|r| r.get("ATTRIBUTE_NAME") == name)
                .map(Row::attr),
            name,
        )
    }
    fn named_item(&self, q: Id, name: &str) -> Result<Id> {
        let mut ids = self
            .items(q)
            .into_iter()
            .filter(|r| r.get("ELEMENT_NAME") == name)
            .map(Row::element)
            .peekable();
        if ids.peek().is_none()
            && let Some(n) = name.strip_prefix('E').and_then(|id| id.parse::<Id>().ok())
            && self.element(n).is_some()
        {
            return Ok(n);
        }
        single(ids, name)
    }
    fn resolve_named(&self, target: Target, key: &str) -> Result<Reference> {
        let group = target.group(self)?;
        match names(key)?.as_slice() {
            [name] => {
                let attr = self.named_attr(group, name)?;
                if let Target::Cell { element, .. } = target {
                    Ok(Reference::Cell(element, attr))
                } else {
                    Ok(Reference::Attribute(attr))
                }
            }
            [label, col] => {
                if let Target::Table { table, .. } = target
                    && self
                        .attribute(table)
                        .is_some_and(|a| a.get("ATTRIBUTE_NAME") == label)
                {
                    return Ok(Reference::Table(
                        table,
                        self.named_attr(self.table_group(table), col)?,
                    ));
                }
                let id = self.named_item(group, label)?;
                Ok(Reference::Cell(
                    id,
                    self.named_attr(self.element(id).unwrap().qualifier(), col)?,
                ))
            }
            [qual, label, col] => {
                let q = single(
                    self.rows("qualifiers")
                        .iter()
                        .filter(|r| r.live() && r.get("QUALIFIER_NAME") == qual)
                        .map(Row::qualifier),
                    qual,
                )?;
                let id = self.named_item(q, label)?;
                let a = self.named_attr(q, col)?;
                ensure!(
                    self.element(id).is_some_and(|r| r.qualifier() == q),
                    "Элемент из другого классификатора"
                );
                Ok(Reference::Cell(id, a))
            }
            _ => bail!("Неверная ссылка {key}"),
        }
    }
    pub fn reference_label(&self, target: Target, r: Reference) -> String {
        let col = |a| {
            self.attribute(a)
                .map(|a| escaped(a.get("ATTRIBUTE_NAME")))
                .unwrap_or_else(|| format!("A{a}"))
        };
        match r {
            Reference::Element => "ELEMENT".into(),
            Reference::Table(t, a) => format!("[{}.{}]", col(t), col(a)),
            Reference::Attribute(a) => format!("[{}]", col(a)),
            Reference::Cell(id, a) => {
                if matches!(target,Target::Cell{element,..} if element==id) {
                    return format!("[{}]", col(a));
                }
                let Some(e) = self.element(id) else {
                    return r.code();
                };
                let name = e.get("ELEMENT_NAME");
                if name.is_empty() || self.named_item(e.qualifier(), name).is_err() {
                    return format!("[E{id}.{}]", col(a));
                }
                if matches!(target, Target::Cell { .. })
                    && target.group(self).ok() == Some(e.qualifier())
                {
                    return format!("[{}.{}]", escaped(name), col(a));
                }
                let Some(q) = self.qualifier(e.qualifier()) else {
                    return r.code();
                };
                format!(
                    "[{}.{}.{}]",
                    escaped(q.get("QUALIFIER_NAME")),
                    escaped(name),
                    col(a)
                )
            }
        }
    }
    pub(super) fn compile_formula(&self, target: Target, source: &str) -> Result<Expression> {
        target.check(self)?;
        let expr = Expression::compile(
            source,
            |key| self.resolve_named(target, key),
            &crate::script::Library::load(self),
        )?;
        let q = target.group(self)?;
        for r in expr.references() {
            let valid = match r {
                Reference::Attribute(a) => {
                    !matches!(target, Target::Cell { .. }) && self.has_column(q, a)
                }
                Reference::Cell(id, a) => self
                    .element(id)
                    .is_some_and(|e| self.has_column(e.qualifier(), a)),
                Reference::Element => !matches!(target, Target::Cell { .. }),
                Reference::Table(t, a) => {
                    matches!(target,Target::Table{table,..} if table==t)
                        && self.has_column(self.table_group(t), a)
                }
            };
            ensure!(valid, "Неверная ссылка {}", r.code());
        }
        Ok(expr)
    }

    pub(super) fn input_value(&self, (id, a): Cell) -> Result<Value> {
        ensure!(
            self.element(id).is_some() && self.attribute(a).is_some(),
            "Ссылка на отсутствующую ячейку E{id}A{a}"
        );
        let text = self.cell(id, a);
        if text.is_empty() {
            return Ok(Value::Null);
        }
        match self.kind(a) {
            "Long" | "Double" | "Currency" | "Price" => {
                Value::number(text.replace(',', ".").parse::<f64>()?)
            }
            "Boolean" => Ok(Value::flag(text == "Да")),
            "Date" => Value::date(&text),
            _ => Value::text(text),
        }
    }
    pub(super) fn name_cell(&self, id: Id) -> Cell {
        let a = self
            .element(id)
            .and_then(|e| self.qualifier(e.qualifier()))
            .map_or(-1, |q| q.id("ATTRIBUTE_FOR_NAME"));
        (id, a)
    }
    pub fn preview_formula(
        &self,
        target: Target,
        source: &str,
        example: Option<Id>,
    ) -> Result<String> {
        let e = self.compile_formula(target, source)?;
        let (parent, element) = match target {
            Target::Cell { element, .. } => (element, element),
            Target::Column { qualifier, .. } => {
                let id = example
                    .filter(|id| {
                        self.element(*id)
                            .is_some_and(|r| r.qualifier() == qualifier)
                    })
                    .or_else(|| self.items(qualifier).first().map(|r| r.element()))
                    .context("Для просмотра добавьте элемент")?;
                (id, id)
            }
            Target::Table {
                qualifier, table, ..
            } => {
                let pair = self.items(qualifier).into_iter().flat_map(|p| {
                    self.table_rows(p.element(), table)
                        .into_iter()
                        .map(move |row| (p.element(), row))
                });
                pair.min_by_key(|(_, id)| Some(*id) != example)
                    .context("Для просмотра добавьте строку таблицы")?
            }
        };
        let row = Instance { parent, element };
        let kind = self.kind(target.attribute());
        let value = e.evaluate(|r| row.value(self, r))?.cell(kind)?;
        Ok(crate::catalog::for_display(kind, value))
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Instance {
    pub parent: Id,
    pub element: Id,
}
impl Instance {
    pub fn cell(self, r: Reference, db: &Database) -> Cell {
        match r {
            Reference::Cell(e, a) => (e, a),
            Reference::Attribute(a) => (self.parent, a),
            Reference::Table(_, a) => (self.element, a),
            Reference::Element => db.name_cell(self.element),
        }
    }
    pub fn value(self, db: &Database, r: Reference) -> Result<Value> {
        if r == Reference::Element {
            return Value::text(db.label(self.element).to_owned());
        }
        db.input_value(self.cell(r, db))
    }
}
