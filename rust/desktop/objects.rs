//! Lists and the inspector read the same Session selection as the drawing.
//! Names are never keys. Only visible rows need a (potentially large) trace.
use super::*;
mod tree;
use egui::{Align, Frame, Layout, ScrollArea, Sense, TopBottomPanel};
use std::collections::BTreeMap;
use tamus::trace::{Graph, Segment, Terminal};

#[derive(Default)]
pub(super) struct Board {
    pub assistant: bool,
    pub focus: bool,
    pub matrix: bool,
    pub objects: Objects,
    pub collapsed: bool,
    pub hide_root: bool,
    pub hide_models: bool,
    pub leaves: tree::Leaves,
}

#[derive(Default)]
pub(super) struct Objects {
    blocks: bool,
    bounds: Option<egui::Rect>,
    key: Option<(Id, u64)>,
    selected: Option<Selection>,
    focus: Option<Selection>,
    edit: Option<Rename>,
    rows: Vec<Row>,
    codes: BTreeMap<Id, String>,
    inspector: Option<(Id, Route)>,
}

struct Rename {
    page: Id,
    target: Selection,
    revision: u64,
    name: String,
    focus: bool,
    scope: String,
}

pub(super) struct Route {
    pub ends: [Vec<Terminal>; 2],
    pub kind: &'static str,
}

pub(super) fn order(a: &tamus::Arrow, n: Notation) -> u8 {
    match (a.a, a.b) {
        (End::Border(Side::Top, _), _) | (_, End::Block(_, Side::Top, _))
            if n == Notation::Idef0 =>
        {
            3
        }
        (End::Border(Side::Bottom, _), _) | (_, End::Block(_, Side::Bottom, _))
            if n == Notation::Idef0 =>
        {
            4
        }
        (End::Border(..), _) => 0,
        (_, End::Border(..)) => 2,
        _ => 1,
    }
}

fn arrow_kind(page: &Page, arrow: &tamus::Arrow) -> &'static str {
    if page.notation == Notation::Idef0 {
        match (arrow.a, arrow.b) {
            (End::Border(Side::Top, _), _) | (_, End::Block(_, Side::Top, _)) => {
                return "Управляющая";
            }
            (End::Border(Side::Bottom, _), _) | (_, End::Block(_, Side::Bottom, _)) => {
                return "Ресурсная";
            }
            _ => {}
        }
    }
    if matches!(arrow.a, End::Border(..)) || matches!(arrow.b, End::Border(..)) {
        "Внешняя"
    } else if matches!(arrow.a, End::Free(..)) || matches!(arrow.b, End::Free(..)) {
        "Свободная"
    } else if matches!(arrow.a, End::Joint(..)) || matches!(arrow.b, End::Joint(..)) {
        "Ветвление"
    } else {
        "Внутренняя"
    }
}

impl Route {
    fn new(g: &Graph<'_>, page: &Page, arrow: &tamus::Arrow, codes: &BTreeMap<Id, String>) -> Self {
        let mut ends = g
            .trace(Segment::new(page.id, arrow.id))
            .map(|r| [r.sources, r.destinations])
            .unwrap_or_default();
        // An external entity or store has no process code in Graph. Use
        // the same local label as the block table only on this sheet.
        for t in ends.iter_mut().flatten() {
            if let Some(id) = t.block
                && t.segment.page == page.id
                && t.block_code.is_empty()
            {
                t.block_code = codes.get(&id).cloned().unwrap_or_else(|| format!("#{id}"));
            }
        }
        Self {
            ends,
            kind: arrow_kind(page, arrow),
        }
    }
    fn text(&self, which: usize, page: Id) -> String {
        let values = self.ends[which]
            .iter()
            .map(|t| {
                if t.block.is_none()
                    && t.segment.page == page
                    && t.stop == tamus::trace::Stop::Boundary
                {
                    return "—".to_owned();
                }
                terminal_label(t)
            })
            .collect::<Vec<_>>();
        if values.is_empty() {
            "Нет конца".into()
        } else {
            values.join(", ")
        }
    }
}

pub(super) fn terminal_label(t: &Terminal) -> String {
    format!(
        "{}  {}",
        if t.block_code.is_empty() {
            &t.code
        } else {
            &t.block_code
        },
        t.name
    )
}

