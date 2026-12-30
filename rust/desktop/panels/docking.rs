//! The simple layout keeps the two sides fixed. In the classic layout
//! either pane can be docked on an edge, grouped into tabs or floated.
use super::*;
use egui::{DragAndDrop, LayerId, Order, Rect as Area, Sense};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
enum Dock {
    Left,
    Right,
    Float,
}
impl Dock {
    const ALL: [Self; 3] = [Self::Left, Self::Right, Self::Float];
    fn label(self) -> &'static str {
        match self {
            Self::Left => "Слева",
            Self::Right => "Справа",
            Self::Float => "Поверх листа",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
enum Pane {
    #[default]
    Project,
    Properties,
}
impl Pane {
    const ALL: [Self; 2] = [Self::Project, Self::Properties];
    fn title(self) -> &'static str {
        match self {
            Self::Project => "Дерево проекта",
            Self::Properties => "Свойства",
        }
    }
    fn right(self) -> bool {
        self == Self::Properties
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::desktop) struct LayoutState {
    classic: bool,
    tree: Dock,
    properties: Dock,
    front: Pane,
    positions: [Option<[f32; 2]>; 2],
    #[serde(skip)]
    epoch: u64,
}
impl Default for LayoutState {
    fn default() -> Self {
        Self {
            classic: false,
            tree: Dock::Left,
            properties: Dock::Right,
            front: Pane::Project,
            positions: [None, None],
            epoch: 0,
        }
    }
}
impl LayoutState {
    pub(in crate::desktop) fn bring_to_front(&mut self, properties: bool) {
        self.front = if properties {
            Pane::Properties
        } else {
            Pane::Project
        };
    }
    fn side(self, p: Pane) -> Dock {
        if !self.classic {
            if p.right() { Dock::Right } else { Dock::Left }
        } else if p.right() {
            self.properties
        } else {
            self.tree
        }
    }
    fn dock(&mut self, p: Pane, dock: Dock) {
        self.front = p;
        if p.right() {
            self.properties = dock
        } else {
            self.tree = dock
        }
    }
    fn reset(&mut self) {
        *self = Self {
            classic: self.classic,
            epoch: self.epoch.wrapping_add(1),
            ..Default::default()
        };
    }
    fn pick(&mut self, ui: &mut Ui, p: Pane) {
        for side in Dock::ALL {
            if ui
                .selectable_label(self.side(p) == side, side.label())
                .clicked()
            {
                self.dock(p, side);
                ui.close();
            }
        }
    }
    fn target(rect: Area, at: Pos2) -> Dock {
        let third = (rect.width() / 4.).min(240.);
        if at.x < rect.left() + third {
            Dock::Left
        } else if at.x > rect.right() - third {
            Dock::Right
        } else {
            Dock::Float
        }
    }
    fn default_pos(&self, p: Pane, rect: Area) -> Pos2 {
        let [x, y] =
            self.positions[p as usize].unwrap_or([if p.right() { 0.94 } else { 0.06 }, 0.12]);
        pos2(
            rect.left() + (rect.width() - 310.).max(0.) * x.clamp(0., 1.),
            rect.top() + (rect.height() - 365.).max(0.) * y.clamp(0., 1.),
        )
    }
    fn moved(&mut self, p: Pane, rect: Area, at: Pos2) {
        let x = (at.x - rect.left()) / (rect.width() - 310.).max(1.);
        let y = (at.y - rect.top()) / (rect.height() - 365.).max(1.);
        self.positions[p as usize] = Some([x.clamp(0., 1.), y.clamp(0., 1.)]);
    }
}

#[derive(Clone, Copy)]
struct Moving(Pane);
impl Editor {
    pub(in crate::desktop) fn window_modes(&mut self, ui: &mut Ui) {
        ui.menu_button("Расположение панелей", |ui| {
            let layout = &mut self.prefs.panels;
            for (classic, label, tip) in [
                (false, "Простое", "Дерево слева, свойства справа"),
                (
                    true,
                    "Классическое",
                    "Перемещайте панели, объединяйте их во вкладки или оставляйте поверх листа",
                ),
            ] {
                if ui
                    .radio_value(&mut layout.classic, classic, label)
                    .on_hover_text(tip)
                    .changed()
                {
                    ui.close();
                }
            }
            if layout.classic {
                ui.separator();
                for p in Pane::ALL {
                    ui.menu_button(p.title(), |ui| layout.pick(ui, p));
                }
                if ui.button("Сбросить расположение").clicked() {
                    layout.reset();
                    ui.close();
                }
            }
        });
    }
    fn dock_header(&mut self, ui: &mut Ui, p: Pane, grouped: bool) {
        ui.horizontal(|ui| {
            let (r, hit) = ui.allocate_exact_size(vec2(16., 21.), Sense::drag());
            for dx in [-2.5, 2.5] {
                for dy in [-5., 0., 5.] {
                    ui.painter()
                        .circle_filled(r.center() + vec2(dx, dy), 1.35, palette().muted);
                }
            }
            let drag = hit
                .on_hover_cursor(egui::CursorIcon::Grab)
                .on_hover_text("Потяните к краю экрана или на лист");
            drag.dnd_set_drag_payload(Moving(p));
            if grouped {
                for other in Pane::ALL {
                    if ui
                        .selectable_label(other == p, other.title())
                        .on_hover_text(other.title())
                        .clicked()
                    {
                        self.prefs.panels.front = other;
                    }
                }
            }
            ui.menu_button(if grouped { "⋯" } else { "Положение" }, |ui| {
                self.prefs.panels.pick(ui, p);
                ui.separator();
                if ui.button("Скрыть панель").clicked() {
                    self.set_side(p.right(), false);
                    ui.close();
                }
            });
        });
        ui.separator();
    }
    fn pane_contents(&mut self, ui: &mut Ui, p: Pane) {
        if p == Pane::Project {
            self.tree(ui);
        } else {
            let response = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.;
                if tab(ui, "Свойства", None, !self.board.assistant).clicked() {
                    self.board.assistant = false;
                }
                if tab(ui, "Ассистент", None, self.board.assistant).clicked() {
                    self.board.assistant = true;
                    self.flow = None;
                }
                if self.board.assistant {
                    self.chat.header(ui, &self.prefs);
                }
            });
            let y = response.response.rect.bottom();
            ui.painter().hline(
                ui.max_rect().x_range(),
                y,
                Stroke::new(1_f32, palette().line),
            );
            ui.add_space(4.);
            if self.board.assistant {
                self.chat_view(ui);
            } else if self.in_draft() {
                self.chat.draft_properties(ui);
            } else if self.flow.is_some() {
                self.flow_panel(ui);
            } else {
                ScrollArea::vertical()
                    .id_salt((
                        "properties",
                        self.doc.page_id(),
                        format!("{:?}", self.doc.selected()),
                    ))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.;
                        self.properties(ui)
                    });
            }
        }
    }
    fn edge_pane(&mut self, ctx: &Context, p: Pane, grouped: bool) {
        let layout = self.prefs.panels;
        let width = ctx.screen_rect().width();
        let (id, small, normal, min, max, narrow, x, y) = if p.right() && self.board.assistant {
            (
                if self.compact {
                    "small assistant"
                } else {
                    "assistant"
                },
                340.,
                (width * 0.332).clamp(340., 460.),
                316.,
                600.,
                430.,
                12,
                4,
            )
        } else if p.right() {
            (
                if self.compact {
                    "small properties"
                } else {
                    "properties"
                },
                250.,
                (width * 0.218).clamp(260., 330.),
                236.,
                400.,
                315.,
                13,
                4,
            )
        } else {
            (
                if self.compact {
                    "small navigator"
                } else {
                    "navigator"
                },
                (width * 0.28).clamp(210., 228.),
                (width * 0.188).clamp(210., 260.),
                178.,
                360.,
                270.,
                7,
                6,
            )
        };
        let side = layout.side(p);
        let id = if grouped {
            egui::Id::new(("grouped", self.compact, layout.epoch))
        } else if layout.classic {
            egui::Id::new((id, "classic", layout.epoch))
        } else {
            egui::Id::new(id)
        };
        let area = if side == Dock::Left {
            SidePanel::left(id)
        } else {
            SidePanel::right(id)
        };
        area.resizable(true)
            .default_width(if self.compact { small } else { normal })
            .width_range(
                (if grouped { 244. } else { min })..=if self.compact { narrow } else { max },
            )
            .frame(panel(palette().paper, x, y))
            .show(ctx, |ui| {
                if layout.classic {
                    self.dock_header(ui, p, grouped);
                }
                self.pane_contents(ui, p);
            });
    }
    fn floating_pane(&mut self, ctx: &Context, p: Pane, room: Area) {
        let mut open = true;
        let layout = self.prefs.panels;
        let pos = layout.default_pos(p, room);
        let content = egui::Window::new(p.title())
            .id(egui::Id::new(("float-panel", p as u8, layout.epoch)))
            .open(&mut open)
            .default_pos(pos)
            .constrain_to(room)
            .default_size(vec2(276., (room.height() * 0.72).min(540.)))
            .min_size(vec2(218., 170.))
            .max_height((room.height() - 50.).max(170.))
            .max_width((room.width() - 44.).clamp(230., 505.))
            .resizable(true)
            .show(ctx, |ui| {
                self.dock_header(ui, p, false);
                self.pane_contents(ui, p);
            });
        if let Some(response) = content {
            self.prefs.panels.moved(p, room, response.response.rect.min);
        }
        if !open {
            self.set_side(p.right(), false);
        }
    }
    pub(super) fn docked_panes(&mut self, ctx: &Context) {
        let (tree, properties) = self.visible_sides();
        let layout = self.prefs.panels;
        if layout.classic
            && tree
            && properties
            && layout.tree == layout.properties
            && layout.tree != Dock::Float
        {
            self.edge_pane(
                ctx,
                if self.flow.is_some() {
                    Pane::Properties
                } else {
                    layout.front
                },
                true,
            );
            return;
        }
        for (p, show) in [(Pane::Project, tree), (Pane::Properties, properties)] {
            if show && layout.side(p) != Dock::Float {
                self.edge_pane(ctx, p, false);
            }
        }
    }
    pub(super) fn free_panes(&mut self, ctx: &Context, room: Area) {
        if !self.prefs.panels.classic {
            return;
        }
        let (tree, properties) = self.visible_sides();
        for (p, show) in [(Pane::Project, tree), (Pane::Properties, properties)] {
            if show && self.prefs.panels.side(p) == Dock::Float {
                self.floating_pane(ctx, p, room);
            }
        }
        if let Some(drag) = DragAndDrop::payload::<Moving>(ctx)
            && self.dialog.is_none()
            && let Some(point) = ctx
                .input(|i| i.pointer.interact_pos())
                .filter(|p| room.contains(*p))
        {
            let p = drag.0;
            let dock = LayoutState::target(room, point);
            let area = match dock {
                Dock::Left => Area::from_min_size(room.min, vec2(203., room.height())),
                Dock::Right => Area::from_min_size(
                    pos2(room.right() - 203., room.top()),
                    vec2(203., room.height()),
                ),
                Dock::Float => Area::from_center_size(point, vec2(210., 132.)).intersect(room),
            };
            let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, "dock-preview".into()));
            painter.rect_filled(area, 6., palette().accent.gamma_multiply(0.25));
            painter.rect_stroke(
                area,
                6.,
                Stroke::new(1.6_f32, palette().accent),
                StrokeKind::Inside,
            );
            painter.text(
                area.center(),
                egui::Align2::CENTER_CENTER,
                dock.label(),
                bold_font(15.),
                palette().ink,
            );
            if ctx.input(|i| i.pointer.primary_released()) {
                DragAndDrop::take_payload::<Moving>(ctx);
                let layout = &mut self.prefs.panels;
                layout.dock(p, dock);
                if dock == Dock::Float {
                    layout.moved(p, room, point - vec2(138., 24.));
                    layout.epoch = layout.epoch.wrapping_add(1);
                }
                ctx.request_repaint();
            }
        }
    }
}

