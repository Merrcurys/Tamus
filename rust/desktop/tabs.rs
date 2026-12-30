//! Groups of sheets share the same project and undo stack. A sheet has
//! one viewport. Moving a tab between groups keeps its camera and selection.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Destination {
    Here,
    New,
    Inner,
}
impl Destination {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Here => "Здесь",
            Self::New => "Новая вкладка",
            Self::Inner => "Внутренняя вкладка",
        }
    }
}

struct Group {
    pages: Vec<Id>,
    active: Id,
}
impl Group {
    fn new(id: Id) -> Self {
        Self {
            pages: vec![id],
            active: id,
        }
    }
    fn remove(&mut self, id: Id) {
        if let Some(i) = self.pages.iter().position(|&p| p == id) {
            self.pages.remove(i);
            if self.active == id && !self.pages.is_empty() {
                self.active = self.pages[i.saturating_sub(1)];
            }
        }
    }
}
#[derive(Default)]
pub(super) struct Tabs {
    groups: Vec<Group>,
    parked: BTreeMap<Id, (canvas::Camera, Vec<Selection>)>,
    reveal: bool,
}
impl Tabs {
    pub(super) fn len(&self) -> usize {
        self.groups.iter().map(|g| g.pages.len()).sum()
    }
    fn pages(&self) -> Vec<Id> {
        self.groups
            .iter()
            .flat_map(|g| g.pages.iter().copied())
            .collect()
    }
    fn find(&self, page: Id) -> Option<usize> {
        self.groups.iter().position(|g| g.pages.contains(&page))
    }
    fn sync(&mut self, doc: &Session) {
        let current = doc.page_id();
        let mut valid = BTreeSet::new();
        for group in &mut self.groups {
            group
                .pages
                .retain(|&id| doc.project().page(id).is_some() && valid.insert(id));
            if group.pages.contains(&current) {
                group.active = current;
            } else if !group.pages.contains(&group.active)
                && let Some(&next) = group.pages.first()
            {
                group.active = next;
            }
        }
        self.groups.retain(|g| !g.pages.is_empty());
        self.parked
            .retain(|id, _| valid.contains(id) && *id != current);
        if doc.page().is_some() && !valid.contains(&current) {
            self.groups.push(Group::new(current));
            self.reveal = true;
        }
    }
    fn remove(&mut self, page: Id) {
        if let Some(i) = self.find(page) {
            self.groups[i].remove(page);
            if self.groups[i].pages.is_empty() {
                self.groups.remove(i);
            }
        }
    }
    fn arrange(&mut self, current: Id, page: Id, destination: Destination) {
        let exists = self.find(page);
        if destination == Destination::Inner && self.find(current) != exists {
            self.remove(page);
        }
        if let Some(i) = self.find(page) {
            self.groups[i].active = page;
        } else if let Some(i) = self.find(current)
            && destination != Destination::New
        {
            let group = &mut self.groups[i];
            let j = group.pages.iter().position(|&id| id == current).unwrap();
            if destination == Destination::Here {
                group.pages[j] = page;
                self.parked.remove(&current);
            } else {
                group.pages.insert(j + 1, page);
            }
            group.active = page;
        } else {
            self.groups.push(Group::new(page));
        }
        self.reveal = true;
    }
    fn detach(&mut self, page: Id) {
        if let Some(i) = self.find(page)
            && self.groups[i].pages.len() > 1
        {
            self.groups[i].remove(page);
            self.groups.insert(i + 1, Group::new(page));
            self.reveal = true;
        }
    }
    fn combine(&mut self, current: Id, other: Id) {
        if let (Some(i), Some(j)) = (self.find(current), self.find(other))
            && i != j
        {
            let group = self.groups.remove(j);
            self.groups[i - usize::from(j < i)]
                .pages
                .extend(group.pages);
            self.reveal = true;
        }
    }
    fn neighbour(&self, page: Id, whole: bool) -> Option<Id> {
        let i = self.find(page)?;
        let group = &self.groups[i];
        if !whole && group.pages.len() > 1 {
            let j = group.pages.iter().position(|&id| id == page)?;
            Some(group.pages[if j == 0 { 1 } else { j - 1 }])
        } else {
            self.groups
                .get(if i == 0 { 1 } else { i - 1 })
                .map(|g| g.active)
        }
    }
}