fn symbols(p: &Page) -> impl Iterator<Item = (usize, String)> {
    let mut store = 0;
    p.blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| !b.process())
        .map(move |(i, b)| {
            let code = if b.kind == 1002 {
                store += 1;
                format!("D{store}")
            } else {
                format!("#{}", b.id)
            };
            (i, code)
        })
}

pub(super) fn block_glyph(block: &tamus::Block) -> Glyph {
    if block.kind == 1002 {
        Glyph::Rows
    } else if block.process() {
        Glyph::Process
    } else {
        Glyph::Block
    }
}

struct Row {
    target: Selection,
    icon: Glyph,
    data: [String; 4],
    route: Option<Route>,
}

impl Objects {
    fn sync(&mut self, doc: &Session) {
        let key = (doc.page_id(), doc.revision());
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        self.edit = None;
        self.focus = None;
        self.rows.clear();
        self.codes.clear();
        self.inspector = None;
        if let Some(model) = doc.model() {
            self.codes
                .extend(model.tree().into_iter().map(|n| (n.id, n.code)));
        }
        let Some(p) = doc.page() else { return };
        // Store numbers are local to the rendered sheet. They are labels
        // only, just like process codes. Identity stays with the block ID.
        self.codes
            .extend(symbols(p).map(|(i, code)| (p.blocks[i].id, code)));
        if self.blocks {
            for b in &p.blocks {
                let code = self
                    .codes
                    .get(&b.id)
                    .cloned()
                    .unwrap_or_else(|| format!("#{}", b.id));
                let kind = model::TYPES
                    .iter()
                    .find(|t| t.0 == b.kind)
                    .map_or("Другой", |t| t.1);
                self.rows.push(Row {
                    target: Selection::Block(b.id),
                    icon: block_glyph(b),
                    data: [
                        b.name.clone(),
                        code,
                        kind.into(),
                        format!("{:.0} × {:.0}", b.rect.w, b.rect.h),
                    ],
                    route: None,
                });
            }
        } else {
            let mut arrows = p.arrows.iter().collect::<Vec<_>>();
            arrows.sort_by_key(|a| order(a, p.notation));
            for a in arrows {
                self.rows.push(Row {
                    target: Selection::Arrow(a.id),
                    icon: Glyph::Forward,
                    data: [
                        a.name.clone(),
                        String::new(),
                        String::new(),
                        arrow_kind(p, a).into(),
                    ],
                    route: None,
                });
            }
        }
    }
    fn ensure_routes(&mut self, doc: &Session, range: std::ops::Range<usize>) {
        if self.blocks {
            return;
        }
        let (Some(m), Some(p)) = (doc.model(), doc.page()) else {
            return;
        };
        let mut graph = None;
        for row in &mut self.rows[range] {
            if row.route.is_none()
                && let Selection::Arrow(id) = row.target
                && let Some(a) = p.arrow(id)
            {
                let route = Route::new(
                    graph.get_or_insert_with(|| Graph::new(m)),
                    p,
                    a,
                    &self.codes,
                );
                row.data[1] = route.text(0, p.id);
                row.data[2] = route.text(1, p.id);
                row.route = Some(route);
            }
        }
    }
    pub(super) fn route(&mut self, doc: &Session, id: Id) -> Option<&Route> {
        self.sync(doc);
        if self.blocks {
            if self.inspector.as_ref().is_none_or(|(last, _)| *last != id) {
                let p = doc.page()?;
                self.inspector = Some((
                    id,
                    Route::new(&Graph::new(doc.model()?), p, p.arrow(id)?, &self.codes),
                ));
            }
            return self.inspector.as_ref().map(|(_, r)| r);
        }
        let i = self
            .rows
            .iter()
            .position(|row| row.target == Selection::Arrow(id))?;
        self.ensure_routes(doc, i..i + 1);
        self.rows[i].route.as_ref()
    }
    pub(super) fn codes(&mut self, doc: &Session) -> &BTreeMap<Id, String> {
        self.sync(doc);
        &self.codes
    }

