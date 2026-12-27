//! The preview and exported file share the same frozen grid. Background
//! work produces data only, so closing the dialog cannot write a file.
use super::super::*;
use super::{amount, dates, today};
use std::sync::{
    Arc,
    mpsc::{Receiver, TryRecvError, channel},
};

#[derive(Clone, Debug, Eq, PartialEq)]
struct Request {
    revision: u64,
    root: Option<Id>,
    day: Option<String>,
}
enum Output {
    Grid(Arc<Grid>),
    Bytes(Vec<u8>, &'static str),
}
struct Job {
    key: Request,
    receiver: Receiver<Result<Output>>,
    saving: bool,
}

pub(in crate::desktop) struct List {
    q: Id,
    preview_rows: usize,
    all: bool,
    history: bool,
    date: String,
    key: Option<Request>,
    grid: Option<Arc<Grid>>,
    job: Option<Job>,
    error: String,
}

impl List {
    fn new(q: Id) -> Self {
        Self {
            q,
            preview_rows: 4,
            all: false,
            history: false,
            date: today(),
            key: None,
            grid: None,
            job: None,
            error: String::new(),
        }
    }
    fn request(&self, revision: u64) -> Result<Request> {
        let day = if self.history {
            None
        } else {
            Some(
                dates::day(&self.date)
                    .context("Укажите дату в формате ДД.ММ.ГГГГ")?
                    .to_string(),
            )
        };
        Ok(Request {
            revision,
            root: (!self.all).then_some(self.q),
            day,
        })
    }
    fn start(
        &mut self,
        ctx: &Context,
        key: Request,
        saving: bool,
        work: impl FnOnce(&Request) -> Result<Output> + Send + 'static,
    ) {
        self.error.clear();
        let ctx = ctx.clone();
        let (sender, receiver) = channel();
        let input = key.clone();
        match std::thread::Builder::new()
            .name("tamus-price-table".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                let _ = sender.send(work(&input));
                ctx.request_repaint();
            }) {
            Ok(_) => {
                self.job = Some(Job {
                    key,
                    receiver,
                    saving,
                })
            }
            Err(err) => self.error = format!("Не удалось подготовить таблицу · {err}"),
        }
    }
    fn update(&mut self, doc: &Session, ctx: &Context) -> Option<(Vec<u8>, &'static str)> {
        let reply = self
            .job
            .as_ref()
            .and_then(|job| match job.receiver.try_recv() {
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    Some(Err(anyhow::anyhow!("Обработчик таблиц остановлен")))
                }
                Ok(result) => Some(result),
            });
        let previous = reply.and_then(|result| self.job.take().map(|job| (job.key, result)));
        let query = match self.request(doc.revision()) {
            Ok(key) => key,
            Err(e) => {
                self.key = None;
                self.grid = None;
                self.error = e.to_string();
                return None;
            }
        };
        if let Some((key, result)) = previous
            && key == query
        {
            self.key = Some(key);
            self.error.clear();
            match result {
                Ok(Output::Grid(grid)) => self.grid = Some(grid),
                Ok(Output::Bytes(data, ext)) => return Some((data, ext)),
                Err(err) => self.error = format!("{err:#}"),
            }
        }
        if self.key.as_ref() != Some(&query) {
            self.grid = None;
            self.error.clear();
            if self.job.is_none() {
                let p = doc.project().clone();
                self.key = Some(query.clone());
                self.start(ctx, query, false, move |r| {
                    p.price_grid(r.root, r.day.as_deref())
                        .map(|g| Output::Grid(Arc::new(g)))
                });
            }
        }
        None
    }
    fn export(&mut self, ctx: &Context, ext: &'static str) {
        if let (Some(key), Some(grid), None) = (&self.key, &self.grid, &self.job) {
            let grid = grid.clone();
            self.start(ctx, key.clone(), true, move |_| {
                grid.bytes(ext).map(|data| Output::Bytes(data, ext))
            });
        }
    }
    fn options(&mut self, ui: &mut Ui, name: &str) {
        ui.horizontal(|ui| {
            ui.heading("Выгрузка цен");
            ui.add(
                egui::Label::new(subtle(if self.all {
                    "Все классификаторы"
                } else {
                    name
                }))
                .truncate(),
            )
            .on_hover_text(name);
        });
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.history, false, "На дату");
            ui.selectable_value(&mut self.history, true, "Все периоды");
            ui.separator();
            ui.add_enabled_ui(!self.history, |ui| {
                ui.add(
                    TextEdit::singleline(&mut self.date)
                        .desired_width(100.)
                        .hint_text("ДД.ММ.ГГГГ"),
                );
                if ui.button("Сегодня").clicked() {
                    self.date = today();
                }
            });
            ui.separator();
            ui.checkbox(&mut self.all, "Все классификаторы");
        });
        ui.label(subtle(if self.history {
            "Каждый период цены попадёт в отдельную строку. Сначала идут ранние значения."
        } else {
            "Если к выбранному дню цена ещё не задана, ячейка останется пустой."
        }));
    }
    fn preview(&self, ui: &mut Ui, grid: &Grid, height: f32, group: bool) {
        let width = (ui.available_width() - 14.).max(556.);
        let columns: &[(usize, f32)] = if self.all || group {
            &[
                (0, 0.235),
                (6, 0.19),
                (1, 0.115),
                (2, 0.15),
                (3, 0.15),
                (4, 0.16),
            ]
        } else {
            &[(0, 0.30), (1, 0.16), (2, 0.17), (3, 0.17), (4, 0.20)]
        };
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.horizontal(|ui| {
                for &(i, share) in columns {
                    let w = (width * share).floor();
                    cell(ui, &grid.headers[i], w, 0, false, true);
                }
            });
            ScrollArea::vertical()
                .id_salt(("prices", self.all, self.history, &self.date))
                .auto_shrink([false, false])
                .max_height(height)
                .show_rows(ui, 30., grid.rows.len(), |ui, range| {
                    for row in &grid.rows[range] {
                        ui.horizontal(|ui| {
                            for &(i, share) in columns {
                                let w = (width * share).floor();
                                let v = &row[i];
                                let text = match i {
                                    _ if v.is_empty() => "—".to_owned(),
                                    2 | 3 => amount(v),
                                    4 => dates::display(v),
                                    _ => v.to_owned(),
                                };
                                let response = cell(ui, &text, w, 0, false, false);
                                if i == 0 {
                                    response.on_hover_text(format!("{} · #{}", row[6], row[7]));
                                } else if i == 4 && !row[5].is_empty() {
                                    response.on_hover_text(&row[5]);
                                }
                            }
                        });
                    }
                });
        });
        ui.label(subtle(format!(
            "Строк в таблице {}   ·   В файл войдут время, название классификатора и номера записей и полей.",
            grid.rows.len()
        )));
    }
}