impl Editor {
    #[cfg(feature = "screenshot")]
    pub(super) fn test_tabs(&mut self, inner: bool) {
        let Some(m) = self.doc.model() else { return };
        let pages = m
            .tree()
            .into_iter()
            .skip(1)
            .filter(|n| m.pages.get(&n.id).is_some_and(Page::has_content))
            .map(|n| n.id)
            .take(4)
            .collect::<Vec<_>>();
        let Some(&page) = pages.first() else { return };
        if inner {
            let root = m.root;
            if let Some(&other) = pages.last().filter(|&&other| other != page) {
                self.show_sheet(other, true);
                self.follow_tab(root);
            }
            self.show_destination(page, Destination::Inner);
            if pages.len() > 2 {
                self.show_destination(pages[1], Destination::Inner);
            }
        } else {
            self.show_sheet(page, true);
        }
        if let Some(arrow) = self.doc.page().and_then(|d| d.arrows.first()) {
            self.doc.select(Some(Selection::Arrow(arrow.id)));
        }
    }

    pub(super) fn show_sheet(&mut self, page: Id, keep: bool) -> bool {
        self.show_destination(
            page,
            if keep {
                Destination::New
            } else {
                Destination::Here
            },
        )
    }

    pub(super) fn show_destination(&mut self, page: Id, destination: Destination) -> bool {
        if self.project().page(page).is_none() {
            return false;
        }
        let current = self.doc.page_id();
        self.tabs.sync(&self.doc);
        if current != page {
            if self.view == View::Diagram {
                self.remember_location();
            }
            let exists = self.tabs.find(page).is_some();
            if self.doc.page().is_some() && (destination != Destination::Here || exists) {
                self.tabs.parked.insert(
                    current,
                    (self.canvas.camera(), self.doc.selection().to_vec()),
                );
            }
            self.tabs.arrange(current, page, destination);
            self.doc.navigate(page);
            if let Some((camera, mut selection)) = self.tabs.parked.remove(&page) {
                self.canvas.restore(camera);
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
        if self.canvas.tool != Tool::Brush {
            self.canvas.select_tool(Tool::Select);
        }
        self.reveal(page);
        true
    }

    pub(super) fn open_child_tab(&mut self) {
        self.open_as(Destination::New);
    }

    pub(super) fn open_as(&mut self, destination: Destination) {
        let Some(Selection::Block(id)) = self.doc.selected() else {
            return;
        };
        let Some(sheet) = self.doc.page() else {
            return;
        };
        if sheet.block(id).is_some_and(|b| b.process()) {
            self.descend_as(id, sheet.notation, destination);
        }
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
                if self.in_draft() {
                    self.chat.show_project();
                } else {
                    self.next_tab(modifiers.shift);
                }
                return false;
            }
            true
        });
    }
    pub(super) fn next_tab(&mut self, back: bool) {
        self.tabs.sync(&self.doc);
        let pages = self.tabs.pages();
        let n = pages.len();
        if n > 1
            && let Some(i) = pages.iter().position(|&id| id == self.doc.page_id())
        {
            self.follow_tab(pages[(if back { i + n - 1 } else { i + 1 }) % n]);
        }
    }

    pub(super) fn close_tab(&mut self, page: Id) {
        self.close_pages(page, false);
    }

    fn close_pages(&mut self, page: Id, whole: bool) {
        self.tabs.sync(&self.doc);
        let Some(next) = self.tabs.neighbour(page, whole) else {
            return;
        };
        let drop_ids = if whole {
            self.tabs.groups[self.tabs.find(page).unwrap()]
                .pages
                .clone()
        } else {
            vec![page]
        };
        if self
            .canvas
            .pending_sheet()
            .is_some_and(|p| drop_ids.contains(&p))
        {
            self.canvas.select_tool(Tool::Select);
        }
        if drop_ids.contains(&self.doc.page_id()) {
            self.show_sheet(next, true);
        }
        for id in drop_ids {
            self.tabs.remove(id);
            self.tabs.parked.remove(&id);
        }
        self.tabs.reveal = true;
    }
    pub(super) fn sheet_tabs(&mut self, ui: &mut Ui) {
        self.tabs.sync(&self.doc);
        if self.tabs.len() == 0 {
            return;
        }
        let current = if self.view == View::Matrix {
            -1
        } else {
            self.doc.page_id()
        };
        let names = self
            .project()
            .models
            .iter()
            .flat_map(|m| m.tree())
            .map(|n| (n.id, format!("{}   {}", n.code, n.name)))
            .collect::<BTreeMap<_, _>>();
        let mut action = None;
        let reveal = std::mem::take(&mut self.tabs.reveal);
        let pending = self.canvas.pending_sheet();
        if !self.tabs.groups.is_empty() {
            let outer = self
                .tabs
                .groups
                .iter()
                .map(|g| {
                    let count = g.pages.len();
                    let mut title = names.get(&g.pages[0]).cloned().unwrap_or_default();
                    if count > 1 {
                        title = format!("[{count}]  {title}");
                    }
                    let hint = if count > 1 {
                        g.pages
                            .iter()
                            .filter_map(|p| names.get(p).map(String::as_str))
                            .collect::<Vec<_>>()
                            .join("\n")
                    } else {
                        title.clone()
                    };
                    Button {
                        id: g.active,
                        name: title,
                        hint,
                        group: count > 1,
                        pending: pending.is_some_and(|p| g.pages.contains(&p)),
                    }
                })
                .collect::<Vec<_>>();
            ui.horizontal(|ui| {
                let matrix = self.board.matrix;
                let size = vec2(
                    (ui.available_width() - if matrix { 172. } else { 0. }).max(110.),
                    TAB_HEIGHT,
                );
                ui.allocate_ui(size, |ui| {
                    action = strip(ui, outer.into_iter(), current, false, reveal);
                });
                if matrix {
                    let name = self
                        .projections()
                        .into_iter()
                        .find(|(id, _)| *id == self.catalog.projection)
                        .map(|(_, name)| name)
                        .unwrap_or_else(|| "Матрицы".into());
                    let label = if name.chars().count() > 13 {
                        format!("{}…", name.chars().take(12).collect::<String>())
                    } else {
                        name.clone()
                    };
                    if command(
                        ui,
                        Glyph::Matrix,
                        &label,
                        &name,
                        palette().purple,
                        self.view == View::Matrix,
                    )
                    .clicked()
                    {
                        self.switch(View::Matrix);
                    }
                    if tool(ui, Glyph::Close, "Закрыть матрицу", false).clicked() {
                        self.board.matrix = false;
                        self.switch(View::Diagram);
                    }
                }
            });
        }
        if let Some(group) = self.tabs.find(current).map(|i| &self.tabs.groups[i])
            && group.pages.len() > 1
        {
            let inner = group.pages.iter().map(|&id| {
                let name = names.get(&id).cloned().unwrap_or_default();
                Button {
                    id,
                    name: name.clone(),
                    hint: name,
                    group: false,
                    pending: pending == Some(id),
                }
            });
            action = strip(ui, inner, current, true, reveal).or(action);
        }
        match action {
            Some(Action::Open(id)) => self.follow_tab(id),
            Some(Action::Close(id, group)) => self.close_pages(id, group),
            Some(Action::Detach(id)) => self.tabs.detach(id),
            Some(Action::Join(id)) => self.tabs.combine(current, id),
            None => {}
        }
    }
}

