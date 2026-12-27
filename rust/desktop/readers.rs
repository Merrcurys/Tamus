//! The title block has three visible rows. The draft keeps every reader,
//! including older entries and multiple reviews on the same day.
use super::*;
use chrono::Local;
use egui::{Align, ScrollArea, TextEdit};
use model::Reader;
use tamus::dates::day as date;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Cell {
    Entry(usize, bool),
    List,
    Add,
}

pub(super) fn hit(page: &Page, at: Point) -> Option<Cell> {
    let x = at.x * 800. / page.area().w;
    let y = at.y + model::TOP;
    if !(551. ..686.).contains(&x) || !(0. ..model::TOP).contains(&y) {
        return None;
    }
    let i = (4. * y / model::TOP).floor() as usize;
    if i == 0 {
        return Some(Cell::List);
    }
    Some(
        model::frame_readers(&page.readers)
            .get(i - 1)
            .map_or(Cell::Add, |&idx| Cell::Entry(idx, x >= 633.)),
    )
}

fn today() -> String {
    Local::now().format("%d.%m.%Y").to_string()
}

pub(super) struct Form {
    page: Id,
    rows: Vec<Reader>,
    focus: Option<(usize, bool)>,
    changed: bool,
    discard: bool,
}

impl Form {
    fn new(sheet: &Page, where_: Cell) -> Self {
        let mut rows = sheet.readers.clone();
        for r in &mut rows {
            if let Some(day) = date(&r.date) {
                r.date = day.format("%d.%m.%Y").to_string();
            }
        }
        let mut f = Self {
            page: sheet.id,
            rows,
            focus: None,
            changed: false,
            discard: false,
        };
        match where_ {
            Cell::Entry(i, day) if i < f.rows.len() => f.focus = Some((i, day)),
            Cell::Add => f.add(),
            _ if f.rows.is_empty() => f.add(),
            _ => {}
        }
        f
    }
    pub(super) fn project(sheet: &Page) -> Self {
        let mut form = Self::new(sheet, Cell::List);
        if sheet.readers.is_empty() {
            form.rows.clear();
            form.focus = None;
        }
        form
    }
    pub(super) fn changed(&self) -> bool {
        self.changed
    }
    pub(super) fn changes(&self) -> Result<Option<Vec<Reader>>> {
        self.changed.then(|| self.normalized()).transpose()
    }
    fn add(&mut self) {
        self.focus = Some((self.rows.len(), false));
        self.rows.push(Reader {
            name: String::new(),
            date: today(),
        });
    }
    pub(super) fn guard(&mut self) -> bool {
        self.discard = self.changed;
        self.changed
    }
    fn normalized(&self) -> Result<Vec<Reader>> {
        self.rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let name = r.name.trim();
                ensure!(!name.is_empty(), "Строка {}. Укажите имя читателя.", i + 1);
                let d = date(&r.date).with_context(|| {
                    format!("Строка {}. Проверьте дату. Пример 25.04.2026.", i + 1)
                })?;
                Ok(Reader {
                    name: name.into(),
                    date: d.format("%Y-%m-%d").to_string(),
                })
            })
            .collect()
    }
    fn apply(&self, doc: &mut Session) -> Result<()> {
        ensure!(doc.page_id() == self.page, "Открыт другой лист");
        let value = self.normalized()?;
        if doc.page().is_some_and(|p| p.readers == value) {
            return Ok(());
        }
        doc.edit("Читатели листа", |p| {
            p.page_mut(self.page).context("Лист не найден")?.readers = value;
            Ok(())
        })
    }
}

