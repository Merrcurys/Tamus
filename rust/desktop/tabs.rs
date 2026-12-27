//! Individual viewports over a single shared history and project.
use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Tabs {
    pub(super) pages: Vec<Id>,
    parked: BTreeMap<Id, (canvas::Camera, Vec<Selection>)>,
    reveal: bool,
}
impl Tabs {
    fn sync(&mut self, doc: &Session) {
        self.pages.retain(|&id| doc.project().page(id).is_some());
        self.parked.retain(|id, _| self.pages.contains(id));
        if doc.page().is_some() && !self.pages.contains(&doc.page_id()) {
            self.pages.push(doc.page_id());
            self.reveal = true;
        }
    }
}

impl Editor {
    #[cfg(feature = "screenshot")]
    pub(super) fn test_tabs(&mut self) {
        if let Some(page) = self
            .doc
            .model()
            .and_then(|m| {
                m.tree()
                    .into_iter()
                    .skip(1)
                    .find(|n| m.pages.get(&n.id).is_some_and(Page::has_content))
            })
            .map(|n| n.id)
        {
            self.show_sheet(page, true);
            if let Some(arrow) = self.doc.page().and_then(|d| d.arrows.first()) {
                self.doc.select(Some(Selection::Arrow(arrow.id)));
            }
        }
    }
    pub(super) fn show_sheet(&mut self, page: Id, keep: bool) -> bool {
        if self.project().page(page).is_none() {
            return false;
        }
        let current = self.doc.page_id();
        self.tabs.sync(&self.doc);
        if current != page {
            if self.view == View::Diagram {
                self.remember_location();
            }
            let exists = self.tabs.pages.contains(&page);
            if self.doc.page().is_some() && (keep || exists) {
                self.tabs.parked.insert(
                    current,
                    (self.canvas.camera(), self.doc.selection().to_vec()),
                );
            }
            if !exists {
                if let Some(slot) = self.tabs.pages.iter_mut().find(|p| **p == current)
                    && !keep
                {
                    *slot = page;
                    self.tabs.parked.remove(&current);
                } else {
                    self.tabs.pages.push(page);
                }
            }
            self.doc.navigate(page);
            if let Some((camera, mut selection)) = self.tabs.parked.remove(&page) {
                self.canvas.restore(camera);
                // Changes on another sheet can have deleted an object.
                if let Some(d) = self.doc.page() {
                    selection.retain(|s| s.bounds(d).is_some());
                }
                self.doc.select_many(selection);
            } else {
                self.canvas.fit();
            }
        }
        self.tabs.reveal = true;
        self.switch(View::Diagram);
        self.canvas.select_tool(Tool::Select);
        self.reveal(page);
        true
    }
    pub(super) fn open_child_tab(&mut self) {
        let Some(Selection::Block(id)) = self.doc.selected() else {
            return;
        };
        let Some(sheet) = self.doc.page() else { return };
        if !sheet.block(id).is_some_and(|b| b.process()) {
            return;
        }
        self.descend_in(id, sheet.notation, true);
    }
    /// egui handles Tab navigation before the first widget is drawn, even
    /// with Ctrl/Command held. Take only the editor chord at that point so
    /// the first toolbar control cannot capture the next drawing shortcut.
    pub(super) fn tab_shortcuts(&mut self, ctx: &Context, input: &mut egui::RawInput) {
        if self.view != View::Diagram || self.dialog.is_some() || !input.focused {
            return;
        }
        input.events.retain(|event| {
            if let egui::Event::Key {
                key: Key::Tab,
                pressed: true,
                modifiers,
                ..
            } = event
                && modifiers.command
                && !modifiers.alt
            {
                ctx.memory_mut(|m| m.stop_text_input());
                self.next_tab(modifiers.shift);
                return false;
            }
            true
        });
    }
    pub(super) fn next_tab(&mut self, back: bool) {
        self.tabs.sync(&self.doc);
        let len = self.tabs.pages.len();
        if len > 1
            && let Some(i) = self
                .tabs
                .pages
                .iter()
                .position(|&id| id == self.doc.page_id())
        {
            let j = if back { i + len - 1 } else { i + 1 };
            self.follow_tab(self.tabs.pages[j % len]);
        }
    }
    pub(super) fn close_tab(&mut self, page: Id) {
        if self.tabs.pages.len() <= 1 {
            return;
        }
        if self.canvas.pending_sheet() == Some(page) {
            self.canvas.select_tool(Tool::Select);
        }
        if page == self.doc.page_id()
            && let Some(i) = self.tabs.pages.iter().position(|&p| p == page)
        {
            let next = if i > 0 { i - 1 } else { 1 };
            self.show_sheet(self.tabs.pages[next], true);
        }
        self.tabs.pages.retain(|&p| p != page);
        self.tabs.parked.remove(&page);
    }
    pub(super) fn sheet_tabs(&mut self, ui: &mut Ui) {
        self.tabs.sync(&self.doc);
        if self.tabs.pages.len() < 2 {
            return;
        }
        let mut open = None;
        let mut close = None;
        let nodes = self
            .project()
            .models
            .iter()
            .flat_map(|m| m.tree())
            .map(|n| (n.id, n))
            .collect::<BTreeMap<_, _>>();
        let current = self.doc.page_id();
        let scroll = self.tabs.reveal;
        self.tabs.reveal = false;
        egui::Frame::NONE
            .fill(palette().paper)
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::horizontal()
                    .id_salt("diagram-tabs")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for &id in &self.tabs.pages {
                                let Some(n) = nodes.get(&id) else { continue };
                                let active = current == id;
                                let name = format!("{}   {}", n.code, n.name);
                                let fill = if active {
                                    palette().select
                                } else {
                                    palette().base
                                };
                                let color = if self.canvas.pending_sheet() == Some(id) && !active {
                                    palette().ocean
                                } else if active {
                                    palette().accent
                                } else {
                                    palette().ink
                                };
                                ui.push_id(id, |ui| {
                                    egui::Frame::NONE
                                        .fill(fill)
                                        .corner_radius(5)
                                        .inner_margin(egui::Margin::symmetric(5, 2))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 2.;
                                                let width =
                                                    (ui.available_width() - 26.).clamp(115., 197.);
                                                let (r, s) = ui.allocate_exact_size(
                                                    vec2(width, 23.),
                                                    egui::Sense::click(),
                                                );
                                                label_at(
                                                    ui,
                                                    pos2(r.left() + 6., r.center().y),
                                                    r.right() - 3.,
                                                    &name,
                                                    13.5,
                                                    active,
                                                    color,
                                                );
                                                let s = s
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .on_hover_text(&name);
                                                if s.clicked() {
                                                    open = Some(id);
                                                }
                                                if s.middle_clicked() {
                                                    close = Some(id);
                                                }
                                                if active && scroll {
                                                    s.scroll_to_me(Some(egui::Align::Center));
                                                }
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("×")
                                                                .size(17.)
                                                                .color(palette().muted),
                                                        )
                                                        .frame(false),
                                                    )
                                                    .on_hover_text("Закрыть вкладку")
                                                    .clicked()
                                                {
                                                    close = Some(id);
                                                }
                                            });
                                        });
                                });
                            }
                        });
                    });
            });
        if let Some(id) = open {
            self.follow_tab(id);
        }
        if let Some(id) = close {
            self.close_tab(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tab_viewports_do_not_fork_document_history() {
        let mut app = Editor::new(Preferences::default());
        let p = Project::demo();
        let root = p.models[0].root;
        let child = p.page(root).unwrap().blocks[0].id;
        app.doc = Session::new(p, true);
        app.go(root, Some(Selection::Block(child)));
        app.canvas.zoom(1.7);
        let previous = app.canvas.scale;
        app.open_child_tab();
        let ctx = Context::default();
        theme::install(&ctx);
        for width in [820., 1380.] {
            let shapes = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(width, 650.))),
                    focused: true,
                    ..Default::default()
                },
                |ctx| app.frame(ctx),
            );
            assert!(!shapes.shapes.is_empty());
            assert!(app.dialog.is_none());
            assert_eq!(app.tabs.pages, [root, child]);
        }
        assert!(!app.doc.dirty());
        app.edit_page("Исправление", |page| {
            page.author = "Автор".into()
        });
        app.next_tab(true);
        assert_eq!(app.doc.page_id(), root);
        assert_eq!(app.doc.selected(), Some(Selection::Block(child)));
        assert_eq!(app.canvas.scale, previous);
        app.close_tab(child);
        assert_eq!(app.tabs.pages, [root]);
        assert_eq!(app.project().page(child).unwrap().author, "Автор");
        app.history(false);
        assert_eq!(app.project().page(child).unwrap().author, "");
    }
}
