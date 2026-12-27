//! Vertical attribute editor for one record. This is a view of the same
//! cells as the table. The usual typed editors own their drafts and undo.
use super::*;
use std::sync::Arc;
use tamus::{Database, formula::Target};

#[cfg(test)]
mod tests;
mod view;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Empty,
    Filled,
}

#[derive(Clone, Debug, Default)]
pub(in crate::desktop) struct Place {
    search: String,
    filter: Filter,
    field: Option<Id>,
    parent: Option<TableFilter>,
}

#[derive(Default)]
pub(super) struct Card {
    place: Place,
    data: Option<Fields>,
    reveal: bool,
    focus: bool,
}

struct Fields {
    key: (u64, Id, Id),
    rows: Vec<Field>,
    count: usize,
    filter: Filter,
    search: String,
    shown: Vec<usize>,
}
struct Field {
    attr: Id,
    name: String,
    kind: String,
    value: String,
    search: String,
    empty: bool,
    edit: bool,
    formula: Option<(Target, String)>,
    linked: Option<Id>,
}
impl Fields {
    fn new(db: &Database, key: (u64, Id, Id)) -> Self {
        let (_, q, item) = key;
        let mut rows = Vec::new();
        let mut count = 0;
        let formulas = db
            .formula_targets()
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>();
        let name_attr = db.qualifier(q).map(|r| r.id("ATTRIBUTE_FOR_NAME"));
        for a in db.columns(q) {
            let attr = a.attr();
            let kind = db.kind(attr);
            let name = a.get("ATTRIBUTE_NAME").to_owned();
            let value = db.display_cell(item, attr);
            let empty = match kind {
                "Table" => db.table_rows(item, attr).is_empty(),
                "ElementList" => db.connected(attr, item).is_empty(),
                "OtherElement" => db.reference_id(item, attr).is_none(),
                _ => value.trim().is_empty(),
            };
            if !empty {
                count += 1;
            }
            let linked = if kind == "OtherElement" {
                db.reference_id(item, attr)
                    .filter(|id| db.element(*id).is_some())
            } else {
                None
            };
            let formula = [
                Target::Cell {
                    element: item,
                    attribute: attr,
                },
                Target::Column {
                    qualifier: q,
                    attribute: attr,
                },
            ]
            .into_iter()
            .find(|t| formulas.contains(t))
            .and_then(|t| db.formula(t).map(|f| (t, f.source)));
            let caption = KINDS.iter().find(|k| k.0 == kind).map(|k| k.1);
            let edit = caption.is_some() || name_attr == Some(attr) || kind == "DFDSName";
            let kind = if kind == "DFDSName" {
                "Название DFDS"
            } else {
                caption.unwrap_or(kind)
            }
            .to_owned();
            let search = format!("{name}\n{kind}\n{value}").to_lowercase();
            rows.push(Field {
                attr,
                name,
                kind,
                value,
                search,
                empty,
                edit,
                formula,
                linked,
            });
        }
        let shown = (0..rows.len()).collect();
        Self {
            key,
            rows,
            count,
            filter: Filter::All,
            search: String::new(),
            shown,
        }
    }
    fn filter(&mut self, place: &mut Place) {
        let s = place.search.trim().to_lowercase();
        if self.filter != place.filter || self.search != s {
            self.filter = place.filter;
            self.search = s;
            self.shown.clear();
            self.shown
                .extend(self.rows.iter().enumerate().filter_map(|(i, f)| {
                    let accepts = match place.filter {
                        Filter::All => true,
                        Filter::Empty => f.empty,
                        Filter::Filled => !f.empty,
                    };
                    (accepts && f.search.contains(&self.search)).then_some(i)
                }));
        }
        if self.position(place).is_none() {
            place.field = self.shown.first().map(|&i| self.rows[i].attr);
        }
    }
    fn position(&self, place: &Place) -> Option<usize> {
        let id = place.field?;
        self.shown.iter().position(|&i| self.rows[i].attr == id)
    }
}
enum Action {
    Close,
    Record(Id),
    Cell(Id),
    Link(Id),
    Formula(Target),
    Schema,
    Diagram(Id),
    Related,
}
type Items = Arc<Vec<(Id, usize)>>;

impl Card {
    fn refresh(&mut self, db: &Database, revision: u64, q: Id, item: Id) -> &mut Fields {
        let key = (revision, q, item);
        if self.data.as_ref().is_none_or(|d| d.key != key) {
            self.data = Some(Fields::new(db, key));
            self.reveal = true;
        }
        let data = self.data.as_mut().unwrap();
        data.filter(&mut self.place);
        data
    }
    fn record_key(
        &mut self,
        key: Key,
        selection: Option<usize>,
        items: &[(Id, usize)],
    ) -> Option<Action> {
        match key {
            Key::Escape | Key::F3 => return Some(Action::Close),
            Key::PageUp | Key::PageDown => {
                let pos = selection?;
                let dest = if key == Key::PageUp {
                    pos.checked_sub(1)?
                } else {
                    pos + 1
                };
                return items.get(dest).map(|(id, _)| Action::Record(*id));
            }
            _ => {}
        }
        let data = self.data.as_ref()?;
        let i = data.position(&self.place)?;
        let dest = match key {
            Key::F2 | Key::Enter => {
                let field = &data.rows[data.shown[i]];
                return field.edit.then_some(Action::Cell(field.attr));
            }
            Key::Home => 0,
            Key::ArrowUp => i.saturating_sub(1),
            Key::ArrowDown => (i + 1).min(data.shown.len() - 1),
            Key::End => data.shown.len() - 1,
            _ => return None,
        };
        self.place.field = Some(data.rows[data.shown[dest]].attr);
        self.reveal = true;
        None
    }
}

