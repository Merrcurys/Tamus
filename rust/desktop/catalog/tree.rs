//! Per-document view state. Hiding columns and folding branches are local
//! operations and never rewrite the shared order of a classifier.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use tamus::{Database, Row};

type Items = Arc<Vec<(Id, usize)>>;

#[derive(Default)]
pub(super) struct Tree {
    closed: BTreeSet<Id>,
    columns: BTreeMap<Id, BTreeSet<Id>>,
    shown: Option<(Items, Items)>,
}

fn branch(rows: &[(Id, usize)], i: usize) -> bool {
    rows.get(i + 1).is_some_and(|&(_, depth)| depth > rows[i].1)
}

impl Tree {
    pub(super) fn columns<'a>(&self, q: Id, all: &[&'a Row]) -> Vec<&'a Row> {
        let hidden = self.columns.get(&q);
        all.iter()
            .enumerate()
            .filter(|(i, c)| *i == 0 || !hidden.is_some_and(|s| s.contains(&c.attr())))
            .map(|(_, c)| *c)
            .collect()
    }
    fn toggle(&mut self, id: Id) {
        if !self.closed.remove(&id) {
            self.closed.insert(id);
        }
        self.shown = None;
    }
    fn close_all(&mut self, rows: &[(Id, usize)], item: &mut Id) {
        let mut root = None;
        for (i, &(id, depth)) in rows.iter().enumerate() {
            if depth == 0 {
                root = Some(id);
            }
            if id == *item
                && let Some(id) = root
            {
                *item = id;
            }
            if branch(rows, i) {
                self.closed.insert(id);
            }
        }
        self.shown = None;
    }
    fn open_path(&mut self, rows: &[(Id, usize)], id: Id) {
        if self.closed.is_empty() {
            return;
        }
        let Some(i) = rows.iter().position(|v| v.0 == id) else {
            return;
        };
        let mut depth = rows[i].1;
        for &(parent, level) in rows[..i].iter().rev() {
            if depth == 0 {
                break;
            }
            if level < depth {
                if self.closed.remove(&parent) {
                    self.shown = None;
                }
                depth = level;
            }
        }
    }
    pub(super) fn visible(&mut self, rows: Items, search: bool, reveal: Option<Id>) -> Items {
        // A text match may be a descendant of a folded parent. Keep the
        // folds intact until the filter is cleared or the user navigates.
        if search {
            return rows;
        }
        if let Some(id) = reveal {
            self.open_path(&rows, id);
        }
        if self.closed.is_empty() {
            return rows;
        }
        if let Some((source, shown)) = &self.shown
            && Arc::ptr_eq(source, &rows)
        {
            return shown.clone();
        }
        let mut out = Vec::new();
        let mut hidden_at = None;
        for (i, &(id, depth)) in rows.iter().enumerate() {
            if hidden_at.is_some_and(|n| depth > n) {
                continue;
            }
            // The final child may have moved or been deleted since the fold.
            if !branch(&rows, i) {
                self.closed.remove(&id);
            }
            hidden_at = self.closed.contains(&id).then_some(depth);
            out.push((id, depth));
        }
        let visible = Arc::new(out);
        self.shown = Some((rows, visible.clone()));
        visible
    }

    fn key(&mut self, key: Key, rows: &[(Id, usize)], item: Id, searching: bool) -> Option<Id> {
        let last = rows.len().checked_sub(1)?;
        let current = rows.iter().position(|r| r.0 == item);
        let index = current.unwrap_or(0);
        let (id, depth) = rows[index];
        let next = match key {
            Key::Home => 0,
            Key::End => last,
            Key::ArrowUp => index.saturating_sub(1),
            Key::ArrowDown => current.map_or(0, |i| (i + 1).min(last)),
            Key::ArrowLeft if !searching => {
                if let Some(i) = current
                    && !self.closed.contains(&id)
                    && branch(rows, i)
                {
                    self.toggle(id);
                    i
                } else {
                    rows[..index]
                        .iter()
                        .rposition(|r| r.1 < depth)
                        .unwrap_or(index)
                }
            }
            Key::ArrowRight if !searching => {
                if self.closed.contains(&id) {
                    self.toggle(id);
                    index
                } else if branch(rows, index) {
                    index + 1
                } else {
                    index
                }
            }
            _ => return None,
        };
        Some(rows[next].0)
    }
}

