use super::*;
mod activation;
mod arrow_menu;
mod brush;
mod guides;
mod leader;
mod texture;
mod through;
use egui::{CursorIcon, Painter, PointerButton, Rect as Screen, Sense};
use tamus::{layout::ArrowGeometry, routing::nearest_segment};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    Port(End),
    Split(Id, Point),
}
impl Target {
    fn at(d: &Page, p: Point, skip: Option<Id>, distance: f64) -> Self {
        let anchor = d.snap(p);
        if matches!(anchor, End::Block(..)) {
            return Self::Port(anchor);
        }
        if let Some((id, q, _)) = d
            .arrows
            .iter()
            .filter(|e| Some(e.id) != skip)
            .filter_map(|e| nearest_segment(&d.route(e), p).map(|(_, q, dist)| (e.id, q, dist)))
            .filter(|t| t.2 < distance)
            .min_by(|a, b| a.2.total_cmp(&b.2))
        {
            if let Some(end) = d
                .arrow(id)
                .unwrap()
                .ends()
                .into_iter()
                .find(|e| matches!(e, End::Joint(..)) && d.pos(*e).distance(q) < distance)
            {
                return Self::Port(end);
            }
            if !d
                .arrow(id)
                .unwrap()
                .ends()
                .iter()
                .any(|e| d.pos(*e).distance(q) < 1.)
            {
                return Self::Split(id, q);
            }
        }
        Self::Port(anchor)
    }
    fn preview(self) -> End {
        match self {
            Self::Port(e) => e,
            Self::Split(_, p) => End::Free(p),
        }
    }
    fn resolve(self, p: &mut Project, id: Id) -> Result<End> {
        match self {
            Self::Port(e) => Ok(e),
            Self::Split(a, point) => p.split(id, a, point),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Hit {
    Move(Selection),
    Resize(Selection),
    End(Id, usize),
    Line(Id, usize),
    Empty,
}
impl Hit {
    fn selection(self) -> Option<Selection> {
        match self {
            Self::Move(s) | Self::Resize(s) => Some(s),
            Self::End(id, _) | Self::Line(id, _) => Some(Selection::Arrow(id)),
            Self::Empty => None,
        }
    }
    fn cursor(self, d: &Page) -> CursorIcon {
        match self {
            Self::Move(_) => CursorIcon::Move,
            Self::Resize(_) => CursorIcon::ResizeNwSe,
            Self::End(..) => CursorIcon::Crosshair,
            Self::Line(id, i) => {
                let pts = d.route(d.arrow(id).unwrap());
                if (pts[i].x - pts[i + 1].x).abs() < 0.1 {
                    CursorIcon::ResizeHorizontal
                } else {
                    CursorIcon::ResizeVertical
                }
            }
            Self::Empty => CursorIcon::Default,
        }
    }
}

fn hit(d: &Page, p: Point, sel: &[Selection], dist: f64, cached: Option<&[ArrowGeometry]>) -> Hit {
    let computed;
    let geometry = if let Some(paths) = cached {
        paths
    } else {
        computed = d.arrow_geometry();
        &computed
    };
    for &s in sel.iter().rev() {
        if let Selection::Arrow(id) = s
            && let Some(a) = d.arrow(id)
        {
            let path = d.route(a);
            for (i, q) in [path.first(), path.last()].into_iter().enumerate() {
                if q.is_some_and(|q| q.distance(p) < dist * 1.55) {
                    return Hit::End(id, i);
                }
            }
            if a.hidden || a.name.is_empty() {
                continue;
            }
        }
        if s.bounds_in(d, Some(geometry))
            .is_some_and(|r| r.max().distance(p) < dist * 1.4)
        {
            return Hit::Resize(s);
        }
    }
    for (i, n) in d.notes.iter().enumerate().rev() {
        if n.rect.contains(p) {
            return Hit::Move(Selection::Note(i));
        }
    }
    for b in d.blocks.iter().rev() {
        if b.rect.contains(p) {
            return Hit::Move(Selection::Block(b.id));
        }
    }
    let mut line = None;
    for (a, path) in d.arrows.iter().zip(geometry).rev() {
        let pts = &path.points;
        if !a.hidden && !a.name.is_empty() && path.label.contains(p) {
            return Hit::Move(Selection::Arrow(a.id));
        }
        if let Some((i, _, distance)) = nearest_segment(pts, p)
            && distance <= dist
            && line.is_none_or(|(_, _, old)| distance < old)
        {
            line = Some((a.id, i, distance));
        }
    }
    line.map_or(Hit::Empty, |(id, i, _)| Hit::Line(id, i))
}

#[derive(Clone, Copy)]
enum Gesture {
    Pan,
    Arrow(Target),
    Drag(Hit, Point),
    New(Tool, Point),
}
#[derive(Clone, Copy, Debug)]
struct Transform {
    sheet: Screen,
    scale: f32,
}
impl Transform {
    fn point(self, q: Point) -> Pos2 {
        self.sheet.min + vec2(q.x as f32, (model::TOP + q.y) as f32) * self.scale
    }
    fn doc(self, q: Pos2) -> Point {
        let v = (q - self.sheet.min) / self.scale;
        Point::new(v.x as f64, v.y as f64 - model::TOP)
    }
    fn rect(self, r: Rect) -> Screen {
        Screen::from_min_max(self.point(r.min()), self.point(r.max()))
    }
    fn threshold(self) -> f64 {
        (5.5 / self.scale as f64).clamp(2., 16.)
    }
    fn path(self, p: &Painter, pts: Vec<Point>, stroke: Stroke) {
        p.line(pts.into_iter().map(|q| self.point(q)).collect(), stroke);
    }
}
#[derive(Clone, Debug, PartialEq)]
struct Motion {
    hit: Hit,
    delta: Point,
    selected: Vec<Selection>,
}
impl Motion {
    fn apply(&self, original: &Page) -> Page {
        let mut sheet = original.clone();
        match self.hit {
            Hit::Move(_) => sheet.shift_selection(&self.selected, self.delta),
            Hit::Resize(Selection::Block(id)) => {
                if let Some(b) = sheet.block(id) {
                    sheet.place(id, scaled(b.rect, self.delta, sheet.area()));
                }
            }
            _ => {}
        }
        sheet
    }
}
pub(super) fn workspace_style(zoom: f32, arrow: Option<Id>) -> render::canvas::CanvasStyle {
    let c = palette();
    let rgb = |v: Color| u32::from_be_bytes([0, v.r(), v.g(), v.b()]);
    render::canvas::CanvasStyle {
        dark: c.dark,
        board: rgb(c.board),
        surface: rgb(c.base),
        ink: rgb(c.ink),
        line: rgb(c.wire),
        accent: rgb(c.accent),
        green: rgb(c.success),
        secondary: match sheet_style() {
            render::SheetStyle::Display { secondary, .. } => secondary,
            _ => 2,
        },
        zoom,
        arrow,
    }
}

fn dots(p: &Painter, t: Transform, viewport: Screen) {
    // Stay anchored to model coordinates. At small zoom levels only draw
    // every second / fourth ... grid point to keep the canvas legible.
    let mut step = t.scale * 10.;
    while step < 11. {
        step *= 2.;
    }
    let origin = t.point(Point::new(0., 0.));
    let x0 = viewport.left() + (origin.x - viewport.left()).rem_euclid(step);
    let mut y = viewport.top() + (origin.y - viewport.top()).rem_euclid(step);
    let color = palette()
        .wire
        .gamma_multiply(if palette().dark { 0.24 } else { 0.21 });
    let pixel = 1. / p.ctx().pixels_per_point();
    let mut mesh = egui::Mesh::default();
    while y < viewport.bottom() {
        let mut x = x0;
        while x < viewport.right() {
            let q = pos2((x / pixel).round() * pixel, (y / pixel).round() * pixel);
            mesh.add_colored_rect(Screen::from_min_size(q, Vec2::splat(pixel.max(1.))), color);
            x += step;
        }
        y += step;
    }
    p.add(mesh);
}

struct Raster {
    style: render::SheetStyle,
    workspace: Option<render::canvas::CanvasStyle>,
    density: f32,
    quality: (bool, bool),
    motion: Option<Motion>,
    page: Id,
    revision: u64,
    sampling: texture::Sampling,
    texture: egui::TextureHandle,
    geometry: Vec<ArrowGeometry>,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Camera {
    scale: f32,
    pan: Vec2,
    fit: bool,
}
pub(super) struct Canvas {
    pub tool: Tool,
    original: bool,
    brush: Option<tamus::appearance::Brush>,
    pub cursor: Option<Point>,
    pub scale: f32,
    pan: Vec2,
    fit: bool,
    raster: Option<Raster>,
    live: Option<render::LiveSheet>,
    pending: Option<(Selection, Option<Rect>)>,
    pulse: Option<(Rect, Instant)>,
    gesture: Option<Gesture>,
    last_click: Option<activation::Click>,
    menu_point: Option<Point>,
    start: Option<Target>,
    across: Option<through::Pending>,
}
impl Default for Canvas {
    fn default() -> Self {
        Self {
            tool: Tool::Select,
            original: false,
            brush: None,
            cursor: None,
            scale: 1.,
            pan: Vec2::ZERO,
            fit: true,
            raster: None,
            live: None,
            pending: None,
            pulse: None,
            gesture: None,
            last_click: None,
            menu_point: None,
            start: None,
            across: None,
        }
    }
}
impl Canvas {
    pub fn locate(&mut self, object: Selection) {
        self.pending = Some((object, None));
    }
    pub fn locate_at(&mut self, object: Selection, spot: Rect) {
        self.pending = Some((object, Some(spot)));
    }
    pub fn begin_arrow(&mut self, end: End) {
        // Keep the frame visible so the second click can land on a border.
        self.fit();
        self.stop();
        self.start = Some(Target::Port(end));
        self.tool = Tool::Arrow;
    }
    fn focus_target(&mut self, doc: &Session, viewport: Screen, t: Transform) -> Transform {
        let Some((selection, spot)) = self.pending.take() else {
            return t;
        };
        let Some(sheet) = doc.page() else { return t };
        let mut r = spot.or_else(|| selection.bounds_in(sheet, self.geometry(doc)));
        if spot.is_none()
            && let Selection::Arrow(id) = selection
            && let Some(a) = sheet.arrow(id)
            && (a.hidden || a.name.trim().is_empty())
        {
            r = sheet
                .route(a)
                .windows(2)
                .max_by(|a, b| a[0].distance(a[1]).total_cmp(&b[0].distance(b[1])))
                .map(|p| Rect::at((p[0] + p[1]) * 0.5, 32., 22.));
        }
        let Some(r) = r else { return t };
        self.pulse = Some((r, Instant::now()));
        let target = t.rect(r);
        if self.start.is_some() || viewport.shrink(18.).contains_rect(target) && t.scale >= 0.85 {
            return t;
        }
        let room = viewport.size() - Vec2::splat(88.);
        let scale = (room.x / (r.w as f32).max(1.))
            .min(room.y / (r.h as f32).max(1.))
            .clamp(0.035, 2.5);
        let before = t.scale;
        self.scale = before.max(1.3).min(scale);
        self.fit = false;
        let origin = if self.original {
            t.sheet.center()
        } else {
            t.rect(sheet.area()).center()
        };
        self.pan = (origin - target.center()) * (self.scale / before);
        self.transform(viewport, sheet.area())
    }

    pub fn camera(&self) -> Camera {
        Camera {
            scale: self.scale,
            pan: self.pan,
            fit: self.fit,
        }
    }
    pub fn restore(&mut self, camera: Camera) {
        self.scale = camera.scale;
        self.pan = camera.pan;
        self.fit = camera.fit;
    }
    pub(super) fn fitted(&self) -> bool {
        self.fit
    }
    pub fn fit(&mut self) {
        self.fit = true;
        self.pan = Vec2::ZERO;
    }
    pub fn stop(&mut self) {
        self.last_click = None;
        self.live = None;
        self.pending = None;
        self.pulse = None;
        self.start = None;
        self.across = None;
        self.gesture = None;
    }
    pub fn select_tool(&mut self, t: Tool) {
        self.stop();
        if t != Tool::Brush {
            self.brush = None;
        }
        self.tool = t;
    }
    pub fn zoom(&mut self, factor: f32) {
        self.zoom_at(factor, Vec2::ZERO);
    }
    fn zoom_at(&mut self, factor: f32, pos: Vec2) {
        let before = self.scale;
        self.scale = (self.scale * factor).clamp(0.035, 6.);
        self.fit = false;
        self.pan = pos + (self.pan - pos) * (self.scale / before);
    }
    #[cfg(test)]
    pub(super) fn screen_point(&mut self, viewport: Screen, page: &Page, point: Point) -> Pos2 {
        self.transform(viewport, page.area()).point(point)
    }

    fn transform(&mut self, viewport: Screen, area: Rect) -> Transform {
        let size = vec2(area.w as f32, (area.h + model::TOP + model::BOTTOM) as f32);
        if self.fit {
            let (content, margin) = if self.original {
                (size, 44.)
            } else {
                (vec2(area.w as f32, area.h as f32), 28.)
            };
            let available = (viewport.size() - Vec2::splat(margin)).max(Vec2::splat(20.));
            self.scale = (available.x / content.x)
                .min(available.y / content.y)
                .min(3.);
        }
        let bound = (viewport.size() + size * self.scale) * 0.5 - Vec2::splat(25.);
        self.pan = self
            .pan
            .clamp(-bound.max(Vec2::ZERO), bound.max(Vec2::ZERO));
        let offset = if self.original {
            0.
        } else {
            ((model::TOP - model::BOTTOM) * 0.5) as f32 * self.scale
        };
        Transform {
            sheet: Screen::from_center_size(
                viewport.center() + self.pan - vec2(0., offset),
                size * self.scale,
            ),
            scale: self.scale,
        }
    }
    pub(super) fn geometry(&self, doc: &Session) -> Option<&[ArrowGeometry]> {
        self.raster
            .as_ref()
            .filter(|r| r.page == doc.page_id() && r.revision == doc.revision())
            .map(|r| r.geometry.as_slice())
    }
    fn motion(
        &self,
        doc: &Session,
        prefs: &Preferences,
        free: bool,
    ) -> Option<(Motion, guides::Guides)> {
        let Gesture::Drag(hit, from) = self.gesture? else {
            return None;
        };
        if !matches!(
            hit,
            Hit::Move(Selection::Block(_)) | Hit::Resize(Selection::Block(_))
        ) && !(matches!(hit, Hit::Move(_))
            && doc
                .selection()
                .iter()
                .any(|s| matches!(s, Selection::Block(_))))
        {
            return None;
        }
        let (delta, hints) = guides::adjust(doc, hit, self.cursor? - from, self.scale, prefs, free);
        Some((
            Motion {
                hit,
                delta,
                selected: doc.selection().to_vec(),
            },
            hints,
        ))
    }
    /// A draft uses the editor's sampling, sheet transform and hit testing.
    /// No mutation tools, undo stack or document clipboard are attached.
    pub(super) fn preview(&mut self, ui: &mut Ui, doc: &mut Session, grid: bool) -> Option<Id> {
        let d = doc.page()?;
        let (viewport, response) =
            ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        if response.dragged() {
            self.pan += response.drag_delta();
            self.fit = false;
        }
        let hover = response.hover_pos();
        if let Some(pos) = hover {
            let (zoom, wheel) = ui.input(|i| (i.zoom_delta(), i.raw_scroll_delta));
            if zoom != 1. || wheel.y != 0. {
                let factor = if zoom != 1. {
                    zoom
                } else {
                    (wheel.y * 0.0025).exp()
                };
                self.zoom_at(factor, pos - viewport.center());
            }
            self.pan.x += wheel.x;
        }
        let t = self.transform(viewport, d.area());
        let t = self.focus_target(doc, viewport, t);
        let mut open = None;
        if let Some(pos) = response
            .interact_pointer_pos()
            .filter(|_| response.clicked())
        {
            let target = hit(
                d,
                t.doc(pos),
                doc.selection(),
                t.threshold(),
                self.geometry(doc),
            )
            .selection();
            if response.double_clicked()
                && let Some(Selection::Block(id)) = target
                && doc.project().page(id).is_some_and(Page::has_content)
            {
                open = Some(id);
            }
            doc.select(target);
        }
        let sheet = doc.page()?;
        let p = ui.painter_at(viewport);
        p.rect_filled(viewport, 0., palette().board);
        if grid {
            dots(&p, t, viewport);
        }
        match self.image(ui.ctx(), doc, t, viewport, sheet, None) {
            Ok((texture, bounds)) => {
                p.image(
                    texture,
                    bounds,
                    Screen::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color::WHITE,
                );
            }
            Err(e) => {
                p.text(
                    viewport.center(),
                    egui::Align2::CENTER_CENTER,
                    e.to_string(),
                    FontId::proportional(14.),
                    palette().danger,
                );
            }
        }
        if let Some(target) = doc.selected()
            && !matches!(target, Selection::Arrow(_))
            && let Some(bounds) = target.bounds(sheet)
        {
            p.rect_stroke(
                t.rect(bounds),
                3.,
                Stroke::new(2.4_f32, palette().accent),
                StrokeKind::Middle,
            );
        }
        response.on_hover_cursor(CursorIcon::Grab).on_hover_text("Щелчок — выбрать объект. Перетаскивание — сдвинуть вид. Двойной щелчок — открыть декомпозицию.");
        open
    }
    fn image(
        &mut self,
        ctx: &Context,
        doc: &Session,
        t: Transform,
        viewport: Screen,
        sheet: &Page,
        motion: Option<Motion>,
    ) -> Result<(egui::TextureId, Screen)> {
        let id = doc.page_id();
        let area = sheet.area();
        let size = vec2(area.w as f32, (area.h + model::TOP + model::BOTTOM) as f32);
        let sampling = texture::Sampling::plan(
            t,
            viewport,
            size,
            ctx.pixels_per_point(),
            ctx.input(|i| i.max_texture_side),
            motion.is_some(),
        );
        let style = sheet_style();
        let workspace = (!self.original).then(|| {
            let arrow = match doc.selected() {
                Some(Selection::Arrow(id)) => Some(id),
                _ => None,
            };
            workspace_style(t.scale, arrow)
        });
        let quality = theme::quality();
        let (smooth, keep_background) = quality;
        if let Some(cache) = &self.raster
            && cache.quality == quality
            && cache.style == style
            && cache.workspace == workspace
            && cache.density == ctx.pixels_per_point()
            && cache.motion == motion
            && cache.page == id
            && cache.revision == doc.revision()
            && cache.sampling.usable(t, viewport, sampling)
        {
            return Ok((cache.texture.id(), cache.sampling.bounds(t)));
        }
        let model = doc.model().context("Нет модели")?;
        let moving = motion.is_some() && keep_background;
        let (map, geometry) = if let Some(view) = workspace {
            if !moving {
                self.live = None;
            }
            view.draw(
                model,
                sheet,
                sampling.scale,
                sampling.window,
                moving.then(|| self.live.get_or_insert_default()),
            )?
        } else if moving {
            self.live.get_or_insert_default().draw_window(
                model,
                sheet,
                style,
                sampling.scale,
                sampling.window,
            )?
        } else {
            self.live = None;
            let (scene, geometry) = render::display_sheet(model, sheet, style)?;
            let map = if let Some(window) = sampling.window {
                render::pixmap_window(&scene, sampling.scale, window)?
            } else {
                render::pixmap(&scene, sampling.scale)?
            };
            (map, geometry)
        };
        let image = egui::ColorImage::from_rgba_premultiplied(
            [map.width() as usize, map.height() as usize],
            map.data(),
        );
        let filter = if smooth {
            egui::TextureOptions::LINEAR
        } else {
            egui::TextureOptions::NEAREST
        };
        let texture = if let Some(mut old) = self
            .raster
            .take()
            .filter(|r| r.motion.is_some() && motion.is_some())
        {
            old.texture.set(image, filter);
            old.texture
        } else {
            ctx.load_texture("Лист", image, filter)
        };
        let texture_id = texture.id();
        self.raster = Some(Raster {
            workspace,
            density: ctx.pixels_per_point(),
            quality,
            style,
            motion,
            page: id,
            revision: doc.revision(),
            sampling,
            texture,
            geometry,
        });
        Ok((texture_id, sampling.bounds(t)))
    }
    pub fn hint(&self) -> &'static str {
        match self.tool {
            Tool::Select => "Двойной щелчок по процессу открывает декомпозицию",
            Tool::Block(_) => "Щёлкните на листе или растяните прямоугольник",
            Tool::Note => "Укажите место для текста",
            Tool::Leader => "Щелчок по стрелке ставит выноску, Shift + щелчок снимает её",
            Tool::Pan => "Перетащите лист. Esc завершает перемещение",
            Tool::Brush if self.brush.is_none() => {
                "Выберите образец оформления. Esc завершает перенос"
            }
            Tool::Brush => "Щелчок переносит оформление, Shift сохраняет размер. Esc для выхода",
            Tool::Arrow if self.remote().is_some() => {
                "Выберите сторону блока для сквозной стрелки. Esc для отмены"
            }
            Tool::Arrow if self.across.is_some() => {
                "Укажите конец стрелки на листе или откройте другую вкладку"
            }
            Tool::Arrow if self.start.is_some() => "Укажите конец стрелки. Esc для отмены",
            Tool::Arrow => "Укажите начало на блоке, рамке или другой стрелке",
        }
    }
}
fn box_between(a: Point, b: Point) -> Rect {
    Rect::new(
        a.x.min(b.x),
        a.y.min(b.y),
        (a.x - b.x).abs(),
        (a.y - b.y).abs(),
    )
}
fn scaled(r: Rect, delta: Point, area: Rect) -> Rect {
    Rect::new(r.x, r.y, (r.w + delta.x).max(24.), (r.h + delta.y).max(14.)).inside(area)
}

impl Editor {
    fn connect(&mut self, from: Target, to: Target) {
        let page = self.doc.page_id();
        let brush = self.prefs.options.arrow().clone();
        let id = self.edit("Новая стрелка", |p| {
            ensure!(
                !matches!((from,to),(Target::Split(a,_),Target::Split(b,_)) if a==b),
                "Выберите разные стрелки"
            );
            let a = from.resolve(p, page)?;
            let b = to.resolve(p, page)?;
            let id = p.connect(page, a, b, "Поток")?;
            brush.set_arrow(p, page, id);
            for idx in 0..2 {
                p.continue_into_child(tamus::hierarchy::Port::new(page, id, idx))?;
            }
            Ok(id)
        });
        self.canvas.stop();
        if let Some(id) = id {
            self.new_object(Selection::Arrow(id));
        }
    }
    fn new_object(&mut self, s: Selection) {
        self.doc.select(Some(s));
        self.open_properties();
        self.focus_name = true;
        self.canvas.select_tool(Tool::Select);
    }
    fn place_object(&mut self, tool: Tool, at: Point, size: Option<Rect>) {
        let page = self.doc.page_id();
        let at = if self.prefs.snap { at.grid(5.) } else { at };
        if let Tool::Block(kind) = tool {
            let title = match kind {
                1001 => "Внешняя сущность",
                1002 => "Хранилище",
                1003 => "Роль",
                _ => "Новый процесс",
            };
            let brush = self.prefs.options.block(kind).clone();
            if let Some(id) = self.edit("Добавление блока", |p| {
                p.check_block_addition(page, 1)?;
                let id = p.add_block_sized(page, at, title, kind, size)?;
                let b = p
                    .page_mut(page)
                    .and_then(|d| d.blocks.iter_mut().find(|b| b.id == id))
                    .context("Созданный блок не найден")?;
                brush.set_block(b);
                Ok(id)
            }) {
                self.new_object(Selection::Block(id));
            }
        } else if tool == Tool::Note {
            let index = self.doc.page().unwrap().notes.len();
            let brush = self.prefs.options.note().clone();
            self.edit_page("Надпись", |d| {
                d.notes.push(Note {
                    rect: size
                        .unwrap_or(Rect::new(at.x, at.y, 132., 28.))
                        .inside(d.area()),
                    text: "Надпись".into(),
                    font: brush.font,
                    color: brush.ink & 0xffffff,
                });
            });
            self.new_object(Selection::Note(index));
        }
    }
    fn finish_drag(&mut self, h: Hit, start: Point, q: Point, t: Transform, free: bool) {
        let page = self.doc.page_id();
        let Some(d) = self.doc.page() else { return };
        let (delta, _) = guides::adjust(&self.doc, h, q - start, t.scale, &self.prefs, free);
        let dest = start + delta;
        match h {
            Hit::Empty => {
                let r = box_between(start, q);
                let s = Selection::all(d)
                    .into_iter()
                    .filter(|s| {
                        s.bounds_in(d, self.canvas.geometry(&self.doc))
                            .is_some_and(|b| r.overlaps(b))
                    })
                    .collect();
                self.doc.select_many(s);
            }
            Hit::Move(_) => {
                let r = self.doc.shift(delta, None);
                self.result(r);
            }
            Hit::Resize(s) => {
                if delta == Point::default() {
                    return;
                }
                let Some(r) = s.bounds_in(d, self.canvas.geometry(&self.doc)) else {
                    return;
                };
                let rect = scaled(r, delta, d.area());
                let leader = self
                    .canvas
                    .geometry(&self.doc)
                    .and_then(|paths| paths.iter().find(|p| s == Selection::Arrow(p.id)))
                    .and_then(|p| p.leader);
                self.edit_page("Размер", |d| match s {
                    Selection::Block(id) => d.place(id, rect),
                    Selection::Note(i) => d.notes[i].rect = rect,
                    Selection::Arrow(id) => d
                        .arrows
                        .iter_mut()
                        .find(|a| a.id == id)
                        .unwrap()
                        .fix_label(rect, leader),
                });
            }
            Hit::End(id, idx) => {
                let Some(a) = d.arrow(id) else { return };
                let end = a.ends()[idx];
                if let End::Joint(n, _) = end {
                    let p = Point::new(dest.x.clamp(0., d.area().w), dest.y.clamp(0., d.area().h));
                    self.edit_page("Перенос узла", |d| d.move_joint(n, p));
                } else {
                    let target = Target::at(d, q, Some(id), t.threshold());
                    self.edit("Переподключение", |p| {
                        let end = target.resolve(p, page)?;
                        let d = p.page_mut(page).unwrap();
                        let prev = d.arrow(id).unwrap().ends()[1 - idx];
                        ensure!(
                            d.pos(prev).distance(d.pos(end)) > 0.1,
                            "Концы стрелки совпадают"
                        );
                        let a = d.arrows.iter_mut().find(|a| a.id == id).unwrap();
                        let old = a.ends()[idx];
                        if idx == 0 {
                            a.a = end;
                        } else {
                            a.b = end;
                        }
                        // Retain a parent/child connection when sliding a port
                        // along its existing side, but detach it when rewired.
                        let rewired = old.side() != end.side()
                            || old.block() != end.block()
                            || end.side().is_none();
                        if rewired {
                            a.cross[idx] = if let End::Joint(n, _) = end { n } else { -1 };
                            a.tunnel[idx] = 0;
                        }
                        a.reroute();
                        d.separate_arrow(id);
                        if rewired {
                            p.continue_into_child(tamus::hierarchy::Port::new(page, id, idx))?;
                        }
                        Ok(())
                    });
                }
            }
            Hit::Line(id, i) => {
                let Some(a) = d.arrow(id) else { return };
                let route = routing::move_segment(&d.route(a), i, dest);
                self.edit_page("Маршрут", |d| {
                    let arrow = d.arrows.iter_mut().find(|a| a.id == id).unwrap();
                    arrow.invalidate_caption();
                    arrow.points = route;
                });
            }
        }
    }

    fn interact_sheet(&mut self, response: &egui::Response, t: Transform, ctx: &Context) {
        let Some(d) = self.doc.page() else { return };
        self.canvas.track_click(response);
        let (origin, mods, space, mouse) = ctx.input(|i| {
            (
                i.pointer.press_origin(),
                // Shift or Alt can already be up at the end of a busy frame.
                // Keep the modifier state recorded on the actual mouse event.
                i.events
                    .iter()
                    .rev()
                    .find_map(|e| match e {
                        egui::Event::PointerButton {
                            button: PointerButton::Primary,
                            pressed: false,
                            modifiers,
                            ..
                        } => Some(*modifiers),
                        _ => None,
                    })
                    .unwrap_or(i.modifiers),
                i.key_down(Key::Space),
                i.pointer.latest_pos(),
            )
        });
        let Some(pos) = response
            .interact_pointer_pos()
            .or(response.hover_pos())
            .or(mouse.filter(|_| response.drag_stopped()))
        else {
            self.canvas.cursor = None;
            return;
        };
        let q = t.doc(pos);
        let in_area = d.area().expand(6.).contains(q);
        self.canvas.cursor = (in_area || response.dragged()).then_some(q);
        let tool = if space || response.dragged_by(PointerButton::Middle) {
            Tool::Pan
        } else {
            self.canvas.tool
        };
        let start = origin.map(|p| t.doc(p)).unwrap_or(q);
        let threshold = t.threshold();
        if (response.clicked() || response.secondary_clicked() || response.drag_started())
            && let Some(focus) = ctx.memory(|m| m.focused())
        {
            ctx.memory_mut(|m| m.surrender_focus(focus));
        }
        if tool == Tool::Select
            && self.canvas.gesture.is_none()
            && self.canvas.original
            && let Some(field) = dates::hit(d, q)
        {
            if response.clicked() {
                self.open_dates(Some(field));
                return;
            }
            if response.hovered() && !response.drag_started() && !response.secondary_clicked() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
                response.clone().on_hover_text("Даты создания и ревизии");
                return;
            }
        }
        if tool == Tool::Select
            && self.canvas.gesture.is_none()
            && let Some(model) = self.doc.model()
            && self.canvas.original
            && let Some(cell) = readers::hit(model, d, q)
        {
            if response.clicked() {
                self.open_readers(cell);
                return;
            }
            if response.hovered() && !response.drag_started() && !response.secondary_clicked() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
                let help = match cell {
                    readers::Cell::List if model.reader_source(d).id == model.root => {
                        "Читатели проекта"
                    }
                    readers::Cell::List => "Читатели листа",
                    readers::Cell::Add => "Добавить читателя",
                    readers::Cell::Entry(..) => "Изменить имя или дату чтения",
                };
                response.clone().on_hover_text(help);
                return;
            }
        }
        if response.secondary_clicked() {
            self.canvas.select_tool(Tool::Select);
            self.canvas.menu_point = Some(q);
            let target = hit(
                d,
                q,
                self.doc.selection(),
                threshold,
                self.canvas.geometry(&self.doc),
            )
            .selection();
            // The first selected arrow determines the default route in the
            // join dialog. A secondary click anywhere on the group keeps it.
            if !self.can_join() || !target.is_some_and(|s| self.doc.selection().contains(&s)) {
                self.doc.select(target);
            }
            return;
        }
        if tool == Tool::Brush && self.canvas.gesture.is_none() {
            let target = hit(
                d,
                q,
                self.doc.selection(),
                threshold,
                self.canvas.geometry(&self.doc),
            )
            .selection();
            if response.hovered() {
                self.brush_cursor(ctx, pos, target.is_some());
            }
            if response.clicked_by(PointerButton::Primary)
                && let Some(target) = target
            {
                self.brush_click(target, !mods.shift);
            }
            return;
        }
        if tool == Tool::Arrow
            && let Some(draft) = self.canvas.remote()
        {
            if response.clicked() || response.drag_stopped() {
                self.finish_through(draft, d.snap(q));
            } else if response.hovered() {
                ctx.set_cursor_icon(CursorIcon::Crosshair);
            }
            return;
        }
        if response.drag_started() {
            let h = hit(
                d,
                start,
                self.doc.selection(),
                threshold,
                self.canvas.geometry(&self.doc),
            );
            self.canvas.gesture = match tool {
                Tool::Pan => Some(Gesture::Pan),
                Tool::Arrow if d.area().expand(8.).contains(start) => Some(Gesture::Arrow(
                    self.canvas
                        .start
                        .unwrap_or_else(|| Target::at(d, start, None, threshold)),
                )),
                Tool::Select => {
                    if let Some(s) = h.selection()
                        && !self.doc.selection().contains(&s)
                    {
                        self.doc.select(Some(s));
                    }
                    Some(Gesture::Drag(h, start))
                }
                Tool::Block(_) | Tool::Note if d.area().contains(start) => {
                    Some(Gesture::New(tool, start))
                }
                _ => None,
            };
        }
        if response.dragged() && matches!(self.canvas.gesture, Some(Gesture::Pan)) {
            self.canvas.pan += response.drag_delta();
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        }
        if response.drag_stopped() {
            let Some(g) = self.canvas.gesture.take() else {
                return;
            };
            match g {
                Gesture::Pan => {}
                Gesture::Arrow(start) if in_area => self.connect(
                    start,
                    Target::at(self.doc.page().unwrap(), q, None, threshold),
                ),
                Gesture::Arrow(_) => self.canvas.stop(),
                Gesture::Drag(h, from) => self.finish_drag(h, from, q, t, mods.alt),
                Gesture::New(tool, from) => {
                    let r = box_between(from, q);
                    self.place_object(tool, from, (r.w >= 25. && r.h >= 15.).then_some(r));
                }
            }
            return;
        }
        if response.clicked() {
            let d = self.doc.page().unwrap();
            match tool {
                Tool::Select => {
                    let s = hit(
                        d,
                        q,
                        self.doc.selection(),
                        threshold,
                        self.canvas.geometry(&self.doc),
                    )
                    .selection();
                    if self.prefs.ramus_keys && mods.command && !mods.shift && !mods.alt && in_area
                    {
                        match s {
                            Some(Selection::Block(id))
                                if d.block(id).is_some_and(|b| b.process()) =>
                            {
                                self.doc.select(s);
                                self.activate();
                                return;
                            }
                            None => {
                                self.up();
                                return;
                            }
                            _ => {}
                        }
                    }
                    if (mods.alt || self.flow.is_some())
                        && !mods.shift
                        && !mods.command
                        && let Some(Selection::Arrow(id)) = s
                    {
                        self.trace_arrow(id);
                        return;
                    }
                    let repeated = mods.is_none()
                        && response.clicked_by(PointerButton::Primary)
                        && self
                            .canvas
                            .repeated_click(&self.doc, s, pos, ctx.input(|i| i.time));
                    if (mods.shift || mods.command)
                        && let Some(s) = s
                    {
                        self.doc.toggle(s);
                    } else {
                        self.doc.select(s);
                    }
                    if repeated {
                        if self.prefs.options.rename_on_double
                            && matches!(s, Some(Selection::Block(_)))
                        {
                            self.open_properties();
                            self.focus_name = true;
                        } else {
                            self.activate();
                        }
                    }
                }
                Tool::Leader if in_area => {
                    self.place_leader(q, threshold, mods.shift);
                    return;
                }
                Tool::Arrow if in_area => {
                    let target = Target::at(d, q, None, threshold);
                    if let Some(start) = self.canvas.start.take() {
                        self.connect(start, target);
                    } else {
                        self.canvas.across =
                            through::Pending::pick(&self.doc, target, q, threshold);
                        self.canvas.start = Some(target);
                    }
                }
                Tool::Block(_) | Tool::Note if in_area => self.place_object(tool, q, None),
                _ => {}
            }
        }
        if response.hovered()
            && let Some(d) = self.doc.page()
        {
            ctx.set_cursor_icon(match tool {
                Tool::Pan => CursorIcon::Grab,
                Tool::Select => hit(
                    d,
                    q,
                    self.doc.selection(),
                    threshold,
                    self.canvas.geometry(&self.doc),
                )
                .cursor(d),
                _ if in_area => CursorIcon::Crosshair,
                _ => CursorIcon::Default,
            });
        }
    }

    fn flow_overlay(&self, p: &Painter, t: Transform, d: &Page) {
        let Some(marks) = self.flow.as_ref().and_then(|f| f.marks(d.id)) else {
            return;
        };
        let Some(geometry) = self.canvas.geometry(&self.doc) else {
            return;
        };
        p.rect_filled(t.rect(d.area()), 0., palette().paper.gamma_multiply(0.45));
        let reveal = |rect: Screen| {
            if rect.is_positive()
                && let Some(img) = self.canvas.raster.as_ref()
            {
                let bounds = img.sampling.bounds(t);
                let rect = rect.intersect(bounds);
                if !rect.is_positive() {
                    return;
                }
                let uv = |q: Pos2| ((q - bounds.min) / bounds.size()).to_pos2();
                p.image(
                    img.texture.id(),
                    rect,
                    Screen::from_min_max(uv(rect.min), uv(rect.max)),
                    Color::WHITE,
                );
            }
        };
        for (&id, &color) in &marks.blocks {
            if let Some(b) = d.block(id) {
                let bounds = t.rect(b.rect);
                p.rect(
                    bounds,
                    3.,
                    color.gamma_multiply(0.10),
                    Stroke::new(2.4_f32, color),
                    StrokeKind::Middle,
                );
                // Reveal original text and fills of the sources and receivers.
                reveal(bounds.shrink(1.3));
            }
        }
        for g in geometry {
            let Some(&direction) = marks.arrows.get(&g.id) else {
                continue;
            };
            let active = self.doc.selected() == Some(Selection::Arrow(g.id));
            let color = if active {
                palette().accent
            } else {
                flow::tint(direction)
            };
            let width: f32 = if active { 3.8 } else { 2.8 };
            let points = g.points.iter().map(|&q| t.point(q)).collect::<Vec<_>>();
            p.line(
                points.clone(),
                Stroke::new(width + 4., palette().paper.gamma_multiply(0.80)),
            );
            p.line(points.clone(), Stroke::new(width, color));
            if let Some(last) = points.last().copied()
                && let Some(prev) = points
                    .iter()
                    .rev()
                    .copied()
                    .find(|q| q.distance(last) > 0.5)
            {
                let dir = (last - prev).normalized();
                let tail = last - dir * 10.;
                let wing = vec2(-dir.y, dir.x) * 4.7;
                p.add(egui::Shape::convex_polygon(
                    vec![last, tail + wing, tail - wing],
                    color,
                    Stroke::NONE,
                ));
            }
            if let Some(a) = d.arrow(g.id)
                && !a.hidden
                && !a.name.trim().is_empty()
            {
                let bounds = t.rect(g.label);
                if let Some((a, b)) = g.callout() {
                    p.line_segment([t.point(a), t.point(b)], Stroke::new(1.2_f32, color));
                }
                reveal(bounds);
                p.rect(
                    bounds.expand(1.),
                    3.,
                    color.gamma_multiply(0.10),
                    Stroke::new(1.3_f32, color),
                    StrokeKind::Outside,
                );
            }
        }
        for &(id, end, color) in &marks.ends {
            if let Some(g) = geometry.iter().find(|g| g.id == id)
                && let Some(&q) = if end == 0 {
                    g.points.first()
                } else {
                    g.points.last()
                }
            {
                p.circle(
                    t.point(q),
                    4.6,
                    palette().paper,
                    Stroke::new(2.7_f32, color),
                );
            }
        }
    }
    fn overlay(&self, p: &Painter, t: Transform, d: &Page) {
        let pen = Stroke::new(1.7_f32, palette().accent);
        let fill = palette().accent.gamma_multiply(0.10);
        let highlight = |r: Screen| {
            p.rect(r, 2., fill, pen, StrokeKind::Middle);
            p.rect(
                Screen::from_center_size(r.max, Vec2::splat(8.)),
                1.,
                palette().paper,
                pen,
                StrokeKind::Middle,
            );
        };
        let dot = |q: Point, c: Color| {
            p.circle(t.point(q), 4.3, palette().paper, Stroke::new(2_f32, c));
        };
        if self.prefs.grid && d.panels() > 1 {
            let area = t.sheet.intersect(p.clip_rect());
            let pen = Stroke::new(1.1_f32, palette().accent.gamma_multiply(0.55));
            for i in 1..d.panels() {
                let x = t.sheet.min.x + t.sheet.width() * (i as f32 / d.panels() as f32);
                if area.is_positive() && (area.left()..=area.right()).contains(&x) {
                    p.extend(egui::Shape::dashed_line(
                        &[pos2(x, area.top()), pos2(x, area.bottom())],
                        pen,
                        7.,
                        5.,
                    ));
                }
            }
        }
        if self.canvas.original && self.prefs.grid && t.scale > 0.42 {
            let area = t.rect(d.area()).intersect(p.clip_rect());
            if area.is_positive() {
                let step = if t.scale < 1. { 20. } else { 10. };
                let start = t.doc(area.min);
                let end = t.doc(area.max);
                for i in (start.x / step).ceil() as i32..=(end.x / step).floor() as i32 {
                    for j in (start.y / step).ceil() as i32..=(end.y / step).floor() as i32 {
                        p.circle_filled(
                            t.point(Point::new(f64::from(i) * step, f64::from(j) * step)),
                            0.85,
                            palette().ink.gamma_multiply(0.26),
                        );
                    }
                }
            }
        }
        self.flow_overlay(p, t, d);
        if let Some((r, when)) = self.canvas.pulse {
            let fraction = when.elapsed().as_secs_f32() / 1.25;
            if fraction < 1. {
                let b = t.rect(r).expand(5. + fraction * 12.);
                let stroke = Stroke::new(2.4_f32, palette().accent.gamma_multiply(1. - fraction));
                p.rect_stroke(b, 6., stroke, StrokeKind::Outside);
                p.ctx().request_repaint_after(Duration::from_millis(32));
            }
        }
        for &s in self.doc.selection() {
            if let Selection::Arrow(id) = s
                && let Some(a) = d.arrow(id)
            {
                if self
                    .flow
                    .as_ref()
                    .and_then(|f| f.marks(d.id))
                    .is_some_and(|m| m.arrows.contains_key(&id))
                {
                    continue;
                }
                let pts = d.route(a);
                if let (Some(first), Some(last)) = (pts.first(), pts.last()) {
                    // Highlight the full strip while keeping the pattern legible.
                    let visual_width = a.stroke.half_width(a.width) as f32 * 2. * t.scale;
                    t.path(
                        p,
                        pts.clone(),
                        Stroke::new(
                            visual_width.max(1.) + 5.,
                            palette().accent.gamma_multiply(0.18),
                        ),
                    );
                    dot(*first, palette().accent);
                    // In the working view the coloured arrowhead is itself
                    // the target. An opaque handle would obscure its direction.
                    if self.canvas.original || matches!(a.b, End::Joint(..) | End::Free(..)) {
                        dot(*last, palette().accent);
                    } else if self
                        .canvas
                        .cursor
                        .is_some_and(|q| q.distance(*last) < t.threshold())
                    {
                        p.circle_stroke(t.point(*last), 6., pen);
                    }
                }
                if a.hidden
                    || a.name.is_empty()
                    || !self.canvas.original && self.doc.selected() == Some(s)
                {
                    continue;
                }
            }
            if let Some(r) = s.bounds_in(d, self.canvas.geometry(&self.doc)) {
                highlight(t.rect(r));
            }
        }
        let Some(q) = self.canvas.cursor else { return };
        if self.canvas.tool == Tool::Leader {
            self.leader_preview(p, t, q);
        }
        if let Some(draft) = self.canvas.remote() {
            self.preview_through(p, t, d, q, draft);
            return;
        }
        if self.canvas.tool == Tool::Arrow {
            let target = Target::at(d, q, None, t.threshold());
            let start = match self.canvas.gesture {
                Some(Gesture::Arrow(s)) => Some(s),
                _ => self.canvas.start,
            };
            for b in &d.blocks {
                if b.rect.expand(24.).contains(q) {
                    p.rect_stroke(t.rect(b.rect), 1., pen, StrokeKind::Outside);
                    for side in Side::ALL {
                        dot(b.rect.at_side(side, 0.5), palette().accent);
                    }
                }
            }
            let point = d.pos(target.preview());
            let col = match target {
                Target::Split(..) => palette().amber,
                Target::Port(End::Free(_)) => palette().muted,
                _ => palette().ocean,
            };
            if let Some(from) = start {
                let (a, b) = End::directed(from.preview(), target.preview(), d.notation);
                let pts = d.draft_route(a, b, None);
                if pts.len() > 1 {
                    let n = pts.len();
                    let delta = t.point(pts[n - 1]) - t.point(pts[n - 2]);
                    let v = delta.normalized() * 10.;
                    p.arrow(t.point(pts[n - 1]) - v, v, pen);
                }
                t.path(p, pts, pen);
                dot(d.pos(from.preview()), palette().accent);
            }
            dot(point, col);
            let text = match target {
                Target::Split(..) => "Ветвление",
                Target::Port(End::Joint(..)) => "Общий узел",
                Target::Port(End::Block(_, s, _) | End::Border(s, _))
                    if d.notation == Notation::Idef0 =>
                {
                    s.role()
                }
                Target::Port(End::Block(..)) => "Блок",
                Target::Port(End::Border(..)) => "Граница",
                _ => "Свободная точка",
            };
            let r = Screen::from_min_size(t.point(point) + vec2(12., -29.), vec2(130., 24.));
            p.rect_filled(r, 5., col);
            p.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                text,
                bold_font(12.5),
                palette().paper,
            );
        }
        if self
            .canvas
            .raster
            .as_ref()
            .is_some_and(|r| r.motion.is_some())
        {
            return;
        }
        match self.canvas.gesture {
            Some(Gesture::Drag(h, from)) => {
                let delta = if self.prefs.snap && !p.ctx().input(|i| i.modifiers.alt) {
                    (q - from).grid(5.)
                } else {
                    q - from
                };
                match h {
                    Hit::Move(_) => {
                        for &s in self.doc.selection() {
                            if let Some(r) = s.bounds_in(d, self.canvas.geometry(&self.doc)) {
                                highlight(t.rect(r.moved(delta).inside(d.area())));
                            }
                        }
                    }
                    Hit::Empty => {
                        p.rect(
                            t.rect(box_between(from, q)),
                            0.,
                            fill,
                            pen,
                            StrokeKind::Inside,
                        );
                    }
                    Hit::Resize(s) => {
                        if let Some(r) = s.bounds_in(d, self.canvas.geometry(&self.doc)) {
                            highlight(t.rect(scaled(r, delta, d.area())));
                        }
                    }
                    Hit::Line(id, i) => {
                        if let Some(a) = d.arrow(id) {
                            t.path(p, routing::move_segment(&d.route(a), i, from + delta), pen);
                        }
                    }
                    Hit::End(id, idx) => {
                        if let Some(a) = d.arrow(id) {
                            let mut ends = a.ends();
                            ends[idx] = Target::at(d, q, Some(id), t.threshold()).preview();
                            t.path(p, d.draft_route(ends[0], ends[1], Some(id)), pen);
                            dot(d.pos(ends[idx]), palette().ocean);
                        }
                    }
                }
            }
            Some(Gesture::New(_, from)) => highlight(t.rect(box_between(from, q))),
            _ => {}
        }
    }