    fn change_tab(&mut self, blocks: bool) {
        if self.blocks != blocks {
            self.blocks = blocks;
            self.key = None;
            self.edit = None;
            self.focus = None;
        }
    }
    fn start(&mut self, doc: &Session, target: Selection) {
        let Some(page) = doc.page() else { return };
        let (name, scope) = match target {
            Selection::Arrow(id) => {
                let Some(a) = page.arrow(id) else { return };
                let count = doc
                    .project()
                    .models
                    .iter()
                    .flat_map(|m| m.pages.values())
                    .flat_map(|d| &d.arrows)
                    .filter(|b| a.stream >= 0 && !b.alternative && b.stream == a.stream)
                    .count();
                let scope = if a.alternative || a.stream < 0 {
                    "Только эта подпись".into()
                } else if count > 1 {
                    format!("Общее имя · связанных подписей {count}")
                } else {
                    "Название потока".into()
                };
                (a.name.clone(), scope)
            }
            Selection::Block(id) => {
                let Some(b) = page.block(id) else { return };
                (b.name.clone(), "Название блока".into())
            }
            _ => return,
        };
        self.edit = Some(Rename {
            page: page.id,
            target,
            revision: doc.revision(),
            name,
            focus: true,
            scope,
        });
    }
    fn follow_selection(&mut self, doc: &Session) -> bool {
        let current = doc.selected();
        if self.selected == current && self.key.is_some_and(|(id, _)| id == doc.page_id()) {
            return false;
        }
        self.selected = current;
        if self.focus != current {
            self.focus = None;
            self.edit = None;
        }
        match current {
            Some(Selection::Block(_)) => self.change_tab(true),
            Some(Selection::Arrow(_)) => self.change_tab(false),
            _ => {}
        }
        true
    }
    fn list(&mut self, ui: &mut Ui, doc: &Session, writable: bool, reveal: bool) -> TableAction {
        self.sync(doc);
        let room = ui.available_rect_before_wrap();
        let reveal = reveal
            || self
                .bounds
                .is_some_and(|prev| prev.height() > room.height() + 1.);
        self.bounds = Some(room);
        let mut action = TableAction::None;
        let h = ROW_HEIGHT;
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let labels = if self.blocks {
            ["Название", "Код", "Тип блока", "Размер"]
        } else {
            ["Название", "Откуда", "Куда", "Тип"]
        };
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        let w = head.width();
        let col0 = (w * 0.055).clamp(28., 45.);
        let rest = w - col0;
        let name_width = if self.blocks { 0.36 } else { 0.27 };
        let cols = [
            0.,
            col0,
            col0 + rest * name_width,
            col0 + rest * 0.515,
            col0 + rest * 0.76,
            w,
        ];
        let cell = |r: egui::Rect, k: usize| {
            egui::Rect::from_min_max(
                pos2(head.left() + cols[k], r.top()),
                pos2(head.left() + cols[k + 1], r.bottom()),
            )
        };
        let rule = Stroke::new(1_f32, palette().line);
        let borders = |ui: &Ui, r: egui::Rect| {
            for c in 1..5 {
                let b = cell(r, c);
                ui.painter()
                    .line_segment([b.left_top(), b.left_bottom()], rule);
            }
            ui.painter()
                .line_segment([r.left_bottom(), r.right_bottom()], rule);
        };
        ui.painter().rect_filled(head, 0., palette().base);
        borders(ui, head);
        ui.painter().text(
            cell(head, 0).center(),
            egui::Align2::CENTER_CENTER,
            "#",
            bold_font(13.),
            palette().muted,
        );
        for (i, t) in labels.iter().enumerate() {
            let b = cell(head, i + 1);
            label_at(
                ui,
                b.left_center() + vec2(10., 0.),
                b.right() - 3.,
                t,
                if w >= 675. { 14. } else { 13. },
                true,
                palette().ink,
            );
        }
        if self.rows.is_empty() {
            ui.add_space(12.);
            ui.centered_and_justified(|ui| {
                ui.label(subtle(if self.blocks {
                    "На листе пока нет блоков"
                } else {
                    "На листе пока нет стрелок"
                }))
            });
            return action;
        }
        let mut list = ScrollArea::vertical()
            .id_salt(("objects", doc.page_id(), self.blocks))
            .auto_shrink([false, false]);
        if (reveal || self.edit.as_ref().is_some_and(|e| e.focus))
            && let Some(i) = self
                .rows
                .iter()
                .position(|r| Some(r.target) == doc.selected())
        {
            let count = (ui.available_height() / h).floor().max(1.) as usize;
            list = list.vertical_scroll_offset(i.saturating_sub(count / 2) as f32 * h);
        }
        list.show_rows(ui, h, self.rows.len(), |ui, range| {
            self.ensure_routes(doc, range.clone());
            for index in range {
                let row = &self.rows[index];
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
                let edit = self.edit.as_ref().is_some_and(|e| e.target == row.target);
                let object = match row.target {
                    Selection::Arrow(id) | Selection::Block(id) => id,
                    Selection::Note(_) => unreachable!(),
                };
                let key = (doc.page_id(), self.blocks, object);
                let hit = ui.interact(
                    r,
                    ui.id().with(("row", key)),
                    if edit { Sense::hover() } else { Sense::click() },
                );
                let selected = doc.selection().contains(&row.target);
                let info = format!(
                    "{} · {}  →  {} · {}",
                    row.data[0], row.data[1], row.data[2], row.data[3]
                );
                selectable_name(&hit, &info, selected);
                if selected || hit.hovered() || hit.has_focus() {
                    ui.painter().rect_filled(
                        r,
                        0.,
                        if selected {
                            palette().select
                        } else {
                            palette().board
                        },
                    );
                    if selected {
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(r.min, vec2(2., h)),
                            0.,
                            palette().accent,
                        );
                    }
                }
                borders(ui, r);
                ui.painter().text(
                    cell(r, 0).center(),
                    egui::Align2::CENTER_CENTER,
                    index + 1,
                    FontId::proportional(12.5),
                    palette().muted,
                );
                for (i, v) in row.data.iter().enumerate() {
                    let b = cell(r, i + 1);
                    if edit
                        && i == 0
                        && let Some(e) = &mut self.edit
                    {
                        let field = egui::TextEdit::singleline(&mut e.name)
                            .id_salt(("object-name", key, e.revision))
                            .desired_width(b.width() - 6.)
                            .clip_text(true);
                        let response = ui.put(b.shrink(1.), field);
                        if e.focus {
                            response.request_focus();
                            if let Some(mut state) =
                                egui::TextEdit::load_state(ui.ctx(), response.id)
                            {
                                state
                                    .cursor
                                    .set_char_range(Some(egui::text::CCursorRange::two(
                                        egui::text::CCursor::new(0),
                                        egui::text::CCursor::new(e.name.chars().count()),
                                    )));
                                state.store(ui.ctx(), response.id);
                            }
                            e.focus = false;
                        } else if response.lost_focus() {
                            action = TableAction::Cancel;
                        }
                        response.on_hover_text(&e.scope);
                        continue;
                    }
                    let mut at = b.left_center() + vec2(9., 0.);
                    if (i == 0 || i == 3 && !self.blocks) && b.width() >= 87. {
                        let color = if self.blocks {
                            palette().success
                        } else if i == 0 {
                            palette().accent
                        } else {
                            match v.as_str() {
                                "Управляющая" => palette().purple,
                                "Ресурсная" => palette().amber,
                                _ => palette().success,
                            }
                        };
                        glyph(
                            ui.painter(),
                            egui::Rect::from_center_size(at + vec2(8., 0.), Vec2::splat(17.)),
                            color,
                            row.icon,
                        );
                        at.x += 23.;
                    }
                    label_at(
                        ui,
                        at,
                        b.right() - 6.,
                        &v.replace(['\r', '\n'], " "),
                        if w >= 675. { 14. } else { 13. },
                        false,
                        palette().ink,
                    );
                }
                if hit.clicked() {
                    let rename = writable
                        && self.focus == Some(row.target)
                        && (hit.double_clicked() || hit.triple_clicked())
                        && hit
                            .interact_pointer_pos()
                            .is_some_and(|p| cell(r, 1).contains(p));
                    action = TableAction::Pick(row.target, rename);
                }
                hit.on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(info);
            }
        });
        action
    }
}
enum TableAction {
    None,
    Cancel,
    Pick(Selection, bool),
}

