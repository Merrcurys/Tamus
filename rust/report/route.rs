//! The form editor works from column definitions, not the contents of the
//! first matching row. A table or a matrix may still be empty while editing.
use super::{escape_name, graph, query};
use crate::{Database, Id, Project};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryStep {
    pub name: String,
    pub target: String,
    /// The standard Java XML engine has no connector for this step.
    pub extended: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryHints {
    pub path: String,
    pub target: String,
    pub steps: Vec<QueryStep>,
    pub fields: Vec<String>,
    pub next: Vec<QueryStep>,
}
impl QueryHints {
    /// Return a complete placeholder, including escaping, or reject a field
    /// that belongs to a different step of the route.
    pub fn placeholder(&self, field: &str) -> Result<String> {
        ensure!(
            self.fields.iter().any(|f| f == field),
            "В «{}» нет поля «{field}»",
            self.target
        );
        Ok(format!("[{}.{}]", self.path, escape_name(field)))
    }
    pub fn prefix(&self, len: usize) -> String {
        self.steps
            .iter()
            .take(len)
            .map(|s| escape_name(&s.name))
            .collect::<Vec<_>>()
            .join(".")
    }
    pub fn uses_owners(&self) -> bool {
        self.steps.iter().any(|v| graph::owner(&v.name))
    }
    pub fn extended(&self) -> bool {
        self.steps.iter().any(|v| v.extended)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scope {
    Group(Id),
    Table(Id, Id),
    Processes,
    Streams,
    Records,
    Participants,
}

pub(super) struct Schema<'a> {
    db: &'a Database,
    groups: BTreeMap<Id, &'a str>,
    models: BTreeSet<Id>,
}

const DIRECTIONS: &[&str] = &[
    "Входы",
    "Управление",
    "Выходы",
    "Механизмы",
    "ВходыУправление",
    "ВходыМеханизмы",
    "ВходыУправлениеМеханизмы",
];

impl Schema<'_> {
    fn group(&self, name: &str) -> Result<Id> {
        let mut ids = self
            .groups
            .iter()
            .filter(|(_, s)| **s == name)
            .map(|(&id, _)| id);
        let id = ids
            .next()
            .with_context(|| format!("Нет классификатора «{name}»"))?;
        ensure!(
            ids.next().is_none(),
            "Несколько классификаторов с названием «{name}»"
        );
        Ok(id)
    }
    fn source(&self, name: &str) -> Result<Scope> {
        Ok(if graph::streams(name) {
            Scope::Streams
        } else if graph::role(name) || graph::owner(name) {
            Scope::Participants
        } else {
            Scope::Group(self.group(name)?)
        })
    }
    fn model_scope(&self) -> Scope {
        if self.models.len() == 1
            && let Some(q) = self.models.first()
        {
            Scope::Group(*q)
        } else {
            Scope::Processes
        }
    }
    fn process(&self, scope: Scope) -> bool {
        scope == Scope::Processes || matches!(scope,Scope::Group(q) if self.models.contains(&q))
    }
    fn step(&self, name: &str, scope: Scope, extended: bool) -> QueryStep {
        let target = match scope {
            Scope::Group(q) => self.groups.get(&q).copied().unwrap_or("Записи"),
            Scope::Table(_, a) => self
                .db
                .attribute(a)
                .map_or("Таблица", |r| r.get("ATTRIBUTE_NAME")),
            Scope::Processes => "Работы",
            Scope::Streams => "Потоки",
            Scope::Records => "Классификаторы",
            Scope::Participants => "Участники",
        };
        QueryStep {
            name: name.to_string(),
            target: target.to_owned(),
            extended,
        }
    }
    fn columns(&self, scope: Scope) -> Vec<&crate::storage::Row> {
        match scope {
            Scope::Group(q) | Scope::Table(q, _) => self.db.columns(q),
            _ => Vec::new(),
        }
    }

    fn connections(&self, scope: Scope) -> BTreeMap<String, (Scope, bool)> {
        let mut links = BTreeMap::new();
        if let Scope::Group(q) = scope {
            // A matrix appears on both sides, including the side where its
            // column is hidden. Reuse its real endpoints in either direction.
            for r in self
                .db
                .rows("element_list_properties")
                .iter()
                .filter(|r| r.live())
            {
                let (a, b) = (r.id("QUALIFIER1"), r.id("QUALIFIER2"));
                let dest = if q == a {
                    b
                } else if q == b {
                    a
                } else {
                    continue;
                };
                if self.groups.contains_key(&dest)
                    && let Some(field) = self.db.attribute(r.attr())
                    && field.live()
                    && !field.flag("ATTRIBUTE_SYSTEM")
                    && self.db.kind(r.attr()) == "ElementList"
                {
                    links.insert(
                        field.get("ATTRIBUTE_NAME").to_string(),
                        (Scope::Group(dest), false),
                    );
                }
            }
        }
        for f in self.columns(scope) {
            let name = f.get("ATTRIBUTE_NAME");
            let a = f.attr();
            let dest = match self.db.kind(a) {
                "Table" => {
                    let q = self.db.table_group(a);
                    if q < 0 {
                        continue;
                    }
                    Scope::Table(q, a)
                }
                "OtherElement" => {
                    let Some((q, _)) = self.db.reference_setting(a) else {
                        continue;
                    };
                    if !self.groups.contains_key(&q) {
                        continue;
                    }
                    Scope::Group(q)
                }
                _ => continue,
            };
            links.insert(name.to_string(), (dest, true));
        }
        links
    }
    fn follow(&self, scope: Scope, name: &str) -> Result<(Scope, bool)> {
        Ok(if graph::sides(name).is_some() {
            (
                if self.process(scope) {
                    Scope::Streams
                } else {
                    self.model_scope()
                },
                false,
            )
        } else if scope == Scope::Streams {
            (
                if matches!(
                    name,
                    "Классификаторы" | "Класифікатори" | "Catalogs" | "Qualifiers"
                ) {
                    Scope::Records
                } else {
                    Scope::Group(self.group(name)?)
                },
                false,
            )
        } else if graph::owner(name) || graph::role(name) {
            (
                if self.process(scope) {
                    Scope::Participants
                } else {
                    self.model_scope()
                },
                false,
            )
        } else {
            *self.connections(scope).get(name).with_context(|| {
                format!(
                    "Нет связи «{name}» в «{}»",
                    self.step("", scope, false).target
                )
            })?
        })
    }

    // Only the stream-to-catalog connector has this historical spelling.
    // The same word can be a user's source, column, table or projection.
    pub(super) fn catalog_steps(&self, words: &[String]) -> Result<Vec<usize>> {
        let mut steps = Vec::new();
        if words.iter().skip(1).any(|s| s == "Qualifiers") {
            let mut scope = self.source(&words[0])?;
            for (i, name) in words.iter().enumerate().skip(1) {
                if scope == Scope::Streams && name == "Qualifiers" {
                    steps.push(i);
                }
                (scope, _) = self.follow(scope, name)?;
            }
        }
        Ok(steps)
    }

    fn suggest(&self, scope: Scope) -> Vec<QueryStep> {
        let mut options = vec![];
        if scope == Scope::Streams {
            options.push(self.step("Классификаторы", Scope::Records, false));
            for (&q, &label) in &self.groups {
                if !self.models.contains(&q)
                    && !matches!(
                        label,
                        "Классификаторы" | "Класифікатори" | "Catalogs" | "Qualifiers"
                    )
                    && graph::sides(label).is_none()
                {
                    options.push(self.step(label, Scope::Group(q), false));
                }
            }
        } else {
            for (name, (to, extended)) in self.connections(scope) {
                if !graph::owner(&name) && !graph::role(&name) && graph::sides(&name).is_none() {
                    options.push(self.step(&name, to, extended));
                }
            }
        }
        if !matches!(scope, Scope::Table(..)) && !self.models.is_empty() {
            for name in DIRECTIONS {
                let target = if self.process(scope) {
                    Scope::Streams
                } else {
                    self.model_scope()
                };
                options.push(self.step(name, target, false));
                if !self.process(scope) {
                    options.push(self.step(&format!("Все{name}"), target, false));
                }
            }
            if scope != Scope::Streams {
                for name in ["Собственники", "Роли"] {
                    let target = if self.process(scope) {
                        Scope::Participants
                    } else {
                        self.model_scope()
                    };
                    options.push(self.step(name, target, false));
                }
            }
        }
        options
    }
}
impl Project {
    pub(super) fn report_schema(&self) -> Schema<'_> {
        Schema {
            db: &self.db,
            groups: self
                .report_sources()
                .into_iter()
                .map(|r| (r.qualifier(), r.get("QUALIFIER_NAME")))
                .collect(),
            models: self.models.iter().map(|m| m.qualifier).collect(),
        }
    }

    /// Suggestions follow the schema even when the query would return no
    /// records. Scope changes never change the underlying report by themselves.
    pub fn report_query_hints(&self, raw: &str) -> Result<QueryHints> {
        let schema = self.report_schema();
        let words = query::words(raw)?;
        let mut scope = schema.source(&words[0])?;
        let mut steps = vec![schema.step(&words[0], scope, false)];
        for name in &words[1..] {
            let (to, extended) = schema.follow(scope, name)?;
            scope = to;
            steps.push(schema.step(name, scope, extended));
        }
        let mut fields = vec![
            "Название".to_string(),
            "Код".into(),
            "НПП".into(),
            "НазваниеКлассификатора".into(),
        ];
        if schema.process(scope) {
            fields.push("КодIDEF0".into())
        }
        if scope == Scope::Streams {
            fields.push("Текст".into())
        }
        let mut seen: BTreeSet<_> = fields.iter().cloned().collect();
        for row in schema.columns(scope) {
            let label = row.get("ATTRIBUTE_NAME");
            if !label.is_empty() && seen.insert(label.to_owned()) {
                fields.push(label.to_owned());
            }
        }
        let path = words
            .iter()
            .map(|s| escape_name(s))
            .collect::<Vec<_>>()
            .join(".");
        let next = if words.len() < 33 {
            schema.suggest(scope)
        } else {
            Vec::new()
        };
        Ok(QueryHints {
            path,
            fields,
            next,
            target: steps.last().unwrap().target.clone(),
            steps,
        })
    }
}
