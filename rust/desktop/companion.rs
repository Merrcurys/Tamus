//! Ramus opens the qualifier tools and UndoRedoPlugin on the same engine.
//! This additional viewport only owns table UI state. There is one Session,
//! file binding, journal, clipboard and recovery owner for the whole project.
use super::*;
use egui::{Frame, ViewportBuilder, ViewportCommand, ViewportId};
use std::mem::{swap, take};

const LIMIT: usize = 6;
#[derive(Default)]
pub(super) struct Windows {
    next: u64,
    panes: Vec<Pane>,
    pub(super) nested: bool,
    pub(super) closing: bool,
}
struct Pane {
    id: ViewportId,
    index: u64,
    catalog: catalog::CatalogUi,
    view: View,
    dialog: Option<Dialog>,
    filter: String,
    status: Option<(String, Instant)>,
    visited: navigation::History,
    ordered: input::OrderedInput,
    revision: Option<u64>,
    side: bool,
    title: String,
}
impl Windows {
    pub(super) fn clear(&mut self) {
        self.panes.clear();
    }
    pub(super) fn busy(&self) -> Option<ViewportId> {
        self.panes.iter().find(|p| p.dialog.is_some()).map(|p| p.id)
    }
}
impl Pane {
    fn new(index: u64, from: &Editor) -> Self {
        let mut catalog = catalog::CatalogUi::default();
        catalog.q = from.catalog.q;
        catalog.item = from.catalog.item;
        catalog.projection = from.catalog.projection;
        Self {
            id: ViewportId::from_hash_of(("independent-list", index)),
            index,
            view: if from.view == View::Matrix {
                View::Matrix
            } else {
                View::Catalog
            },
            catalog,
            dialog: None,
            filter: String::new(),
            status: None,
            visited: Default::default(),
            ordered: Default::default(),
            revision: None,
            side: true,
            title: String::new(),
        }
    }
    fn exchange(&mut self, editor: &mut Editor) {
        swap(&mut self.view, &mut editor.view);
        swap(&mut self.catalog, &mut editor.catalog);
        swap(&mut self.dialog, &mut editor.dialog);
        swap(&mut self.filter, &mut editor.tree_filter);
        swap(&mut self.status, &mut editor.status);
        swap(&mut self.visited, &mut editor.visited);
        swap(&mut self.ordered, &mut editor.ordered);
        swap(&mut self.title, &mut editor.title);
    }
    fn with_editor<T>(
        &mut self,
        editor: &mut Editor,
        draw: impl FnOnce(&mut Self, &mut Editor) -> T,
    ) -> T {
        let revision = editor.doc.revision();
        let compact = editor.compact;
        let old_page = editor.doc.page_id();
        self.exchange(editor);
        editor.windows.nested = true;
        editor.windows.closing = false;
        if self.revision != Some(revision) {
            if let Err(e) = editor.doc.materialize() {
                editor.notify(format!("{e:#}"));
            }
            editor.sync_catalog();
            self.revision = Some(revision);
        }
        let result = draw(self, editor);
        let destination = editor.view;
        let redirect = !matches!(destination, View::Catalog | View::Matrix);
        if redirect {
            editor.view = View::Catalog;
        }
        editor.windows.nested = false;
        editor.windows.closing = false;
        self.exchange(editor);
        editor.compact = compact;
        if redirect {
            editor.view = destination;
        }
        if old_page != editor.doc.page_id() {
            editor.canvas.fit();
        }
        if editor.doc.revision() != revision {
            editor.doc.end_group();
            editor.canvas.stop();
            if editor.doc.page().is_none() && editor.view == View::Diagram {
                editor.view = View::Catalog;
            }
            if matches!(editor.view, View::Catalog | View::Matrix) {
                editor.sync_catalog();
            }
        }
        result
    }
    fn keys(&mut self, e: &mut Editor, ctx: &Context) {
        if !ctx.input(|i| i.focused) {
            return;
        }
        let mut raw = egui::RawInput {
            events: ctx.input_mut(|i| take(&mut i.events)),
            ..Default::default()
        };
        e.ordered.prepare(ctx, &mut raw);
        ctx.input_mut(|i| i.events = raw.events);
        // Keep pasted text, submit, and later shortcuts on distinct frames
        // inside the cell dialog as well as over the table.
        if e.dialog.is_some() {
            return;
        }
        let shortcut = |key| {
            ctx.input(|i| {
                i.events.iter().find_map(|event| match event {
                    egui::Event::Key {
                        key: k,
                        pressed: true,
                        modifiers,
                        ..
                    } if *k == key && modifiers.command => Some(*modifiers),
                    _ => None,
                })
            })
        };
        if shortcut(Key::W).is_some() {
            e.windows.closing = true;
            return;
        }
        if shortcut(Key::F).is_some() && e.handle_card_find() {
            return;
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        if let Some(m) = shortcut(Key::Z) {
            e.history(m.shift);
        } else if shortcut(Key::Y).is_some() {
            e.history(true);
        } else if shortcut(Key::S).is_some() {
            e.save(false);
        } else if e.view == View::Matrix {
            e.matrix_keys(ctx);
        } else {
            e.catalog_keys(ctx);
        }
    }
    fn contents(&mut self, e: &mut Editor, ctx: &Context) -> bool {
        e.compact = ctx.screen_rect().width() < 990.;
        if ctx.input(|i| i.viewport().close_requested()) {
            if e.dialog.as_mut().is_some_and(Dialog::guard_draft) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                return true;
            }
            return false;
        }
        self.keys(e, ctx);
        if e.custom_frame {
            e.window_bar(ctx);
        }
        let frame = Frame::NONE.fill(palette().paper).inner_margin(10);
        egui::TopBottomPanel::top(egui::Id::new(("tables-header", self.index)))
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.selectable_label(self.side, "Список").clicked() {
                        self.side = !self.side;
                    }
                    ui.separator();
                    for (v, title) in [(View::Catalog, "Классификаторы"), (View::Matrix, "Матрицы")]
                    {
                        if ui.selectable_label(e.view == v, title).clicked() && e.view != v {
                            e.view = v;
                            e.tree_filter.clear();
                            e.sync_catalog();
                        }
                    }
                    ui.separator();
                    for (redo, title, enabled) in [
                        (false, "Отменить", e.doc.can_undo().is_some()),
                        (true, "Вернуть", e.doc.can_redo().is_some()),
                    ] {
                        if ui.add_enabled(enabled, egui::Button::new(title)).clicked() {
                            e.history(redo);
                        }
                    }
                    if ui.button("Сохранить проект").clicked() {
                        e.save(false);
                    }
                });
            });
        egui::TopBottomPanel::bottom(egui::Id::new(("tables-footer", self.index)))
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("К главному окну").clicked() {
                        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
                    }
                    let text = if let Some((text, when)) = &e.status
                        && when.elapsed().as_secs() < 5
                    {
                        text.as_str()
                    } else if e.doc.dirty() {
                        "Общий проект  ·  есть несохранённые изменения"
                    } else {
                        "Общий проект  ·  изменения сохранены"
                    };
                    ui.add(egui::Label::new(subtle(text)).truncate())
                        .on_hover_text(text);
                });
            });
        if self.side {
            egui::SidePanel::left(egui::Id::new(("tables-tree", self.index)))
                .frame(frame)
                .resizable(true)
                .default_width(195.)
                .width_range(145. ..=320.)
                .show(ctx, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut e.tree_filter)
                            .hint_text("Фильтр по дереву")
                            .desired_width(f32::INFINITY),
                    );
                    let filter = e.tree_filter.to_lowercase();
                    egui::ScrollArea::vertical()
                        .id_salt(("list-nodes", self.index, e.view as u8))
                        .auto_shrink([false, false])
                        .show(ui, |ui| e.data_tree(ui, &filter));
                });
        }
        egui::CentralPanel::default()
            .frame(frame.fill(palette().base))
            .show(ctx, |ui| {
                if e.view == View::Matrix {
                    e.matrix(ui)
                } else {
                    e.catalogue(ui)
                }
            });
        e.show_dialog(ctx);
        if e.custom_frame {
            e.window_edges(ctx);
        }
        if e.ordered.has_pending() {
            ctx.request_repaint();
        }
        !e.windows.closing
    }
}