#[cfg(feature = "screenshot")]
impl Editor {
    pub(in crate::desktop) fn test_panel_mode(&mut self, view: &str) {
        self.switch(View::Diagram);
        if let Some(b) = self.doc.page().and_then(|p| p.blocks.first()) {
            self.doc.select(Some(Selection::Block(b.id)));
        }
        self.prefs.inspector = true;
        self.prefs.tree = true;
        let layout = &mut self.prefs.panels;
        layout.classic = true;
        match view {
            "dock-tab" => layout.dock(Pane::Properties, Dock::Left),
            "dock-float" => layout.dock(Pane::Properties, Dock::Float),
            _ => {
                layout.dock(Pane::Project, Dock::Right);
                layout.dock(Pane::Properties, Dock::Left);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_window_modes_are_reachable_in_the_view_menu_and_survive_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().to_owned()));
        app.request(Request::Demo);
        let before = app.project().rsf().unwrap();
        let size = vec2(1320., 880.);
        let mut w = crate::desktop::test_window::Window::new(&mut app, size);
        for (command, classic) in [("Классическое", true), ("Простое", false)] {
            w.menu(&mut app, "Вид", "Расположение панелей");
            w.click(&mut app, command);
            assert_eq!(app.prefs.panels.classic, classic);
            app.prefs.try_persist().unwrap();
            let saved = Preferences::from_dir(dir.path().to_owned());
            assert_eq!(saved.panels.classic, classic);
            assert!(!app.doc.dirty() && app.dialog.is_none());
            assert_eq!(app.project().rsf().unwrap(), before);
        }
    }