impl Editor {
    /// A column order belongs to the table. Shared attribute definitions and
    /// the visibility preferences for other tables remain untouched.
    pub(super) fn sort_fields(&mut self, q: Id) {
        let db = &self.project().db;
        let name = db.qualifier(q).map_or(-1, |r| r.id("ATTRIBUTE_FOR_NAME"));
        let mut cols = db.columns(q);
        let before = cols.iter().map(|r| r.attr()).collect::<Vec<_>>();
        cols.sort_by_cached_key(|r| {
            (
                r.attr() != name,
                tamus::catalog::name_key(r.get("ATTRIBUTE_NAME")),
            )
        });
        let order = cols.iter().map(|r| r.attr()).collect::<Vec<_>>();
        if order != before {
            self.edit("Столбцы по алфавиту", |p| {
                p.db.set_column_order(q, &order)
            });
        }
    }
}

impl CatalogUi {
    pub(super) fn active_item(&self, db: &Database) -> Id {
        // Preserve the selection when searching but never act on an invisible row.
        if !self.review.accepts(self.item)
            || self.nested.is_none() && !self.grouping.accepts(self.q, self.item)
        {
            return -1;
        }
        let filter = self.filter.trim();
        if self.item < 0 || filter.is_empty() {
            return self.item;
        }
        let cols = self.tree.columns(self.q, &db.columns(self.q));
        if table::Rows::matches(db, &cols, self.item, &filter.to_lowercase()) {
            self.item
        } else {
            -1
        }
    }

