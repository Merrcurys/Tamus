//! Interactive map and link browser over the same destinations as Ctrl+K.
use super::{find::glyph_for, *};
use egui::{Align, Align2, Layout, Response, ScrollArea, Sense};
use tamus::{
    navigator::{Link, Navigator, Relation},
    search::{Entry, Group, Target},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
enum Mode {
    #[default]
    Map,
    List,
    Path,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub(super) struct Place {
    pub object: Option<Target>,
    mode: Mode,
    to: Option<Target>,
    structure: bool,
}
impl Place {
    fn at(object: Target) -> Self {
        Self {
            object: Some(object),
            ..Default::default()
        }
    }
}

#[derive(Default)]
struct Picker {
    text: String,
    last: Option<String>,
    matches: Vec<Target>,
    focus: bool,
    changed: bool,
}
impl Picker {
    fn field(&mut self, ui: &mut Ui, n: &Navigator, hint: &str) -> bool {
        let r = ui
            .horizontal(|ui| {
                // Include the gap and the actual button hit area in the width budget.
                let button = ui.spacing().interact_size.x;
                let w = (ui.available_width() - ui.spacing().item_spacing.x - button).max(40.);
                let input = ui.add_sized(
                    vec2(w, 29.),
                    egui::TextEdit::singleline(&mut self.text)
                        .hint_text(hint)
                        .margin(egui::Margin::symmetric(8, 5)),
                );
                if ui
                    .add_enabled_ui(!self.text.is_empty(), |ui| {
                        ui.add_sized([button, 29.], egui::Button::new("×"))
                    })
                    .inner
                    .on_hover_text("Очистить запрос")
                    .clicked()
                {
                    self.text.clear();
                    self.focus = true;
                }
                if self.focus {
                    input.request_focus();
                    self.focus = false;
                }
                input
            })
            .inner;
        self.changed = self.last.as_ref() != Some(&self.text);
        if self.changed {
            self.matches = n
                .index
                .search(&self.text, None)
                .into_iter()
                .map(|h| n.index.entries[h.index].target)
                .collect();
            self.last = Some(self.text.clone());
        }
        r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
    }
}
#[derive(Default)]
struct PathCache {
    key: Option<(Target, Target, bool)>,
    steps: Option<Vec<Link>>,
}
impl PathCache {
    fn get(&mut self, n: &Navigator, from: Target, to: Target, structure: bool) -> Option<&[Link]> {
        let key = (from, to, structure);
        if self.key != Some(key) {
            self.steps = n
                .path(from, to, structure)
                .map(|steps| steps.into_iter().cloned().collect());
            self.key = Some(key);
        }
        self.steps.as_deref()
    }
}

#[derive(Default)]
pub(super) struct State {
    revision: Option<u64>,
    pub place: Place,
    nav: Navigator,
    left: Picker,
    dest: Picker,
    filter: String,
    pending: bool,
    cache: PathCache,
}
#[derive(Clone, Copy)]
enum Pick {
    Card(Target),
    Open(Target),
    Trace(Id, Id),
    Path(Target),
    Swap,
    List,
}
fn short(s: &str) -> String {
    let mut text = s
        .chars()
        .take(240)
        .collect::<String>()
        .replace(['\n', '\r'], " ");
    if text.len() < s.len() {
        text.push('…');
    }
    text
}
fn heading(e: &Entry) -> String {
    let name = short(e.title.trim());
    if e.code.is_empty() {
        name
    } else {
        format!("{}   {name}", e.code)
    }
}
fn detail(e: &Entry) -> String {
    let name = short(&e.context);
    let id = e
        .target
        .id()
        .map(|n| format!("  ·  #{n}"))
        .unwrap_or_default();
    format!("{}  ·  {name}{id}", e.target.kind())
}
fn help(e: &Entry) -> String {
    let mut text = format!("{}\n{}", heading(e), detail(e));
    if !e.extra.trim().is_empty() {
        text.push('\n');
        text.push_str(&short(&e.extra));
    }
    text
}
fn accent(t: Target) -> Color {
    match t.group() {
        Group::Diagrams | Group::Blocks => palette().accent,
        Group::Flows => palette().ocean,
        Group::Data => palette().purple,
        Group::Outputs => palette().amber,
    }
}
fn hit(ui: &Ui, r: egui::Rect, e: &Entry, id: impl std::hash::Hash) -> Response {
    let response = ui.interact(r, ui.id().with(id), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, heading(e)));
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(help(e))
}
fn choice(ui: &Ui, response: &Response, t: Target) -> Option<Pick> {
    if response.clicked() {
        Some(if ui.input(|i| i.modifiers.command) {
            Pick::Open(t)
        } else {
            Pick::Card(t)
        })
    } else {
        None
    }
}

fn picker_row(ui: &mut Ui, e: &Entry, active: bool, wide: bool) -> Response {
    let (r, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), if wide { 49. } else { 42. }),
        Sense::hover(),
    );
    let response = hit(ui, r, e, ("object", e.target));
    let p = ui.painter();
    if active || response.hovered() || response.has_focus() {
        p.rect_filled(
            r,
            5.,
            if active {
                palette().select
            } else if wide {
                palette().paper
            } else {
                palette().base
            },
        );
    }
    let x = r.left_center() + vec2(16., 0.);
    glyph(
        p,
        egui::Rect::from_center_size(x, Vec2::splat(18.)),
        accent(e.target),
        glyph_for(e.target),
    );
    label_at(
        ui,
        x + vec2(16., -8.),
        r.right() - 4.,
        &heading(e),
        13.3,
        active,
        if active {
            palette().accent
        } else {
            palette().ink
        },
    );
    label_at(
        ui,
        x + vec2(16., 9.),
        r.right() - 4.,
        &detail(e),
        11.7,
        false,
        palette().muted,
    );
    response
}

