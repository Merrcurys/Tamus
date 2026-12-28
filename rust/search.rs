//! Local, revision-scoped project search. No attachment contents or scripts
//! are loaded to build the index. Hits hold stable object IDs.
use crate::{Database, Id, Project};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    Sheet { page: Id },
    Block { page: Id, block: Id },
    Arrow { page: Id, arrow: Id },
    Note { page: Id, note: usize },
    Catalog { qualifier: Id },
    Item { qualifier: Id, item: Id },
    Matrix { attribute: Id },
    Report { report: Id },
    Chart { chart: Id, set: bool },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Group {
    Diagrams,
    Blocks,
    Flows,
    Data,
    Outputs,
}
impl Group {
    pub const ALL: [Self; 5] = [
        Self::Diagrams,
        Self::Blocks,
        Self::Flows,
        Self::Data,
        Self::Outputs,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Diagrams => "Листы",
            Self::Blocks => "Блоки",
            Self::Flows => "Стрелки",
            Self::Data => "Данные",
            Self::Outputs => "Отчёты и графики",
        }
    }
}
impl Target {
    pub fn id(self) -> Option<Id> {
        use Target::*;
        match self {
            Sheet { page } => Some(page),
            Block { block, .. } => Some(block),
            Arrow { arrow, .. } => Some(arrow),
            Note { .. } => None,
            Catalog { qualifier } => Some(qualifier),
            Item { item, .. } => Some(item),
            Matrix { attribute } => Some(attribute),
            Report { report } => Some(report),
            Chart { chart, .. } => Some(chart),
        }
    }
    pub fn group(self) -> Group {
        use Target::*;
        match self {
            Sheet { .. } | Note { .. } => Group::Diagrams,
            Block { .. } => Group::Blocks,
            Arrow { .. } => Group::Flows,
            Item { .. } | Catalog { .. } | Matrix { .. } => Group::Data,
            Report { .. } | Chart { .. } => Group::Outputs,
        }
    }
    pub fn kind(self) -> &'static str {
        use Target::*;
        match self {
            Sheet { .. } => "Лист",
            Block { .. } => "Блок",
            Arrow { .. } => "Стрелка",
            Note { .. } => "Надпись",
            Catalog { .. } => "Классификатор",
            Item { .. } => "Элемент",
            Matrix { .. } => "Матрица",
            Report { .. } => "Отчёт",
            Chart { set: true, .. } => "Набор графиков",
            Chart { .. } => "График",
        }
    }
}

fn fold(text: &str) -> String {
    // A dotted process ordinal is one search key. Keep punctuation
    // significant for it, unlike dots separating words in normal prose.
    if text.contains('.') {
        let q = text.trim();
        let lead = q.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
        let tail = &q[lead.len()..];
        if !lead.is_empty()
            && lead.chars().all(char::is_alphabetic)
            && tail.contains('.')
            && tail.bytes().any(|b| b.is_ascii_digit())
        {
            let prefix = match lead {
                "а" | "А" => "a".to_owned(),
                _ => lead.to_lowercase(),
            };
            return format!("{prefix}{}", tail.trim_end_matches('.'));
        }
    }
    let mut s = String::with_capacity(text.len());
    let mut separate = false;
    for c in text.nfkc().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() || c == '-' {
            if separate && !s.is_empty() {
                s.push(' ');
            }
            if c == 'ё' {
                s.push('е');
            } else {
                s.push(c);
            }
            separate = false;
        } else {
            separate = true;
        }
    }
    // Cyrillic and Latin A are visually indistinguishable in sheet numbers.
    if s.contains('а') {
        let mut fixed = String::with_capacity(s.len());
        for word in s.split_whitespace() {
            if !fixed.is_empty() {
                fixed.push(' ');
            }
            if let Some(tail) = word.strip_prefix('а')
                && !tail.is_empty()
                && tail.trim_start_matches('-').parse::<u64>().is_ok()
            {
                fixed.push('a');
                fixed.push_str(tail);
            } else {
                fixed.push_str(word);
            }
        }
        fixed
    } else {
        s
    }
}