    pub(super) fn diagram(&mut self, ui: &mut Ui) {
        let Some(d) = self.doc.page() else {
            let space = ui.available_rect_before_wrap();
            ui.painter().rect_filled(space, 0., palette().board);
            ui.vertical_centered(|ui| {
                ui.add_space((space.height() * 0.43 - 38.).max(8.));
                let (_, r) = ui.allocate_space(Vec2::splat(28.));
                glyph(ui.painter(), r, palette().accent, Glyph::Process);
                ui.add_space(6.);
                if self.board.assistant && self.visible_sides().1 {
                    ui.label(bold("Здесь появится черновик", 16.));
                    ui.label(subtle(
                        "Опишите процесс в чате и проверьте готовую схему перед добавлением.",
                    ));
                } else {
                    ui.label(bold("Создайте или выберите модель", 16.));
                    if dialog_button(ui, Some(Glyph::Chat), "Схема с ИИ…", false).clicked()
                    {
                        self.switch(View::Chat);
                    }
                }
                ui.add_space(9.);
                if ui.link("Создать модель вручную").clicked() {
                    self.dialog = Some(Dialog::model(false));
                }
            });
            return;
        };
        let ctx = ui.ctx().clone();
        let (viewport, response) =
            ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        if response.hovered() {
            let (zoom, wheel, hover) =
                ctx.input(|i| (i.zoom_delta(), i.raw_scroll_delta, i.pointer.hover_pos()));
            if zoom != 1. || wheel.y.abs() + wheel.x.abs() > 0. {
                let factor = if zoom != 1. {
                    zoom
                } else {
                    (wheel.y * 0.0025).exp()
                };
                self.canvas.zoom_at(
                    factor,
                    hover.unwrap_or(viewport.center()) - viewport.center(),
                );
                self.canvas.pan.x += wheel.x;
            }
        }
        self.canvas.original = self.prefs.original_sheet;
        let t = self.canvas.transform(viewport, d.area());
        let t = self.canvas.focus_target(&self.doc, viewport, t);
        self.interact_sheet(&response, t, &ctx);
        if self.doc.page().is_none() {
            return;
        }
        let p = ui.painter_at(viewport);
        p.rect_filled(viewport, 0., palette().board);
        if self.canvas.original {
            for i in (1..=5).rev() {
                let r = t.sheet.expand(i as f32).translate(vec2(0., 2.));
                p.rect_filled(r, i as f32, Color::from_black_alpha(6));
            }
        } else if self.prefs.grid {
            dots(&p, t, viewport);
        }
        let (motion, hints) = self
            .canvas
            .motion(&self.doc, &self.prefs, ctx.input(|i| i.modifiers.alt))
            .map_or((None, guides::Guides::default()), |(m, g)| (Some(m), g));
        let original = self.doc.page().unwrap();
        let preview = motion.as_ref().map(|m| m.apply(original));
        let sheet = preview.as_ref().unwrap_or(original);
        match self
            .canvas
            .image(&ctx, &self.doc, t, viewport, sheet, motion)
        {
            Ok((texture, bounds)) => {
                p.image(
                    texture,
                    bounds,
                    Screen::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color::WHITE,
                );
            }
            Err(e) => {
                p.text(
                    viewport.center(),
                    egui::Align2::CENTER_CENTER,
                    e.to_string(),
                    FontId::proportional(14.),
                    palette().danger,
                );
            }
        }
        self.overlay(&p, t, sheet);
        if preview.is_some() {
            hints.paint(&p, t, sheet);
            guides::overlaps(&p, t, original, sheet);
        }
        response.context_menu(|ui| {
            if self.can_join() {
                ui.label(subtle(format!(
                    "Стрелок выбрано · {}",
                    self.doc.selection().len()
                )));
                if ui.button("Объединить стрелки…").clicked() {
                    self.open_join();
                    ui.close();
                }
            } else if self.doc.selected().is_some() {
                if ui.button("Связи объекта    F4").clicked() {
                    self.switch(View::Navigator);
                    ui.close();
                }
                if ui.button("Свойства    F2").clicked() {
                    self.open_properties();
                    self.focus_name = true;
                    ui.close();
                }
                if let Some(Selection::Block(id)) = self.doc.selected()
                    && self
                        .doc
                        .page()
                        .is_some_and(|d| d.block(id).is_some_and(|b| b.process()))
                    && ui.button("Декомпозиция").clicked()
                {
                    self.activate();
                    ui.close();
                }
                if let Some(Selection::Block(id)) = self.doc.selected() {
                    self.block_actions(ui, id);
                }
                if let Some(Selection::Arrow(id)) = self.doc.selected() {
                    if ui.button("Проследить поток    F6").clicked() {
                        self.trace_arrow(id);
                        ui.close();
                    }
                    if self
                        .doc
                        .page()
                        .and_then(|d| d.arrow(id))
                        .is_some_and(|a| a.stream >= 0)
                        && ui.button("Состав потока…").clicked()
                    {
                        self.open_stream(id);
                        ui.close();
                    }
                    ui.menu_button("Связи с листами", |ui| {
                        self.port_actions(ui, id)
                    });
                    self.arrow_actions(ui, id);
                }
            }
            if self.doc.selected().is_some() {
                if ui.button("Оформление по образцу    I").clicked() {
                    self.toggle_brush();
                    ui.close();
                }
                if ui.button("Перенести на другой лист    Ctrl+X").clicked() {
                    self.cut(ui.ctx());
                    ui.close();
                }
                if ui.button("Дублировать").clicked() {
                    self.duplicate();
                    ui.close();
                }
                if ui
                    .button(RichText::new("Удалить").color(palette().danger))
                    .clicked()
                {
                    self.delete();
                    ui.close();
                }
            } else {
                if self
                    .pending_move
                    .as_ref()
                    .is_some_and(|p| p.source() != self.doc.page_id())
                    && ui.button("Перенести сюда    Ctrl+V").clicked()
                {
                    self.paste();
                    ui.close();
                }
                if ui.button("Добавить блок").clicked() {
                    self.canvas.select_tool(Tool::Block(3));
                    ui.close();
                }
                if ui.button("Процессы из списка…").clicked() {
                    self.open_processes(String::new());
                    ui.close();
                }
                if ui.button("Вставить надпись").clicked() {
                    self.canvas.select_tool(Tool::Note);
                    ui.close();
                }
                if ui.button("Весь лист").clicked() {
                    self.canvas.fit();
                    ui.close();
                }
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dfd_objects_can_be_placed_reloaded_and_undone_after_a_cancelled_move() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().to_owned()));
        let p = Project::new("Грузы", Notation::Dfd);
        let root = p.models[0].root;
        app.doc = Session::new(p, true);
        app.switch(View::Diagram);
        let size = vec2(1480., 1060.);
        let mut w = crate::desktop::test_window::Window::new(&mut app, size);
        let before = app.project().rsf().unwrap();
        let external = (1001, "Внешняя сущность", 525.);
        let store = (1002, "Хранилище", 823.);
        for (kind, title, x) in [external, store] {
            app.canvas.select_tool(Tool::Block(kind));
            w.click_at(&mut app, pos2(x, 445.));
            let Some(Selection::Block(id)) = app.doc.selected() else {
                panic!("Не создан объект {title}");
            };
            let b = app.doc.page().unwrap().block(id).unwrap();
            assert_eq!(b.kind, kind);
            assert_eq!(b.name, title);
            assert!(app.canvas.tool == Tool::Select);
        }
        let bytes = app.project().rsf().unwrap();
        let p = Project::from_rsf(&bytes).unwrap();
        let blocks = &p.page(root).unwrap().blocks;
        assert_eq!(blocks.len(), 2);
        assert!(blocks.iter().any(|b| b.kind == 1001));
        assert!(blocks.iter().any(|b| b.kind == 1002));
        w.menu(&mut app, "Правка", "Перенести на другой лист");
        assert!(app.pending_move.is_some());
        assert_eq!(w.copied.last().map(String::as_str), Some("Хранилище"));
        w.key(&mut app, Key::Escape, egui::Modifiers::NONE);
        assert!(app.pending_move.is_none());
        assert_eq!(app.project().rsf().unwrap(), bytes);
        assert!(app.doc.undo() && app.doc.undo());
        assert!(!app.doc.dirty());
        assert_eq!(app.project().rsf().unwrap(), before);
    }

    #[test]
    fn dfds_role_actions_preserve_its_name_and_undo_the_process_detachment() {
        let mut p = Project::new("Склад", Notation::Dfds);
        let root = p.models[0].root;
        let first = Point::new(90., 120.);
        let a = p.add_block(root, first, "Приёмка", 3).unwrap();
        let at = Point::new(400., 220.);
        let b = p.add_block(root, at, "Экспедитор", 1003).unwrap();
        p.set_role_process(root, b, Some(a)).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().to_owned()));
        app.doc = Session::new(p, true);
        app.switch(View::Diagram);
        app.doc.select(Some(Selection::Block(b)));
        app.open_properties();
        let size = vec2(1600., 1240.);
        let mut w = crate::desktop::test_window::Window::new(&mut app, size);
        assert!(w.shows("Связанный процесс") && w.shows("Приёмка · #"));
        let before = app.project().rsf().unwrap();
        let menu = "Действия с блоком";
        w.menu(&mut app, menu, "Копировать оформление роли…");
        assert!(w.shows("Оформление ролей"));
        w.click(&mut app, "Отмена");
        assert!(!app.doc.dirty());
        w.menu(&mut app, menu, "Отвязать роль от процесса");
        let role = app.doc.page().unwrap().block(b).unwrap();
        assert_eq!(role.name, "Экспедитор");
        assert!(role.owner < 0 && w.shows("Не назначен"));
        assert!(app.doc.undo());
        assert_eq!(app.project().rsf().unwrap(), before);
    }

    #[test]
    fn idef_context_rejects_another_block_and_duplicate_before_any_edit() {
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let before = app.doc.revision();
        let id = app.doc.page().unwrap().blocks[0].id;
        app.place_object(Tool::Block(3), Point::new(600., 120.), None);
        assert_eq!(app.doc.revision(), before);
        app.doc.select(Some(Selection::Block(id)));
        app.duplicate();
        assert_eq!(app.doc.revision(), before);
        assert_eq!(app.doc.page().unwrap().blocks.len(), 1);
    }

    #[test]
    fn new_context_arrows_follow_decomposition_and_undo_together() {
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let root = app.doc.page_id();
        let child = app.doc.page().unwrap().blocks[0].id;
        let before = app.project().page(child).unwrap().clone();
        for side in [Side::Left, Side::Top, Side::Right, Side::Bottom] {
            app.connect(
                Target::Port(End::Border(side, 0.27)),
                Target::Port(End::Block(child, side, 0.27)),
            );
            let saved = Project::from_rsf(&app.project().desktop_rsf().unwrap()).unwrap();
            let parent = saved.page(root).unwrap().arrows.last().unwrap();
            let index = usize::from(side != Side::Right);
            let linked = tamus::hierarchy::Interfaces::new(saved.model(root).unwrap())
                .state(tamus::hierarchy::Port::new(root, parent.id, index))
                .paired()
                .unwrap();
            assert_eq!(linked.page, child);
            let page = saved.page(child).unwrap();
            assert_eq!(page.arrows.len(), before.arrows.len() + 1);
            assert_eq!(page.arrow(linked.arrow).unwrap().stream, parent.stream);
            assert!(app.doc.undo());
            assert_eq!(app.project().page(child), Some(&before));
        }
    }

    #[test]
    fn a_suggested_control_or_output_reaches_the_frame_and_reverses_as_needed() {
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        app.edit_page("Удалить связи", |d| {
            d.arrows.retain(|a| {
                !matches!(a.b, End::Block(_, Side::Top, _))
                    && !matches!(a.a, End::Block(_, Side::Right, _))
            })
        });
        let original = app.doc.page().unwrap().clone();
        let block = original.blocks[0].id;
        let vp = Screen::from_min_size(Pos2::ZERO, vec2(440., 235.));
        for (side, n) in [(Side::Top, 1), (Side::Right, 0)] {
            let at = End::Block(block, side, 0.5);
            let edge = End::Border(side, 0.5);
            app.canvas.zoom(1.7);
            app.canvas.locate_at(
                Selection::Block(block),
                Rect::at(original.pos(at), 26., 26.),
            );
            app.canvas.begin_arrow(at);
            let t = app.canvas.transform(vp, original.area());
            let t = app.canvas.focus_target(&app.doc, vp, t);
            assert!(vp.contains(t.point(original.pos(edge))));
            let start = app.canvas.start.take().unwrap();
            app.connect(start, Target::Port(edge));
            let ends = app.doc.page().unwrap().arrows.last().unwrap().ends();
            assert_eq!(ends[n], at);
            assert_eq!(ends[1 - n], edge);
            assert!(app.doc.undo());
            assert_eq!(app.doc.page(), Some(&original));
        }
    }

    #[test]
    fn fast_shift_click_toggles_the_second_block_using_event_modifiers() {
        use egui::{CentralPanel, Event, Modifiers, RawInput};
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let sheet = app.doc.page().unwrap().blocks[0].id;
        assert!(app.doc.navigate(sheet));
        let page = app.doc.page().unwrap().clone();
        let mut pos = Pos2::ZERO;
        let mut step = |app: &mut Editor, events| {
            let input = RawInput {
                screen_rect: Some(Screen::from_min_size(Pos2::ZERO, vec2(1030., 766.))),
                focused: true,
                events,
                modifiers: Modifiers::default(),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    pos = app
                        .canvas
                        .transform(ui.available_rect_before_wrap(), page.area())
                        .point(page.blocks[1].rect.center());
                    app.diagram(ui);
                });
            });
            pos
        };
        let at = step(&mut app, vec![]);
        let first = Selection::Block(page.blocks[0].id);
        let second = Selection::Block(page.blocks[1].id);
        for modifiers in [Modifiers::SHIFT, Modifiers::COMMAND] {
            app.doc.select(Some(first));
            let click = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers,
            };
            step(
                &mut app,
                vec![Event::PointerMoved(at), click(true), click(false)],
            );
            assert_eq!(app.doc.selection(), &[first, second]);
        }
    }

    #[test]
    fn cursor_zoom_and_geometry() {
        let mut c = Canvas::default();
        let a = Rect::new(0., 0., 800., 444.);
        let vp = Screen::from_min_max(pos2(0., 0.), pos2(920., 620.));
        let t = c.transform(vp, a);
        let q = Point::new(183., 218.);
        let pos = t.point(q);
        assert!(t.doc(pos).distance(q) < 0.001);
        c.zoom_at(1.8, pos - vp.center());
        assert!(c.transform(vp, a).point(q).distance(pos) < 0.001);
    }
    #[test]
    fn pointer_motion_reroutes_all_four_sides_before_release_with_one_undo() {
        use egui::{CentralPanel, Event, RawInput};
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        app.prefs.snap = true;
        let unsaved = app.doc.page().unwrap().clone();
        let data = app.project().rsf().unwrap();
        app.doc = Session::new(Project::from_rsf(&data).unwrap(), true);
        let original = app.doc.page().unwrap().clone();
        assert!(original.arrows.iter().all(|a| a.label.is_some()));
        let center = original.blocks[0].rect.center();
        let mut t = None;
        let mut step = |app: &mut Editor, events| {
            let input = RawInput {
                screen_rect: Some(Screen::from_min_size(Pos2::ZERO, vec2(1160., 760.))),
                events,
                focused: true,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    t = Some(
                        app.canvas
                            .transform(ui.available_rect_before_wrap(), original.area()),
                    );
                    app.diagram(ui);
                });
            });
            t.unwrap()
        };
        let t = step(&mut app, vec![]);
        let start = t.point(center);
        let press = |pos, pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]
        };
        for cancel in [true, false] {
            step(&mut app, press(start, true));
            for delta in [Point::new(-35., 15.), Point::new(50., 45.)] {
                step(&mut app, vec![Event::PointerMoved(t.point(center + delta))]);
                assert_eq!(app.doc.page(), Some(&original));
                assert!(!app.doc.dirty());
                assert!(app.canvas.live.is_some());
                let raster = app.canvas.raster.as_ref().unwrap();
                assert_eq!(raster.motion.as_ref().unwrap().delta, delta);
                let mut expected = unsaved.clone();
                expected.place(original.blocks[0].id, original.blocks[0].rect.moved(delta));
                let positions = expected.arrow_geometry();
                for geometry in &raster.geometry {
                    let from_new = positions.iter().find(|g| g.id == geometry.id).unwrap();
                    assert_eq!(geometry.label, from_new.label);
                    let arrow = original.arrow(geometry.id).unwrap();
                    for (i, end) in arrow.ends().iter().enumerate() {
                        let expected = original.pos(*end)
                            + if end.block().is_some() {
                                delta
                            } else {
                                Point::default()
                            };
                        let actual = if i == 0 {
                            geometry.points[0]
                        } else {
                            *geometry.points.last().unwrap()
                        };
                        assert!(
                            actual.distance(expected) < 0.001,
                            "{actual:?} != {expected:?}"
                        );
                    }
                }
            }
            if cancel {
                app.canvas.stop();
            }
            step(
                &mut app,
                press(t.point(center + Point::new(50., 45.)), false),
            );
            assert!(app.canvas.raster.as_ref().unwrap().motion.is_none());
            assert!(app.canvas.live.is_none());
            if !cancel {
                assert_eq!(
                    app.doc.page().unwrap().blocks[0].rect.center(),
                    center + Point::new(50., 45.)
                );
                assert!(app.doc.undo());
            }
            assert_eq!(app.doc.page(), Some(&original));
            assert!(!app.doc.dirty() && !app.doc.undo());
        }
    }

    #[test]
    fn new_object_defaults_do_not_repaint_existing_objects_or_require_a_second_undo() {
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        assert!(app.doc.navigate(app.doc.page().unwrap().blocks[0].id));
        let old_page = app.doc.page().unwrap().clone();
        let b = &mut app.prefs.options.brushes[0];
        b.fill = 0x9addee;
        b.ink = 0x224466;
        b.font.size = 17;
        b.font.name = "Liberation Mono".into();
        app.prefs.options.brushes[4].ink = 0x2451ac;
        app.prefs.options.brushes[4].font.name = "Times New Roman".into();
        app.prefs.options.brushes[5].ink = 0x7744aa;
        app.place_object(Tool::Block(3), Point::new(620., 108.), None);
        let page = app.doc.page().unwrap();
        assert_eq!(page.blocks[0], old_page.blocks[0]);
        let last = page.blocks.last().unwrap();
        assert_eq!(
            (last.fill, last.ink, last.font.size),
            (0x9addee, 0x224466, 17)
        );
        let id = last.id;
        app.connect(
            Target::Port(End::Border(Side::Top, 0.76)),
            Target::Port(End::Block(id, Side::Top, 0.5)),
        );
        let last = app.doc.page().unwrap().arrows.last().unwrap();
        assert_eq!(last.color, 0x2451ac);
        assert_eq!(last.font.name, "Times New Roman");
        app.place_object(Tool::Note, Point::new(324., 380.), None);
        assert_eq!(
            app.doc.page().unwrap().notes.last().unwrap().color,
            0x7744aa
        );
        let copy = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
        let saved = copy.page(old_page.id).unwrap();
        assert_eq!(saved.block(id).unwrap().font.name, "Liberation Mono");
        assert_eq!(saved.notes.last().unwrap().color, 0x7744aa);
        assert!(app.doc.undo() && app.doc.undo() && app.doc.undo());
        assert_eq!(app.doc.page().unwrap(), &old_page);
        assert!(!app.doc.dirty());
    }

    #[test]
    fn workspace_keeps_sheet_paths_and_export_identical_across_themes_and_selection() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let page = app.doc.page().unwrap().blocks[0].id;
        assert!(app.doc.navigate(page));
        let before = app.project().rsf().unwrap();
        let model = app.doc.model().unwrap();
        let svg = render::svg(model, page).unwrap();
        let png = render::export(model, page, "png", 1.).unwrap();
        let pdf = render::pdf(model, &[page]).unwrap();
        let mut live = render::LiveSheet::default();
        for dark in [true, false, true] {
            theme::activate(&ctx, dark);
            let arrow = app.doc.page().unwrap().arrows[0].id;
            app.doc.select(Some(Selection::Arrow(arrow)));
            let sheet = app.doc.page().unwrap();
            let model = app.doc.model().unwrap();
            let view = workspace_style(1., Some(arrow));
            let (image, geometry) = view.draw(model, sheet, 1., None, None).unwrap();
            let (moving, _) = view.draw(model, sheet, 1., None, Some(&mut live)).unwrap();
            // The gesture cache composites individual translucent stamps.
            // One rounding unit is possible at their overlapping edges.
            assert_eq!(
                (image.width(), image.height()),
                (moving.width(), moving.height())
            );
            assert!(
                image
                    .data()
                    .iter()
                    .zip(moving.data())
                    .all(|(a, b)| a.abs_diff(*b) <= 1)
            );
            for (g, want) in geometry.iter().zip(sheet.arrow_geometry()) {
                assert_eq!(
                    (g.id, &g.points, g.label),
                    (want.id, &want.points, want.label)
                );
            }
            assert_eq!(render::svg(model, page).unwrap(), svg);
            assert_eq!(render::export(model, page, "png", 1.).unwrap(), png);
            assert_eq!(render::pdf(model, &[page]).unwrap(), pdf);
            assert_eq!(app.project().rsf().unwrap(), before);
            assert!(!app.doc.dirty() && app.doc.can_undo().is_none());
        }
    }

    #[test]
    fn dfds_secondary_size_changes_only_workspace_text() {
        let ctx = Context::default();
        let mut p = Project::new("Обращения", Notation::Dfds);
        let id = p.models[0].root;
        p.add_block(id, Point::new(220., 150.), "Ответить", 1)
            .unwrap();
        p.page_mut(id).unwrap().blocks[0].long_name = "Принять заявку".into();
        let model = &p.models[0];
        let sheet = p.page(id).unwrap();
        let svg = render::svg(model, id).unwrap();
        let snapshot = sheet.clone();
        let mut options = settings::Options::default();
        for dark in [true, false] {
            theme::activate(&ctx, dark);
            let default = workspace_style(1., None);
            assert_eq!(default.secondary, 2);
            let initial = default.draw(model, sheet, 1., None, None).unwrap().0;
            options.secondary = 5;
            theme::screen_options(&options);
            let adjusted = workspace_style(1., None);
            assert_eq!(adjusted.secondary, 5);
            let smaller = adjusted.draw(model, sheet, 1., None, None).unwrap().0;
            assert_ne!(initial.data(), smaller.data());
            assert_eq!(render::svg(model, id).unwrap(), svg);
            assert_eq!(sheet, &snapshot);
        }
    }

    #[test]
    fn title_fields_open_without_changing_the_sheet() {
        for (x, y, reader) in [
            (606., -0.625, true),
            (350., -0.875, false),
            (380., -0.625, false),
        ] {
            open_title_field(x, y, reader);
        }
    }
    fn open_title_field(x: f64, y: f64, reader: bool) {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut app = Editor::new(Preferences::default());
        app.prefs.original_sheet = true;
        app.request(Request::Demo);
        app.canvas.original = true;
        let original = app.doc.page().unwrap().clone();
        let selection = app.doc.selection().to_vec();
        let mut pos = Pos2::ZERO;
        for pressed in [None, Some(true), Some(false)] {
            let mut input = egui::RawInput {
                screen_rect: Some(Screen::from_min_size(Pos2::ZERO, vec2(1160., 760.))),
                focused: true,
                ..Default::default()
            };
            if let Some(pressed) = pressed {
                input.events.push(egui::Event::PointerMoved(pos));
                input.events.push(egui::Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let t = app
                        .canvas
                        .transform(ui.available_rect_before_wrap(), original.area());
                    pos = t.point(Point::new(x, model::TOP * y));
                    app.diagram(ui);
                });
                app.show_dialog(ctx);
            });
        }
        if reader {
            assert!(matches!(app.dialog, Some(Dialog::Readers(_))));
        } else {
            assert!(matches!(app.dialog, Some(Dialog::Dates(_))));
        }
        assert_eq!(app.doc.page(), Some(&original));
        assert_eq!(app.doc.selection(), selection);
        assert!(app.canvas.gesture.is_none() && !app.doc.dirty() && !app.doc.undo());
    }
    #[test]
    fn cancel_does_not_split_flow() {
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let d = app.doc.page().unwrap();
        let route = d.route(&d.arrows[0]);
        let target = Target::at(d, (route[0] + route[1]) * 0.5, None, 5.);
        assert!(matches!(target, Target::Split(..)));
        app.canvas.start = Some(target);
        app.canvas.stop();
        assert_eq!(app.doc.page().unwrap().arrows.len(), 4);
        app.connect(target, Target::Port(End::Free(Point::new(132., 356.))));
        assert_eq!(app.doc.page().unwrap().arrows.len(), 6);
        assert!(app.doc.undo() && !app.doc.dirty());
    }
}