impl Editor {
    pub(super) fn open_table_window(&mut self) {
        if self.view == View::Home
            || self.windows.nested
            || self.dialog.is_some()
            || self.windows.busy().is_some()
        {
            return;
        }
        if self.windows.panes.len() >= LIMIT {
            self.notify(format!(
                "Открыто окон данных · {LIMIT}. Закройте одно из них."
            ));
            return;
        }
        self.windows.next += 1;
        let pane = Pane::new(self.windows.next, self);
        self.windows.panes.push(pane);
        self.doc.end_group();
    }
    pub(super) fn other_windows(&mut self, ctx: &Context) {
        if self.view == View::Home || self.quitting {
            self.windows.clear();
            return;
        }
        let mut panes = take(&mut self.windows.panes);
        let mut owner = panes.iter().find(|p| p.dialog.is_some()).map(|p| p.id);
        panes.retain_mut(|pane| {
            let title = format!(
                "{}{}  —  Данные {}  ·  Tamus",
                if self.doc.dirty() { "• " } else { "" },
                self.display_name(),
                pane.index
            );
            let revision = self.doc.revision();
            let builder = ViewportBuilder::default()
                .with_title(&title)
                .with_inner_size([1130., 735.])
                .with_min_inner_size([760., 520.])
                .with_decorations(!self.custom_frame);
            let locked = self.dialog.is_some() || owner.is_some_and(|id| id != pane.id);
            let mut keep = true;
            ctx.show_viewport_immediate(pane.id, builder, |sub, class| {
                if !keep {
                    return;
                }
                if class == egui::ViewportClass::Embedded {
                    // A host may not have a native multi-window renderer.
                    egui::Window::new(&title)
                        .id(egui::Id::new(("data", pane.index)))
                        .open(&mut keep)
                        .default_width(735.)
                        .enabled(!locked)
                        .show(sub, |ui| {
                            if !locked {
                                pane.with_editor(self, |_, e| {
                                    if e.view == View::Matrix {
                                        e.matrix(ui)
                                    } else {
                                        e.catalogue(ui)
                                    }
                                    e.show_dialog(sub);
                                });
                            }
                        });
                    return;
                }
                if locked {
                    if sub.input(|i| i.viewport().close_requested()) {
                        keep = false;
                        return;
                    }
                    egui::CentralPanel::default().show(sub, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.add_space(ui.available_height() * 0.4);
                            ui.heading("Сначала завершите действие в другом окне");
                            if ui.button("Перейти к нему").clicked() {
                                sub.send_viewport_cmd_to(
                                    owner.unwrap_or(ViewportId::ROOT),
                                    ViewportCommand::Focus,
                                );
                            }
                            if ui.button("Закрыть это окно").clicked() {
                                keep = false;
                            }
                        });
                    });
                    return;
                }
                pane.title = title.clone();
                keep = pane.with_editor(self, |pane, e| pane.contents(e, sub));
            });
            if keep && pane.dialog.is_some() {
                if owner != Some(pane.id) {
                    ctx.request_repaint();
                }
                owner = Some(pane.id);
            } else if owner == Some(pane.id) {
                owner = None;
                ctx.request_repaint();
            }
            if self.doc.revision() != revision || !keep {
                ctx.request_repaint();
            }
            keep
        });
        self.windows.panes = panes;
    }
    pub(super) fn window_notice(&self, ctx: &Context, owner: ViewportId) {
        crate::desktop::theme::dialog_surface(ctx, "secondary-busy".into()).show(ctx, |ui| {
            ui.heading("Правка в другом окне");
            if ui.button("Перейти к правке").clicked() {
                ctx.send_viewport_cmd_to(owner, ViewportCommand::Focus);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> (Editor, Id, Id, Id, Id) {
        let mut p = Project::demo();
        let q = p.add_catalog("Отгрузки").unwrap();
        let q2 = p.add_catalog("Станки").unwrap();
        let id = p.add_item(q, -1, "Дополнение").unwrap();
        let a = p.add_column(q, "Тариф", "Long", -1).unwrap();
        let mut e = Editor::new(Preferences::default());
        e.doc = Session::new(p, true);
        e.switch(View::Catalog);
        e.select_data_source(q);
        e.catalog.item = id;
        (e, q, q2, id, a)
    }
    #[test]
    fn second_table_window_shares_live_data_and_undo_but_keeps_its_own_selection() {
        let (mut e, q, q2, id, a) = sample();
        e.open_table_window();
        let mut second = e.windows.panes.pop().unwrap();
        e.select_data_source(q2);
        e.tree_filter = "Станки".into();
        second.with_editor(&mut e, |_, e| {
            assert_eq!(e.catalog.q, q);
            assert_eq!(e.catalog.item, id);
            assert!(e.tree_filter.is_empty());
            e.tree_filter = "Отгрузки".into();
            e.edit("Новая ставка", |p| p.set_user_cell(id, a, "17"))
                .unwrap();
        });
        assert_eq!(e.project().db.cell(id, a), "17");
        assert_eq!(e.catalog.q, q2);
        assert_eq!(e.tree_filter, "Станки");
        assert_eq!(second.filter, "Отгрузки");
        e.history(false);
        assert!(!e.doc.dirty());
        second.with_editor(&mut e, |_, e| {
            assert_eq!(e.project().db.cell(id, a), "");
            e.history(true);
        });
        assert_eq!(e.project().db.cell(id, a), "17");
        assert!(e.doc.dirty());
        drop(second);
        assert!(e.doc.dirty() && !e.quitting);
        assert_eq!(e.catalog.q, q2);
    }
    #[test]
    fn opening_table_panes_and_closing_a_project_retains_no_cross_project_state() {
        let (mut e, _, _, _, _) = sample();
        e.switch(View::Diagram);
        let id = e.doc.page_id();
        let initial = e.project().rsf().unwrap();
        for _ in 0..LIMIT + 2 {
            e.open_table_window();
        }
        assert_eq!(e.windows.panes.len(), LIMIT);
        assert_ne!(e.windows.panes[0].id, e.windows.panes[1].id);
        assert_eq!(e.doc.page_id(), id);
        assert_eq!(e.view, View::Diagram);
        assert!(!e.doc.dirty());
        assert_eq!(e.project().rsf().unwrap(), initial);
        e.request(Request::Home);
        assert!(e.windows.panes.is_empty());
        e.open_table_window();
        assert!(e.windows.panes.is_empty());
    }
    #[test]
    fn fast_paste_and_enter_in_a_secondary_dialog_belongs_to_one_window() {
        let (mut e, _, _, id, a) = sample();
        e.open_table_window();
        let mut pane = e.windows.panes.pop().unwrap();
        let ctx = Context::default();
        let mut events = vec![
            egui::Event::Paste("47".into()),
            egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        pane.with_editor(&mut e, |pane, e| {
            e.edit_cell(id, a);
            for first in [true, false] {
                let input = egui::RawInput {
                    events: take(&mut events),
                    focused: true,
                    ..Default::default()
                };
                ctx.begin_pass(input);
                pane.keys(e, &ctx);
                assert_eq!(e.ordered.has_pending(), first);
                ctx.input(|i| {
                    assert_eq!(i.events.len(), 1);
                    assert_eq!(matches!(&i.events[0], egui::Event::Paste(_)), first);
                });
                let _ = ctx.end_pass();
            }
        });
        assert!(pane.dialog.is_some());
        assert!(!e.ordered.has_pending() && e.dialog.is_none());
    }
    #[test]
    fn a_table_dialog_blocks_new_windows_without_discarding_the_draft() {
        let (mut e, _, _, id, a) = sample();
        e.open_table_window();
        let mut pane = e.windows.panes.pop().unwrap();
        pane.with_editor(&mut e, |_, e| e.edit_cell(id, a));
        assert!(e.dialog.is_none());
        let target = pane.id;
        e.windows.panes.push(pane);
        assert_eq!(e.windows.busy(), Some(target));
        e.open_table_window();
        assert_eq!(e.windows.panes.len(), 1);
        assert!(e.windows.panes[0].dialog.is_some());
        assert!(!e.doc.dirty());
    }
}
