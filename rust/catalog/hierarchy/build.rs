use super::*;
use std::cmp::Ordering;

// A matrix column can place one source record in several groups. Limit the
// product before materialising every combination, even on a hostile project.
const MAX_ROWS: usize = 400_000;
const MAX_TEXT: usize = 32 * 1024 * 1024;
const MAX_VISITS: usize = 2_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupRow {
    Header {
        depth: usize,
        field: Id,
        label: String,
        reference: Option<Id>,
        count: usize,
        /// Exclusive end in the flattened list, for constant-time folding.
        end: usize,
    },
    Record {
        depth: usize,
        element: Id,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grouped {
    pub rows: Vec<GroupRow>,
    pub groups: usize,
    pub records: usize,
}

#[derive(Eq, PartialEq)]
struct Decimal(String);
impl Ord for Decimal {
    fn cmp(&self, other: &Self) -> Ordering {
        let a = &self.0;
        let b = &other.0;
        let left = a.starts_with('-');
        let right = b.starts_with('-');
        if left != right {
            return right.cmp(&left);
        }
        let whole = |s: &str| s.find('.').unwrap_or(s.len());
        let order = whole(a).cmp(&whole(b)).then_with(|| a.cmp(b));
        if left { order.reverse() } else { order }
    }
}
impl PartialOrd for Decimal {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Eq, PartialEq, PartialOrd, Ord)]
enum Key {
    Number(Decimal),
    Text(String, String, Id),
    Empty,
}
impl Key {
    fn text(name: &str, id: Id) -> Self {
        if name.is_empty() && id < 0 {
            Self::Empty
        } else {
            Self::Text(name.to_lowercase().replace('ё', "е"), name.to_owned(), id)
        }
    }
    fn cost(&self) -> usize {
        match self {
            Self::Number(v) => v.0.len(),
            Self::Text(f, s, _) => f.len() + s.len(),
            Self::Empty => 0,
        }
    }
}
struct Bucket {
    label: String,
    reference: Option<Id>,
    items: Vec<usize>,
}
struct Build<'a> {
    db: &'a Database,
    scheme: &'a Hierarchy,
    items: &'a [(Id, usize)],
    links: BTreeMap<(Id, Id), BTreeSet<Id>>,
    total: Grouped,
    visits: usize,
    text: usize,
}
fn number(s: &str) -> Option<Decimal> {
    let value = numeric::comparable(s);
    let mut parts = value.trim_start_matches('-').split('.');
    let clean = |part: &str| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit());
    if !clean(parts.next()?) || parts.next().is_some_and(|p| !clean(p)) || parts.next().is_some() {
        return None;
    }
    Some(Decimal(value))
}
impl Build<'_> {
    fn record(&mut self, depth: usize, element: Id) -> Result<()> {
        ensure!(
            self.total.rows.len() < MAX_ROWS,
            "Слишком много строк. Примените фильтр или сократите число уровней."
        );
        self.total.rows.push(GroupRow::Record { depth, element });
        Ok(())
    }
    fn values(db: &Database, id: Id, a: Id, kind: &str) -> (Key, String, Option<Id>) {
        let raw = db.cell(id, a);
        let reference = if kind == "OtherElement" {
            db.reference_id(id, a)
        } else {
            None
        };
        let identity = reference.or_else(|| {
            (kind == "Variant")
                .then(|| db.value("variants", id, a).map(|r| r.id("VARIANT_ID")))
                .flatten()
        });
        let key = if matches!(kind, "Long" | "Double" | "Price" | "Currency")
            && let Some(n) = number(&raw)
        {
            Key::Number(n)
        } else if kind == "Date" {
            let when = db.value("dates", id, a).map_or("", |r| r.get("VALUE"));
            if let Some(day) = crate::dates::calendar(when) {
                return (
                    Key::text(&day.to_string(), -1),
                    crate::dates::display(when),
                    None,
                );
            }
            Key::text(when, -1)
        } else {
            Key::text(&raw, identity.unwrap_or(-1))
        };
        let label = db.display_cell(id, a);
        (key, label, reference)
    }
    fn children(&mut self, level: usize, indices: &[usize]) -> Result<()> {
        let Some(&field) = self.scheme.fields.get(level) else {
            for &i in indices {
                let (id, depth) = self.items[i];
                self.record(level, id)?;
                if self.scheme.show_base {
                    for j in i + 1..self.items.len() {
                        let (child, d) = self.items[j];
                        if d <= depth {
                            break;
                        }
                        self.record(level + (d - depth), child)?;
                    }
                }
            }
            return Ok(());
        };
        let kind = self.db.kind(field);
        let mut buckets = BTreeMap::<Key, Bucket>::new();
        for &i in indices {
            let (id, _) = self.items[i];
            let mut add = |key: Key, label: String, reference: Option<Id>| -> Result<()> {
                self.visits += 1;
                ensure!(
                    self.visits <= MAX_VISITS,
                    "Слишком много связей в группировке. Сократите число уровней."
                );
                let bucket = match buckets.entry(key) {
                    std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::btree_map::Entry::Vacant(e) => {
                        self.text = self
                            .text
                            .saturating_add(e.key().cost())
                            .saturating_add(label.len());
                        ensure!(
                            self.text <= MAX_TEXT,
                            "Превышен размер подписей группировки"
                        );
                        self.total.groups += 1;
                        ensure!(
                            self.total.groups <= MAX_ROWS,
                            "Слишком много групп. Примените фильтр."
                        );
                        e.insert(Bucket {
                            label,
                            reference,
                            items: Vec::new(),
                        })
                    }
                };
                bucket.items.push(i);
                Ok(())
            };
            if kind == "ElementList" {
                if let Some(others) = self.links.get(&(id, field)) {
                    for &target in others {
                        let name = self.db.label(target);
                        add(Key::text(name, target), name.to_owned(), Some(target))?;
                    }
                } else {
                    add(Key::Empty, String::new(), None)?;
                }
            } else {
                let (key, label, target) = Self::values(self.db, id, field, kind);
                add(key, label, target)?;
            }
        }
        for bucket in buckets.into_values() {
            let index = self.total.rows.len();
            ensure!(
                index < MAX_ROWS,
                "Слишком много строк. Примените фильтр или сократите число уровней."
            );
            self.total.rows.push(GroupRow::Header {
                depth: level,
                field,
                label: bucket.label,
                reference: bucket.reference,
                count: bucket.items.len(),
                end: 0,
            });
            self.children(level + 1, &bucket.items)?;
            let finish = self.total.rows.len();
            if let GroupRow::Header { end, .. } = &mut self.total.rows[index] {
                *end = finish;
            }
        }
        Ok(())
    }
}
impl Database {
    /// Items are in base tree order, possibly filtered. A record is grouped
    /// on its own values, and, with show_base, also below its grouped parent.
    pub fn group_items(&self, q: Id, scheme: &Hierarchy, items: &[(Id, usize)]) -> Result<Grouped> {
        scheme.validate(self, q)?;
        ensure!(
            items.len() <= MAX_ROWS,
            "Слишком много записей. Сначала примените фильтр."
        );
        let mut seen = BTreeSet::new();
        for &(id, d) in items {
            ensure!(
                d <= MAX_ROWS
                    && seen.insert(id)
                    && self.element(id).is_some_and(|r| r.qualifier() == q),
                "Неверная запись в выборке #{id}"
            );
        }
        // A filtered-out parent must not attach its children to an
        // unrelated preceding match just because that row was less deep.
        let mut base = Vec::new();
        let items = if scheme.show_base {
            let mut retained_depths = Vec::new();
            for (id, depth) in self.item_tree(q) {
                retained_depths.truncate(depth);
                let present = seen.contains(&id);
                let kept = retained_depths.last().copied().unwrap_or(0);
                if present {
                    base.push((id, kept));
                }
                retained_depths.push(kept + usize::from(present));
            }
            ensure!(
                base.len() == items.len(),
                "Исходная иерархия содержит неизвестные записи"
            );
            base.as_slice()
        } else {
            items
        };
        let matrices = scheme
            .fields
            .iter()
            .copied()
            .filter(|a| self.kind(*a) == "ElementList")
            .collect::<BTreeSet<_>>();
        let mut links = BTreeMap::<(Id, Id), BTreeSet<Id>>::new();
        if !matrices.is_empty() {
            for row in self
                .rows("element_lists")
                .iter()
                .filter(|r| r.live() && matrices.contains(&r.attr()))
            {
                let (left, right) = (row.id("ELEMENT1_ID"), row.id("ELEMENT2_ID"));
                for (id, to) in [(left, right), (right, left)] {
                    if to >= 0 && seen.contains(&id) {
                        links.entry((id, row.attr())).or_default().insert(to);
                    }
                }
            }
        }
        let mut build = Build {
            db: self,
            scheme,
            items,
            links,
            total: Grouped {
                records: items.len(),
                ..Default::default()
            },
            visits: 0,
            text: 0,
        };
        build.children(0, &(0..items.len()).collect::<Vec<_>>())?;
        Ok(build.total)
    }
}