impl Editor {
    pub(in crate::desktop) fn open_price_list(&mut self, q: Id) {
        self.dialog = Some(Dialog::PriceList(Box::new(List::new(q))));
    }
    pub(in crate::desktop) fn price_list_dialog(&mut self, ui: &mut Ui, f: &mut List) -> bool {
        let size = ui.ctx().screen_rect().size();
        ui.set_width((size.x - 88.).clamp(580., 800.));
        ui.spacing_mut().item_spacing.y = 8.;
        let name = self
            .project()
            .db
            .qualifier(f.q)
            .map_or("", |r| r.get("QUALIFIER_NAME"));
        let saving = f.job.as_ref().is_some_and(|job| job.saving);
        ui.add_enabled_ui(!saving, |ui| f.options(ui, name));
        let result = f.update(&self.doc, ui.ctx());
        if let Some((bytes, ext)) = result
            && let Some(grid) = &f.grid
            && let Some(mut path) = save_to(&grid.title, ext)
        {
            if path.extension().is_none() {
                path.set_extension(ext);
            }
            if tamus::tabular::extension(&path) != ext {
                f.error = format!("Для выбранного формата укажите расширение .{ext}");
            } else {
                match write_file(&path, &bytes) {
                    Ok(()) => {
                        self.notify(format!("Сохранено · {}", path.display()));
                        return false;
                    }
                    Err(e) => f.error = format!("{e:#}"),
                }
            }
        }
        if let Some(grid) = &f.grid {
            f.preview_rows = grid.rows.len().clamp(4, 11);
        }
        let height = ((size.y - 295.) / 30.)
            .floor()
            .clamp(3., f.preview_rows as f32)
            * 30.;
        if let Some(grid) = &f.grid {
            f.preview(ui, grid, height, self.project().db.is_catalog_group(f.q));
        } else {
            ui.allocate_ui(vec2(ui.available_width(), height + 52.), |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(height * 0.36);
                    if f.job.is_some() {
                        ui.spinner();
                        ui.label("Подготовка таблицы…");
                    } else {
                        ui.label(subtle("Проверьте параметры выгрузки"));
                    }
                });
            });
        }
        if !f.error.is_empty() {
            ui.add(egui::Label::new(RichText::new(&f.error).color(palette().danger)).truncate())
                .on_hover_text(&f.error);
        }
        ui.separator();
        let mut keep = true;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(f.grid.is_some() && f.job.is_none(), |ui| {
                for (title, ext) in [
                    ("Сохранить в Excel…", "xlsx"),
                    ("CSV…", "csv"),
                    ("TSV…", "tsv"),
                ] {
                    let button = if ext == "xlsx" {
                        primary(ui, title)
                    } else {
                        ui.button(title)
                    };
                    if button.clicked() {
                        f.export(ui.ctx(), ext);
                    }
                }
            });
            if ui.button("Закрыть").clicked() {
                keep = false;
            }
            if f.job.as_ref().is_some_and(|job| job.saving) {
                ui.spinner();
                ui.label(subtle("Подготовка файла…"));
            }
        });
        keep
    }
    #[cfg(feature = "screenshot")]
    pub(in crate::desktop) fn test_price_list(&mut self, history: bool) {
        self.switch(View::Catalog);
        let q = self
            .project()
            .db
            .rows("prices")
            .first()
            .and_then(|r| self.project().db.element(r.element()))
            .unwrap()
            .qualifier();
        self.select_data_source(q);
        let mut f = List::new(q);
        f.history = history;
        let key = f.request(self.doc.revision()).unwrap();
        f.grid = Some(Arc::new(
            self.project()
                .price_grid(key.root, key.day.as_deref())
                .unwrap(),
        ));
        f.key = Some(key);
        self.dialog = Some(Dialog::PriceList(Box::new(f)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    fn sample() -> (Session, List) {
        let mut p = Project::demo();
        let q = p.add_catalog("Каталог услуг").unwrap();
        let a = p.add_column(q, "Тариф", "Price", -1).unwrap();
        let id = p.add_item(q, -1, "Утро").unwrap();
        p.db.set_price(id, a, "2026-03-19", 1500.).unwrap();
        p.db.set_price(id, a, "2024-01-03", 1021.).unwrap();
        let mut f = List::new(q);
        f.date = "01.01.2026".to_owned();
        (Session::new(p, true), f)
    }
    fn finish(f: &mut List, doc: &Session, ctx: &Context) -> Option<(Vec<u8>, &'static str)> {
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            let ready = f.update(doc, ctx);
            if f.job.is_none() {
                return ready;
            }
            assert!(Instant::now() < until, "Превышено время ожидания");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    #[test]
    fn ignore_stale_preview_and_export_exactly_the_displayed_grid() {
        let (doc, mut f) = sample();
        let ctx = Context::default();
        assert!(f.update(&doc, &ctx).is_none());
        f.history = true;
        assert!(finish(&mut f, &doc, &ctx).is_none());
        let shown = f.grid.clone().unwrap();
        assert_eq!(shown.rows.len(), 2);
        f.export(&ctx, "csv");
        let (bytes, ext) = finish(&mut f, &doc, &ctx).unwrap();
        assert_eq!(ext, "csv");
        assert_eq!(bytes, shown.bytes("csv").unwrap());
        f.history = false;
        assert!(finish(&mut f, &doc, &ctx).is_none());
        let shown = f.grid.clone().unwrap();
        assert_eq!(shown.rows.len(), 1);
        assert_eq!(shown.rows[0][2], "1021");
        assert!(!doc.dirty());
    }
    #[test]
    fn invalid_day_and_new_document_revision_never_publish_stale_bytes() {
        let (mut doc, mut f) = sample();
        let ctx = Context::default();
        finish(&mut f, &doc, &ctx);
        f.export(&ctx, "xlsx");
        f.date = "31.04.2026".into();
        assert!(finish(&mut f, &doc, &ctx).is_none());
        assert!(!f.error.is_empty() && f.grid.is_none());
        f.date = "01.12.2026".into();
        finish(&mut f, &doc, &ctx);
        assert!(f.error.is_empty());
        f.export(&ctx, "tsv");
        doc.edit("Новая услуга", |p| {
            p.add_item(f.q, -1, "Вечер")?;
            Ok(())
        })
        .unwrap();
        assert!(finish(&mut f, &doc, &ctx).is_none());
        assert_eq!(f.grid.as_ref().unwrap().rows.len(), 2);
        assert!(f.error.is_empty());
    }
}