    #[test]
    fn simple_and_classic_modes_preserve_the_chosen_layout_without_changing_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().to_owned()));
        app.doc = Session::new(Project::demo(), true);
        app.switch(View::Diagram);
        let before = app.project().rsf().unwrap();
        let mut state = app.prefs.panels;
        assert_eq!(state.side(Pane::Project), Dock::Left);
        assert_eq!(state.side(Pane::Properties), Dock::Right);
        state.classic = true;
        state.dock(Pane::Project, Dock::Right);
        assert_eq!(state.side(Pane::Project), state.side(Pane::Properties));
        app.prefs.panels = state;
        app.open_properties();
        assert_eq!(app.prefs.panels.front, Pane::Properties);
        app.prefs.panels.dock(Pane::Properties, Dock::Float);
        app.prefs.panels.classic = false;
        assert_eq!(app.prefs.panels.side(Pane::Project), Dock::Left);
        assert_eq!(app.prefs.panels.side(Pane::Properties), Dock::Right);
        app.prefs.try_persist().unwrap();
        let mut loaded = Preferences::from_dir(dir.path().to_owned()).panels;
        assert!(!loaded.classic);
        loaded.classic = true;
        assert_eq!(loaded.side(Pane::Project), Dock::Right);
        assert_eq!(loaded.side(Pane::Properties), Dock::Float);
        loaded.reset();
        assert!(loaded.classic);
        assert_eq!(loaded.side(Pane::Project), Dock::Left);
        assert_eq!(loaded.side(Pane::Properties), Dock::Right);
        assert_eq!(app.project().rsf().unwrap(), before);
        assert!(!app.doc.dirty() && app.doc.can_undo().is_none());
    }
    #[test]
    fn drag_positions_and_floating_windows_survive_a_smaller_monitor() {
        let room = Area::from_min_size(pos2(0., 80.), vec2(1800., 900.));
        let narrow = Area::from_min_size(pos2(40., 120.), vec2(730., 412.));
        assert_eq!(LayoutState::target(room, pos2(76., 280.)), Dock::Left);
        assert_eq!(LayoutState::target(room, pos2(1690., 448.)), Dock::Right);
        assert_eq!(LayoutState::target(room, room.center()), Dock::Float);
        let mut layout = LayoutState::default();
        for p in Pane::ALL {
            for point in [room.left_top(), room.center(), room.right_bottom()] {
                layout.moved(p, room, point);
                let top = layout.default_pos(p, narrow);
                assert!(narrow.contains(top));
                assert!(narrow.contains(top + vec2(280., 361.)));
            }
        }
    }
    #[test]
    fn docked_tabbed_and_floating_panels_render_with_an_active_sheet_and_undo_state() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(Project::demo(), true);
        app.switch(View::Diagram);
        app.prefs.panels.classic = true;
        for side in Dock::ALL {
            app.prefs.panels.dock(Pane::Properties, side);
            for size in [vec2(1320., 795.), vec2(850., 605.)] {
                let input = egui::RawInput {
                    screen_rect: Some(Area::from_min_size(Pos2::ZERO, size)),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| app.frame(ctx));
                assert_eq!(app.view, View::Diagram);
                assert!(!app.doc.dirty());
            }
        }
    }
}