impl Editor {
    pub(super) fn table_keys(&mut self, ctx: &Context) -> bool {
        if self.view != View::Diagram {
            return false;
        }
        if ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !self.board.objects.bounds.is_some_and(|r| r.contains(p)))
        }) {
            self.board.objects.focus = None;
            self.board.objects.edit = None;
        }
        let key = |k| ctx.input(|i| i.key_pressed(k));
        if self.board.objects.edit.is_some() {
            if key(Key::Escape) {
                self.board.objects.edit = None;
            } else if key(Key::Enter)
                && let Some(edit) = self.board.objects.edit.take()
            {
                let result = self.commit_name(edit);
                self.result(result);
            }
            return true;
        }
        if ctx.wants_keyboard_input()
            || self.board.focus
            || self.board.collapsed
            || self.checks.open
        {
            return false;
        }
        let Some(target) = self
            .board
            .objects
            .focus
            .filter(|t| Some(*t) == self.doc.selected())
        else {
            return false;
        };
        if key(Key::F2) {
            if self.can_edit_object(target) {
                self.board.objects.start(&self.doc, target);
            }
            return true;
        }
        if key(Key::ArrowUp) || key(Key::ArrowDown) {
            let rows = &self.board.objects.rows;
            if let Some(i) = rows.iter().position(|r| r.target == target) {
                let j = if key(Key::ArrowUp) {
                    i.saturating_sub(1)
                } else {
                    (i + 1).min(rows.len() - 1)
                };
                self.pick_row(rows[j].target, false);
            }
            return true;
        }
        false
    }

    fn can_edit_object(&self, target: Selection) -> bool {
        let Some(page) = self.doc.page() else {
            return false;
        };
        let stream = if let Selection::Arrow(id) = target {
            page.arrow(id)
                .filter(|a| !a.alternative && a.stream >= 0)
                .map(|a| a.stream)
        } else {
            None
        };
        self.team.allows_rename(self.project(), page.id, stream)
    }
    fn commit_name(&mut self, edit: Rename) -> Result<()> {
        ensure!(
            edit.page == self.doc.page_id() && edit.revision == self.doc.revision(),
            "Лист изменился. Откройте имя заново."
        );
        ensure!(self.can_edit_object(edit.target), "Только чтение");
        self.doc.edit_counted("Переименование", |p| {
            let d = p.page_mut(edit.page).context("Нет листа")?;
            match edit.target {
                Selection::Arrow(id) => {
                    let a = d
                        .arrows
                        .iter_mut()
                        .find(|a| a.id == id)
                        .context("Нет стрелки")?;
                    if a.name == edit.name {
                        return Ok(0);
                    }
                    if a.alternative || a.stream < 0 {
                        a.name = edit.name;
                        a.derived = false;
                        a.invalidate_caption();
                    } else {
                        let stream = a.stream;
                        p.rename_stream(stream, &edit.name);
                    }
                }
                Selection::Block(id) => {
                    let b = d
                        .blocks
                        .iter_mut()
                        .find(|b| b.id == id)
                        .context("Нет блока")?;
                    if b.name == edit.name {
                        return Ok(0);
                    }
                    b.name = edit.name;
                }
                _ => return Ok(0),
            }
            Ok(1)
        })?;
        Ok(())
    }
    fn pick_row(&mut self, target: Selection, rename: bool) {
        self.doc.select(Some(target));
        self.board.objects.focus = Some(target);
        if rename && self.can_edit_object(target) {
            self.board.objects.start(&self.doc, target);
        }
        if !self.canvas.fitted() {
            self.canvas.locate(target);
        }
    }
    pub(super) fn object_panel(&mut self, ctx: &Context) {
        let follow = self.board.objects.follow_selection(&self.doc);
        let panel = self.board.panel(ctx, self.checks.open);
        panel.show(ctx, |ui| {
            self.board.header(ui, &mut self.checks.open);
            if self.board.collapsed {
                return;
            }
            if self.checks.open {
                self.board.objects.edit = None;
                self.checks.refresh(&self.doc);
                self.sheet_issues(ui);
            } else {
                let writable = self.doc.selected().is_none_or(|s| self.can_edit_object(s));
                match self.board.objects.list(ui, &self.doc, writable, follow) {
                    TableAction::Pick(t, rename) => self.pick_row(t, rename),
                    TableAction::Cancel => self.board.objects.edit = None,
                    TableAction::None => {}
                }
            }
        });
    }
}

