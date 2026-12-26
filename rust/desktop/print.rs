//! Modeless printer interaction is deliberately separated from opening the
//! preview. Selecting a sheet or exporting a PDF never starts a print job.
use super::*;
use egui::{Align, Layout, ScrollArea, TextureHandle};
use std::collections::{BTreeSet, VecDeque};
use std::sync::mpsc::{self, TryRecvError};
use tamus::{
    Model,
    model::TreeNode,
    printing::{self, Margins, Options, Orientation, Paper},
};

#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum Mode {
    #[default]
    Fit,
    Zoom,
    Grid,
}

#[derive(Default)]
pub(super) struct Panel {
    sheets: Vec<TreeNode>,
    marked: BTreeSet<Id>,
    current: usize,
    active: usize,
    scroll: bool,
    options: Options,
    separate: bool,
    mode: Mode,
    cache: VecDeque<(Id, bool, TextureHandle)>,
    error: String,
    job: Option<mpsc::Receiver<Result<Reply>>>,
    destination: spool::Destination,
    #[cfg(not(windows))]
    queues: Option<Vec<String>>,
}
enum Reply {
    #[cfg(not(windows))]
    Queues(Vec<String>),
    Sent(Option<String>),
}
#[derive(Default)]
enum Action {
    #[default]
    Stay,
    Close,
    Save,
    Submit,
    #[cfg(not(windows))]
    Browse,
}