struct Button {
    id: Id,
    name: String,
    hint: String,
    group: bool,
    pending: bool,
}
enum Action {
    Open(Id),
    Close(Id, bool),
    Detach(Id),
    Join(Id),
}

fn strip(
    ui: &mut Ui,
    buttons: impl ExactSizeIterator<Item = Button>,
    current: Id,
    inner: bool,
    reveal: bool,
) -> Option<Action> {
    let mut action = None;
    let group = if inner {
        "diagram-subtabs"
    } else {
        "diagram-tabs"
    };
    egui::Frame::NONE
        .fill(if inner {
            palette().base
        } else {
            palette().paper
        })
        .inner_margin(egui::Margin::symmetric(3, if inner { 1 } else { 3 }))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.push_id(group, |ui| {
                ui.horizontal(|ui| {
                    if inner {
                        ui.label(subtle("Внутри")).on_hover_text(
                            "Щёлкните правой кнопкой, чтобы вынести лист в отдельную вкладку",
                        );
                    }
                    // Let short rows fit without scrolling the close buttons offscreen.
                    // Keep the group label fixed when there are more sheets than fit.
                    let spacing = ui.spacing().item_spacing.x;
                    let count = buttons.len().max(1) as f32;
                    let width = ((ui.available_width() + spacing) / count - spacing - 38.)
                        .clamp(115., if inner { 178. } else { 197. });
                    egui::ScrollArea::horizontal()
                        .id_salt(group)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for tab in buttons {
                                    ui.push_id(tab.id, |ui| {
                                        let active = tab.id == current;
                                        if let Some(next) =
                                            tab.draw(ui, width, active, inner, reveal)
                                        {
                                            action = Some(next);
                                        }
                                    });
                                }
                            });
                        });
                });
            });
        });
    action
}