impl Editor {
    fn current_object(&self) -> Option<Target> {
        let page = self.doc.page_id();
        match self.view {
            View::Diagram => Some(match self.doc.selected() {
                Some(Selection::Block(block)) => Target::Block { page, block },
                Some(Selection::Arrow(arrow)) => Target::Arrow { page, arrow },
                Some(Selection::Note(note)) => Target::Note { page, note },
                None => Target::Sheet { page },
            }),
            View::Catalog => {
                let q = self.catalog.q;
                let id = self.catalog.item;
                if let Some(model) = self.project().models.iter().find(|m| m.qualifier == q) {
                    if let Some((page, _)) = model.pages.iter().find(|(_, d)| d.block(id).is_some())
                    {
                        Some(Target::Block {
                            page: *page,
                            block: id,
                        })
                    } else {
                        Some(Target::Sheet { page: model.root })
                    }
                } else if self
                    .project()
                    .db
                    .element(id)
                    .is_some_and(|r| r.qualifier() == q)
                {
                    Some(Target::Item {
                        qualifier: q,
                        item: id,
                    })
                } else {
                    Some(Target::Catalog { qualifier: q })
                }
            }
            View::Reports => Some(Target::Report {
                report: self.report.id,
            }),
            View::Matrix => Some(Target::Matrix {
                attribute: self.catalog.projection,
            }),
            View::Charts => Some(Target::Chart {
                chart: self.charts.id,
                set: self.project().db.is_chart_set(self.charts.id),
            }),
            _ => None,
        }
    }
    pub(super) fn refresh_map(&mut self) {
        if self.map.revision != Some(self.doc.revision()) {
            self.map.nav = Navigator::new(self.project());
            self.map.left.last = None;
            self.map.dest.last = None;
            self.map.cache = PathCache::default();
            self.map.revision = Some(self.doc.revision());
            let state = &mut self.map;
            let valid = |t: &Target| state.nav.entry(*t).is_some();
            state.place.object = state
                .place
                .object
                .filter(valid)
                .or_else(|| state.nav.index.entries.first().map(|e| e.target));
            state.place.to = state.place.to.filter(valid);
        }
    }
    pub(super) fn begin_map(&mut self) {
        let start = self.current_object();
        self.refresh_map();
        if let Some(t) = start.filter(|t| self.map.nav.entry(*t).is_some()) {
            self.map.place = Place::at(t);
            self.map.filter.clear();
            self.map.dest = Picker::default();
            self.map.left.text.clear();
            self.map.pending = true;
        }
    }
    pub(super) fn restore_map(&mut self, place: Place) -> bool {
        self.refresh_map();
        if let Some(t) = place.object
            && self.map.nav.entry(t).is_none()
        {
            return false;
        }
        self.switch(View::Navigator);
        self.map.place = place;
        self.map.place.to = place.to.filter(|t| self.map.nav.entry(*t).is_some());
        self.map.pending = true;
        self.map.filter.clear();
        self.map.left.text.clear();
        true
    }
    fn map_pick(&mut self, pick: Pick) {
        match pick {
            Pick::Open(t) => self.open_target(t, false),
            Pick::Trace(page, id) => {
                self.go(page, Some(Selection::Arrow(id)));
                self.trace_arrow(id);
            }
            Pick::List => {
                self.map.place.mode = Mode::List;
                self.map.filter.clear();
            }
            Pick::Card(t) => {
                if self.map.place.object != Some(t) {
                    self.remember_location();
                    self.map.place = Place {
                        mode: if self.map.place.mode == Mode::List {
                            Mode::List
                        } else {
                            Mode::Map
                        },
                        ..Place::at(t)
                    };
                    self.map.pending = true;
                    self.map.filter.clear();
                    self.map.left.text.clear();
                }
            }
            Pick::Swap => {
                self.remember_location();
                let state = &mut self.map;
                std::mem::swap(&mut state.place.object, &mut state.place.to);
                state.left.text.clear();
                state.pending = true;
            }
            Pick::Path(t) => {
                self.map.place.to = Some(t);
                self.map.place.mode = Mode::Path;
            }
        }
    }
    pub(super) fn map_tree(&mut self, ui: &mut Ui) {
        self.refresh_map();
        let state = &mut self.map;
        let input = state.left.field(ui, &state.nav, "Найти объект");
        let matches = &state.left.matches;
        let object = state.place.object;
        let mut next = if input {
            matches.first().copied().map(Pick::Card)
        } else {
            None
        };
        let count = matches.len();
        ui.label(subtle(format!("Объектов {count}")));
        let mut view = ScrollArea::vertical()
            .id_salt("map-objects")
            .auto_shrink([false, false]);
        if state.left.changed {
            view = view.vertical_scroll_offset(0.);
        }
        if state.pending || input {
            if let Some(t) = object
                && let Some(n) = matches.iter().position(|&i| i == t)
            {
                view = view.vertical_scroll_offset(
                    (n as f32 * 45. - ui.available_height() * 0.35).max(0.),
                );
            }
            state.pending = false;
        }
        ui.spacing_mut().item_spacing.y = 3.;
        view.show_rows(ui, 42., count, |ui, range| {
            for &t in &matches[range] {
                if let Some(e) = state.nav.entry(t) {
                    let response = picker_row(ui, e, Some(t) == object, false);
                    if let Some(pick) = choice(ui, &response, t) {
                        next = Some(pick);
                    }
                }
            }
        });
        if let Some(pick) = next {
            self.map_pick(pick);
        }
    }
    pub(super) fn map_panel(&mut self, ui: &mut Ui) {
        self.refresh_map();
        let state = &mut self.map;
        let Some(entry) = state.place.object.and_then(|t| state.nav.entry(t)) else {
            ui.centered_and_justified(|ui| {
                ui.label("Добавьте модель или классификатор, чтобы увидеть связи проекта.")
            });
            return;
        };
        let mut pick = None;
        let full_map = ui.available_width() >= 764. && ui.available_height() >= 364.;
        ui.horizontal_wrapped(|ui| {
            ui.heading("Навигатор");
            ui.add_space(12.);
            for (mode, title) in [
                (Mode::Map, "Карта"),
                (Mode::List, "Список"),
                (Mode::Path, "Найти путь"),
            ] {
                if ui
                    .selectable_value(&mut state.place.mode, mode, title)
                    .changed()
                    && mode == Mode::Path
                    && state.place.to.is_none()
                {
                    state.dest.focus = true;
                }
            }
            if state.place.mode != Mode::Map || !full_map {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary(ui, "Открыть   F4")
                        .on_hover_text("Перейти к объекту в редакторе")
                        .clicked()
                    {
                        pick = Some(Pick::Open(entry.target));
                    }
                });
            }
        });
        ui.separator();
        let result = match state.place.mode {
            Mode::Map if full_map && ui.available_height() >= 314. => map(ui, &state.nav, entry),
            Mode::Map => compact_map(ui, &state.nav, entry),
            Mode::List => list(ui, &state.nav, entry, &mut state.filter),
            Mode::Path => path(
                ui,
                &state.nav,
                entry,
                &mut state.place,
                &mut state.dest,
                &mut state.cache,
            ),
        };
        if let Some(action) = pick.or(result) {
            self.map_pick(action);
        }
    }
    #[cfg(feature = "screenshot")]
    pub(super) fn map_test(&mut self, path: bool) {
        self.switch(View::Navigator);
        let start = if path { "Оператор" } else { "A111" };
        if let Ok(t) = self
            .map
            .nav
            .resolve(start)
            .or_else(|_| self.map.nav.resolve("A1"))
        {
            self.map_pick(Pick::Card(t));
        }
        if path && let Ok(t) = self.map.nav.resolve("Заявка на сборку") {
            self.map_pick(Pick::Path(t));
        }
    }
}

