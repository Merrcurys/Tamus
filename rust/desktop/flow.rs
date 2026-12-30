//! Inspect real connections without editing the drawing or its printable style.
use super::*;
use egui::{Align, Align2, Layout, ScrollArea, Sense};
use std::collections::BTreeMap;
use tamus::trace::{Direction, Segment, Stop, Terminal, Trace};

pub(super) fn tint(d: Direction) -> Color {
    match d {
        Direction::Upstream => palette().ocean,
        Direction::Downstream => palette().purple,
        Direction::Both => palette().amber,
        Direction::Selected => palette().accent,
    }
}
const fn caption(direction: Direction) -> &'static str {
    match direction {
        Direction::Upstream => "К источнику",
        Direction::Downstream => "К получателю",
        Direction::Both => "Петля",
        Direction::Selected => "Начало просмотра",
    }
}

#[derive(Default)]
pub(super) struct Marks {
    pub arrows: BTreeMap<Id, Direction>,
    pub blocks: BTreeMap<Id, Color>,
    pub ends: Vec<(Id, usize, Color)>,
}
struct Item {
    id: Segment,
    block: Option<Id>,
    text: String,
    info: String,
    color: Color,
}
impl Item {
    fn terminal(t: &Terminal, color: Color) -> Self {
        let color = if t.stop.unfinished() {
            palette().amber
        } else {
            color
        };
        let code = if t.block_code.is_empty() {
            &t.code
        } else {
            &t.block_code
        };
        let mut info = format!("Лист {}", t.code);
        if !t.role.is_empty() {
            info.push_str("  ·  ");
            info.push_str(&t.role);
        }
        if t.stop != Stop::Block && t.block.is_some() {
            info.push_str("  ·  ");
            info.push_str(t.stop.title());
        }
        Self {
            id: t.segment,
            block: t.block,
            text: format!("{code}   {}", t.name),
            info,
            color,
        }
    }
    fn selection(&self) -> Selection {
        self.block
            .map(Selection::Block)
            .unwrap_or(Selection::Arrow(self.id.arrow))
    }
    fn draw(&self, ui: &mut Ui, current: Id, selected: Option<Selection>) -> egui::Response {
        let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 43.), Sense::click());
        hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &self.text));
        let p = ui.painter();
        let active = self.id.page == current && selected == Some(self.selection());
        let hover = hit.hovered() || hit.has_focus();
        let bg = if active {
            palette().select
        } else if hover {
            palette().base
        } else {
            Color::TRANSPARENT
        };
        p.rect_filled(r, 6., bg);
        let c = r.left_center() + vec2(12., 0.);
        if self.block.is_some() {
            p.rect_stroke(
                egui::Rect::from_center_size(c, vec2(12., 9.)),
                2.,
                Stroke::new(1.7_f32, self.color),
                StrokeKind::Middle,
            );
        } else {
            p.circle(
                c,
                4.2,
                if active { self.color } else { palette().paper },
                Stroke::new(1.7_f32, self.color),
            );
        }
        let edge = r.right() - if hover { 17. } else { 4. };
        label_at(
            ui,
            c + vec2(13., -9.),
            edge,
            &self.text,
            13.4,
            true,
            if active {
                palette().accent
            } else {
                palette().ink
            },
        );
        label_at(
            ui,
            c + vec2(13., 9.),
            edge,
            &self.info,
            12.,
            false,
            palette().muted,
        );
        if hover {
            p.text(
                r.right_center() - vec2(5., 0.),
                Align2::RIGHT_CENTER,
                "›",
                FontId::proportional(17.),
                palette().accent,
            );
        }
        hit.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!(
                "{}\n{}  ·  #{}\nCtrl+щелчок откроет лист в соседней вкладке",
                self.text, self.info, self.id.arrow
            ))
    }
}
pub(super) struct Flow {
    dark: bool,
    revision: u64,
    pub data: Trace,
    by_page: BTreeMap<Id, Marks>,
    rows: Vec<Item>,
    preview: Option<(Segment, BTreeMap<Id, Marks>)>,
}
impl Flow {
    fn new(data: Trace, revision: u64) -> Self {
        let mut by_page = BTreeMap::<Id, Marks>::new();
        let mut rows = vec![];
        for (end, terminals, color) in [
            (0, &data.sources, palette().ocean),
            (1, &data.destinations, palette().purple),
        ] {
            for t in terminals {
                let item = Item::terminal(t, color);
                let marks = by_page.entry(t.segment.page).or_default();
                if let Some(b) = t.block {
                    marks.blocks.insert(b, item.color);
                }
                marks.ends.push((t.segment.arrow, end, item.color));
                rows.push(item);
            }
        }
        for step in &data.steps {
            let id = step.segment;
            by_page
                .entry(id.page)
                .or_default()
                .arrows
                .insert(id.arrow, step.direction);
            let name = if step.name.trim().is_empty() {
                "Без названия"
            } else {
                &step.name
            };
            rows.push(Item {
                id,
                block: None,
                text: format!("{}   {name}", step.code),
                info: format!("{}  ·  #{}", caption(step.direction), id.arrow),
                color: tint(step.direction),
            });
        }
        Self {
            dark: palette().dark,
            revision,
            data,
            by_page,
            rows,
            preview: None,
        }
    }
    pub fn marks(&self, page: Id) -> Option<&Marks> {
        self.preview
            .as_ref()
            .and_then(|(_, m)| m.get(&page))
            .or_else(|| self.by_page.get(&page))
    }
    fn preview(&mut self, to: Option<Segment>) {
        if self.preview.as_ref().map(|(s, _)| *s) == to {
            return;
        }
        self.preview = to
            .filter(|&target| target != self.data.selected)
            .and_then(|target| {
                let mut active = BTreeMap::<Id, Marks>::new();
                for key in self.data.path_to(target)? {
                    let base = &self.by_page[&key.page];
                    active
                        .entry(key.page)
                        .or_default()
                        .arrows
                        .insert(key.arrow, base.arrows[&key.arrow]);
                }
                for (end, terminals) in [(0, &self.data.sources), (1, &self.data.destinations)] {
                    for t in terminals {
                        let s = t.segment;
                        if let Some(mark) = active.get_mut(&s.page)
                            && mark.arrows.contains_key(&s.arrow)
                        {
                            let color = if t.stop.unfinished() {
                                palette().amber
                            } else if end == 0 {
                                palette().ocean
                            } else {
                                palette().purple
                            };
                            mark.ends.push((s.arrow, end, color));
                            if let Some(id) = t.block {
                                mark.blocks.insert(id, color);
                            }
                        }
                    }
                }
                Some((target, active))
            });
    }
}
impl Editor {
    pub(super) fn trace_arrow(&mut self, arrow: Id) {
        let Some(m) = self.doc.model() else { return };
        let page = self.doc.page_id();
        let data = m.trace(page, arrow);
        let Some(data) = self.result(data) else {
            return;
        };
        self.switch(View::Diagram);
        self.doc.select(Some(Selection::Arrow(arrow)));
        self.canvas.select_tool(Tool::Select);
        // The trace temporarily owns the inspector, even if the user was
        // chatting or working with hidden panes. Keep the saved layout.
        self.board.assistant = false;
        self.board.focus = false;
        self.flow = Some(Flow::new(data, self.doc.revision()));
    }
    pub(super) fn trace_selected(&mut self) {
        if let Some(Selection::Arrow(id)) = self.doc.selected() {
            self.trace_arrow(id);
        } else if self.flow.is_some() {
            self.flow = None;
        } else {
            self.notify("Выберите стрелку, затем нажмите F6");
        }
    }
    pub(super) fn refresh_flow(&mut self) {
        let Some(flow) = &self.flow else { return };
        let Some(model) = self.doc.model() else {
            self.flow = None;
            return;
        };
        let start = flow.data.selected;
        if !model.pages.contains_key(&start.page) || self.view != View::Diagram {
            self.flow = None;
        } else if self.doc.revision() != flow.revision || flow.dark != palette().dark {
            self.flow = model
                .trace(start.page, start.arrow)
                .ok()
                .map(|t| Flow::new(t, self.doc.revision()));
        }
    }
    pub(super) fn flow_panel(&mut self, ui: &mut Ui) {
        let Some(flow) = &mut self.flow else { return };
        let mut hover = None;
        let data = &flow.data;
        let mut close = false;
        let mut copy = false;
        let mut next = None;
        ui.horizontal(|ui| {
            ui.heading("Путь потока");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = ui
                    .button("×")
                    .on_hover_text("Завершить просмотр  ·  Esc")
                    .clicked();
            });
        });
        let name = if data.name.trim().is_empty() {
            "Без названия"
        } else {
            &data.name
        };
        ui.add(egui::Label::new(bold(name, 14.).color(palette().accent)).truncate())
            .on_hover_text(name);
        ui.label(subtle(format!(
            "Листов {}   ·   Участков {}",
            flow.by_page.len(),
            data.steps.len()
        )));
        if data.cycle {
            ui.colored_label(palette().amber, "Есть замкнутый путь");
        }
        if data.unfinished() > 0 {
            ui.colored_label(
                palette().amber,
                format!("Незавершённых концов {}", data.unfinished()),
            );
        }
        let page = self.doc.page_id();
        let selection = self.doc.selected();
        let keep = ui.input(|i| i.modifiers.command);
        if !flow.by_page.contains_key(&page) && ui.link("Вернуться к потоку").clicked()
        {
            next = Some((data.selected, Selection::Arrow(data.selected.arrow)));
        }
        ui.separator();
        let height = (ui.available_height() - 44.).max(60.);
        ui.spacing_mut().item_spacing.y = 2.;
        let src = data.sources.len();
        let dst = data.destinations.len();
        ScrollArea::vertical()
            .id_salt(("flow", data.selected.page, data.selected.arrow))
            .auto_shrink([false, false])
            .max_height(height)
            .show_rows(ui, 43., flow.rows.len() + 3, |ui, range| {
                for n in range {
                    let header = if n == 0 {
                        Some(("Источники", src, palette().ocean))
                    } else if n == src + 1 {
                        Some(("Получатели", dst, palette().purple))
                    } else if n == src + dst + 2 {
                        Some(("Участки пути", data.steps.len(), palette().ink))
                    } else {
                        None
                    };
                    if let Some((text, count, color)) = header {
                        let (r, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 43.), Sense::hover());
                        label_at(
                            ui,
                            r.left_center() + vec2(4., 2.),
                            r.right() - 38.,
                            text,
                            14.,
                            true,
                            color,
                        );
                        ui.painter().text(
                            r.right_center() - vec2(7., -2.),
                            Align2::RIGHT_CENTER,
                            count.to_string(),
                            bold_font(13.),
                            color,
                        );
                    } else {
                        let idx = if n <= src {
                            n - 1
                        } else if n <= src + dst + 1 {
                            n - 2
                        } else {
                            n - 3
                        };
                        let row = &flow.rows[idx];
                        let response = ui.push_id(n, |ui| row.draw(ui, page, selection)).inner;
                        if response.hovered() {
                            hover = Some(row.id);
                        }
                        if response.clicked() {
                            next = Some((row.id, row.selection()));
                        }
                    }
                }
            });
        ui.separator();
        ui.horizontal(|ui| {
            copy = ui
                .button("Копировать путь")
                .on_hover_text("Скопировать источники, получателей и участки пути")
                .clicked();
            if ui.button("Готово").clicked() {
                close = true;
            }
        });
        flow.preview(hover);
        if copy {
            ui.ctx().copy_text(flow.data.to_string());
            self.notify("Путь потока скопирован");
        }
        if let Some((segment, sel)) = next {
            self.go_tab(segment.page, Some(sel), keep);
        }
        if close {
            self.flow = None;
        }
    }
    #[cfg(feature = "screenshot")]
    pub(super) fn test_trace(&mut self) {
        self.test_tabs(false);
        let Some(d) = self.doc.page() else { return };
        let graph = tamus::trace::Graph::new(self.doc.model().unwrap());
        if let Some(t) = d
            .arrows
            .iter()
            .filter(|a| !a.name.is_empty())
            .filter_map(|a| graph.trace(Segment::new(d.id, a.id)).ok())
            .max_by_key(|t| (t.pages(), t.steps.len()))
        {
            self.trace_arrow(t.selected.arrow);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trace_opens_from_chat_and_focus_without_changing_dock_visibility() {
        use crate::desktop::test_window::Window;
        let dir = tempfile::tempdir().unwrap();
        for size in [vec2(1440., 900.), vec2(820., 560.)] {
            let mut app = Editor::new(Preferences::from_dir(dir.path().to_owned()));
            app.request(Request::Demo);
            let arrow = app.doc.page().unwrap().arrows[0].id;
            app.doc.select(Some(Selection::Arrow(arrow)));
            let mut window = Window::new(&mut app, size);
            for focus in [false, true] {
                app.switch(View::Chat);
                app.board.focus = focus;
                let layout = (app.prefs.tree, app.prefs.inspector, app.small_side);
                window.redraw(&mut app);
                window.key(&mut app, Key::F6, egui::Modifiers::NONE);
                assert!(window.shows("Путь потока"));
                assert!(!app.board.assistant && !app.board.focus);
                assert_eq!(app.flow.as_ref().unwrap().data.selected.arrow, arrow);
                window.key(&mut app, Key::Escape, egui::Modifiers::NONE);
                assert!(app.flow.is_none());
                assert_eq!(
                    (app.prefs.tree, app.prefs.inspector, app.small_side),
                    layout
                );
                assert!(!app.doc.dirty() && app.doc.can_undo().is_none());
            }
        }
    }

    #[test]
    fn hovering_receiver_hides_other_branches_until_pointer_leaves() {
        let mut p = Project::demo();
        let root = p.models[0].root;
        let first = p.page(root).unwrap().arrows[0].id;
        let joint = p.split(root, first, Point::new(115., 222.)).unwrap();
        let other = p
            .connect(root, joint, End::Free(Point::new(115., 300.)), "Дополнение")
            .unwrap();
        let data = p.models[0].trace(root, first).unwrap();
        assert_eq!(data.destinations.len(), 2);
        let mut f = Flow::new(data, 1);
        assert_eq!(f.marks(root).unwrap().arrows.len(), 3);
        f.preview(Some(Segment::new(root, other)));
        let subset = f.marks(root).unwrap();
        assert_eq!(subset.arrows.len(), 2);
        assert!(subset.arrows.contains_key(&first));
        assert!(subset.arrows.contains_key(&other));
        f.preview(None);
        assert_eq!(f.marks(root).unwrap().arrows.len(), 3);
    }
}