pub(super) fn table(ui: &mut Ui, f: &mut Form, width: f32, reserve: f32) -> bool {
    ui.label(subtle(
        "В рамке видны три последние записи по дате. В списке сохраняются все.",
    ));
    let name_w = width - 324.;
    ui.horizontal(|ui| {
        ui.add_space(28.);
        ui.add_sized([name_w + 6., 18.], egui::Label::new(bold("Читатель", 13.)));
        ui.add_sized([110., 18.], egui::Label::new(bold("Дата", 13.)));
    });
    ui.separator();
    let mut remove = None;
    let mut scroll = ScrollArea::vertical()
        .id_salt(("reader-table", f.page))
        .max_height((ui.ctx().screen_rect().height() - reserve).clamp(138., 335.))
        .auto_shrink([false, true]);
    let row_height = 30.;
    if let Some((i, _)) = f.focus {
        scroll = scroll.vertical_scroll_offset(
            (i.saturating_sub(2) as f32) * (row_height + ui.spacing().item_spacing.y),
        );
    }
    scroll.show_rows(ui, row_height, f.rows.len(), |ui, range| {
        for i in range {
            let reader = &mut f.rows[i];
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(row_height);
                    ui.add_sized(
                        [26., 24.],
                        egui::Label::new(subtle((i + 1).to_string())).truncate(),
                    );
                    let name = ui.add(
                        TextEdit::singleline(&mut reader.name)
                            .id_salt("reader")
                            .hint_text("Фамилия и имя")
                            .desired_width(name_w),
                    );
                    let day = ui
                        .add(
                            TextEdit::singleline(&mut reader.date)
                                .id_salt("date")
                                .hint_text("ДД.ММ.ГГГГ")
                                .char_limit(10)
                                .desired_width(101.),
                        )
                        .on_hover_text("Можно ввести ДД.ММ.ГГГГ или ГГГГ-ММ-ДД");
                    if let Some((idx, day_focus)) = f.focus
                        && idx == i
                    {
                        let target = if day_focus { &day } else { &name };
                        target.request_focus();
                        target.scroll_to_me(Some(Align::Center));
                        f.focus = None;
                    }
                    f.changed |= name.changed() || day.changed();
                    f.changed |= calendar::button(ui, &day, &mut reader.date);
                    if ui.button("Сегодня").clicked() {
                        reader.date = today();
                        f.changed = true;
                    }
                    if ui.button("×").on_hover_text("Удалить запись").clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
    });
    if let Some(index) = remove {
        f.rows.remove(index);
        f.changed = true;
    }
    ui.separator();
    if ui.button("+  Добавить читателя").clicked() {
        f.add();
        f.changed = true;
    }
    let rows = f.normalized();
    if let Err(e) = &rows {
        ui.colored_label(palette().danger, e.to_string());
    } else if let Ok(rows) = &rows
        && !rows.is_empty()
    {
        let shown = model::frame_readers(rows)
            .into_iter()
            .map(|i| (i + 1).to_string())
            .collect::<Vec<_>>()
            .join(", ");
        ui.label(subtle(format!("В рамке показаны строки  {shown}")));
    } else {
        ui.label(subtle("Список пуст. Строки в рамке останутся свободными."));
    }
    rows.is_ok()
}

impl Editor {
    pub(super) fn open_readers(&mut self, where_: Cell) {
        if let Some(sheet) = self.doc.page() {
            self.canvas.stop();
            self.dialog = Some(Dialog::Readers(Form::new(sheet, where_)));
        }
    }

    pub(super) fn reader_dialog(&mut self, ui: &mut Ui, f: &mut Form) -> bool {
        let width = (ui.ctx().screen_rect().width() - 86.).clamp(470., 610.);
        ui.set_width(width);
        let title = self
            .doc
            .model()
            .and_then(|m| m.tree().into_iter().find(|n| n.id == f.page))
            .map(|n| n.code)
            .unwrap_or_default();
        ui.horizontal(|ui| {
            ui.heading("Читатели листа");
            ui.label(bold(&title, 15.).color(palette().accent));
        });
        if f.discard {
            ui.label("Закрыть список без сохранения изменений?");
            let mut keep = true;
            ui.horizontal(|ui| {
                if primary(ui, "Продолжить правку").clicked() {
                    f.discard = false;
                }
                if ui.button("Закрыть без сохранения").clicked() {
                    keep = false;
                }
            });
            return keep;
        }
        let valid = table(ui, f, width, 272.);
        let mut keep = true;
        ui.horizontal(|ui| {
            if ui
                .add_enabled_ui(valid, |ui| primary(ui, "Применить"))
                .inner
                .clicked()
            {
                let result = f.apply(&mut self.doc);
                keep = self.result(result).is_none();
            }
            if ui.button("Отмена").clicked() {
                keep = false;
            }
        });
        keep
    }
    #[cfg(feature = "screenshot")]
    pub(super) fn test_readers(&mut self) {
        self.open_readers(Cell::List);
        if let Some(Dialog::Readers(f)) = &mut self.dialog {
            f.focus = None;
            f.rows = [
                "Анна Соколова",
                "Пётр Ильин",
                "Мария Попова",
                "Иван Кузнецов",
            ]
            .into_iter()
            .enumerate()
            .map(|(i, name)| Reader {
                name: name.into(),
                date: format!("{}.04.2026", 12 + i),
            })
            .collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(name: &str, date: &str) -> Reader {
        Reader {
            name: name.into(),
            date: date.into(),
        }
    }

    #[test]
    fn sheet_rows_follow_review_dates_on_all_paper_sizes() {
        let p = Project::demo();
        let m = &p.models[0];
        let mut d = m.pages[&m.root].clone();
        d.readers = vec![
            row("Анна", "2026-03-26"),
            row("Иван", "2026-03-26"),
            row("Ирина", "2022-01-03"),
            row("Мария", "2026-03-27"),
        ];
        assert_eq!(model::frame_readers(&d.readers), [0, 1, 3]);
        for size in ["A4", "A3", "A4x3"] {
            d.size = size.into();
            let cell = |x: f64, y: f64| {
                hit(
                    &d,
                    Point::new(x * d.area().w / 800., (y / 4. - 1.) * model::TOP),
                )
            };
            assert_eq!(cell(618., 0.5), Some(Cell::List));
            assert_eq!(cell(556., 1.5), Some(Cell::Entry(0, false)));
            assert_eq!(cell(654., 2.5), Some(Cell::Entry(1, true)));
            assert_eq!(cell(654., 3.5), Some(Cell::Entry(3, true)));
            assert_eq!(cell(690., 2.5), None);
            assert_eq!(cell(550., 2.5), None);
            assert_eq!(cell(562., 4.1), None);
        }
        d.readers[2].date = "2026-03-26".to_owned();
        assert_eq!(model::frame_readers(&d.readers), [1, 2, 3]);
        let form = Form::new(&d, Cell::Entry(2, true));
        assert_eq!(form.focus, Some((2, true)));
        assert_eq!(form.rows[2].date, "26.03.2026");
        assert_eq!(form.normalized().unwrap(), d.readers);
    }

    #[test]
    fn drafts_validate_dates_and_keep_older_and_same_day_reviews_through_save_and_undo() {
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let id = app.doc.page_id();
        app.open_readers(Cell::Add);
        let mut dialog = app.dialog.take().unwrap();
        assert!(!dialog.guard_draft());
        if let Dialog::Readers(f) = &mut dialog {
            assert_eq!(f.focus, Some((0, false)));
            assert!(f.apply(&mut app.doc).is_err());
            f.rows[0] = row("Иван", "29.02.2025");
            f.changed = true;
            assert!(f.apply(&mut app.doc).is_err());
        } else {
            panic!()
        }
        assert!(dialog.guard_draft());
        assert!(!app.doc.dirty() && app.doc.page().unwrap().readers.is_empty());
        let Dialog::Readers(mut f) = dialog else {
            panic!()
        };
        assert!(f.discard);
        f.rows = vec![
            row("  Анна ", "29.02.2024"),
            row("Иван", "2026-04-15"),
            row("Мария", "15.04.2026"),
            row("Пётр", "16.04.2026"),
        ];
        f.apply(&mut app.doc).unwrap();
        let expected = f.normalized().unwrap();
        assert_eq!(expected[0], row("Анна", "2024-02-29"));
        assert_eq!(app.doc.page().unwrap().readers, expected);
        let saved = Project::from_rsf(&app.doc.project().rsf().unwrap()).unwrap();
        assert_eq!(saved.page(id).unwrap().readers, expected);
        let xml = render::svg(&saved.models[0], id).unwrap();
        assert!(
            !xml.contains("Анна")
                && xml.contains("Иван")
                && xml.contains("Мария")
                && xml.contains("Пётр")
        );
        assert_eq!(xml.matches("15.04.2026").count(), 2);
        // Reopening without edits is not a second transaction.
        Form::new(app.doc.page().unwrap(), Cell::List)
            .apply(&mut app.doc)
            .unwrap();
        assert!(app.doc.undo());
        assert!(!app.doc.dirty() && !app.doc.undo());
        assert!(app.doc.page().unwrap().readers.is_empty());
        assert!(app.doc.redo());
        assert_eq!(app.doc.page().unwrap().readers, expected);
    }
}