fn card(ui: &Ui, r: egui::Rect, e: &Entry, link: &Link, ordinal: usize) -> Response {
    let response = hit(ui, r, e, ("connection", ordinal, link.inbound));
    let hover = response.hovered() || response.has_focus();
    let (main, bg) = if link.inbound {
        (palette().ocean, palette().mint)
    } else {
        (palette().purple, palette().lilac)
    };
    let p = ui.painter();
    p.rect(
        r,
        9.,
        palette().paper,
        Stroke::new(1.3_f32, if hover { main } else { palette().line }),
        StrokeKind::Inside,
    );
    let center = r.left_center() + vec2(23., 0.);
    let rect = egui::Rect::from_center_size(center, Vec2::splat(30.));
    p.rect_filled(rect, 7., bg);
    glyph(p, rect.shrink(5.), main, glyph_for(e.target));
    let origin = center + vec2(24., 0.);
    let right = r.right() - 9.;
    let mut role = short(&link.role);
    if link.relation == Relation::Matrix
        && let Some((name, suffix)) = role.rsplit_once(" · ")
        && suffix.len() <= 8
    {
        role = format!("{suffix}  ·  {name}");
    }
    label_at(ui, origin - vec2(0., 18.), right, &role, 12., true, main);
    label_at(
        ui,
        origin,
        right,
        &heading(e),
        14.5,
        true,
        if hover { main } else { palette().ink },
    );
    label_at(
        ui,
        origin + vec2(0., 18.),
        right,
        &detail(e),
        12.,
        false,
        palette().muted,
    );
    response
}
fn action(ui: &Ui, r: egui::Rect, label: &str, key: impl std::hash::Hash, accent: Color) -> bool {
    let response = ui.interact(r, ui.id().with(key), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let hover = response.hovered() || response.has_focus();
    ui.painter()
        .rect_filled(r, 6., if hover { accent } else { palette().select });
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        bold_font(13.),
        if hover { palette().paper } else { accent },
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}
fn hero(ui: &Ui, rect: egui::Rect, e: &Entry) -> Option<Pick> {
    let p = ui.painter();
    p.rect_filled(
        rect.translate(vec2(0., 3.)),
        12.,
        Color::from_black_alpha(12),
    );
    p.rect(
        rect,
        12.,
        palette().paper,
        Stroke::new(1.8_f32, palette().accent),
        StrokeKind::Inside,
    );
    let r = rect.shrink(14.);
    let icon = egui::Rect::from_min_size(r.min, Vec2::splat(34.));
    p.rect_filled(icon, 8., palette().select);
    glyph(p, icon.shrink(5.), palette().accent, glyph_for(e.target));
    let kind = if e.code.is_empty() {
        e.target.kind().to_string()
    } else {
        format!("{} · {}", e.target.kind(), e.code)
    };
    label_at(
        ui,
        icon.right_center() + vec2(10., 0.),
        r.right(),
        &kind,
        13.2,
        true,
        palette().accent,
    );
    let mut job =
        egui::text::LayoutJob::simple(short(&e.title), bold_font(17.5), palette().ink, r.width());
    job.wrap.max_rows = 3;
    job.wrap.break_anywhere = false;
    let galley = p.layout_job(job);
    p.galley(r.min + vec2(0., 44.), galley, palette().ink);
    let y = r.bottom() - 31.;
    label_at(
        ui,
        pos2(r.left(), y - 20.),
        r.right(),
        &short(&e.context),
        12.5,
        false,
        palette().muted,
    );
    let hit = ui.interact(
        egui::Rect::from_min_max(r.min, pos2(r.right(), y - 3.)),
        ui.id().with("main-card"),
        Sense::hover(),
    );
    hit.on_hover_text(help(e));
    let button = egui::Rect::from_min_max(pos2(r.left(), y), r.max);
    if let Target::Arrow { page, arrow } = e.target {
        if action(ui, button, "Путь потока", "trace", palette().accent) {
            return Some(Pick::Trace(page, arrow));
        }
    } else if action(
        ui,
        button,
        "Открыть в редакторе   F4",
        "open",
        palette().accent,
    ) {
        return Some(Pick::Open(e.target));
    }
    None
}
fn map(ui: &mut Ui, n: &Navigator, current: &Entry) -> Option<Pick> {
    let mut sides = [vec![], vec![]];
    for link in n.links(current.target) {
        sides[usize::from(!link.inbound)].push(link);
    }
    let h = ui.available_height();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let board = r.shrink(1.);
    let p = ui.painter();
    let half = (board.width() * 0.265).clamp(210., 298.);
    let mid = egui::Rect::from_center_size(board.center(), vec2(half, 218.));
    let gap = (board.width() * 0.049).clamp(32., 70.);
    let w = (board.width() - mid.width()) * 0.5 - gap;
    let capacity = ((h - 76.) / 80.).floor().max(1.) as usize;
    let mut next = None;
    for (i, column) in sides.iter().enumerate() {
        let left = i == 0;
        let (heading, main, line) = if left {
            (
                "Входящие",
                palette().ocean,
                tone([146, 201, 194], [49, 118, 120]),
            )
        } else {
            (
                "Исходящие",
                palette().purple,
                tone([194, 174, 230], [108, 88, 146]),
            )
        };
        let count = capacity.min(column.len());
        let x = if left {
            board.left()
        } else {
            board.right() - w
        };
        let top = board.center().y - 40. * count.max(1) as f32;
        label_at(
            ui,
            pos2(x + 2., top - 17.),
            x + w,
            &format!("{heading}   ·   {}", column.len()),
            13.5,
            true,
            main,
        );
        if column.is_empty() {
            label_at(
                ui,
                pos2(x + 4., top + 35.),
                x + w,
                "Нет связей",
                13.,
                false,
                palette().muted,
            );
        }
        let source = if left {
            mid.left_center()
        } else {
            mid.right_center()
        };
        for (j, &link) in column.iter().take(count).enumerate() {
            let Some(entry) = n.entry(link.target) else {
                continue;
            };
            let rect = egui::Rect::from_min_size(pos2(x, top + j as f32 * 80.), vec2(w, 70.));
            let hit = card(ui, rect, entry, link, j);
            let edge = if left {
                rect.right_center()
            } else {
                rect.left_center()
            };
            let dx = vec2(0.52 * (edge.x - source.x), 0.);
            let active = hit.hovered() || hit.has_focus();
            let c = if active { main } else { line };
            let pen = Stroke::new(if active { 2.6_f32 } else { 1.5 }, c);
            p.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [source, source + dx, edge - dx, edge],
                false,
                Color::TRANSPARENT,
                pen,
            ));
            p.circle(edge, 3., palette().paper, Stroke::new(1.5_f32, c));
            if let Some(pick) = choice(ui, &hit, entry.target) {
                next = Some(pick);
            }
        }
        if count < column.len()
            && action(
                ui,
                egui::Rect::from_min_size(pos2(x, top + 80. * count as f32), vec2(w, 28.)),
                &format!("Ещё {}  ·  Весь список", column.len() - count),
                ("all", i),
                palette().accent,
            )
        {
            next = Some(Pick::List);
        }
    }
    let center = hero(ui, mid, current);
    if sides.iter().all(Vec::is_empty) {
        p.text(
            mid.center_bottom() + vec2(0., 28.),
            Align2::CENTER_CENTER,
            "У этого объекта пока нет связей",
            FontId::proportional(13.),
            palette().muted,
        );
    }
    center.or(next)
}
fn top_card(ui: &mut Ui, e: &Entry) -> Option<Pick> {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 68.), Sense::hover());
    let response = hit(ui, r, e, ("active", e.target));
    ui.painter().rect(
        r,
        9.,
        palette().paper,
        Stroke::new(
            1.2_f32,
            if response.hovered() {
                palette().accent
            } else {
                palette().line
            },
        ),
        StrokeKind::Inside,
    );
    let icon = egui::Rect::from_center_size(r.left_center() + vec2(32., 0.), Vec2::splat(40.));
    ui.painter().rect_filled(icon, 9., palette().select);
    glyph(
        ui.painter(),
        icon.shrink(8.),
        palette().accent,
        glyph_for(e.target),
    );
    let origin = r.left_center() + vec2(64., 0.);
    label_at(
        ui,
        origin - vec2(0., 10.),
        r.right() - 16.,
        &heading(e),
        16.,
        true,
        palette().ink,
    );
    label_at(
        ui,
        origin + vec2(0., 11.),
        r.right() - 16.,
        &detail(e),
        13.,
        false,
        palette().muted,
    );
    response.clicked().then_some(Pick::Open(e.target))
}
/// In a narrow window keep the current object visible and put both
/// directions below it. Each side can be scrolled independently.
fn compact_map(ui: &mut Ui, n: &Navigator, entry: &Entry) -> Option<Pick> {
    let mut next = top_card(ui, entry);
    let mut sides = [vec![], vec![]];
    for link in n.links(entry.target) {
        sides[usize::from(!link.inbound)].push(link);
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
    let start = r.center_top() - vec2(0., ui.spacing().item_spacing.y);
    let p = ui.painter();
    for (i, color) in [palette().ocean, palette().purple].into_iter().enumerate() {
        let x = r.left() + r.width() * (0.25 + 0.5 * i as f32);
        p.add(egui::Shape::line(
            vec![
                start,
                r.center(),
                pos2(x, r.center().y),
                pos2(x, r.bottom()),
            ],
            Stroke::new(1.3_f32, color.gamma_multiply(0.6)),
        ));
        p.circle_filled(pos2(x, r.bottom()), 2.8, color);
    }
    ui.columns(2, |cols| {
        for (i, col) in cols.iter_mut().enumerate() {
            let links = &sides[i];
            let (title, color) = if i == 0 {
                ("Входящие", palette().ocean)
            } else {
                ("Исходящие", palette().purple)
            };
            col.vertical_centered(|ui| {
                ui.label(bold(format!("{title}   ·   {}", links.len()), 13.5).color(color));
            });
            col.spacing_mut().item_spacing.y = 7.;
            ScrollArea::vertical()
                .id_salt(("branch", entry.target, i))
                .auto_shrink([false, false])
                .show_rows(col, 70., links.len(), |ui, range| {
                    for j in range {
                        let link = links[j];
                        if let Some(e) = n.entry(link.target) {
                            let (r, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 70.),
                                Sense::hover(),
                            );
                            let response = card(ui, r, e, link, j);
                            if let Some(pick) = choice(ui, &response, e.target) {
                                next = Some(pick);
                            }
                        }
                    }
                });
        }
    });
    next
}
fn list(ui: &mut Ui, n: &Navigator, entry: &Entry, filter: &mut String) -> Option<Pick> {
    let mut next = top_card(ui, entry);
    let query_changed = ui
        .horizontal(|ui| {
            let r = ui.add_sized(
                vec2((ui.available_width() - 160.).max(110.), 29.),
                egui::TextEdit::singleline(filter)
                    .hint_text("Фильтр по связи или названию")
                    .margin(egui::Margin::symmetric(8, 5)),
            );
            let reset = ui
                .add_enabled(!filter.is_empty(), egui::Button::new("×"))
                .clicked();
            if reset {
                filter.clear();
            }
            if let Target::Arrow { page, arrow } = entry.target
                && ui.link("Путь потока").clicked()
            {
                next = Some(Pick::Trace(page, arrow));
            }
            r.changed() || reset
        })
        .inner;
    let q = filter.trim().to_lowercase();
    let rows = n
        .links(entry.target)
        .filter_map(|link| {
            let e = n.entry(link.target)?;
            if q.is_empty()
                || link.role.to_lowercase().contains(&q)
                || heading(e).to_lowercase().contains(&q)
                || detail(e).to_lowercase().contains(&q)
            {
                Some((link, e))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    ui.label(subtle(format!(
        "Связей {}   ·   Щелчок открывает карточку. Ctrl+щелчок — объект в редакторе.",
        rows.len()
    )));
    let mut view = ScrollArea::vertical()
        .id_salt(("links", entry.target))
        .auto_shrink([false, false]);
    if query_changed {
        view = view.vertical_scroll_offset(0.);
    }
    ui.spacing_mut().item_spacing.y = 6.;
    view.show_rows(ui, 70., rows.len(), |ui, range| {
        for i in range {
            let (link, e) = rows[i];
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 70.), Sense::hover());
            let hit = card(ui, r, e, link, i);
            if let Some(pick) = choice(ui, &hit, e.target) {
                next = Some(pick);
            }
        }
    });
    next
}
fn path(
    ui: &mut Ui,
    n: &Navigator,
    entry: &Entry,
    place: &mut Place,
    dest: &mut Picker,
    cache: &mut PathCache,
) -> Option<Pick> {
    let mut next = top_card(ui, entry);
    ui.add_space(5.);
    if let Some(to) = place.to.filter(|t| n.entry(*t).is_some()) {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut place.structure, "Учитывать общие листы и группы");
            if ui.button("Сменить цель").clicked() {
                place.to = None;
                dest.focus = true;
            }
            if ui.button("Поменять местами").clicked() {
                next = Some(Pick::Swap);
            }
        });
        let Some(path) = cache.get(n, entry.target, to, place.structure) else {
            ui.add_space(10.);
            if let Some(end) = n.entry(to) {
                ui.label(bold(format!("До «{}» нет пути", short(&end.title)), 15.));
            }
            ui.label(subtle(
                "Выберите другую цель или включите поиск по расположению объектов.",
            ));
            return next;
        };
        ui.horizontal(|ui| {
            ui.label(subtle(format!("Шагов до цели {}", path.len())));
            if ui.link("Скопировать путь").clicked() {
                let mut text = entry.label();
                for link in path {
                    if let Some(e) = n.entry(link.target) {
                        text.push_str(&format!("\n{}  →  {}", link.role, e.label()));
                    }
                }
                ui.ctx().copy_text(text);
            }
        });
        ui.spacing_mut().item_spacing.y = 12.;
        ScrollArea::vertical()
            .id_salt(("path", entry.target, to))
            .auto_shrink([false, false])
            .show_rows(ui, 70., path.len(), |ui, range| {
                for i in range {
                    let link = &path[i];
                    let Some(e) = n.entry(link.target) else {
                        continue;
                    };
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 70.), Sense::hover());
                    let x = r.left() + 18.;
                    let c = pos2(x, r.center().y);
                    let p = ui.painter();
                    p.line_segment(
                        [
                            pos2(x, r.top() - 7.),
                            pos2(
                                x,
                                if i == path.len() - 1 {
                                    c.y
                                } else {
                                    r.bottom() + 7.
                                },
                            ),
                        ],
                        Stroke::new(1.5_f32, palette().line),
                    );
                    p.circle_filled(
                        c,
                        14.,
                        if i == path.len() - 1 {
                            palette().ocean
                        } else {
                            palette().accent
                        },
                    );
                    p.text(
                        c,
                        Align2::CENTER_CENTER,
                        (i + 1).to_string(),
                        bold_font(13.),
                        palette().paper,
                    );
                    let r = egui::Rect::from_min_max(r.min + vec2(46., 0.), r.max);
                    let response = card(ui, r, e, link, i);
                    if let Some(action) = choice(ui, &response, e.target) {
                        next = Some(action);
                    }
                }
            });
    } else {
        ui.label(bold("До какого объекта найти путь?", 15.));
        let input = dest.field(ui, n, "Имя, код листа или номер объекта");
        let matches = dest
            .matches
            .iter()
            .copied()
            .filter(|&t| t != entry.target)
            .collect::<Vec<_>>();
        if matches.is_empty() {
            ui.label(subtle("Объект не найден"));
        }
        if input && let Some(&t) = matches.first() {
            next = Some(Pick::Path(t));
        }
        ui.spacing_mut().item_spacing.y = 4.;
        let mut area = ScrollArea::vertical()
            .id_salt("dest")
            .auto_shrink([false, false]);
        if dest.changed {
            area = area.vertical_scroll_offset(0.);
        }
        area.show_rows(ui, 49., matches.len(), |ui, range| {
            for &t in &matches[range] {
                if let Some(e) = n.entry(t)
                    && picker_row(ui, e, false, true).clicked()
                {
                    next = Some(Pick::Path(t));
                }
            }
        });
    }
    next
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changing_ownership_and_undo_invalidate_a_visible_path() {
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Example(tamus::templates::Example::Order));
        app.switch(View::Navigator);
        let a = app.map.nav.resolve("Оператор").unwrap();
        let b = app.map.nav.resolve("Принять заказ").unwrap();
        app.map_pick(Pick::Card(a));
        app.map_pick(Pick::Path(b));
        let steps = |app: &mut Editor| {
            app.refresh_map();
            app.map
                .cache
                .get(&app.map.nav, a, b, false)
                .map(|p| p.len())
        };
        assert_eq!(steps(&mut app), Some(1));
        app.edit_page("Снять ответственного", |d| {
            d.blocks[0].owner = -1
        });
        assert_eq!(steps(&mut app), None);
        app.history(false);
        assert_eq!(steps(&mut app), Some(1));
        app.map_pick(Pick::Swap);
        assert_eq!(app.map.place.object, Some(b));
        assert_eq!(app.map.place.to, Some(a));
        app.navigate_history(false);
        assert_eq!(app.map.place.object, Some(a));
        assert_eq!(app.map.place.to, Some(b));
        assert_eq!(app.map.place.mode, Mode::Path);
        assert!(!app.doc.dirty());
    }
}