    pub(super) fn view_menu(&mut self, ui: &mut Ui, db: &Database, q: Id) -> (bool, bool) {
        let mut open = false;
        let mut sort = false;
        let columns = db.columns(q);
        let mut reset = false;
        ui.menu_button("Вид таблицы", |ui| {
            if self.nested.is_none() {
                if ui
                    .button("Иерархия по полям…")
                    .on_hover_text("Сгруппировать записи по значениям одного или нескольких полей")
                    .clicked()
                {
                    open = true;
                    ui.close();
                }
                ui.separator();
                if self.grouping.active(q) {
                    if ui.button("Свернуть группы").clicked() {
                        self.grouping.fold(q, true);
                        self.item = -1;
                        ui.close();
                    }
                    if ui.button("Развернуть группы").clicked() {
                        self.grouping.fold(q, false);
                        ui.close();
                    }
                } else {
                    if ui.button("Свернуть дерево").clicked() {
                        self.tree.close_all(&db.item_tree(q), &mut self.item);
                        self.filter.clear();
                        self.review = Default::default();
                        self.reveal_item = true;
                        ui.close();
                    }
                    if ui.button("Развернуть дерево").clicked() {
                        self.review = Default::default();
                        self.filter.clear();
                        for (id, _) in db.item_tree(q) {
                            self.tree.closed.remove(&id);
                        }
                        self.tree.shown = None;
                        self.reveal_item = true;
                        ui.close();
                    }
                }
                ui.separator();
            }
            if ui.add_enabled(columns.len()>1,egui::Button::new("Столбцы по алфавиту"))
                .on_hover_text("Сохранить порядок всех полей в проекте. Поле названия останется первым. Изменение можно отменить.")
                .clicked(){
                sort=true;
                ui.close();
            }
            ui.label(subtle("Видимые столбцы"));
            let hidden = self.tree.columns.entry(q).or_default();
            ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                for (i, &attr) in columns.iter().enumerate() {
                    let mut visible = i == 0 || !hidden.contains(&attr.attr());
                    if ui
                        .add_enabled(
                            i > 0,
                            egui::Checkbox::new(&mut visible, attr.get("ATTRIBUTE_NAME")),
                        )
                        .changed()
                    {
                        if visible {
                            hidden.remove(&attr.attr());
                        } else {
                            hidden.insert(attr.attr());
                        }
                        reset = true;
                    }
                }
            });
            if ui
                .add_enabled(
                    !hidden.is_empty(),
                    egui::Button::new("Показать все столбцы"),
                )
                .clicked()
            {
                hidden.clear();
                reset = true;
            }
        });
        if let Some(hidden) = self.tree.columns.get(&q) {
            let count = columns
                .iter()
                .skip(1)
                .filter(|col| hidden.contains(&col.attr()))
                .count();
            if count > 0
                && ui
                    .small_button(format!("Вернуть столбцы · {count}"))
                    .on_hover_text("Показать все скрытые столбцы в этом классификаторе")
                    .clicked()
            {
                self.tree.columns.remove(&q);
                self.reveal_item = true;
                reset = true;
            }
        }
        if reset {
            self.rows = None;
        }
        (open, sort)
    }

    pub(super) fn filtered(
        &mut self,
        db: &Database,
        revision: u64,
        q: Id,
        columns: &[&Row],
    ) -> Items {
        let rows = table::Rows::get(
            &mut self.rows,
            db,
            revision,
            q,
            self.nested,
            &self.filter,
            columns,
        );
        if self.nested.is_some() {
            return rows;
        }
        let rows = if self.review.enabled() {
            self.review.visible(rows)
        } else {
            rows
        };
        if let Some(ordered) = self.grouping.visible(
            db,
            revision,
            q,
            &rows,
            self.reveal_item.then_some(self.item),
        ) {
            return ordered;
        }
        if self.review.enabled() {
            return rows;
        }
        self.tree.visible(
            rows,
            !self.filter.trim().is_empty(),
            self.reveal_item.then_some(self.item),
        )
    }

    // The branch control has a separate click target. Opening a branch
    // must not open the editor for the first attribute in the same row.
    pub(super) fn name_cell(
        &mut self,
        ui: &mut Ui,
        db: &Database,
        (rows, index): (&[(Id, usize)], usize),
        label: &str,
        width: f32,
        colors: Option<(Color, Color)>,
    ) -> bool {
        let (id, depth) = rows[index];
        let closed = !self.grouping.active(self.q) && self.tree.closed.contains(&id);
        let can_fold = !self.grouping.active(self.q)
            && !self.review.enabled()
            && self.filter.trim().is_empty()
            && (closed || branch(rows, index));
        let active = id == self.item;
        let icon = self.icons.texture(ui.ctx(), db, id, closed);
        let extra = if icon.is_some() { 20. } else { 0. };
        let space = depth.min(12) as f32 * 12. + 24. + extra;
        let (r, hit) = ui.allocate_exact_size(
            vec2(space, 30.),
            if can_fold {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        );
        let painter = ui.painter();
        painter.rect_filled(
            r,
            0.,
            if let Some((fill, _)) = colors {
                fill
            } else if active {
                palette().select
            } else {
                palette().paper
            },
        );
        let stroke = Stroke::new(1_f32, palette().line);
        painter.line_segment([r.left_bottom(), r.right_bottom()], stroke);
        for n in 0..depth.min(12) {
            let x = r.left() + 12. + 12. * n as f32;
            painter.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], stroke);
        }
        if let Some(texture) = icon {
            painter.image(
                texture,
                egui::Rect::from_center_size(r.right_center() - vec2(9., 0.), vec2(16., 16.)),
                egui::Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color::WHITE,
            );
        }
        let c = r.right_center() - vec2(11. + extra, 0.);
        if can_fold {
            hit.widget_info(|| {
                let action = if closed {
                    "Развернуть"
                } else {
                    "Свернуть"
                };
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    hit.enabled(),
                    format!("{action} · {label}"),
                )
            });
            let fold = disclosure(&hit, !closed);
            if hit.hovered() {
                painter.circle_filled(c, 10., palette().select);
            }
            let v = if closed {
                [vec2(-2., -4.), vec2(2., 0.), vec2(-2., 4.)]
            } else {
                [vec2(-4., -2.), vec2(0., 2.), vec2(4., -2.)]
            };
            let pen = Stroke::new(
                1.7_f32,
                if active || hit.hovered() {
                    palette().accent
                } else {
                    palette().muted
                },
            );
            painter.line_segment([c + v[0], c + v[1]], pen);
            painter.line_segment([c + v[1], c + v[2]], pen);
            if fold
                || hit
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(if closed {
                        "Развернуть ветку"
                    } else {
                        "Свернуть ветку"
                    })
                    .clicked()
            {
                self.tree.toggle(id);
                self.item = id;
            }
        } else if icon.is_none() {
            painter.circle_filled(c, 2., palette().muted);
        }
        shaded_cell(ui, label, width - space, 0, active, false, colors).clicked()
    }
}

