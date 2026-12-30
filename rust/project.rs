//! Editing session. Diagram edits are projected onto the original database
//! at save, so unrelated classifiers, graphs and report files stay in place.
use crate::{Database, Id, model::*, storage::BASE};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Project {
    pub db: Database,
    pub models: Vec<Model>,
    pub(crate) original: Arc<Vec<Model>>,
    pub(crate) opened_at: String,
    pub(crate) next_id: Id,
    pub(crate) next_cross: Id,
}

impl Project {
    pub fn from_database(mut db: Database) -> Result<Self> {
        db.hydrate_names();
        db.restore_cell_rules()?;
        let models = db.models()?;
        let next_id = db.next_element();
        let next_cross = db.next("sector_borders", "CROSSPOINT").max(
            db.sequences
                .get("crosspoint_sequence")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1),
        );
        ensure!(
            next_id < i64::MAX - 1_000_000 && next_cross < i64::MAX - 1_000_000,
            "Недопустимый диапазон идентификаторов"
        );
        Ok(Self {
            db,
            original: Arc::new(models.clone()),
            opened_at: timestamp(),
            models,
            next_id,
            next_cross,
        })
    }

    pub fn empty() -> Self {
        let mut db = BASE.clone();
        // The Java-generated template includes one example qualifier and root.
        db.edit("qualifiers").retain(|r| r.qualifier() != 14);
        db.edit("qualifiers_attributes")
            .retain(|r| r.qualifier() != 14);
        db.remove_elements(&BTreeSet::from([2]));
        Self::from_database(db).expect("bundled project")
    }

    pub fn new(name: &str, notation: Notation) -> Self {
        let mut p = Self::empty();
        p.add_model(
            if name.trim().is_empty() {
                "Новая модель"
            } else {
                name
            },
            notation,
        )
        .expect("new project");
        p
    }

    pub fn allocate(&mut self) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        id
    }
    pub fn new_joint(&mut self) -> Id {
        let id = self.next_cross;
        self.next_cross += 1;
        id
    }

    pub fn page(&self, id: Id) -> Option<&Page> {
        self.models.iter().find_map(|m| m.pages.get(&id))
    }
    pub fn page_mut(&mut self, id: Id) -> Option<&mut Page> {
        self.models.iter_mut().find_map(|m| m.pages.get_mut(&id))
    }
    pub fn model(&self, page: Id) -> Option<&Model> {
        self.models.iter().find(|m| m.pages.contains_key(&page))
    }
    pub fn model_mut(&mut self, page: Id) -> Option<&mut Model> {
        self.models.iter_mut().find(|m| m.pages.contains_key(&page))
    }

    pub fn add_model(&mut self, name: &str, notation: Notation) -> Result<Id> {
        let name = name.trim();
        self.check_tree_name(-1, name)?;
        self.prepare_tree()?;
        let q = self.db.next("qualifiers", "QUALIFIER_ID");
        let root = self.allocate();
        let name_attr = if notation == Notation::Dfds {
            self.db.dfds_attribute("Название DFDS")
        } else {
            self.name_attribute()
        };
        self.db.push("qualifiers",row!{"QUALIFIER_ID":q,"QUALIFIER_NAME":name,"QUALIFIER_SYSTEM":"FALSE","ATTRIBUTE_FOR_NAME":name_attr});
        self.db.attach_function_attrs(q);
        self.db.associate(q, name_attr, false);
        self.db
            .put_element(root, self.db.system("F_BASE_FUNCTIONS"), "", -1, -1);
        self.db
            .set_simple("longs", root, "F_BASE_FUNCTION_QUALIFIER_ID", q);
        self.tree_entry("F_MODEL_TREE", q, name, -1);
        self.models.push(Model::new(root, q, name, notation));
        Ok(root)
    }

    pub(crate) fn tree_entry(&mut self, tree: &str, q: Id, name: &str, parent: Id) -> Id {
        let group = self.db.system(tree);
        let id = self.allocate();
        let prev = self
            .db
            .children(group, parent)
            .last()
            .copied()
            .unwrap_or(-1);
        self.db.put_element(id, group, name, parent, prev);
        self.db.set_simple("longs", id, "QualifierId", q);
        id
    }

    pub(crate) fn name_attribute(&mut self) -> Id {
        if let Some(r) = self.db.rows("attributes").iter().find(|r| {
            !r.flag("ATTRIBUTE_SYSTEM")
                && r.get("ATTRIBUTE_TYPE_NAME") == "Text"
                && matches!(r.get("ATTRIBUTE_NAME"), "Name" | "Название")
                && r.live()
        }) {
            return r.attr();
        }
        let id = self.db.next("attributes", "ATTRIBUTE_ID");
        self.db.push(
            "attributes",
            row! {"ATTRIBUTE_ID":id,"ATTRIBUTE_NAME":"Название",
            "ATTRIBUTE_TYPE_PLUGIN_NAME":"Core","ATTRIBUTE_TYPE_NAME":"Text",
            "ATTRIBUTE_TYPE_COMPARABLE":"TRUE","ATTRIBUTE_SYSTEM":"FALSE"},
        );
        id
    }

    /// Interactive additions only. Importers must still be able to load and
    /// repair existing models with more than one context function.
    pub fn check_block_addition(&self, page: Id, count: usize) -> Result<()> {
        let m = self.model(page).context("Нет листа")?;
        let d = &m.pages[&page];
        ensure!(
            count == 0
                || m.root != page
                || d.notation != Notation::Idef0
                || d.blocks.len().saturating_add(count) <= 1,
            "На контекстной диаграмме IDEF0 разрешён один блок. Добавляйте остальные функции на листе декомпозиции."
        );
        Ok(())
    }

    pub fn add_block(&mut self, page: Id, center: Point, name: &str, kind: Id) -> Result<Id> {
        self.add_block_sized(page, center, name, kind, None)
    }

    /// The drag tool supplies a final rectangle. Only that rectangle may
    /// invalidate routes, never the transient default size of a new block.
    pub fn add_block_sized(
        &mut self,
        page: Id,
        center: Point,
        name: &str,
        kind: Id,
        size: Option<Rect>,
    ) -> Result<Id> {
        ensure!(
            center.valid() && size.is_none_or(|r| r.valid()),
            "Недопустимый размер блока"
        );
        let id = self.allocate();
        let d = self.page_mut(page).context("Нет листа")?;
        ensure!(
            d.notation != Notation::Idef0 || kind < 1001,
            "Объект не поддерживается IDEF0"
        );
        let mut b = Block::new(id, name, center);
        b.kind = kind;
        let rect = size
            .unwrap_or(b.rect)
            .inside(d.block_area())
            .inside(d.area().expand(-5.));
        b.rect = rect;
        d.blocks.push(b);
        if !d.arrows.is_empty() {
            d.place_blocks([(id, rect)].into(), None);
        }
        Ok(id)
    }

    pub fn connect(&mut self, page: Id, a: End, b: End, name: &str) -> Result<Id> {
        let id = self.allocate();
        let stream = self.allocate();
        let d = self.page_mut(page).context("Нет листа")?;
        let (a, b) = End::directed(a, b, d.notation);
        for anchor in [a, b] {
            if let Some(block) = anchor.block() {
                d.block(block).context("Нет такого блока")?;
            }
        }
        ensure!(d.pos(a).distance(d.pos(b)) > 0.1, "Концы стрелки совпадают");
        d.arrows.push(Arrow::new(id, stream, a, b, name));
        d.separate_arrow(id);
        Ok(id)
    }

    pub fn rename_stream(&mut self, stream: Id, value: &str) {
        for a in self
            .models
            .iter_mut()
            .flat_map(|m| m.pages.values_mut())
            .flat_map(|p| &mut p.arrows)
        {
            if a.stream == stream && !a.alternative {
                a.derived = false;
                if a.name != value {
                    a.invalidate_caption();
                    a.name = value.to_string();
                }
            }
        }
    }

    pub fn decompose(&mut self, parent: Id, id: Id, notation: Notation) -> Result<()> {
        let d = self.page(parent).context("Нет родительского листа")?;
        let b = d.block(id).context("Нет такого блока")?;
        ensure!(b.process(), "Для этого типа нет дочерней диаграммы");
        if self.page(id).is_some_and(|p| p.has_content()) {
            return Ok(());
        }
        let model = self.model(parent).context("Нет родительской модели")?;
        let mut child = model
            .pages
            .get(&id)
            .cloned()
            .unwrap_or_else(|| model.new_sheet(id, notation));
        child.notation = notation;
        let mut links = BTreeMap::<Side, Vec<_>>::new();
        for e in &d.arrows {
            for (end, a) in e.ends().into_iter().enumerate() {
                if let End::Block(block, side, t) = a
                    && block == id
                    && e.tunnel[end] == 0
                {
                    links.entry(side).or_default().push((t, end, e.clone()));
                }
            }
        }
        for (s, mut group) in links {
            group.sort_by(|a, b| a.0.total_cmp(&b.0));
            let count = group.len();
            for (i, (_, end, original)) in group.into_iter().enumerate() {
                let t = (i + 1) as f64 / (count + 1) as f64;
                let port = End::Border(s, t);
                let free = End::Free(child.pos(port) - s.normal() * 60.);
                let (a, b) = if end == 0 { (free, port) } else { (port, free) };
                let new_id = self.allocate();
                let mut e = crate::hierarchy::segment(&original, new_id, a, b);
                let cross = if original.cross[end] >= 0 {
                    original.cross[end]
                } else {
                    self.new_joint()
                };
                self.page_mut(parent)
                    .unwrap()
                    .arrows
                    .iter_mut()
                    .find(|r| r.id == original.id)
                    .unwrap()
                    .cross[end] = cross;
                e.cross[1 - end] = cross;
                child.arrows.push(e);
            }
        }
        self.model_mut(parent).unwrap().pages.insert(id, child);
        Ok(())
    }

    pub fn delete_block(&mut self, parent: Id, id: Id) -> Result<()> {
        let m = self.model_mut(parent).context("Нет листа")?;
        let d = m.pages.get_mut(&parent).unwrap();
        d.block(id).context("Нет блока")?;
        d.blocks.retain(|b| b.id != id);
        for b in &mut d.blocks {
            if b.dfds_role() && b.owner == id {
                b.owner = -1;
            }
        }
        d.arrows
            .retain(|a| a.a.block() != Some(id) && a.b.block() != Some(id));
        let mut to_remove = vec![id];
        while let Some(next) = to_remove.pop() {
            if let Some(sub) = m.pages.remove(&next) {
                to_remove.extend(sub.blocks.iter().map(|b| b.id));
            }
        }
        Ok(())
    }

    pub fn split(&mut self, page: Id, arrow: Id, point: Point) -> Result<End> {
        let next = self.allocate();
        let cross = self.new_joint();
        self.page_mut(page)
            .context("Нет листа")?
            .split(arrow, point, next, cross)
    }

    pub fn demo() -> Self {
        use Side::*;
        let mut p = Self::new("Выполнить заказ", Notation::Idef0);
        let m = &mut p.models[0];
        m.project = "Обработка заказа".into();
        m.author = "Tamus".into();
        m.description = "Учебный пример с декомпозицией".into();
        m.used_at = "Интернет-магазин".into();
        let root = m.root;
        let context = p
            .add_block(root, Point::new(400., 222.), "Выполнить заказ", 3)
            .unwrap();
        let edge = |side| End::Border(side, 0.5);
        let port = |id, side| End::Block(id, side, 0.5);
        for (s, name) in [
            (Left, "Заказ"),
            (Top, "Регламент"),
            (Right, "Готовый заказ"),
            (Bottom, "Сотрудник"),
        ] {
            p.connect(root, edge(s), port(context, s), name).unwrap();
        }
        p.decompose(root, context, Notation::Idef0).unwrap();
        let a = p
            .add_block(context, Point::new(140., 106.), "Принять заказ", 3)
            .unwrap();
        let b = p
            .add_block(context, Point::new(400., 222.), "Собрать заказ", 3)
            .unwrap();
        let c = p
            .add_block(context, Point::new(625., 338.), "Выдать заказ", 3)
            .unwrap();
        let d = p.page_mut(context).unwrap();
        for e in &mut d.arrows {
            match e.name.as_str() {
                "Заказ" => {
                    e.a = End::Border(Left, 106. / 444.);
                    e.b = port(a, Left);
                }
                "Готовый заказ" => {
                    e.a = port(c, Right);
                    e.b = End::Border(Right, 338. / 444.);
                }
                "Сотрудник" => e.b = port(b, Bottom),
                _ => e.b = port(b, Top),
            }
        }
        p.connect(context, port(a, Right), port(b, Left), "Заявка")
            .unwrap();
        p.connect(context, port(b, Right), port(c, Left), "Посылка")
            .unwrap();
        for (block, x) in [(a, 140.), (c, 625.)] {
            // Additional controls are intentionally local to this sheet.
            let extra = p
                .connect(
                    context,
                    End::Border(Top, x / 800.),
                    port(block, Top),
                    "Регламент",
                )
                .unwrap();
            p.page_mut(context)
                .unwrap()
                .arrows
                .iter_mut()
                .find(|e| e.id == extra)
                .unwrap()
                .tunnel[0] = 3;
        }
        p
    }
}