impl CatalogUi {
    pub(super) fn restore_card_filter(&mut self) {
        if let Some(filter) = self.card.as_mut().and_then(|c| c.place.parent.take()) {
            self.restore_filter(filter);
        }
    }
    pub(in crate::desktop) fn record_place(&self) -> Option<Place> {
        self.card.as_ref().map(|c| c.place.clone())
    }
    pub(in crate::desktop) fn restore_record(&mut self, place: Option<Place>) {
        self.card = place.map(|place| {
            Box::new(Card {
                place,
                reveal: true,
                ..Default::default()
            })
        });
    }
}

impl Editor {
    pub(super) fn record_items(&mut self) -> Items {
        let q = self.catalog.q;
        let db = &self.doc.project().db;
        let columns = self.catalog.tree.columns(q, &db.columns(q));
        self.catalog
            .review
            .update(self.doc.project(), self.doc.revision(), q);
        self.catalog.filtered(db, self.doc.revision(), q, &columns)
    }
    pub(super) fn open_card(&mut self, item: Id) {
        if self.catalog.nested.is_some()
            || !self
                .project()
                .db
                .element(item)
                .is_some_and(|r| r.qualifier() == self.catalog.q)
        {
            return;
        }
        self.catalog.item = item;
        self.remember_location();
        self.catalog.restore_record(Some(Place::default()));
        self.doc.end_group();
    }
    pub(in crate::desktop) fn open_block_card(&mut self, page: Id, block: Id) {
        self.open_model_table(page, block);
        if self
            .project()
            .db
            .element(block)
            .is_some_and(|r| r.qualifier() == self.catalog.q)
        {
            self.catalog.restore_record(Some(Place::default()));
        }
    }
    fn card_action(&mut self, action: Action) {
        let id = self.catalog.item;
        match action {
            Action::Close => {
                self.catalog.card = None;
                self.catalog.reveal_item = true;
            }
            Action::Record(next) => {
                if self
                    .project()
                    .db
                    .element(next)
                    .is_some_and(|r| r.qualifier() == self.catalog.q)
                {
                    self.catalog.item = next;
                    self.catalog.reveal_item = true;
                }
            }
            Action::Cell(attr) => {
                if self.project().db.kind(attr) == "Table" {
                    self.remember_location();
                    let previous = self.catalog.table_filter();
                    if let Some(card) = self.catalog.card.as_mut() {
                        card.place.parent = Some(previous);
                    }
                }
                self.edit_cell(id, attr);
            }
            Action::Link(target) => {
                if let Some(q) = self.project().db.element(target).map(|r| r.qualifier())
                    && groups(self.project()).iter().any(|g| g.0 == q)
                {
                    self.remember_location();
                    self.select_data_source(q);
                    self.catalog.item = target;
                    self.catalog.reveal_item = true;
                    self.catalog.restore_record(Some(Place::default()));
                }
            }
            Action::Formula(t) => self.start_formula(t),
            Action::Diagram(sheet) => self.go(sheet, Some(Selection::Block(id))),
            Action::Schema => self.new_column(self.catalog.q, 0),
            Action::Related => self.switch(View::Navigator),
        }
    }
    pub(in crate::desktop) fn handle_card_find(&mut self) -> bool {
        if self.view == View::Catalog
            && self.catalog.nested.is_none()
            && let Some(f) = &mut self.catalog.card
        {
            f.focus = true;
            return true;
        }
        false
    }
    pub(super) fn card_key(&mut self, key: Key, items: &[(Id, usize)]) {
        let id = self.catalog.item;
        if let Some(card) = &mut self.catalog.card {
            card.refresh(
                &self.doc.project().db,
                self.doc.revision(),
                self.catalog.q,
                id,
            );
            let position = items.iter().position(|e| e.0 == id);
            if let Some(action) = card.record_key(key, position, items) {
                self.card_action(action);
            }
        } else if key == Key::F3
            && let Some(item) = items.iter().find(|e| e.0 == id).or_else(|| items.first())
        {
            self.open_card(item.0);
        }
    }
    #[cfg(feature = "screenshot")]
    pub(in crate::desktop) fn test_record(&mut self, view: &str) {
        self.switch(View::Catalog);
        let q = self
            .project()
            .catalogs()
            .into_iter()
            .max_by_key(|r| self.project().db.columns(r.qualifier()).len())
            .unwrap()
            .qualifier();
        self.select_data_source(q);
        let rows = self.record_items();
        self.open_card(rows.first().unwrap().0);
        if view == "record-empty" {
            self.catalog.card.as_mut().unwrap().place.filter = Filter::Empty;
        }
    }
    pub(super) fn show_record(&mut self, ui: &mut Ui) -> bool {
        if self.catalog.nested.is_some() || self.catalog.card.is_none() {
            return false;
        }
        let (q, item) = (self.catalog.q, self.catalog.item);
        if !self
            .project()
            .db
            .element(item)
            .is_some_and(|e| e.qualifier() == q)
        {
            self.catalog.card = None;
            return false;
        }
        let items = self.record_items();
        self.catalog.reveal_item = false;
        let p = self.doc.project();
        let card = self.catalog.card.as_mut().unwrap();
        card.refresh(&p.db, self.doc.revision(), q, item);
        if let Some(action) = card.show(ui, p, q, item, &items) {
            self.card_action(action);
        }
        true
    }
}
