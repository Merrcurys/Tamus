//! Location history is independent of undo and never restores document data.
use super::*;
use std::collections::VecDeque;

#[derive(Clone, Debug)]
enum Location {
    Diagram {
        page: Id,
        selection: Vec<Selection>,
        camera: canvas::Camera,
    },
    Table {
        q: Id,
        item: Id,
        nested: Option<(Id, Id)>,
        filter: catalog::TableFilter,
        card: Option<catalog::RecordPlace>,
    },
    Matrix(Id),
    Report(Id),
    Chart(Id),
    Navigator(navigator::Place),
    Panel(View),
}
#[derive(Default)]
pub(super) struct History {
    back: VecDeque<Location>,
    forward: VecDeque<Location>,
    restoring: bool,
}
impl History {
    fn stack(&mut self, forward: bool) -> &mut VecDeque<Location> {
        if forward {
            &mut self.forward
        } else {
            &mut self.back
        }
    }
    fn push(&mut self, forward: bool, place: Location) {
        let stack = self.stack(forward);
        if stack.len() >= 100 {
            stack.pop_front();
        }
        stack.push_back(place);
    }
    pub fn can(&self, forward: bool) -> bool {
        if forward {
            !self.forward.is_empty()
        } else {
            !self.back.is_empty()
        }
    }
}
impl Editor {
    fn location(&self) -> Location {
        match self.view {
            View::Diagram => Location::Diagram {
                page: self.doc.page_id(),
                selection: self.doc.selection().to_vec(),
                camera: self.canvas.camera(),
            },
            View::Catalog => Location::Table {
                q: self.catalog.q,
                item: self.catalog.item,
                nested: self.catalog.nested,
                filter: self.catalog.table_filter(),
                card: self.catalog.record_place(),
            },
            View::Matrix => Location::Matrix(self.catalog.projection),
            View::Reports => Location::Report(self.report.id),
            View::Charts => Location::Chart(self.charts.id),
            View::Navigator => Location::Navigator(self.map.place),
            view => Location::Panel(view),
        }
    }
    /// After receiving a newer snapshot of the same project, only revisit
    /// objects that survived it. Never revive deleted selections or drafts.
    pub(super) fn keep_location(&mut self, update: impl FnOnce(&mut Self)) {
        let location = self.location();
        let tabs = std::mem::take(&mut self.tabs);
        let before = self.visited.restoring;
        self.visited.restoring = true;
        update(self);
        self.tabs = tabs;
        if !matches!(location, Location::Panel(View::Versions | View::Home)) {
            self.visit(location);
        }
        self.visited.restoring = before;
    }

    pub(super) fn remember_location(&mut self) {
        if self.view != View::Home && !self.visited.restoring {
            self.visited.push(false, self.location());
            self.visited.forward.clear();
        }
    }
    fn visit(&mut self, location: Location) -> bool {
        let db = &self.project().db;
        match location {
            Location::Diagram {
                page,
                mut selection,
                camera,
            } => {
                let Some(sheet) = self.project().page(page) else {
                    return false;
                };
                selection.retain(|entry| match entry {
                    Selection::Block(id) => sheet.block(*id).is_some(),
                    Selection::Arrow(id) => sheet.arrow(*id).is_some(),
                    Selection::Note(i) => *i < sheet.notes.len(),
                });
                if !self.show_sheet(page, false) {
                    return false;
                }
                self.doc.select_many(selection);
                self.canvas.restore(camera);
            }
            Location::Table {
                q,
                item,
                nested,
                filter,
                card,
            } => {
                if q >= 0
                    && !catalog::groups(self.project())
                        .iter()
                        .any(|(id, _)| *id == q)
                {
                    return false;
                }
                let nested =
                    nested.filter(|&(id, a)| db.element(id).is_some() && db.table_group(a) >= 0);
                let exists = db.element(item).is_some_and(|r| r.qualifier() == q);
                self.switch(View::Catalog);
                self.select_data_source(q);
                self.catalog.nested = nested;
                self.catalog.restore_filter(filter);
                if exists {
                    self.catalog.restore_record(card);
                    self.catalog.item = item;
                    self.catalog.reveal_item = true;
                }
            }
            Location::Matrix(a) => {
                if a > 0 && !self.projections().iter().any(|(id, _)| *id == a) {
                    return false;
                }
                self.switch(View::Matrix);
                if a > 0 {
                    self.select_data_source(a);
                }
            }
            Location::Chart(id) => {
                if id > 0 && !db.charts().iter().any(|e| e.id == id) {
                    return false;
                }
                self.switch(View::Charts);
                if id > 0 && self.charts.id != id {
                    self.charts.select(id);
                }
            }
            Location::Report(id) => {
                if id > 0 && !db.reports().iter().any(|e| e.id == id) {
                    return false;
                }
                self.switch(View::Reports);
                if id > 0 && self.report.id != id {
                    self.report.preview(id);
                }
            }
            Location::Navigator(place) => return self.restore_map(place),
            Location::Panel(view) => self.switch(view),
        }
        true
    }
    pub(super) fn navigate_history(&mut self, forward: bool) {
        if self.view == View::Home {
            return;
        }
        let current = self.location();
        self.visited.restoring = true;
        while let Some(location) = self.visited.stack(forward).pop_back() {
            if self.visit(location) {
                self.visited.push(!forward, current);
                break;
            }
        }
        self.visited.restoring = false;
    }