impl Board {
    pub(super) fn panel(&mut self, ctx: &Context, checking: bool) -> TopBottomPanel {
        if checking {
            self.collapsed = false;
        }
        let height = ctx.available_rect().height();
        let min = if self.collapsed { TAB_HEIGHT } else { 102. };
        // Preserve the user's two heights independently. Otherwise a panel
        // dragged on a large display can cover the drawing after a resize.
        let short = height < 600.;
        let max = if self.collapsed {
            TAB_HEIGHT
        } else {
            (height * if short { 0.42 } else { 0.54 }).max(min)
        };
        TopBottomPanel::bottom(egui::Id::new(("sheet-objects", self.collapsed, short)))
            .resizable(!self.collapsed)
            .default_height(if self.collapsed {
                TAB_HEIGHT
            } else {
                // Start on a full row, leaving the user's subsequent drag
                // unconstrained. Include the two panel borders and headings.
                let base = TAB_HEIGHT + ROW_HEIGHT + 2.;
                let rows = ((height * 0.335 - base) / ROW_HEIGHT).round();
                (base + rows * ROW_HEIGHT).clamp(min, max)
            })
            .height_range(min..=max)
            .frame(
                Frame::NONE
                    .fill(palette().paper)
                    .stroke(Stroke::new(1_f32, palette().line)),
            )
    }
    pub(super) fn header(&mut self, ui: &mut Ui, checking: &mut bool) {
        // The size stored by egui comes from the actual content rect.
        // Keep it when switching to an empty list or a short validation message.
        if !self.collapsed {
            ui.set_min_height(ui.available_height());
        }
        ui.spacing_mut().item_spacing.y = 0.;
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), TAB_HEIGHT),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.add_space(6.);
                for (i, g, name, color) in [
                    (0, Glyph::Forward, "Стрелки", palette().accent),
                    (1, Glyph::Process, "Блоки", palette().success),
                    (2, Glyph::Check, "Проверка", palette().ink),
                ] {
                    let active = !self.collapsed
                        && if i == 2 {
                            *checking
                        } else {
                            !*checking && self.objects.blocks == (i == 1)
                        };
                    let label = if ui.available_width() < 205. && i == 2 {
                        ""
                    } else {
                        name
                    };
                    if command(ui, g, label, name, color, active).clicked() {
                        self.objects.edit = None;
                        self.objects.focus = None;
                        self.collapsed = false;
                        *checking = i == 2;
                        if i != 2 {
                            self.objects.change_tab(i == 1);
                        }
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(5.);
                    let icon = if self.collapsed {
                        Glyph::Up
                    } else {
                        Glyph::Chevron
                    };
                    if tool(
                        ui,
                        icon,
                        if self.collapsed {
                            "Развернуть таблицу"
                        } else {
                            "Свернуть таблицу"
                        },
                        false,
                    )
                    .clicked()
                    {
                        self.collapsed = !self.collapsed;
                        *checking = false;
                        self.objects.edit = None;
                    }
                    if let Some(edit) = &self.objects.edit {
                        ui.add(egui::Label::new(subtle(&edit.scope)).truncate());
                    }
                });
            },
        );
    }
    pub(super) fn read_only_list(&mut self, ui: &mut Ui, doc: &Session) -> Option<Selection> {
        let follow = self.objects.follow_selection(doc);
        if let TableAction::Pick(target, _) = self.objects.list(ui, doc, false, follow) {
            Some(target)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::test_window::Window;
    use egui::Modifiers;

    fn order_sheet() -> Editor {
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let id = app.doc.page().unwrap().blocks[0].id;
        app.go_tab(id, None, true);
        app
    }
    #[test]
    fn tree_and_table_select_each_namesake_by_id_and_reveal_the_actual_end() {
        let mut app = order_sheet();
        let mut w = Window::new(&mut app, vec2(1440., 930.));
        let controls = app
            .doc
            .page()
            .unwrap()
            .arrows
            .iter()
            .filter(|a| a.name == "Регламент")
            .map(|a| (a.id, a.b.block()))
            .collect::<Vec<_>>();
        assert_eq!(controls.len(), 3);
        // Use the tree and then the table (both preserve order within one kind).
        for i in [0, 2, 1] {
            w.click_from_end(&mut app, "Регламент", 2 - i);
            let arrow = Selection::Arrow(controls[i].0);
            assert_eq!(app.doc.selected(), Some(arrow));
            assert_eq!(app.board.objects.selected, Some(arrow));
            assert_eq!(
                app.board
                    .objects
                    .route(&app.doc, controls[i].0)
                    .unwrap()
                    .ends[1][0]
                    .block,
                controls[i].1
            );
        }
        let first = w.text_bounds("Регламент").unwrap();
        assert!(first.center().x < 260.);
        w.click_at(&mut app, first.center());
        assert_eq!(app.doc.selected(), Some(Selection::Arrow(controls[0].0)));
        assert_eq!(app.board.objects.selected, app.doc.selected());
        assert!(!app.doc.dirty() && app.doc.can_undo().is_none());
    }
    #[test]
    fn keyboard_inline_rename_click_cancel_and_undo_preserve_linked_scope() {
        let mut app = order_sheet();
        let mut w = Window::new(&mut app, vec2(1440., 900.));
        let stream = app
            .doc
            .page()
            .unwrap()
            .arrows
            .iter()
            .find(|a| a.name == "Заказ")
            .unwrap()
            .stream;
        let names = |app: &Editor| {
            app.doc
                .model()
                .unwrap()
                .pages
                .values()
                .flat_map(|d| &d.arrows)
                .filter(|a| a.stream == stream)
                .map(|a| a.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&app), ["Заказ", "Заказ"]);
        let original = app.project().rsf().unwrap();
        w.click(&mut app, "Заказ");
        w.key(&mut app, Key::F2, Modifiers::NONE);
        assert!(w.shows("связанных подписей 2"));
        w.text(&mut app, "Не сохранять");
        w.key(&mut app, Key::Escape, Modifiers::NONE);
        assert!(!app.doc.dirty());
        w.key(&mut app, Key::F2, Modifiers::NONE);
        w.text(&mut app, "Документ");
        w.key(&mut app, Key::Enter, Modifiers::NONE);
        assert_eq!(names(&app), ["Документ", "Документ"]);
        assert_eq!(app.doc.can_undo(), Some("Переименование"));
        w.key(&mut app, Key::Z, Modifiers::COMMAND);
        assert!(app.doc.can_undo().is_none() && !app.doc.dirty());
        assert_eq!(app.project().rsf().unwrap(), original);
        w.key(&mut app, Key::Y, Modifiers::COMMAND);
        assert_eq!(names(&app), ["Документ", "Документ"]);
        assert!(app.doc.undo());
        w.redraw(&mut app);
        w.click(&mut app, "Блоки");
        let at = w
            .text_in("Собрать заказ", app.board.objects.bounds.unwrap())
            .unwrap()
            .center();
        w.double_click(&mut app, at);
        assert!(app.board.objects.edit.is_some());
        w.text(&mut app, "Скомплектовать заказ");
        w.key(&mut app, Key::Enter, Modifiers::NONE);
        assert_eq!(
            app.doc.page().unwrap().blocks[1].name,
            "Скомплектовать заказ"
        );
        assert!(app.doc.undo() && !app.doc.dirty());
        assert_eq!(app.project().rsf().unwrap(), original);
    }
    #[test]
    fn alternatives_are_local_and_stale_edits_and_no_ops_cannot_commit() {
        let mut p = Project::demo();
        let root = p.models[0].root;
        let a = &mut p.page_mut(root).unwrap().arrows[0];
        let (id, stream) = (a.id, a.stream);
        a.alternative = true;
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(p, true);
        let draft = |app: &mut Editor| {
            app.board.objects.start(&app.doc, Selection::Arrow(id));
            app.board.objects.edit.take().unwrap()
        };
        let mut alt = draft(&mut app);
        assert_eq!(alt.scope, "Только эта подпись");
        let noop = draft(&mut app);
        app.commit_name(noop).unwrap();
        assert!(!app.doc.dirty());
        let stale = draft(&mut app);
        alt.name = "Локально".into();
        app.commit_name(alt).unwrap();
        assert_eq!(app.doc.page().unwrap().arrow(id).unwrap().name, "Локально");
        assert!(
            app.doc
                .model()
                .unwrap()
                .pages
                .values()
                .flat_map(|p| &p.arrows)
                .any(|a| a.stream == stream && a.id != id && a.name == "Заказ")
        );
        assert!(app.commit_name(stale).is_err());
        assert!(app.doc.undo() && !app.doc.dirty());
    }
    #[test]
    fn focus_and_panels_restore_width_and_manual_zoom_without_touching_the_document() {
        let mut app = order_sheet();
        let mut w = Window::new(&mut app, vec2(1280., 800.));
        w.click(&mut app, "Блоки");
        app.canvas.zoom(1.25);
        w.redraw(&mut app);
        let before = app.board.objects.bounds.unwrap();
        let zoom = app.canvas.scale;
        let rsf = app.project().rsf().unwrap();
        w.accessible_button(&mut app, "Фокус на схеме");
        assert_eq!(app.visible_sides(), (false, false));
        assert!(!w.shows("Блоки") && !w.shows("Модели") && !w.shows("Свойства"));
        assert_eq!(app.canvas.scale, zoom);
        w.accessible_button(&mut app, "Фокус на схеме");
        assert_eq!(app.visible_sides(), (true, true));
        assert_eq!(app.board.objects.bounds, Some(before));
        for label in [
            "Дерево проекта",
            "Свойства и ассистент",
            "Таблица под схемой",
        ] {
            w.accessible_button(&mut app, "Фокус на схеме");
            w.accessible_button(&mut app, "Панели");
            w.click(&mut app, label);
            assert!(!app.board.focus && !app.board.collapsed);
            w.key(&mut app, Key::Escape, egui::Modifiers::NONE);
            assert_eq!(app.board.objects.bounds, Some(before));
        }
        assert!(app.board.objects.blocks);
        assert_eq!(app.canvas.scale, zoom);
        assert_eq!(app.project().rsf().unwrap(), rsf);
        assert!(app.doc.can_undo().is_none() && !app.doc.dirty());
    }

    #[test]
    fn short_window_and_empty_check_results_preserve_the_normal_table_height() {
        let mut app = order_sheet();
        let large = vec2(1440., 900.);
        let mut w = Window::new(&mut app, large);
        let table = app.board.objects.bounds.unwrap();
        assert!(table.height() > 200.);
        w.click(&mut app, "Проверка");
        assert!(w.shows("На этом листе ошибок нет"));
        w.click(&mut app, "Стрелки");
        assert_eq!(app.board.objects.bounds.unwrap(), table);
        w.resize(&mut app, vec2(820., 560.));
        let short = app.board.objects.bounds.unwrap();
        assert!(short.height() < 150. && short.height() > 95.);
        assert!((short.height() - 5. * ROW_HEIGHT).abs() < 2., "{short:?}");
        assert!(app.canvas.scale > 0.45);
        assert_eq!(app.visible_sides(), (true, false));
        for b in &app.doc.page().unwrap().blocks {
            let at = w.text_bounds(&b.name).expect("Имя работы в узком дереве");
            assert!(at.right() < short.left());
        }
        app.switch(View::Chat);
        w.redraw(&mut app);
        assert_eq!(app.visible_sides(), (false, true));
        w.resize(&mut app, large);
        app.open_properties();
        w.redraw(&mut app);
        assert_eq!(app.board.objects.bounds.unwrap(), table);
        assert!(app.doc.can_undo().is_none() && !app.doc.dirty());
    }

    #[test]
    fn fork_follows_all_branches_and_jumps_across_sheets() {
        let mut app = order_sheet();
        let d = app.doc.page().unwrap();
        let page = d.id;
        let first = d.arrows.iter().find(|a| a.name == "Заказ").unwrap().id;
        let third = d.blocks[2].id;
        app.edit("Ветка", |p| {
            let from = p.split(page, first, Point::new(36., 106.))?;
            p.connect(page, from, End::Block(third, Side::Left, 0.22), "Ветка")?;
            Ok(())
        });
        let r = app.board.objects.route(&app.doc, first).unwrap();
        assert_eq!(r.ends[1].len(), 2);
        assert_eq!(r.ends[0][0].segment.page, app.doc.model().unwrap().root);
        assert!(r.ends[1].iter().any(|e| e.block == Some(third)));
        assert!(r.text(1, page).contains("A3"));
        assert!(app.doc.undo());
        assert_eq!(
            app.board.objects.route(&app.doc, first).unwrap().ends[1].len(),
            1
        );
    }
}
