//! Modeless printer interaction is deliberately separated from opening the
//! preview. Selecting a sheet or exporting a PDF never starts a print job.
mod overview;
use super::*;
use crate::desktop::picker::OptionsMenu as _;
use egui::{Align, Layout, ScrollArea, TextureHandle};
use std::collections::VecDeque;
use std::sync::mpsc::{self, TryRecvError};
use tamus::{
    Model,
    printing::{self, Margins, Options, Orientation, Pagination, Paper, PrintedPage},
};

#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum Mode {
    #[default]
    Fit,
    Zoom,
    Grid,
    Column,
}
impl Mode {
    fn overview(self) -> bool {
        matches!(self, Self::Grid | Self::Column)
    }
    fn label(self) -> &'static str {
        match self {
            Self::Fit => "Лист",
            Self::Zoom => "150 %",
            Self::Grid => "Сетка",
            Self::Column => "Столбец",
        }
    }
    fn choose(&mut self, ui: &mut Ui) {
        let options = |ui: &mut Ui, current: &mut Self| {
            for mode in [Self::Fit, Self::Zoom, Self::Grid, Self::Column] {
                ui.selectable_value(current, mode, mode.label());
            }
        };
        if ui.available_width() < 644. {
            egui::ComboBox::from_id_salt("print-preview-mode")
                .width(98.)
                .selected_text(self.label())
                .choices(ui, crate::desktop::theme::Glyph::Report, |ui| {
                    for mode in [Self::Fit, Self::Zoom, Self::Grid, Self::Column] {
                        ui.selectable_value(self, mode, mode.label());
                    }
                })
                .response
                .on_hover_text("Режим просмотра страниц");
        } else {
            options(ui, self);
        }
    }
}