impl Editor {
    pub(super) fn open_print(&mut self) {
        let Some(m) = self.doc.model() else { return };
        if self.printing.busy() {
            return;
        }
        self.printing = Panel::open(m, self.doc.page_id());
        self.dialog = Some(Dialog::Print);
    }
    #[cfg(feature = "screenshot")]
    pub(super) fn test_print(&mut self, view: &str) {
        self.open_print();
        let p = &mut self.printing;
        match view {
            "print-grid" => p.mode = Mode::Grid,
            "print-portrait" => {
                p.options.orientation = Orientation::Portrait;
                p.separate = true;
                p.options.margins.left = 18.;
                p.options.paper = Paper::A4;
            }
            #[cfg(not(windows))]
            "print-printer" => p.queues = Some(vec!["Studio".into()]),
            _ => {}
        }
    }
    pub(super) fn print_dialog(&mut self, ui: &mut Ui) -> bool {
        if let Some(message) = self.printing.poll() {
            self.notify(message);
            return false;
        }
        let Some(m) = self.doc.model() else {
            return false;
        };
        match self.printing.show(ui, m) {
            Action::Close => return false,
            Action::Save => return !self.file_task(FileTask::Print) && self.dialog.is_none(),
            #[cfg(not(windows))]
            Action::Browse => self
                .printing
                .start(ui.ctx(), || spool::printers().map(Reply::Queues)),
            Action::Submit => {
                let (model, ids, options, printer) = (
                    m.clone(),
                    self.printing.ids(),
                    self.printing.options,
                    self.printing.destination.clone(),
                );
                self.printing.start(ui.ctx(), move || {
                    spool::send(&model, &ids, options, &printer).map(Reply::Sent)
                });
            }
            Action::Stay => {}
        }
        true
    }
}
impl Panel {
    fn open(m: &Model, id: Id) -> Self {
        let sheets = printing::sheets(m);
        let current = sheets.iter().position(|n| n.id == id).unwrap_or_default();
        Self {
            current,
            active: current,
            scroll: true,
            options: Options {
                margins: Margins::uniform(10.),
                ..Default::default()
            },
            marked: sheets.iter().map(|n| n.id).collect(),
            sheets,
            #[cfg(not(windows))]
            destination: spool::Destination {
                name: String::new(),
                copies: 1,
            },
            ..Default::default()
        }
    }
    fn ids(&self) -> Vec<Id> {
        self.sheets
            .iter()
            .filter(|n| self.marked.contains(&n.id))
            .map(|n| n.id)
            .collect()
    }
    fn validate(&self, m: &Model) -> Result<()> {
        ensure!(!self.marked.is_empty(), "Отметьте хотя бы один лист");
        for id in &self.marked {
            self.options
                .placement(m.pages.get(id).context("Нет листа для печати")?)?;
        }
        Ok(())
    }
    pub(super) fn pdf(&self, m: &Model) -> Result<Vec<u8>> {
        self.options.pdf(m, &self.ids())
    }
    pub(super) fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub(super) fn release_preview(&mut self) {
        self.cache.clear();
    }
    #[cfg(any(test, feature = "screenshot"))]
    pub(super) fn has_preview(&self) -> bool {
        !self.cache.is_empty()
    }
    fn start(&mut self, ctx: &Context, job: impl FnOnce() -> Result<Reply> + Send + 'static) {
        if self.busy() {
            return;
        }
        self.error.clear();
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        match std::thread::Builder::new()
            .name("tamus-print".into())
            .spawn(move || {
                let _ = tx.send(job());
                ctx.request_repaint();
            }) {
            Ok(_) => self.job = Some(rx),
            Err(e) => self.error = format!("Не удалось начать печать · {e}"),
        }
    }
    fn poll(&mut self) -> Option<String> {
        let result = match self.job.as_ref()?.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("Обработчик печати остановлен")),
            Ok(v) => v,
        };
        self.job = None;
        match result {
            #[cfg(not(windows))]
            Ok(Reply::Queues(names)) => self.queues = Some(names),
            Ok(Reply::Sent(msg)) => return msg,
            Err(e) => self.error = format!("{e:#}"),
        }
        None
    }
    fn show(&mut self, ui: &mut Ui, m: &Model) -> Action {
        if self.sheets.is_empty() {
            ui.label("В модели нет листов для печати");
            return if ui.button("Закрыть").clicked() {
                Action::Close
            } else {
                Action::Stay
            };
        }
        let screen = ui.ctx().screen_rect();
        let width = (screen.width() - 66.).clamp(650., 1160.);
        ui.set_width(width);
        ui.spacing_mut().item_spacing = vec2(8., 7.);
        ui.horizontal(|ui| {
            ui.heading("Печать диаграмм");
            ui.add_space(6.);
            ui.label(
                bold(
                    format!("Выбрано {} из {}", self.marked.len(), self.sheets.len()),
                    14.,
                )
                .color(palette().ocean),
            );
            ui.add(egui::Label::new(RichText::new(&m.name).color(palette().muted)).truncate())
                .on_hover_text(&m.name);
        });
        let busy = self.busy();
        let mut action = Action::Stay;
        ui.add_enabled_ui(!busy,|ui|{
            self.controls(ui);
            let extra=if self.separate{ 33. }else{ 0. };
            let mut height=(screen.height()-244.-extra).clamp(170.,637.);
            #[cfg(not(windows))]
            if self.queues.is_some(){height-=36.;}
            if !self.error.is_empty(){height-=26.;}
            let left=(width*0.306).max(248.);
            let right=width-left-ui.spacing().item_spacing.x;
            ui.horizontal_top(|ui|{
                ui.allocate_ui_with_layout(vec2(left,height),Layout::top_down(Align::Min),|ui|{
                    ui.set_width(left);
                    self.list(ui,height);
                });
                ui.allocate_ui_with_layout(vec2(right,height),Layout::top_down(Align::Min),|ui|{
                    ui.set_width(right);
                    self.preview(ui,m,height);
                });
            });
            ui.separator();
            #[cfg(not(windows))]
            if self.queues.is_some(){self.choose_queue(ui);}
            if !self.error.is_empty(){
                ui.add(egui::Label::new(RichText::new(&self.error).color(palette().danger)).truncate()).on_hover_text(&self.error);
            }
            let valid=self.validate(m);
            ui.horizontal(|ui|{
                if ui.button("Закрыть").clicked(){action=Action::Close;}
                if busy{
                    ui.spinner();ui.label("Ожидание службы печати…");
                }else if let Err(e)=&valid{
                    ui.colored_label(palette().amber,e.to_string());
                }
                ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                    ui.add_enabled_ui(valid.is_ok(),|ui|{
                        if primary(ui,"Сохранить PDF…").clicked(){action=Action::Save;}
                        #[cfg(windows)]
                        if ui.button("На принтер…").on_hover_text("В диалоге Windows проверьте устройство, формат бумаги и число копий").clicked(){action=Action::Submit;}
                        #[cfg(not(windows))]
                        if self.queues.is_some(){
                            if ui.button("Печатать").clicked(){action=Action::Submit;}
                        }else if ui.button("На принтер…").clicked(){action=Action::Browse;}
                    });
                });
            });
        });
        if busy {
            ui.ctx().request_repaint_after(Duration::from_millis(400));
        }
        action
    }

    fn controls(&mut self, ui: &mut Ui) {
        let previous = self.options;
        let opt = &mut self.options;
        ui.horizontal(|ui| {
            ui.label("Бумага");
            egui::ComboBox::from_id_salt("paper")
                .width(127.)
                .selected_text(opt.paper.title())
                .show_ui(ui, |ui| {
                    for p in Paper::ALL {
                        ui.selectable_value(&mut opt.paper, p, p.title());
                    }
                });
            egui::ComboBox::from_id_salt("orientation")
                .width(114.)
                .selected_text(opt.orientation.title())
                .show_ui(ui, |ui| {
                    for o in [Orientation::Landscape, Orientation::Portrait] {
                        ui.selectable_value(&mut opt.orientation, o, o.title());
                    }
                });
            ui.add_space(6.);
            ui.label("Поля");
            if !self.separate {
                let mut v = opt.margins.left;
                if margin(ui, &mut v).changed() {
                    opt.margins = Margins::uniform(v);
                }
            }
            if ui.checkbox(&mut self.separate, "По сторонам").changed() && !self.separate
            {
                opt.margins = Margins::uniform(opt.margins.left);
            }
        });
        if self.separate {
            ui.horizontal(|ui| {
                let m = &mut opt.margins;
                for (title, v) in [
                    ("Слева", &mut m.left),
                    ("Справа", &mut m.right),
                    ("Сверху", &mut m.top),
                    ("Снизу", &mut m.bottom),
                ] {
                    ui.label(title);
                    margin(ui, v);
                }
            });
        }
        if previous != self.options {
            self.release_preview();
            self.error.clear();
        }
    }
    #[cfg(not(windows))]
    fn choose_queue(&mut self, ui: &mut Ui) {
        let Some(names) = &self.queues else { return };
        let d = &mut self.destination;
        let cancel = ui
            .horizontal(|ui| {
                ui.label("Принтер");
                let title = if d.name.is_empty() {
                    "По умолчанию"
                } else {
                    d.name.as_str()
                };
                egui::ComboBox::from_id_salt("printer")
                    .width(236.)
                    .truncate()
                    .selected_text(title)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut d.name, String::new(), "По умолчанию");
                        for name in names {
                            ui.selectable_value(&mut d.name, name.clone(), name);
                        }
                    });
                ui.label("Копий");
                ui.add(egui::DragValue::new(&mut d.copies).range(1..=99));
                ui.button("Отмена").clicked()
            })
            .inner;
        if cancel {
            self.queues = None;
        }
    }
    fn list(&mut self, ui: &mut Ui, height: f32) {
        let start = ui.cursor().min.y;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            if ui.button("Все").clicked() {
                self.marked = self.sheets.iter().map(|n| n.id).collect();
            }
            if ui
                .button("Снять")
                .on_hover_text("Снять все отметки")
                .clicked()
            {
                self.marked.clear();
            }
            if ui
                .button("Текущий")
                .on_hover_text("Выбрать только открытый в редакторе лист")
                .clicked()
            {
                self.active = self.current;
                self.marked = BTreeSet::from([self.sheets[self.active].id]);
                self.scroll = true;
            }
            if ui
                .button("Ветка")
                .on_hover_text("Выбрать этот лист и всю его декомпозицию")
                .clicked()
            {
                self.marked = printing::branch(&self.sheets, self.sheets[self.active].id);
            }
        });
        let h = (height - (ui.cursor().min.y - start)).max(90.);
        ui.spacing_mut().item_spacing.y = 2.;
        let mut area = ScrollArea::vertical()
            .id_salt("print-list")
            .auto_shrink([false, false])
            .max_height(h);
        if std::mem::take(&mut self.scroll) {
            area = area.vertical_scroll_offset((self.active as f32 * 31. + 15. - h / 2.).max(0.));
        }
        area.show_rows(ui, 29., self.sheets.len(), |ui, range| {
            for i in range {
                let n = &self.sheets[i];
                let label = format!("{}   {}", n.code, n.name);
                ui.horizontal(|ui| {
                    ui.set_height(29.);
                    ui.spacing_mut().item_spacing.x = 4.;
                    let mut mark = self.marked.contains(&n.id);
                    if ui
                        .checkbox(&mut mark, "")
                        .on_hover_text("Включить лист в печать")
                        .changed()
                    {
                        if mark {
                            self.marked.insert(n.id);
                        } else {
                            self.marked.remove(&n.id);
                        }
                    }
                    ui.add_space(n.depth.min(5) as f32 * 7.);
                    let txt = RichText::new(&label).color(if mark {
                        palette().ink
                    } else {
                        palette().muted
                    });
                    let button = egui::Button::selectable(self.active == i, txt).truncate();
                    let hit = ui
                        .add_sized(vec2((ui.available_width() - 8.).max(50.), 27.), button)
                        .on_hover_text(&label);
                    if hit.clicked() {
                        self.active = i;
                        if self.mode == Mode::Grid {
                            self.mode = Mode::Fit;
                        }
                    }
                });
            }
        });
    }
    fn preview(&mut self, ui: &mut Ui, m: &Model, height: f32) {
        let start = ui.cursor().min.y;
        let size = self.sheets.len();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            for (mode, txt) in [
                (Mode::Fit, "Лист"),
                (Mode::Zoom, "150 %"),
                (Mode::Grid, "Сетка"),
            ] {
                ui.selectable_value(&mut self.mode, mode, txt);
            }
            ui.separator();
            let previous = self.options.color;
            let narrow = ui.available_width() < 372.;
            for (mode, compact, hint) in [
                (
                    printing::ColorMode::Color,
                    "Цвет",
                    "Цвета модели на белой бумаге",
                ),
                (
                    printing::ColorMode::Monochrome,
                    "Ч/б",
                    "Чёрные линии и текст без цветных заливок",
                ),
                (
                    printing::ColorMode::Original,
                    "Фон",
                    "Цвета модели на кремовом фоне редактора",
                ),
            ] {
                let name = if narrow { compact } else { mode.title() };
                ui.selectable_value(&mut self.options.color, mode, name)
                    .on_hover_text(hint);
            }
            if self.options.color != previous {
                self.release_preview();
                self.error.clear();
            }
            if self.mode == Mode::Grid {
                return;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(self.active + 1 < size, egui::Button::new("→"))
                    .on_hover_text("Следующий лист")
                    .clicked()
                {
                    self.active += 1;
                    self.scroll = true;
                }
                ui.label(format!("{} / {}", self.active + 1, size));
                if ui
                    .add_enabled(self.active > 0, egui::Button::new("←"))
                    .on_hover_text("Предыдущий лист")
                    .clicked()
                {
                    self.active -= 1;
                    self.scroll = true;
                }
            });
        });
        let h = (height - (ui.cursor().min.y - start)).max(90.);
        let w = ui.available_width();
        let r = egui::Rect::from_min_size(ui.cursor().min, vec2(w, h));
        ui.painter().rect_filled(r, 7., palette().board);
        if self.mode == Mode::Grid {
            self.grid(ui, m, w, h);
        } else {
            let i = self.active;
            let n = &self.sheets[i];
            let id = n.id;
            let size = m
                .pages
                .get(&id)
                .and_then(|p| self.options.placement(p).ok())
                .map(|g| g.mm());
            let note = if self.marked.contains(&id) {
                ""
            } else {
                "  ·  не выбран"
            };
            if let Some((mmx, mmy)) = size {
                let title = format!("{}  ·  {mmx:.0} × {mmy:.0} мм{note}", n.code);
                ui.painter().text(
                    r.center_bottom() - vec2(0., 15.),
                    egui::Align2::CENTER_CENTER,
                    title,
                    bold_font(13.),
                    palette().muted,
                );
            }
            let scale = if self.mode == Mode::Zoom { 1.5 } else { 1. };
            let v = vec2(w, h - 30.);
            ScrollArea::both()
                .id_salt(("print-paper", i))
                .max_height(v.y)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let (rect, _) = ui.allocate_exact_size(v * scale, egui::Sense::hover());
                    self.draw(ui, m, id, rect.shrink(12.), false);
                });
            ui.advance_cursor_after_rect(r);
        }
    }
    fn grid(&mut self, ui: &mut Ui, m: &Model, w: f32, h: f32) {
        let ids = self.ids();
        if ids.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
            ui.painter().text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                "Выберите листы слева",
                bold_font(14.),
                palette().muted,
            );
            return;
        }
        let cols = if w >= 650. { 3 } else { 2 };
        let cell_w = (w - 14.) / cols as f32;
        let cell_h = (cell_w * 0.73 + 36.).min(h);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ScrollArea::vertical()
            .id_salt("print-grid")
            .auto_shrink([false, false])
            .max_height(h)
            .show_rows(ui, cell_h, ids.len().div_ceil(cols), |ui, range| {
                for row in range {
                    ui.horizontal(|ui| {
                        for &id in ids.iter().skip(row * cols).take(cols) {
                            let Some(i) = self.sheets.iter().position(|n| n.id == id) else {
                                continue;
                            };
                            let (r, hit) =
                                ui.allocate_exact_size(vec2(cell_w, cell_h), egui::Sense::click());
                            let label = r.center_bottom() - vec2(0., 15.);
                            if hit.hovered() || i == self.active {
                                ui.painter().rect_stroke(
                                    r.shrink(4.),
                                    6.,
                                    Stroke::new(1.5_f32, palette().accent),
                                    StrokeKind::Inside,
                                );
                            }
                            let mut paper = r.shrink(13.);
                            paper.max.y -= 19.;
                            self.draw(ui, m, id, paper, true);
                            ui.painter().text(
                                label,
                                egui::Align2::CENTER_CENTER,
                                &self.sheets[i].code,
                                bold_font(13.),
                                palette().ink,
                            );
                            if hit.on_hover_text(&self.sheets[i].name).clicked() {
                                self.active = i;
                                self.scroll = true;
                                self.mode = Mode::Fit;
                            }
                        }
                    });
                }
            });
    }
    fn draw(&mut self, ui: &Ui, m: &Model, id: Id, available: egui::Rect, small: bool) {
        if !ui.is_rect_visible(available) || ui.is_sizing_pass() {
            return;
        }
        let image = match self.image(ui.ctx(), m, id, small) {
            Ok(img) => img,
            Err(e) => {
                ui.painter().text(
                    available.center(),
                    egui::Align2::CENTER_CENTER,
                    "Нет предпросмотра",
                    FontId::proportional(14.),
                    palette().amber,
                );
                if !small && self.validate(m).is_ok() {
                    self.error = e.to_string();
                }
                return;
            }
        };
        let size = image.size_vec2();
        let scaled = size * (available.width() / size.x).min(available.height() / size.y);
        let page = egui::Rect::from_center_size(available.center(), scaled);
        ui.painter().rect_filled(
            page.translate(vec2(1.5, 2.5)),
            1.,
            Color::from_black_alpha(30),
        );
        ui.painter().image(
            image.id(),
            page,
            egui::Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            Color::WHITE,
        );
    }
    fn image(&mut self, ctx: &Context, m: &Model, id: Id, small: bool) -> Result<TextureHandle> {
        if let Some((_, _, handle)) = self
            .cache
            .iter()
            .find(|(k, grid, _)| *k == id && *grid == small)
        {
            return Ok(handle.clone());
        }
        let svg = self.options.preview(m, id)?;
        let limit = (ctx.input(|i| i.max_texture_side) as u32).min(if small { 530 } else { 1850 });
        let raster = render::pixmap_bounded(&svg, 3., limit)?;
        let img = egui::ColorImage::from_rgba_premultiplied(
            [raster.width() as usize, raster.height() as usize],
            raster.data(),
        );
        let handle = ctx.load_texture(format!("paper-{id}"), img, egui::TextureOptions::LINEAR);
        let limit = if small { 21 } else { 2 };
        if self
            .cache
            .iter()
            .filter(|(_, grid, _)| *grid == small)
            .count()
            >= limit
            && let Some(i) = self.cache.iter().position(|(_, grid, _)| *grid == small)
        {
            self.cache.remove(i);
        }
        self.cache.push_back((id, small, handle.clone()));
        Ok(handle)
    }
}
fn margin(ui: &mut Ui, v: &mut f32) -> egui::Response {
    ui.add(
        egui::DragValue::new(v)
            .speed(0.5)
            .range(0.0..=200.0)
            .max_decimals(1)
            .suffix(" мм"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marks_start_in_tree_order_and_invalid_margins_block_output() {
        let p = Project::demo();
        let m = &p.models[0];
        let mut panel = Panel::open(m, m.root);
        assert!(panel.ids().len() >= 2);
        panel.validate(m).unwrap();
        let tree = printing::sheets(m);
        assert_eq!(panel.ids(), tree.iter().map(|n| n.id).collect::<Vec<_>>());
        panel.marked = printing::branch(&tree, tree[1].id);
        assert_eq!(panel.ids()[0], tree[1].id);
        assert!(panel.pdf(m).unwrap().starts_with(b"%PDF-"));
        panel.options.margins = Margins::uniform(160.);
        assert!(panel.validate(m).is_err());
        assert!(panel.pdf(m).is_err());
        panel.marked.clear();
        assert!(panel.pdf(m).is_err());
    }
}