impl Editor {
    pub(in crate::desktop) fn catalog_keys(&mut self, ctx: &Context) {
        if self.catalog.nested.is_some() {
            return;
        }
        let key = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key {
                    key:
                        key @ (Key::F2
                        | Key::F3
                        | Key::Insert
                        | Key::Escape
                        | Key::PageUp
                        | Key::PageDown
                        | Key::Enter
                        | Key::Home
                        | Key::End
                        | Key::ArrowUp
                        | Key::ArrowDown
                        | Key::ArrowRight
                        | Key::ArrowLeft),
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.is_none() => Some(*key),
                _ => None,
            })
        });
        let Some(key) = key else { return };
        let q = self.catalog.q;
        self.catalog
            .review
            .update(self.doc.project(), self.doc.revision(), q);
        let db = &self.doc.project().db;
        let cols = self.catalog.tree.columns(q, &db.columns(q));
        let rows = self.catalog.filtered(db, self.doc.revision(), q, &cols);
        let id = self.catalog.item;
        if self.catalog.card.is_some() || key == Key::F3 {
            self.card_key(key, &rows);
            return;
        }
        if key == Key::Insert {
            if rows.iter().any(|r| r.0 == id)
                && self.project().catalogs().iter().any(|c| c.qualifier() == q)
                && !db.is_catalog_group(q)
            {
                self.item_form(db.parent(id), Some(ItemPosition::Before(id)));
            }
            return;
        }
        if matches!(key, Key::F2 | Key::Enter) {
            if let Some(attr) = cols.first()
                && rows.iter().any(|r| r.0 == id)
            {
                self.edit_cell(id, attr.attr());
            }
        } else if let Some(item) = self.catalog.tree.key(
            key,
            &rows,
            id,
            self.catalog.grouping.active(q)
                || self.catalog.review.enabled()
                || !self.catalog.filter.trim().is_empty(),
        ) {
            self.catalog.item = item;
            self.catalog.reveal_item = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, RawInput};
    use tamus::editing::Session;
    #[test]
    fn sorting_fields_keeps_titles_first_and_does_not_change_other_tables() {
        let mut p = Project::demo();
        let q = p.add_catalog("Каталог").unwrap();
        let q2 = p.add_catalog("Другой").unwrap();
        let name = p.db.qualifier(q).unwrap().id("ATTRIBUTE_FOR_NAME");
        let fields = [
            "Январь",
            "ёлка",
            "Слово",
            "Еда",
            "10 записей",
            "2 записи",
            "999999999999999999999999 раз",
            "Автомобиль",
        ];
        let ids = fields.map(|s| p.add_column(q, s, "Text", -1).unwrap());
        for a in ids[..3].iter().copied() {
            p.db.attach_column(q2, a).unwrap();
        }
        let order = |p: &Project, q| {
            p.db.columns(q)
                .into_iter()
                .map(|r| r.attr())
                .collect::<Vec<_>>()
        };
        let other = order(&p, q2);
        let before = p.rsf().unwrap();
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(p, true);
        app.catalog.tree.columns.insert(q, BTreeSet::from([ids[3]]));
        app.sort_fields(q);
        let expected = [
            name, ids[5], ids[4], ids[6], ids[7], ids[3], ids[1], ids[2], ids[0],
        ];
        assert_eq!(order(app.project(), q), expected);
        assert!(app.catalog.tree.columns[&q].contains(&ids[3]));
        let loaded = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
        assert_eq!(order(&loaded, q), expected);
        assert_eq!(order(&loaded, q2), other);
        let revision = app.doc.revision();
        app.sort_fields(q);
        assert_eq!(app.doc.revision(), revision);
        assert!(app.doc.undo());
        assert_eq!(app.project().rsf().unwrap(), before);
        assert!(!app.doc.dirty());
    }
    #[test]
    fn folds_are_individual_across_classifiers_and_reveal_only_the_required_path() {
        let a = Arc::new(vec![(1, 0), (2, 1), (3, 2), (4, 1), (5, 0), (6, 1)]);
        let b = Arc::new(vec![(7, 0), (8, 1)]);
        let mut tree = Tree::default();
        let mut item = 3;
        tree.close_all(&a, &mut item);
        assert_eq!(item, 1);
        assert_eq!(*tree.visible(a.clone(), false, None), [(1, 0), (5, 0)]);
        assert_eq!(*tree.visible(a.clone(), true, None), *a);
        assert_eq!(*tree.visible(b.clone(), false, None), *b);
        tree.toggle(7);
        let rows = tree.visible(a.clone(), false, Some(3));
        assert_eq!(*rows, [(1, 0), (2, 1), (3, 2), (4, 1), (5, 0)]);
        assert!(Arc::ptr_eq(&rows, &tree.visible(a.clone(), false, None)));
        assert_eq!(*tree.visible(b, false, None), [(7, 0)]);
        tree.toggle(1);
        let new = Arc::new(vec![(1, 0), (5, 0), (6, 1), (10, 0)]);
        assert_eq!(*tree.visible(new, false, None), [(1, 0), (5, 0), (10, 0)]);
        assert!(!tree.closed.contains(&1));
    }
    #[test]
    fn keyboard_explores_catalog_tree_and_opens_the_visible_name_without_an_edit() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut p = Project::demo();
        let q = p.add_catalog("Регионы").unwrap();
        let root = p.add_item(q, -1, "Урал").unwrap();
        let city = p.add_item(q, root, "Пермь").unwrap();
        let last = p.add_item(q, -1, "Сибирь").unwrap();
        let hidden = p.add_column(q, "Округ", "Text", -1).unwrap();
        p.db.set_cell(city, hidden, "Приволжский").unwrap();
        let before = p.db.columns(q).iter().map(|r| r.attr()).collect::<Vec<_>>();
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(p, true);
        app.switch(View::Catalog);
        app.select_data_source(q);
        let press = |app: &mut Editor, key| {
            for pressed in [true, false] {
                let evt = Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                };
                let data = RawInput {
                    focused: true,
                    screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(1280., 760.))),
                    events: vec![evt],
                    ..Default::default()
                };
                let _ = ctx.run(data, |ctx| app.frame(ctx));
            }
        };
        for (key, want) in [
            (Key::Home, root),
            (Key::ArrowLeft, root),
            (Key::ArrowDown, last),
            (Key::ArrowUp, root),
            (Key::ArrowRight, root),
            (Key::ArrowRight, city),
            (Key::ArrowLeft, root),
            (Key::End, last),
        ] {
            press(&mut app, key);
            assert_eq!(app.catalog.item, want, "{key:?}");
        }
        app.catalog.tree.columns.insert(q, BTreeSet::from([hidden]));
        app.catalog.filter = "приволж".into();
        let db = &app.doc.project().db;
        app.catalog.item = city;
        assert_eq!(app.catalog.active_item(db), -1);
        let cols = app.catalog.tree.columns(q, &db.columns(q));
        assert_eq!(cols.len(), 1);
        assert!(
            app.catalog
                .filtered(db, app.doc.revision(), q, &cols)
                .is_empty()
        );
        app.catalog.rows = None;
        app.catalog.tree.columns.remove(&q);
        assert_eq!(app.catalog.active_item(db), city);
        assert_eq!(
            *app.catalog
                .filtered(db, app.doc.revision(), q, &db.columns(q)),
            [(city, 1)]
        );
        assert_eq!(
            before,
            db.columns(q).iter().map(|r| r.attr()).collect::<Vec<_>>()
        );
        press(&mut app, Key::Home);
        press(&mut app, Key::F2);
        assert!(
            matches!(app.dialog,Some(Dialog::Data(Form::Cell{id,a,..})) if id==city && a==before[0])
        );
        assert!(!app.doc.dirty() && app.doc.can_undo().is_none());
    }
}