fn keyboard(text: &str) -> String {
    const US: &str = "\u{60}qwertyuiop[]asdfghjkl;'zxcvbnm,.";
    const RU: &str = "ёйцукенгшщзхъфывапролджэячсмитьбю";
    // Convert physical keys only. Keep the original query as the best match.
    let mut out = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        let t = US.chars().zip(RU.chars()).find_map(|(a, b)| {
            if a == c {
                Some(b)
            } else if b == c {
                Some(a)
            } else {
                None
            }
        });
        out.push(t.unwrap_or(c));
    }
    out
}

fn one_edit(a: &[char], word: &str) -> bool {
    if !(4..=48).contains(&a.len()) || word.len() > 4 * (a.len() + 1) {
        return false;
    }
    let v = word.chars().collect::<Vec<_>>();
    if a.len().abs_diff(v.len()) > 1 {
        return false;
    }
    let (a, b) = if a.len() <= v.len() {
        (a, v.as_slice())
    } else {
        (v.as_slice(), a)
    };
    let i = a.iter().zip(b).take_while(|(l, r)| l == r).count();
    if i == a.len() {
        return true;
    }
    if a.len() < b.len() {
        return a[i..] == b[i + 1..];
    }
    a[i + 1..] == b[i + 1..]
        || (i + 1 < a.len() && a[i] == b[i + 1] && a[i + 1] == b[i] && a[i + 2..] == b[i + 2..])
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Match {
    Direct,
    Layout,
    Typo,
}

struct Phrase {
    normalized: String,
    words: Vec<(String, Vec<char>)>,
}
impl Phrase {
    fn new(normalized: String) -> Self {
        let words = normalized
            .split_whitespace()
            .map(|w| (w.into(), w.chars().collect()))
            .collect();
        Self { normalized, words }
    }
    fn score(&self, key: &Key, kind: Target, layout: bool) -> Option<(u32, bool)> {
        let s = &self.normalized;
        if s.is_empty() {
            return None;
        }
        if key.code == *s {
            return Some((
                if matches!(kind, Target::Sheet { .. }) {
                    0
                } else {
                    1
                },
                false,
            ));
        }
        if key.code.contains('.') && !s.contains('.') && key.code.replace('.', "") == *s {
            return Some((3, false));
        }
        if key.name == *s {
            return Some((2, false));
        }
        if key.name.starts_with(s) {
            return Some((4, false));
        }
        if key.name.split_whitespace().any(|w| w == s) {
            return Some((6, false));
        }
        if key.name.contains(s) {
            return Some((8, false));
        }
        let mut best = 0;
        let mut typo = false;
        for (word, chars) in &self.words {
            let rank = if &key.code == word {
                0
            } else if key.name.split_whitespace().any(|w| w.starts_with(word)) {
                1
            } else if key.name.contains(word) {
                2
            } else if key.code.starts_with(word) {
                3
            } else if key.extra.contains(word) {
                5
            } else if key.context.contains(word) {
                7
            } else if !layout
                && chars.len() >= 4
                && key.name.split_whitespace().any(|w| one_edit(chars, w))
            {
                typo = true;
                10
            } else {
                return None;
            };
            best = best.max(rank);
        }
        Some((10 + best * 3, typo))
    }
}

pub struct Query {
    direct: Phrase,
    alternate: Option<Phrase>,
    id: Option<Id>,
    blank: bool,
}
impl Query {
    pub fn new(input: &str) -> Self {
        let q = input.trim();
        let direct = fold(q);
        let alt = fold(&keyboard(q));
        Self {
            alternate: (!alt.is_empty() && alt != direct).then(|| Phrase::new(alt)),
            direct: Phrase::new(direct),
            id: q.strip_prefix('#').and_then(|n| n.parse::<Id>().ok()),
            blank: q.is_empty(),
        }
    }
    fn matches(&self, key: &Key, target: Target) -> Option<(u32, Match)> {
        if self.blank {
            return Some((0, Match::Direct));
        }
        if let Some(id) = self.id {
            return (target.id() == Some(id)).then_some((0, Match::Direct));
        }
        let regular = self
            .direct
            .score(key, target, false)
            .map(|(score, typo)| (score, if typo { Match::Typo } else { Match::Direct }));
        if regular.is_some_and(|(s, _)| s <= 10) {
            return regular;
        }
        let other = self
            .alternate
            .as_ref()
            .and_then(|a| a.score(key, target, true))
            .map(|(score, _)| (score + 13, Match::Layout));
        regular
            .into_iter()
            .chain(other)
            .min_by_key(|(score, _)| *score)
    }
    /// Small display excerpt. Keep the original text and script, including
    /// case and diacritics. Neither exports nor indexed values are shortened.
    pub fn excerpt(&self, text: &str, matched: Match) -> String {
        const LIMIT: usize = 180;
        if text.chars().nth(LIMIT).is_none() {
            return text.replace(['\n', '\r'], " ");
        }
        let phrase = match matched {
            Match::Layout => self.alternate.as_ref().unwrap_or(&self.direct),
            _ => &self.direct,
        };
        let hit = if phrase.words.is_empty() {
            0
        } else {
            // Search in the original coordinates for common Latin and
            // Cyrillic words. Case expansion can shift a match slightly.
            let plain: String = text
                .chars()
                .flat_map(char::to_lowercase)
                .map(|c| if c == 'ё' { 'е' } else { c })
                .collect();
            phrase
                .words
                .iter()
                .filter_map(|(w, _)| plain.find(w).map(|pos| (w.len(), pos)))
                .max_by_key(|x| x.0)
                .map(|(_, pos)| plain[..pos].chars().count())
                .unwrap_or(0)
        };
        let start = hit
            .saturating_sub(21)
            .min(text.chars().count().saturating_sub(1));
        let mut chars = text.chars().skip(start);
        let mut excerpt = String::new();
        if start > 0 {
            excerpt.push('…');
        }
        excerpt.extend(chars.by_ref().take(LIMIT));
        if chars.next().is_some() {
            excerpt.push('…');
        }
        excerpt.replace(['\n', '\r'], " ")
    }
    /// Use the same matching rules for a small command menu.
    pub fn label(&self, title: &str, keywords: &str) -> Option<u32> {
        if self.id.is_some() {
            return None;
        }
        self.matches(
            &Key::new(title, "", "", keywords),
            Target::Note { page: -1, note: 0 },
        )
        .map(|(s, _)| s)
    }
}

struct Key {
    name: String,
    code: String,
    context: String,
    extra: String,
}
impl Key {
    fn new(title: &str, code: &str, context: &str, extra: &str) -> Self {
        Self {
            name: fold(title),
            code: fold(code),
            context: fold(context),
            extra: fold(extra),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Entry {
    #[serde(flatten)]
    pub target: Target,
    pub title: String,
    pub code: String,
    pub context: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub extra: String,
}
impl Entry {
    pub fn label(&self) -> String {
        let id = self
            .target
            .id()
            .map(|n| format!(" #{n}"))
            .unwrap_or_default();
        let code = if self.code.is_empty() {
            String::new()
        } else {
            format!("{}  ", self.code)
        };
        format!(
            "{}{id}  {code}{}",
            self.target.kind(),
            self.title.replace(['\n', '\r'], " ")
        )
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub index: usize,
    pub score: u32,
    pub matched: Match,
}
#[derive(Default)]
pub struct Index {
    pub entries: Vec<Entry>,
    keys: Vec<Key>,
}
impl Index {
    fn add(&mut self, target: Target, title: &str, code: &str, context: &str, extra: String) {
        let fallback;
        let title = if title.trim().is_empty() {
            fallback = format!("{} без названия", target.kind());
            &fallback
        } else {
            title
        };
        let key = Key::new(title, code, context, &extra);
        self.keys.push(key);
        self.entries.push(Entry {
            target,
            title: title.into(),
            code: code.into(),
            context: context.into(),
            extra,
        });
    }
    pub fn search(&self, query: &str, group: Option<Group>) -> Vec<Hit> {
        let pattern = Query::new(query);
        let mut hits = self
            .entries
            .iter()
            .zip(&self.keys)
            .enumerate()
            .filter(|(_, (e, _))| group.is_none_or(|g| e.target.group() == g))
            .filter_map(|(index, (e, k))| {
                let (score, matched) = pattern.matches(k, e.target)?;
                Some(Hit {
                    index,
                    score,
                    matched,
                })
            })
            .collect::<Vec<_>>();
        hits.sort_by_key(|h| h.score);
        hits
    }
}

// Walk value tables once instead of looking up each column for each row.
// Only user-facing attributes are included. Binary streams, HTML sources
// and private module tables remain outside the index.
fn item_text(
    db: &Database,
    groups: &BTreeSet<Id>,
    names: &BTreeMap<Id, &str>,
) -> BTreeMap<Id, String> {
    let ids = db
        .rows("elements")
        .iter()
        .filter(|r| r.live() && groups.contains(&r.qualifier()))
        .map(|r| r.element())
        .collect::<BTreeSet<_>>();
    let attrs = db
        .rows("attributes")
        .iter()
        .filter(|a| a.live() && !a.flag("ATTRIBUTE_SYSTEM"))
        .map(|a| (a.attr(), a.get("ATTRIBUTE_NAME")))
        .collect::<BTreeMap<_, _>>();
    let variants = db
        .rows("variant_properties")
        .iter()
        .map(|r| ((r.id("ATTRIBUTE"), r.id("VARIANT_ID")), r.get("VALUE")))
        .collect::<BTreeMap<_, _>>();
    let mut details = BTreeMap::new();
    for table in [
        "texts",
        "longs",
        "doubles",
        "dates",
        "currencies",
        "booleans",
        "variants",
        "attached_files",
        "other_elements",
    ] {
        for r in db.rows(table) {
            let id = r.element();
            if !ids.contains(&id) {
                continue;
            }
            let Some(title) = attrs.get(&r.attr()) else {
                continue;
            };
            let value = match table {
                "other_elements" => names
                    .get(&r.id("OTHER_ELEMENT"))
                    .copied()
                    .unwrap_or_default(),
                "attached_files" => r.get("NAME"),
                "booleans" => {
                    if r.flag("VALUE") {
                        "Да"
                    } else {
                        "Нет"
                    }
                }
                "variants" => variants
                    .get(&(r.attr(), r.id("VARIANT_ID")))
                    .copied()
                    .unwrap_or_default(),
                _ => r.get("VALUE"),
            };
            if value.is_empty() || names.get(&id) == Some(&value) {
                continue;
            }
            let text = details.entry(id).or_insert_with(String::new);
            if !text.is_empty() {
                text.push_str(" · ");
            }
            text.push_str(title);
            text.push_str(" — ");
            text.push_str(value);
        }
    }
    for (path, raw) in db.files() {
        let Some((id, a)) = crate::description::address(path) else {
            continue;
        };
        if !ids.contains(&id) || !attrs.contains_key(&a) || db.kind(a) != "HTMLText" {
            continue;
        }
        let text = details.entry(id).or_default();
        if text.len() >= 64 * 1024 {
            continue;
        }
        let Ok(d) = crate::description::decode(raw)
            .and_then(|s| crate::description::Description::parse(&s))
        else {
            continue;
        };
        if d.text().is_empty() {
            continue;
        }
        if !text.is_empty() {
            text.push_str(" · ");
        }
        text.push_str(attrs[&a]);
        text.push_str(" — ");
        text.push_str(
            &d.text()[..d.text().floor_char_boundary(
                (64usize * 1024)
                    .saturating_sub(text.len())
                    .min(d.text().len()),
            )],
        );
    }
    details
}

impl Index {
    pub fn new(project: &Project) -> Self {
        use Target::*;
        let mut index = Self::default();
        let db = &project.db;
        let names = db
            .rows("elements")
            .iter()
            .filter(|r| r.live())
            .map(|r| (r.element(), r.get("ELEMENT_NAME")))
            .collect::<BTreeMap<_, _>>();
        let look = |id: Id| names.get(&id).copied().unwrap_or_default();
        let docs = db.stream_titles();
        let catalogs = project.catalogs();
        let groups = catalogs
            .iter()
            .map(|r| r.qualifier())
            .chain(project.models.iter().map(|m| m.qualifier))
            .collect::<BTreeSet<_>>();
        let mut values = item_text(db, &groups, &names);
        for m in &project.models {
            let nodes = m.tree();
            let codes = nodes
                .iter()
                .map(|n| (n.id, n.code.as_str()))
                .collect::<BTreeMap<_, _>>();
            for node in &nodes {
                let Some(sheet) = m.pages.get(&node.id) else {
                    continue;
                };
                let page = node.id;
                let context = format!("{} · {}", m.name, node.code);
                if page == m.root || !sheet.blocks.is_empty() || !sheet.notes.is_empty() {
                    let info = if page == m.root {
                        format!(
                            "{} · {} · {} · {}",
                            m.project, m.author, m.description, m.used_at
                        )
                    } else {
                        sheet.author.clone()
                    };
                    index.add(
                        Sheet { page },
                        &node.name,
                        &node.code,
                        &format!("{} · {}", sheet.notation.title(), m.name),
                        info,
                    );
                }
                let mut store = 0;
                for b in &sheet.blocks {
                    let code = if b.kind == 1002 {
                        store += 1;
                        format!("D{store}")
                    } else {
                        codes.get(&b.id).copied().unwrap_or_default().into()
                    };
                    let mut extra = values.remove(&b.id).unwrap_or_default();
                    for value in [b.long_name.as_str(), look(b.owner)] {
                        if !value.is_empty() {
                            if !extra.is_empty() {
                                extra.push_str(" · ");
                            }
                            extra.push_str(value);
                        }
                    }
                    index.add(Block { page, block: b.id }, &b.name, &code, &context, extra);
                }
                let blocks = sheet
                    .blocks
                    .iter()
                    .map(|b| (b.id, b.name.as_str()))
                    .collect::<BTreeMap<_, _>>();
                for a in &sheet.arrows {
                    let mut extra = a
                        .ends()
                        .into_iter()
                        .filter_map(|e| blocks.get(&e.block()?).copied())
                        .collect::<Vec<_>>()
                        .join(" → ");
                    if let Some(items) = docs.get(&a.stream)
                        && !items.is_empty()
                        && items != &a.name
                    {
                        if !extra.is_empty() {
                            extra.push_str(" · ");
                        }
                        extra.push_str(items);
                    }
                    index.add(Arrow { page, arrow: a.id }, &a.name, "", &context, extra);
                }
                for (note, n) in sheet.notes.iter().enumerate() {
                    index.add(Note { page, note }, &n.text, "", &context, String::new());
                }
            }
        }
        let mut by_group = BTreeMap::<Id, Vec<Id>>::new();
        for row in db
            .rows("elements")
            .iter()
            .filter(|e| e.live() && groups.contains(&e.qualifier()))
        {
            by_group
                .entry(row.qualifier())
                .or_default()
                .push(row.element());
        }
        for q in catalogs {
            let qualifier = q.qualifier();
            let title = q.get("QUALIFIER_NAME");
            let columns = db
                .columns(qualifier)
                .iter()
                .map(|a| a.get("ATTRIBUTE_NAME"))
                .collect::<Vec<_>>()
                .join(" · ");
            index.add(Catalog { qualifier }, title, "", "Классификаторы", columns);
            for &item in by_group.get(&qualifier).into_iter().flatten() {
                index.add(
                    Item { qualifier, item },
                    look(item),
                    "",
                    title,
                    values.remove(&item).unwrap_or_default(),
                );
            }
        }
        for r in db.rows("element_list_properties") {
            let attribute = r.attr();
            let Some(a) = db
                .attribute(attribute)
                .filter(|a| !a.flag("ATTRIBUTE_SYSTEM"))
            else {
                continue;
            };
            let left = db
                .qualifier(r.id("QUALIFIER1"))
                .map_or("", |r| r.get("QUALIFIER_NAME"));
            let right = db
                .qualifier(r.id("QUALIFIER2"))
                .map_or("", |r| r.get("QUALIFIER_NAME"));
            index.add(
                Matrix { attribute },
                a.get("ATTRIBUTE_NAME"),
                "",
                &format!("{left} × {right}"),
                String::new(),
            );
        }
        for r in db.reports() {
            index.add(
                Report { report: r.id },
                &r.name,
                "",
                "Отчёты",
                look(r.parent).to_owned(),
            );
        }
        for c in db.charts() {
            index.add(
                Chart {
                    chart: c.id,
                    set: c.set,
                },
                &c.name,
                "",
                "Графики",
                String::new(),
            );
        }
        index
    }
}