#[derive(Default)]
pub(super) struct Panel {
    picker: sheets::Picker,
    options: Options,
    pagination: Pagination,
    part: u32,
    separate: bool,
    mode: Mode,
    reveal: bool,
    column_offset: Option<f32>,
    cache: VecDeque<(PrintedPage, u32, TextureHandle)>,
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
            "print-column" => p.mode = Mode::Column,
            "print-column-pair" => {
                p.mode = Mode::Column;
                p.pagination = Pagination::TwoUp;
                p.options.paper = Paper::A4;
            }
            "print-split" => {
                p.pagination = Pagination::Split;
                p.options.paper = Paper::A4;
                p.part = 1;
            }
            "print-pair" => {
                p.pagination = Pagination::TwoUp;
                p.options.paper = Paper::A4;
            }
            "print-pair-grid" => {
                p.pagination = Pagination::TwoUp;
                p.options.paper = Paper::A4;
                p.mode = Mode::Grid;
            }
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
                let (model, ids, options, pagination, printer) = (
                    m.clone(),
                    self.printing.ids(),
                    self.printing.options,
                    self.printing.pagination,
                    self.printing.destination.clone(),
                );
                self.printing.start(ui.ctx(), move || {
                    spool::send(&model, &ids, options, pagination, &printer).map(Reply::Sent)
                });
            }
            Action::Stay => {}
        }
        true
    }
}
impl Panel {
    fn open(m: &Model, id: Id) -> Self {
        Self {
            picker: sheets::Picker::new(m, id),
            reveal: true,
            options: Options {
                margins: Margins::uniform(10.),
                ..Default::default()
            },
            #[cfg(not(windows))]
            destination: spool::Destination {
                name: String::new(),
                copies: 1,
            },
            ..Default::default()
        }
    }
    fn ids(&self) -> Vec<Id> {
        self.picker
            .sheets
            .iter()
            .filter(|n| self.picker.marked.contains(&n.id))
            .map(|n| n.id)
            .collect()
    }
    fn validate(&self, m: &Model) -> Result<usize> {
        Ok(self.options.output(m, &self.ids(), self.pagination)?.len())
    }
    pub(super) fn pdf(&self, m: &Model) -> Result<Vec<u8>> {
        self.options
            .pdf_with_layout(m, &self.ids(), self.pagination)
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
        if self.picker.sheets.is_empty() {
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
                    format!(
                        "Выбрано {} из {}",
                        self.picker.marked.len(),
                        self.picker.sheets.len()
                    ),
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
                }else if let Ok(count)=&valid {
                    ui.label(subtle(format!("Страниц · {count}")));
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
        let previous = (self.options, self.pagination);
        let opt = &mut self.options;
        ui.horizontal(|ui| {
            let narrow = ui.available_width() < 755.;
            if !narrow {
                ui.label("Бумага");
            }
            egui::ComboBox::from_id_salt("paper")
                .width(127.)
                .selected_text(opt.paper.title())
                .choices(ui, crate::desktop::theme::Glyph::Report, |ui| {
                    for p in Paper::ALL {
                        ui.selectable_value(&mut opt.paper, p, p.title());
                    }
                });
            egui::ComboBox::from_id_salt("pagination")
                .width(130.)
                .selected_text(self.pagination.title())
                .choices(ui, crate::desktop::theme::Glyph::Grid, |ui| {
                    for layout in Pagination::ALL {
                        ui.selectable_value(&mut self.pagination, layout, layout.title())
                            .on_hover_text(layout.description());
                    }
                })
                .response
                .on_hover_text(self.pagination.description());
            if self.pagination == Pagination::TwoUp {
                ui.add_enabled(false, egui::Button::new("Книжная").min_size(vec2(114., 0.)))
                    .on_disabled_hover_text("По две части печатаются на книжной странице");
            } else {
                egui::ComboBox::from_id_salt("orientation")
                    .width(114.)
                    .selected_text(opt.orientation.title())
                    .choices(ui, crate::desktop::theme::Glyph::Report, |ui| {
                        for o in [Orientation::Landscape, Orientation::Portrait] {
                            ui.selectable_value(&mut opt.orientation, o, o.title());
                        }
                    });
            }
            if !narrow {
                ui.add_space(6.);
            }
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
        if previous.1 != self.pagination {
            self.part = 0;
        }
        if previous != (self.options, self.pagination) {
            self.reveal = true;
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
                    .choices(ui, crate::desktop::theme::Glyph::Report, |ui| {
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
        if let Some(hit) = self.picker.show(ui, height) {
            self.part = 0;
            self.reveal = true;
            if matches!(hit, sheets::Pick::Sheet) && self.mode == Mode::Grid {
                self.mode = Mode::Fit;
            }
        }
    }
    fn previews(&self, m: &Model) -> Result<Vec<PrintedPage>> {
        let active = self.picker.sheets[self.picker.active].id;
        let ids = if !self.mode.overview() && self.pagination == Pagination::Whole {
            self.picker.sheets.iter().map(|n| n.id).collect()
        } else if !self.mode.overview() && !self.picker.marked.contains(&active) {
            vec![active]
        } else {
            self.ids()
        };
        self.options.output(m, &ids, self.pagination)
    }
    fn selected_page(&self, pages: &[PrintedPage]) -> usize {
        let id = self.picker.sheets[self.picker.active].id;
        pages
            .iter()
            .position(|page| {
                page.parts()
                    .iter()
                    .any(|p| p.sheet == id && p.index == self.part)
            })
            .unwrap_or(0)
    }
    fn select_page(&mut self, page: &PrintedPage) {
        let first = page.parts()[0];
        if let Some(i) = self.picker.sheets.iter().position(|n| n.id == first.sheet) {
            self.picker.active = i;
            self.part = first.index;
            self.picker.scroll = true;
            self.reveal = true;
        }
    }
    fn paper_title(&self, page: &PrintedPage, full: bool) -> String {
        page.parts()
            .iter()
            .filter_map(|p| {
                let node = self.picker.sheets.iter().find(|n| n.id == p.sheet)?;
                Some(p.label(if full { &node.name } else { &node.code }))
            })
            .collect::<Vec<_>>()
            .join("   /   ")
    }

    fn preview(&mut self, ui: &mut Ui, m: &Model, height: f32) {
        let start = ui.cursor().min.y;
        let pages = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                let old_mode = self.mode;
                self.mode.choose(ui);
                if old_mode != self.mode {
                    self.reveal = true;
                }
                ui.separator();
                let previous = self.options.color;
                let narrow = ui.available_width() < 448.;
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
                let pages = self.previews(m).unwrap_or_default();
                if self.mode != Mode::Grid && !pages.is_empty() && ui.available_width() >= 116. {
                    let active = self.selected_page(&pages);
                    let count = pages.len();
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(active + 1 < count, egui::Button::new("→"))
                            .on_hover_text("Следующая страница")
                            .clicked()
                        {
                            self.select_page(&pages[active + 1]);
                        }
                        ui.label(format!("{} / {}", active + 1, count));
                        if ui
                            .add_enabled(active > 0, egui::Button::new("←"))
                            .on_hover_text("Предыдущая страница")
                            .clicked()
                        {
                            self.select_page(&pages[active - 1]);
                        }
                    });
                }
                pages
            })
            .inner;
        let h = (height - (ui.cursor().min.y - start)).max(90.);
        let w = ui.available_width();
        let r = egui::Rect::from_min_size(ui.cursor().min, vec2(w, h));
        ui.painter().rect_filled(r, 7., palette().board);
        if pages.is_empty() {
            ui.painter().text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                if self.picker.marked.is_empty() {
                    "Выберите листы слева"
                } else {
                    "Проверьте поля и размер бумаги"
                },
                bold_font(14.),
                palette().muted,
            );
            ui.advance_cursor_after_rect(r);
            return;
        }
        let current = self.selected_page(&pages);
        if self.mode.overview() {
            self.overview(ui, m, &pages, current, vec2(w, h));
        } else {
            let page = &pages[current];
            let (mmx, mmy) = page.mm();
            let note = if self.picker.marked.contains(&page.parts()[0].sheet) {
                ""
            } else {
                "  ·  не выбран"
            };
            let title = format!(
                "{}  ·  {mmx:.0} × {mmy:.0} мм{note}",
                self.paper_title(page, false)
            );
            ui.painter().text(
                r.center_bottom() - vec2(0., 15.),
                egui::Align2::CENTER_CENTER,
                title,
                bold_font(13.),
                palette().muted,
            );
            let scale = if self.mode == Mode::Zoom { 1.5 } else { 1. };
            let v = vec2(w, h - 30.);
            ScrollArea::both()
                .id_salt(("print-paper", page.parts()[0].sheet, page.parts()[0].index))
                .max_height(v.y)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let (rect, _) = ui.allocate_exact_size(v * scale, egui::Sense::hover());
                    self.draw(ui, m, page, rect.shrink(12.), false);
                });
            ui.advance_cursor_after_rect(r);
        }
    }
    fn draw(&mut self, ui: &Ui, m: &Model, page: &PrintedPage, available: egui::Rect, small: bool) {
        if !ui.is_rect_visible(available) || ui.is_sizing_pass() {
            return;
        }
        let image = match self.image(ui.ctx(), m, page, small) {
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
    fn image(
        &mut self,
        ctx: &Context,
        m: &Model,
        page: &PrintedPage,
        small: bool,
    ) -> Result<TextureHandle> {
        let (detail, capacity) = if small {
            (530, 21)
        } else if self.mode == Mode::Column {
            (1180, 8)
        } else {
            (1850, 2)
        };
        if let Some((_, _, handle)) = self
            .cache
            .iter()
            .find(|(k, raster, _)| k == page && *raster == detail)
        {
            return Ok(handle.clone());
        }
        let svg = page.preview(m)?;
        let id = page.parts()[0].sheet;
        let limit = (ctx.input(|i| i.max_texture_side) as u32).min(detail);
        let raster = render::pixmap_bounded(&svg, 3., limit)?;
        let img = egui::ColorImage::from_rgba_premultiplied(
            [raster.width() as usize, raster.height() as usize],
            raster.data(),
        );
        let handle = ctx.load_texture(format!("paper-{id}"), img, egui::TextureOptions::LINEAR);
        if self
            .cache
            .iter()
            .filter(|(_, raster, _)| *raster == detail)
            .count()
            >= capacity
            && let Some(i) = self
                .cache
                .iter()
                .position(|(_, raster, _)| *raster == detail)
        {
            self.cache.remove(i);
        }
        self.cache.push_back((page.clone(), detail, handle.clone()));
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
    fn print_preview_survives_queue_failure_and_retries_without_a_physical_device() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().to_owned()));
        app.request(Request::Demo);
        let before = app.project().rsf().unwrap();
        let size = vec2(1440., 980.);
        let mut w = crate::desktop::test_window::Window::new(&mut app, size);
        w.menu(&mut app, "Файл", "Предпросмотр и печать…");
        assert!(w.shows("Печать диаграмм") && app.printing.has_preview());
        let marked = app.printing.ids();
        assert!(marked.len() >= 2);
        for mode in [Mode::Grid, Mode::Column, Mode::Zoom, Mode::Fit] {
            w.click(&mut app, mode.label());
            assert!(app.printing.mode == mode && app.printing.has_preview());
            assert_eq!(app.printing.ids(), marked);
        }
        let (send, release) = mpsc::channel();
        let ctx = Context::default();
        app.printing.start(&ctx, move || {
            release.recv_timeout(Duration::from_secs(30))?;
            anyhow::bail!("Учебная очередь недоступна")
        });
        w.redraw(&mut app);
        assert!(w.shows("Ожидание службы печати") && app.printing.busy());
        w.click(&mut app, "Закрыть");
        assert!(app.printing.busy() && matches!(app.dialog, Some(Dialog::Print)));
        send.send(()).unwrap();
        let finish = |app: &mut Editor, w: &mut crate::desktop::test_window::Window| {
            let time = Instant::now();
            while app.printing.busy() {
                assert!(time.elapsed() < Duration::from_secs(30));
                w.redraw(app);
            }
            w.redraw(app);
        };
        finish(&mut app, &mut w);
        assert!(w.shows("Учебная очередь недоступна"));
        assert_eq!(app.printing.ids(), marked);
        assert!(app.printing.has_preview() && !app.doc.dirty());
        let done = Reply::Sent(Some("Учебное задание принято".into()));
        app.printing.start(&ctx, move || Ok(done));
        finish(&mut app, &mut w);
        assert!(app.dialog.is_none() && !app.printing.has_preview());
        assert_eq!(app.project().rsf().unwrap(), before);
    }

    #[test]
    fn printed_pages_keep_physical_selection_and_cannot_reuse_a_wrong_preview() {
        let mut p = Project::demo();
        let root = p.models[0].root;
        p.page_mut(root).unwrap().resize_paper("A4x3");
        let m = &p.models[0];
        let mut panel = Panel::open(m, root);
        let ctx = Context::default();
        theme::install(&ctx);
        panel.pagination = Pagination::Split;
        let pages = panel.previews(m).unwrap();
        assert_eq!(pages.len(), 4);
        assert_eq!(panel.validate(m).unwrap(), 4);
        let before = panel.image(&ctx, m, &pages[0], true).unwrap().id();
        let after = panel.image(&ctx, m, &pages[1], true).unwrap().id();
        assert_ne!(before, after);
        assert_eq!(panel.image(&ctx, m, &pages[0], true).unwrap().id(), before);
        panel.select_page(&pages[2]);
        assert_eq!(panel.picker.active, 0);
        assert_eq!(panel.part, 2);
        panel.pagination = Pagination::TwoUp;
        let paired = panel.previews(m).unwrap();
        assert_eq!(paired.len(), 2);
        assert_eq!(panel.selected_page(&paired), 1);
        assert_ne!(panel.image(&ctx, m, &paired[0], true).unwrap().id(), before);
        let child = paired[1].parts()[1].sheet;
        panel.picker.marked.remove(&child);
        let last = panel.previews(m).unwrap().pop().unwrap();
        assert_eq!(last.parts().len(), 1);
        assert_ne!(
            panel.image(&ctx, m, &last, true).unwrap().id(),
            panel.image(&ctx, m, &paired[1], true).unwrap().id()
        );
        panel.picker.active = 1;
        panel.part = 0;
        assert_eq!(panel.previews(m).unwrap()[0].parts()[0].sheet, child);
        panel.mode = Mode::Grid;
        assert!(
            panel
                .previews(m)
                .unwrap()
                .iter()
                .all(|p| p.parts().iter().all(|piece| piece.sheet != child))
        );
    }
    #[test]
    fn page_setup_updates_preview_dimensions_without_altering_diagram_sheets() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().to_owned()));
        app.request(Request::Demo);
        let before = app.project().rsf().unwrap();
        let mut w = crate::desktop::test_window::Window::new(&mut app, vec2(1440., 980.));
        w.menu(&mut app, "Файл", "Предпросмотр и печать…");
        let originals = app.printing.ids();
        let paper = app.printing.options.paper.title();
        w.click(&mut app, paper);
        w.click(&mut app, Paper::A3.title());
        w.click(&mut app, Orientation::Landscape.title());
        w.click(&mut app, Orientation::Portrait.title());
        w.click(&mut app, "По сторонам");
        assert!(app.printing.separate);
        assert_eq!(app.printing.options.paper, Paper::A3);
        assert_eq!(app.printing.options.orientation, Orientation::Portrait);
        let pages = app.printing.previews(&app.project().models[0]).unwrap();
        assert!(!pages.is_empty());
        for p in pages {
            let (width, height) = p.mm();
            assert!((width - 297.).abs() < 0.01 && (height - 420.).abs() < 0.01);
        }
        assert_eq!(app.printing.ids(), originals);
        assert!(app.printing.has_preview() && !app.printing.busy());
        w.click(&mut app, "Закрыть");
        assert!(!app.doc.dirty() && app.dialog.is_none());
        assert_eq!(app.project().rsf().unwrap(), before);
    }

    #[test]
    fn marks_start_in_tree_order_and_invalid_margins_block_output() {
        let p = Project::demo();
        let m = &p.models[0];
        let mut panel = Panel::open(m, m.root);
        assert!(panel.ids().len() >= 2);
        panel.validate(m).unwrap();
        let tree = printing::sheets(m);
        assert_eq!(panel.ids(), tree.iter().map(|n| n.id).collect::<Vec<_>>());
        panel.picker.marked = printing::branch(&tree, tree[1].id);
        assert_eq!(panel.ids()[0], tree[1].id);
        assert!(panel.pdf(m).unwrap().starts_with(b"%PDF-"));
        panel.options.margins = Margins::uniform(160.);
        assert!(panel.validate(m).is_err());
        assert!(panel.pdf(m).is_err());
        panel.picker.marked.clear();
        assert!(panel.pdf(m).is_err());
    }
}
