//! Ramus resolves getReport by exact element name. Review numeric Tamus
//! links without running scripts or touching the source archive.
use super::{
    Database, Id, Project, Result,
    links::{editable, number, rewrite_calls},
};
use crate::script::references;
use std::collections::BTreeMap as Map;
use std::ops::Range;

#[derive(PartialEq)]
pub(crate) struct Index {
    pub(crate) names: Map<Id, String>,
    unique: Map<String, Option<Id>>,
}
impl Index {
    pub(crate) fn new(db: &Database) -> Self {
        let mut names = Map::new();
        let mut unique = Map::new();
        for r in db.reports() {
            unique
                .entry(r.name.clone())
                .and_modify(|v| *v = None)
                .or_insert(Some(r.id));
            names.insert(r.id, r.name);
        }
        Self { names, unique }
    }
    pub(crate) fn find(&self, key: &str) -> Option<Id> {
        self.unique.get(key).copied().flatten()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum LinkState {
    Ready,
    Missing,
    Duplicate,
    NumericName,
    Expression,
    RowIndex,
    RowExpression,
    PossibleRowId,
    XmlCatalogs,
    XmlManual,
    XmlMissing,
    Unreadable,
}

#[derive(Clone, Debug)]
pub struct TemplateLink {
    pub caller: Id,
    pub selector: String,
    pub target: Option<Id>,
    pub count: usize,
    pub state: LinkState,
}
impl TemplateLink {
    pub fn detail(&self, db: &Database) -> String {
        let key = &self.selector;
        match self.state {
            LinkState::Ready => {
                format!("{} → «{}»", key, self.target.map_or("", |id| db.label(id)))
            }
            LinkState::Missing => format!("«{key}» · отчёт не найден"),
            LinkState::Duplicate => format!("«{key}» · несколько отчётов с таким именем"),
            LinkState::NumericName => format!("«{key}» · нужно имя, отличное от номера"),
            LinkState::Expression => "Ссылка вычисляется в коде".into(),
            LinkState::RowIndex => {
                "getRow с номером строки · в редакторе нажмите «Индексы для Ramus»".into()
            }
            LinkState::RowExpression => {
                "Проверьте getRow с выражением. Для позиции используйте get(i)".into()
            }
            LinkState::PossibleRowId => {
                "У строки getId() и id дают номер в группе. Идентификатор — getElementId().".into()
            }
            LinkState::XmlCatalogs => {
                "Путь XML · в Ramus для потока нужно Catalogs вместо Qualifiers".into()
            }
            LinkState::XmlManual => "Проверьте шаблон XML и пути к классификаторам вручную".into(),
            LinkState::XmlMissing => {
                "В реестре есть запись, но нет файла шаблона XML версии 1".into()
            }
            LinkState::Unreadable => "Не удалось разобрать шаблон".into(),
        }
    }
}

#[derive(Default, Debug)]
pub struct LinkReview {
    pub items: Vec<TemplateLink>,
    pub named: usize,
    pub replacements: usize,
    pub warnings: usize,
}
impl LinkReview {
    pub fn xml_catalogs(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.state == LinkState::XmlCatalogs)
            .map(|item| item.count)
            .sum()
    }
    pub(super) fn push(&mut self, entry: TemplateLink) {
        if entry.state == LinkState::Ready {
            self.replacements += entry.count;
        } else {
            self.warnings += 1;
        }
        self.items.push(entry);
    }
}

impl Index {
    fn resolve(&self, key: &str) -> Option<(LinkState, Option<Id>)> {
        use LinkState::*;
        if let Some(id) = number(key) {
            let state = match self.names.get(&id) {
                None => Missing,
                Some(name) if name.trim().is_empty() || number(name).is_some() => NumericName,
                Some(name) if self.find(name) != Some(id) => Duplicate,
                Some(_) => Ready,
            };
            return Some((state, Some(id)));
        }
        match self.unique.get(key) {
            Some(Some(_)) => None,
            Some(None) => Some((Duplicate, None)),
            None => Some((Missing, None)),
        }
    }
}

impl Database {
    fn visit_report_links(
        &self,
        mut visit: impl FnMut(Id, &str, &[(&Range<usize>, &str)]) -> Result<()>,
    ) -> Result<LinkReview> {
        let names = Index::new(self);
        let mut review = LinkReview::default();
        for row in self.reports() {
            if !matches!(row.kind.as_str(), "JSSP" | "DOC_BOOK") {
                continue;
            }
            let caller = row.id;
            let source = self
                .jssp(caller)
                .and_then(|code| Ok((code, references::calls(code)?)));
            let Ok((code, calls)) = source else {
                review.push(TemplateLink {
                    caller,
                    selector: String::new(),
                    target: None,
                    count: 1,
                    state: LinkState::Unreadable,
                });
                continue;
            };
            for (state, count) in [
                (LinkState::RowIndex, calls.indices.len()),
                (LinkState::RowExpression, calls.row_expressions),
                (LinkState::PossibleRowId, calls.possible_row_ids),
            ] {
                if count != 0 {
                    review.push(TemplateLink {
                        caller,
                        selector: String::new(),
                        target: None,
                        count,
                        state,
                    });
                }
            }
            if calls.dynamic != 0 {
                review.push(TemplateLink {
                    caller,
                    selector: String::new(),
                    target: None,
                    count: calls.dynamic,
                    state: LinkState::Expression,
                });
            }
            let mut replace = Vec::new();
            let mut counts = Map::new();
            for c in &calls.literal {
                let Some((state, target)) = names.resolve(&c.selector) else {
                    review.named += 1;
                    continue;
                };
                if state == LinkState::Ready
                    && let Some(id) = target
                {
                    replace.push((&c.range, names.names[&id].as_str()));
                }
                *counts
                    .entry((state, c.selector.as_str(), target))
                    .or_insert(0) += 1;
            }
            for ((state, key, target), count) in counts {
                review.push(TemplateLink {
                    caller,
                    selector: key.to_owned(),
                    target,
                    count,
                    state,
                });
            }
            if !replace.is_empty() {
                visit(caller, code, &replace)?;
            }
        }
        Ok(review)
    }

    /// One review item per caller and unique problem or numeric selector.
    pub fn review_report_links(&self) -> Result<LinkReview> {
        self.visit_report_links(|_, _, _| Ok(()))
    }
}
impl Project {
    /// Apply all verified conversions together. Unresolved expressions
    /// stay byte-for-byte unchanged, with warnings in the review.
    pub fn use_report_names(&mut self) -> Result<usize> {
        let mut next = self.db.clone();
        let review = self.db.visit_report_links(|id, code, replacements| {
            let path = self.db.jssp_path(id);
            editable(&self.db, id, &path)?;
            let updated = rewrite_calls(code, replacements.iter().copied())?;
            next.put_file(&path, updated.into_bytes())
        })?;
        self.db = next;
        Ok(review.replacements)
    }
}