impl Button {
    fn draw(
        &self,
        ui: &mut Ui,
        width: f32,
        active: bool,
        inner: bool,
        reveal: bool,
    ) -> Option<Action> {
        let fill = if active {
            palette().board
        } else {
            palette().paper
        };
        let color = if self.pending && !active {
            palette().ocean
        } else {
            palette().ink
        };
        let close = if self.group {
            "Закрыть группу вкладок"
        } else {
            "Закрыть вкладку"
        };
        let id = self.id;
        let mut action = None;
        egui::Frame::NONE
            .fill(fill)
            .corner_radius(4)
            .stroke(Stroke::new(
                1_f32,
                if active {
                    palette().edge
                } else {
                    Color::TRANSPARENT
                },
            ))
            .inner_margin(egui::Margin::symmetric(4, 2))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.;
                    let (r, s) = ui.allocate_exact_size(
                        vec2(width, if inner { 21. } else { 23. }),
                        egui::Sense::click(),
                    );
                    glyph(
                        ui.painter(),
                        egui::Rect::from_center_size(
                            r.left_center() + vec2(12., 0.),
                            Vec2::splat(17.),
                        ),
                        palette().success,
                        Glyph::File,
                    );
                    label_at(
                        ui,
                        pos2(r.left() + 28., r.center().y),
                        r.right() - 3.,
                        &self.name,
                        14.,
                        active,
                        color,
                    );
                    s.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            true,
                            active,
                            &self.name,
                        )
                    });
                    let s = s
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(&self.hint);
                    if s.clicked() {
                        action = Some(Action::Open(id));
                    }
                    if s.middle_clicked() {
                        action = Some(Action::Close(id, self.group));
                    }
                    if active && reveal {
                        s.scroll_to_me(Some(egui::Align::Center));
                    }
                    s.context_menu(|ui| {
                        if inner && ui.button("Вынести в отдельную вкладку").clicked()
                        {
                            action = Some(Action::Detach(id));
                            ui.close();
                        }
                        if !inner
                            && !active
                            && ui.button("Присоединить к текущей вкладке").clicked()
                        {
                            action = Some(Action::Join(id));
                            ui.close();
                        }
                        if ui.button(close).clicked() {
                            action = Some(Action::Close(id, self.group));
                            ui.close();
                        }
                    });
                    let button =
                        egui::Button::new(RichText::new("×").size(17.).color(palette().muted))
                            .frame(false);
                    if ui
                        .add(button)
                        .on_hover_text(format!("{close} · {}", self.name))
                        .clicked()
                    {
                        action = Some(Action::Close(id, self.group));
                    }
                });
            });
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inner_groups_restore_the_last_sheet_and_camera_without_duplicating_the_document() {
        let mut p = Project::demo();
        let root = p.models[0].root;
        let child = p.page(root).unwrap().blocks[0].id;
        let selected = p.page(child).unwrap().blocks[0].id;
        let another = p.add_model("Бюджет", Notation::Dfd).unwrap();
        let third = p.add_model("Поставки", Notation::Dfds).unwrap();
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(p, true);
        app.go(root, Some(Selection::Block(child)));
        app.open_as(Destination::Inner);
        assert_eq!(app.tabs.groups.len(), 1);
        assert_eq!(app.tabs.groups[0].pages, [root, child]);
        assert_eq!(app.doc.page_id(), child);
        app.doc.select(Some(Selection::Block(selected)));
        app.canvas.zoom(1.45);
        let zoom = app.canvas.scale;
        app.show_sheet(another, true);
        app.show_destination(third, Destination::Inner);
        assert_eq!(app.tabs.groups.len(), 2);
        assert_eq!(app.tabs.groups[0].active, child);
        assert_eq!(app.tabs.groups[1].active, third);
        let ctx = Context::default();
        theme::install(&ctx);
        for w in [780., 1450.] {
            let frame = ctx.run(
                egui::RawInput {
                    focused: true,
                    screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(w, 587.))),
                    ..Default::default()
                },
                |ctx| app.frame(ctx),
            );
            assert!(!frame.shapes.is_empty());
            assert!(app.dialog.is_none());
        }
        app.follow_tab(app.tabs.groups[0].active);
        assert_eq!(app.doc.page_id(), child);
        assert_eq!(app.doc.selected(), Some(Selection::Block(selected)));
        assert_eq!(app.canvas.scale, zoom);
        app.edit_page("Новая подпись", |p| {
            p.author = "Проверка".into()
        });
        app.show_destination(another, Destination::Inner);
        assert_eq!(app.tabs.pages(), [root, child, another, third]);
        assert_eq!(app.tabs.groups[0].pages, [root, child, another]);
        app.close_tab(another);
        assert_eq!(app.doc.page_id(), child);
        app.close_pages(child, true);
        assert_eq!(app.tabs.pages(), [third]);
        assert_eq!(app.doc.page_id(), third);
        assert_eq!(app.project().page(child).unwrap().author, "Проверка");
        assert!(app.doc.undo());
        assert_eq!(app.project().page(child).unwrap().author, "");
    }
    #[test]
    fn detach_rejoin_and_undo_decomposition_never_leave_empty_or_stale_tab_groups() {
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let root = app.doc.page_id();
        let child = app.doc.page().unwrap().blocks[0].id;
        app.show_destination(child, Destination::Inner);
        app.tabs.detach(child);
        assert_eq!(app.tabs.groups.len(), 2);
        app.tabs.combine(child, root);
        assert_eq!(app.tabs.pages(), [child, root]);
        assert_eq!(app.tabs.groups.len(), 1);
        app.tabs.combine(root, child);
        app.show_destination(root, Destination::Inner);
        app.next_tab(true);
        assert_eq!(app.doc.page_id(), child);
        let leaf = app.doc.page().unwrap().blocks[0].id;
        app.doc.select(Some(Selection::Block(leaf)));
        app.open_as(Destination::Inner);
        let Some(Dialog::Decompose(draft)) = app.dialog.take() else {
            panic!("Нет диалога")
        };
        assert_eq!(draft.destination, Destination::Inner);
        assert!(!app.doc.dirty() && !app.doc.undo());
        app.doc
            .edit("Создать лист", |p| {
                p.decompose(child, leaf, Notation::Idef0)?;
                p.add_block(leaf, Point::new(170., 170.), "Тест", 3)?;
                Ok(())
            })
            .unwrap();
        app.show_destination(leaf, draft.destination);
        assert_eq!(app.tabs.groups[0].pages, [child, leaf, root]);
        app.follow_tab(root);
        assert!(app.doc.undo());
        app.tabs.sync(&app.doc);
        assert!(
            app.tabs
                .groups
                .iter()
                .all(|g| !g.pages.is_empty() && g.pages.contains(&g.active))
        );
        if app.project().page(leaf).is_none() {
            assert!(!app.tabs.pages().contains(&leaf));
            assert!(!app.tabs.parked.contains_key(&leaf));
        }
    }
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
            assert_eq!(app.tabs.pages(), [root, child]);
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
        assert_eq!(app.tabs.pages(), [root]);
        assert_eq!(app.project().page(child).unwrap().author, "Автор");
        app.history(false);
        assert_eq!(app.project().page(child).unwrap().author, "");
    }
}
