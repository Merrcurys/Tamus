//! Project-level fields. Selection order determines the order of new
//! columns. Fields and target classifiers keep stable IDs across filters.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use tamus::{Database, catalog::AttributeUse};

#[cfg(test)]
mod tests;
mod view;

pub(super) fn type_label(db: &Database, a: Id) -> String {
    let kind = db.kind(a);
    let label = KINDS.iter().find(|k| k.0 == kind).map_or(kind, |k| k.1);
    if let Some(unit) = db.currency_code(a) {
        format!("{label} · {unit}")
    } else {
        label.to_owned()
    }
}

struct Field {
    name: String,
    kind: String,
    search: String,
    shared: bool,
    usage: AttributeUse,
}
struct Owner {
    id: Id,
    name: String,
    search: String,
    open: bool,
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Attached,
    Shared,
    Free,
}
impl Filter {
    const LIST: [Self; 4] = [Self::All, Self::Attached, Self::Shared, Self::Free];
    fn title(self) -> &'static str {
        match self {
            Self::All => "Все поля",
            Self::Attached => "В текущей",
            Self::Shared => "Общие",
            Self::Free => "Свободные",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Idle,
    Edit,
    Create,
    Open(Id),
    Apply,
    Detach(Id),
    Delete,
    Close,
}

pub(in crate::desktop) struct Draft {
    revision: u64,
    current: Id,
    fields: BTreeMap<Id, Field>,
    tables: Vec<Owner>,
    names: BTreeMap<Id, String>,
    ids: Vec<Id>,
    focus: Id,
    search: String,
    target_search: String,
    filter: Filter,
    alpha: bool,
    selected: Vec<Id>,
    targets: BTreeSet<Id>,
    preview: Result<usize, String>,
    form: Option<Box<Form>>,
    confirm: Option<Action>,
    notice: String,
    error: String,
    reveal: bool,
}
impl Draft {
    fn new(doc: &Session, current: Id) -> Self {
        let p = doc.project();
        let db = &p.db;
        let reusable = db.table_fields().map(|r| r.attr()).collect::<BTreeSet<_>>();
        let mut fields = BTreeMap::new();
        let mut tables = Vec::new();
        let mut names = BTreeMap::new();
        let mut ids = Vec::new();
        let mut add = |id: Id, name: String, open: bool| {
            let search = format!("{} #{id}", name.to_lowercase());
            names.insert(id, name.clone());
            tables.push(Owner {
                id,
                name,
                search,
                open,
            });
        };
        let group_ids = p
            .catalog_tree()
            .into_iter()
            .filter(|entry| entry.children > 0)
            .map(|entry| entry.qualifier)
            .collect::<BTreeSet<_>>();
        for (q, name) in groups(p) {
            if !group_ids.contains(&q) {
                add(q, name, true);
            }
        }
        for r in db
            .rows("attributes")
            .iter()
            .filter(|r| r.live() && !r.flag("ATTRIBUTE_SYSTEM") && db.kind(r.attr()) == "Table")
        {
            let q = db.table_group(r.attr());
            if q >= 0 {
                add(q, format!("Таблица · {}", r.get("ATTRIBUTE_NAME")), false);
            }
        }
        tables.sort_by_cached_key(|t| (t.id != current, !t.open, t.name.to_lowercase(), t.id));
        for (a, usage) in db.attribute_usage() {
            let Some(r) = db.attribute(a) else { continue };
            let name = r.get("ATTRIBUTE_NAME").to_string();
            let kind = type_label(db, a);
            let search = format!("{name} {kind} #{a}").to_lowercase();
            fields.insert(
                a,
                Field {
                    name,
                    kind,
                    search,
                    shared: reusable.contains(&a),
                    usage,
                },
            );
            ids.push(a);
        }
        ids.sort_by_cached_key(|id| (fields[id].name.to_lowercase(), *id));
        let focus = ids
            .iter()
            .find(|&&id| {
                fields[&id].usage.columns.contains_key(&current)
                    && db
                        .qualifier(current)
                        .is_none_or(|r| r.id("ATTRIBUTE_FOR_NAME") != id)
            })
            .or(ids.first())
            .copied()
            .unwrap_or(-1);
        Self {
            revision: doc.revision(),
            current,
            fields,
            tables,
            names,
            ids,
            focus,
            search: String::new(),
            target_search: String::new(),
            filter: Filter::All,
            alpha: true,
            selected: vec![],
            targets: BTreeSet::new(),
            preview: Ok(0),
            form: None,
            confirm: None,
            notice: String::new(),
            error: String::new(),
            reveal: false,
        }
    }
    fn reload(&mut self, doc: &Session, focus: Id) {
        let mut next = Self::new(doc, self.current);
        next.sort(self.alpha);
        if next.fields.contains_key(&focus) {
            next.focus = focus;
        }
        next.reveal = true;
        *self = next;
    }
    fn sort(&mut self, alpha: bool) {
        self.alpha = alpha;
        if alpha {
            self.ids
                .sort_by_cached_key(|id| (self.fields[id].name.to_lowercase(), *id));
        } else {
            self.ids.sort_unstable();
        }
    }
    fn matches(&self, id: Id, needle: &str) -> bool {
        let f = &self.fields[&id];
        f.search.contains(needle)
            && match self.filter {
                Filter::All => true,
                Filter::Attached => f.usage.columns.contains_key(&self.current),
                Filter::Shared => f.usage.columns.len() > 1,
                Filter::Free => f.usage.columns.is_empty() && f.usage.unbound == 0,
            }
    }
    fn preview(&mut self, db: &Database) {
        self.notice.clear();
        self.error.clear();
        self.preview = if self.selected.is_empty() || self.targets.is_empty() {
            Ok(0)
        } else {
            db.count_new_columns(
                &self.selected,
                &self.targets.iter().copied().collect::<Vec<_>>(),
            )
            .map_err(|e| format!("{e:#}"))
        };
    }
    fn toggle(&mut self, db: &Database, a: Id) {
        if !self.fields.get(&a).is_some_and(|f| f.shared) {
            return;
        }
        self.focus = a;
        if let Some(n) = self.selected.iter().position(|&id| id == a) {
            self.selected.remove(n);
            if self.selected.is_empty() {
                self.clear();
            }
        } else {
            self.selected.push(a);
        }
        self.preview(db);
    }
    fn clear(&mut self) {
        self.selected.clear();
        self.targets.clear();
        self.target_search.clear();
        self.error.clear();
        self.notice.clear();
        self.preview = Ok(0);
    }
    fn settings(&mut self, db: &Database) {
        let attr = self.focus;
        let Some(f) = self.fields.get(&attr) else {
            return;
        };
        self.form = Some(Box::new(Form::Attribute {
            attr,
            q: -1,
            rank: 1,
            name: f.name.clone(),
            caption: db.reference_setting(attr).map(|v| v.1),
            chart: db.table_chart_id(attr),
            variants: variants::Draft::read(db, attr),
            currency: currency::Draft::read(db, attr),
        }));
        self.notice.clear();
        self.error.clear();
    }
    pub(in crate::desktop) fn guard(&mut self) -> bool {
        if let Some(form) = self.form.as_mut() {
            if !form.guard() {
                self.form = None;
                self.error.clear();
            }
            return true;
        }
        if self.confirm.take().is_some() {
            return true;
        }
        if !self.selected.is_empty() {
            self.clear();
            return true;
        }
        false
    }
    fn validate(&self, doc: &Session) -> Result<()> {
        ensure!(
            doc.revision() == self.revision,
            "Проект изменился. Откройте набор атрибутов заново."
        );
        Ok(())
    }
    fn apply(&mut self, doc: &mut Session) -> Result<()> {
        self.validate(doc)?;
        let targets = self.targets.iter().copied().collect::<Vec<_>>();
        let db = &doc.project().db;
        let count = db.count_new_columns(&self.selected, &targets)?;
        ensure!(
            count > 0,
            "Все выбранные поля уже используются в этих таблицах"
        );
        doc.edit("Добавление общих полей", |p| {
            p.db.share_attributes(&self.selected, &targets)
        })?;
        self.reload(doc, self.focus);
        self.notice = format!("Добавлено столбцов · {count}");
        Ok(())
    }
    fn request(&mut self, doc: &Session, action: Action) -> Result<()> {
        self.validate(doc)?;
        let db = &doc.project().db;
        match action {
            Action::Detach(q) => db.check_column_detach(q, self.focus)?,
            Action::Delete => db.check_attribute_removal(self.focus)?,
            _ => return Ok(()),
        }
        self.confirm = Some(action);
        Ok(())
    }
    fn remove(&mut self, doc: &mut Session) -> Result<()> {
        self.validate(doc)?;
        let a = self.focus;
        let message = match self.confirm.take() {
            Some(Action::Detach(q)) => {
                doc.edit("Отсоединение пустого поля", |p| {
                    p.db.detach_column(q, a)
                })?;
                "Поле отсоединено от таблицы"
            }
            Some(Action::Delete) => {
                doc.edit("Удаление свободного атрибута", |p| p.db.delete_attribute(a))?;
                "Свободный атрибут удалён"
            }
            _ => return Ok(()),
        };
        self.reload(doc, a);
        self.notice = message.to_owned();
        Ok(())
    }
}
