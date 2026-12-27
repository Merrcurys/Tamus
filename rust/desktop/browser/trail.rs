//! Back/forward reuse immutable pages and never repeat network requests.
//! A successful new visit discards the forward branch. Failed loads
//! leave both the selected page and that branch untouched.
use super::{article::Document, remote::Address};
use anyhow::{Result, ensure};
use std::sync::Arc;

pub(super) const HOME: &str = "tamus://project/";
const CAPACITY: usize = 48;
const LIMIT: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Location {
    Local(String),
    Web(Address),
}

impl Location {
    pub fn parse(text: &str) -> Result<Self> {
        let s = text.trim();
        if let Some(key) = s
            .strip_prefix(HOME)
            .or_else(|| s.starts_with('#').then_some(s))
        {
            let name = if key.is_empty() {
                "home"
            } else {
                key.strip_prefix('#').unwrap_or(key)
            };
            ensure!(
                name.len() <= 96
                    && !name.is_empty()
                    && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'),
                "Проверьте имя раздела проекта"
            );
            return Ok(Self::Local(name.into()));
        }
        Ok(Self::Web(Address::parse(s)?))
    }
    pub fn label(&self) -> String {
        match self {
            Self::Local(id) => format!("{HOME}#{id}"),
            Self::Web(url) => url.as_str().to_owned(),
        }
    }
}

pub(super) struct Visit {
    pub location: Location,
    pub document: Arc<Document>,
    pub first: usize,
    pub filter: String,
    pub offset: f32,
}
impl Visit {
    pub fn new(location: Location, document: Arc<Document>) -> Self {
        let first = match &location {
            Location::Web(url) => url
                .fragment()
                .and_then(|key| document.anchor(key))
                .unwrap_or_default(),
            Location::Local(_) => 0,
        };
        Self {
            location,
            document,
            first,
            filter: String::new(),
            offset: 0.,
        }
    }
}
#[derive(Default)]
pub(super) struct Trail {
    pages: Vec<Visit>,
    position: usize,
}
impl Trail {
    pub fn current(&self) -> Option<&Visit> {
        self.pages.get(self.position)
    }
    pub fn current_mut(&mut self) -> Option<&mut Visit> {
        self.pages.get_mut(self.position)
    }
    pub fn cache(&self, location: &Location) -> Option<Arc<Document>> {
        // After a refresh, a forward entry for another fragment of the
        // same URL can still hold an older snapshot. Prefer the visible one.
        self.current()
            .into_iter()
            .chain(self.pages.iter().rev())
            .find(|p| match (&p.location, location) {
                (Location::Local(a), Location::Local(b)) => a == b,
                (Location::Web(a), Location::Web(b)) => a.same_document(b),
                _ => false,
            })
            .map(|p| p.document.clone())
    }
    pub fn visit(&mut self, visit: Visit) {
        if let Some(old) = self.current_mut().filter(|v| v.location == visit.location) {
            *old = visit;
        } else {
            self.pages.truncate(self.position + 1);
            self.pages.push(visit);
            self.position = self.pages.len() - 1;
        }
        self.trim(LIMIT);
    }
    fn trim(&mut self, limit: usize) {
        // Trim after refresh too. Bound the total of distinct allocations,
        // preferring the current document and its nearest neighbors.
        let mut bytes = 0;
        let mut seen = std::collections::BTreeSet::new();
        let mut start = self.position;
        let mut end = start + 1;
        let mut add = |page: &Visit| {
            if seen.insert(Arc::as_ptr(&page.document)) {
                bytes += page.document.weight();
            }
            bytes <= limit
        };
        add(&self.pages[start]);
        while end - start < CAPACITY && (start > 0 || end < self.pages.len()) {
            let before = self.position - start;
            let after = end - self.position - 1;
            if start > 0 && (before <= after || end == self.pages.len()) {
                if !add(&self.pages[start - 1]) {
                    break;
                }
                start -= 1;
            } else {
                if !add(&self.pages[end]) {
                    break;
                }
                end += 1;
            }
        }
        self.pages.truncate(end);
        self.pages.drain(..start);
        self.position -= start;
    }
    pub fn can_back(&self) -> bool {
        self.position > 0
    }
    pub fn can_forward(&self) -> bool {
        self.position + 1 < self.pages.len()
    }
    pub fn back(&mut self) -> bool {
        if !self.can_back() {
            return false;
        }
        self.position -= 1;
        true
    }
    pub fn forward(&mut self) -> bool {
        if !self.can_forward() {
            return false;
        }
        self.position += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trimming_after_refresh_keeps_the_current_page_and_counts_shared_fragments_once() {
        let doc = Arc::new(Document::plain("Общий текст").unwrap());
        let mut trail = Trail::default();
        for name in ["a", "b", "c"] {
            trail.visit(Visit::new(Location::Local(name.into()), doc.clone()));
        }
        trail.back();
        trail.trim(doc.weight());
        assert!(trail.can_back() && trail.can_forward());
        let current = Location::Local("b".into());
        let replacement = Arc::new(Document::plain("Обновлённая страница").unwrap());
        trail.visit(Visit::new(current.clone(), replacement.clone()));
        trail.trim(replacement.weight());
        assert!(!trail.can_back() && !trail.can_forward());
        assert_eq!(trail.current().unwrap().location, current);
        assert!(Arc::ptr_eq(
            &trail.current().unwrap().document,
            &replacement
        ));
    }
}