// Some older models reference a sibling that was deleted in Ramus.
// A schema-4 directory writes that predecessor as -1. Keep all chains,
// even when two of them begin at the same predecessor, in stable ID order.
pub(crate) fn sibling_order(rows: impl IntoIterator<Item = (Id, Id)>) -> Vec<Id> {
    let mut list = rows.into_iter().collect::<BTreeMap<_, _>>();
    let mut next = BTreeMap::<Id, Vec<Id>>::new();
    let mut roots = vec![];
    for (&id, &prev) in &list {
        if prev <= 0 || !list.contains_key(&prev) || prev == id {
            roots.push(id);
        } else {
            next.entry(prev).or_default().push(id);
        }
    }
    roots.reverse();
    let mut ordered = Vec::with_capacity(list.len());
    while let Some(id) = roots.pop().or_else(|| list.keys().next().copied()) {
        if list.remove(&id).is_some() {
            ordered.push(id);
            if let Some(children) = next.remove(&id) {
                roots.extend(children.into_iter().rev());
            }
        }
    }
    ordered
}

impl Database {
    pub(crate) fn levels(&self, qualifier: Id) -> BTreeMap<Id, Vec<(Id, Id)>> {
        let items = self
            .items(qualifier)
            .into_iter()
            .map(|r| r.element())
            .collect::<BTreeSet<_>>();
        let h = self.attr("HierarchicalAttribute");
        let mut levels = BTreeMap::<Id, Vec<_>>::new();
        for &id in &items {
            let r = self.value("hierarchicals", id, h);
            let parent = r
                .map(|r| r.id("PARENT_ELEMENT_ID"))
                .filter(|&p| p != id && items.contains(&p))
                .unwrap_or(-1);
            let previous = r.map_or(-1, |r| r.id("PREVIOUS_ELEMENT_ID"));
            levels.entry(parent).or_default().push((id, previous));
        }
        levels
    }

    pub fn children(&self, qualifier: Id, parent: Id) -> Vec<Id> {
        self.levels(qualifier)
            .remove(&parent)
            .map(sibling_order)
            .unwrap_or_default()
    }
}