    pub(super) fn nav_buttons(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 1.;
            for (forward, label) in [(false, "Назад  ·  Alt+←"), (true, "Вперёд  ·  Alt+→")]
            {
                let enabled = self.visited.can(forward);
                let (r, hit) = ui.allocate_exact_size(Vec2::splat(27.), egui::Sense::click());
                hit.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label)
                });
                let fg = if !enabled {
                    tone([180, 193, 210], [73, 92, 116])
                } else if hit.hovered() || hit.has_focus() {
                    ui.painter().rect_filled(r, 5., palette().select);
                    palette().accent
                } else {
                    palette().ink
                };
                let c = r.center();
                let dx = if forward { 6.5 } else { -6.5 };
                let pen = Stroke::new(1.7_f32, fg);
                let head = c + vec2(dx, 0.);
                ui.painter().line_segment([c - vec2(dx, 0.), head], pen);
                ui.painter().line(
                    vec![c + vec2(-dx * 0.05, -5.7), head, c + vec2(-dx * 0.05, 5.7)],
                    pen,
                );
                if hit.on_hover_text(label).clicked() && enabled {
                    self.navigate_history(forward);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opening_a_match_in_a_tab_records_exactly_one_location() {
        let mut editor = Editor::new(Preferences::default());
        editor.request(Request::Demo);
        let root = editor.doc.page().unwrap();
        let initial = root.id;
        let child = root.blocks[0].id;
        let hit = editor.project().page(child).unwrap().blocks[0].id;
        editor.go_tab(child, Some(Selection::Block(hit)), true);
        assert_eq!(editor.doc.selected(), Some(Selection::Block(hit)));
        editor.navigate_history(false);
        assert_eq!(editor.doc.page_id(), initial);
        assert!(!editor.visited.can(false));
        editor.navigate_history(true);
        assert_eq!(editor.doc.selected(), Some(Selection::Block(hit)));
    }
    #[test]
    fn history_retains_zoom_selection_and_independent_undo() {
        let mut editor = Editor::new(Preferences::default());
        editor.request(Request::Demo);
        let page = editor.doc.page().unwrap();
        let root = page.id;
        let child = page.blocks[0].id;
        editor.doc.select(Some(Selection::Block(child)));
        editor.canvas.zoom(2.5);
        let original = editor.doc.revision();
        assert!(editor.show_sheet(child, true));
        editor.edit_page("Черновик", |d| d.status = 1);
        editor.switch(View::Reports);
        editor.navigate_history(false);
        assert_eq!(editor.view, View::Diagram);
        assert_eq!(editor.doc.page_id(), child);
        editor.navigate_history(false);
        assert_eq!(editor.doc.page_id(), root);
        assert_eq!(editor.doc.selected(), Some(Selection::Block(child)));
        assert_eq!(editor.canvas.scale, 2.5);
        editor.navigate_history(true);
        assert_eq!(editor.doc.page_id(), child);
        assert_eq!(editor.doc.page().unwrap().status, 1);
        assert!(editor.doc.undo());
        assert_eq!(editor.doc.revision(), original);
        editor.request(Request::Home);
        editor.request(Request::Demo);
        assert!(!editor.visited.can(false) && !editor.visited.can(true));
    }
}
