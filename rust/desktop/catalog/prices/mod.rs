//! Edit dates and amounts locally. Revising a step, adding one, and removing
//! another may be committed as one operation with one undo.
use super::*;
use chrono::Local;
use tamus::{
    Row,
    catalog::{PriceHistory, for_display},
    dates,
};
mod history;
mod list;
pub(in crate::desktop) use list::List;
#[cfg(test)]
mod tests;

#[derive(Clone, PartialEq, Eq)]
struct Fields {
    day: String,
    amount: String,
}

fn today() -> String {
    Local::now().format("%d.%m.%Y").to_string()
}

pub(in crate::desktop) struct Draft {
    rev: u64,
    id: Id,
    attr: Id,
    title: String,
    name: String,
    history: PriceHistory,
    selected: Option<usize>,
    fields: Fields,
    original: Fields,
    lookup: String,
    error: String,
    scroll: bool,
    focus: bool,
    remove: bool,
    discard: bool,
    chart: history::Chart,
}

fn amount(text: &str) -> String {
    let text = for_display("Price", text.to_owned());
    let (sign, raw) = text
        .strip_prefix('-')
        .map_or(("", text.as_str()), |v| ("−", v));
    let (whole, frac) = raw.split_once('.').unwrap_or((raw, ""));
    if whole.is_empty()
        || !whole.bytes().all(|d| d.is_ascii_digit())
        || !frac.bytes().all(|d| d.is_ascii_digit())
    {
        return text;
    }
    let mut result = sign.to_owned();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            result.push('\u{a0}');
        }
        result.push(c);
    }
    result.push(',');
    result.push_str(frac);
    for _ in frac.len()..2 {
        result.push('0');
    }
    result
}

impl Fields {
    fn new(row: Option<&Row>) -> Self {
        row.map_or_else(
            || Self {
                day: today(),
                amount: String::new(),
            },
            |r| Self {
                day: dates::display(r.get("START_DATE")),
                amount: r.get("VALUE").replace('.', ","),
            },
        )
    }
}

impl Draft {
    fn new(p: &Project, rev: u64, id: Id, attr: Id) -> Result<Self> {
        let db = &p.db;
        let history = db.price_history(id, attr)?;
        let selected = history
            .rows()
            .iter()
            .rposition(|r| !r.get("VALUE").is_empty())
            .or_else(|| history.rows().len().checked_sub(1));
        let fields = Fields::new(selected.map(|i| &history.rows()[i]));
        let chart = history::Chart::new(&history);
        Ok(Self {
            rev,
            id,
            attr,
            title: db
                .attribute(attr)
                .context("Поле цены удалено")?
                .get("ATTRIBUTE_NAME")
                .to_string(),
            name: db.label(id).to_string(),
            history,
            selected,
            original: fields.clone(),
            fields,
            lookup: today(),
            error: String::new(),
            scroll: true,
            focus: true,
            remove: false,
            discard: false,
            chart,
        })
    }
    fn modified(&self) -> bool {
        self.fields != self.original
    }
    pub(in crate::desktop) fn guard(&mut self) -> bool {
        self.discard = self.modified() || self.history.changed();
        self.discard
    }
    fn reset(&mut self, next: Option<usize>) {
        self.selected = next;
        self.fields = Fields::new(next.map(|i| &self.history.rows()[i]));
        self.original = self.fields.clone();
        self.focus = true;
        self.scroll = true;
        self.error.clear();
        self.remove = false;
    }
    fn choose(&mut self, next: Option<usize>) {
        if self.modified() {
            self.error = "Сначала запишите правку в список или сбросьте её.".into();
        } else {
            self.reset(next);
        }
    }
    fn record(&mut self) -> Result<()> {
        if self.modified() {
            let i = self
                .history
                .change(self.selected, &self.fields.day, &self.fields.amount)?;
            self.chart = history::Chart::new(&self.history);
            self.reset(Some(i));
        }
        Ok(())
    }
    fn delete(&mut self) -> Result<()> {
        let i = self.selected.context("Выберите цену в истории")?;
        ensure!(self.remove && !self.modified(), "Подтвердите удаление");
        self.history.remove(i)?;
        self.chart = history::Chart::new(&self.history);
        self.reset(
            self.history
                .rows()
                .len()
                .checked_sub(1)
                .map(|last| last.min(i)),
        );
        Ok(())
    }
    fn apply(&mut self, doc: &mut Session) -> Result<()> {
        ensure!(
            doc.revision() == self.rev,
            "Проект изменился. Откройте историю цен заново."
        );
        self.record()?;
        if !self.history.changed() {
            return Ok(());
        }
        doc.edit("История цен", |p| {
            self.history.apply(&mut p.db)?;
            p.refresh_titles();
            Ok(())
        })
    }

    fn summary(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(subtle("Последняя"));
            let last = self.history.latest().map_or_else(|| "—".into(), amount);
            ui.add_sized(
                [103., 22.],
                egui::Label::new(bold(&last, 15.).color(palette().accent)).truncate(),
            )
            .on_hover_text(last);
            ui.separator();
            ui.label(subtle("Цена на"));
            let lookup = ui.add(
                TextEdit::singleline(&mut self.lookup)
                    .desired_width(96.)
                    .hint_text("ДД.ММ.ГГГГ"),
            );
            calendar::button(ui, &lookup, &mut self.lookup);
            if ui.button("Сегодня").clicked() {
                self.lookup = today();
            }
            let found = match self.history.on(&self.lookup) {
                Ok(Some(v)) => bold(amount(v), 15.).color(palette().ocean),
                Ok(None) => subtle("Не задана"),
                Err(_) => RichText::new("Проверьте дату").color(palette().danger),
            };
            let full = found.text().to_owned();
            ui.add(egui::Label::new(found).truncate())
                .on_hover_text(full);
        });
    }
    fn footer(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if self.remove {
                ui.label(format!(
                    "Удалить цену за {}?",
                    if self.fields.day.is_empty() {
                        "период без даты"
                    } else {
                        self.fields.day.as_str()
                    }
                ));
                if ui
                    .button(RichText::new("Удалить запись").color(palette().danger))
                    .clicked()
                    && let Err(e) = self.delete()
                {
                    self.error = format!("{e:#}");
                }
                if ui.button("Оставить").clicked() {
                    self.remove = false;
                }
                return;
            }
            ui.label(subtle(if self.selected.is_none() {
                "Новая с"
            } else {
                "Дата"
            }));
            let d = ui.add(
                TextEdit::singleline(&mut self.fields.day)
                    .desired_width(100.)
                    .hint_text("ДД.ММ.ГГГГ"),
            );
            let picked = calendar::button(ui, &d, &mut self.fields.day);
            ui.label(subtle("Цена"));
            let v = ui.add(
                TextEdit::singleline(&mut self.fields.amount)
                    .desired_width(117.)
                    .hint_text("0,00"),
            );
            if self.focus {
                v.request_focus();
                self.focus = false;
            }
            if picked || d.changed() || v.changed() {
                self.error.clear();
            }
            if self.modified() {
                if ui
                    .button("В список")
                    .on_hover_text("Запомнить правку и продолжить редактирование")
                    .clicked()
                    && let Err(e) = self.record()
                {
                    self.error = format!("{e:#}");
                }
                if ui.button("Сбросить").clicked() {
                    self.reset(self.selected);
                }
            } else {
                if ui.button("+  Новая цена").clicked() {
                    self.choose(None);
                }
                if self.selected.is_some()
                    && ui
                        .button(RichText::new("Удалить…").color(palette().danger))
                        .clicked()
                {
                    self.remove = true;
                }
            }
        });
    }
}

impl Editor {
    pub(super) fn open_prices(&mut self, id: Id, a: Id) {
        let result = Draft::new(self.project(), self.doc.revision(), id, a);
        if let Some(f) = self.result(result) {
            self.dialog = Some(Dialog::Prices(Box::new(f)));
        }
    }
    pub(in crate::desktop) fn price_dialog(&mut self, ui: &mut Ui, f: &mut Draft) -> bool {
        let size = ui.ctx().screen_rect().size();
        ui.set_width((size.x - 88.).clamp(580., 736.));
        ui.spacing_mut().item_spacing.y = 7.;
        ui.horizontal(|ui| {
            ui.heading("История цен");
            ui.add(egui::Label::new(subtle(format!("{}   /   {}", f.name, f.title))).truncate())
                .on_hover_text(format!("{}   /   {}", f.name, f.title));
        });
        if f.discard {
            ui.label("Закрыть без сохранения изменений?");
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
        f.summary(ui);
        let plot = if f.chart.available() {
            (size.y * 0.146).clamp(62., 124.)
        } else {
            0.
        };
        if plot > 0.
            && let Some(target) = f.chart.show(ui, plot, f.selected)
        {
            f.choose(Some(target));
        }
        let height = ((size.y - 290. - plot) / 30.).floor().clamp(3., 9.) * 30.;
        f.history_table(ui, height);
        f.footer(ui);
        if f.error.is_empty() {
            ui.label(subtle(if f.modified(){
                "«В список» оставит окно открытым. «Сохранить» применит все изменения сразу."
            } else if f.history.changed() {
                "Список изменён. Нажмите «Сохранить», чтобы применить правки."
            } else {
                "Выберите строку или точку графика. Новую цену можно задать на любую свободную дату."
            }));
        } else {
            ui.add(egui::Label::new(RichText::new(&f.error).color(palette().danger)).truncate())
                .on_hover_text(&f.error);
        }
        ui.separator();
        let mut keep = true;
        ui.horizontal(|ui| {
            let submit = ui
                .add_enabled_ui(!f.remove, |ui| primary(ui, "Сохранить"))
                .inner
                .clicked();
            if !f.remove
                && (submit || ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter)))
            {
                match f.apply(&mut self.doc) {
                    Ok(()) => keep = false,
                    Err(e) => f.error = format!("{e:#}"),
                }
            }
            if ui.button("Отмена").clicked() {
                keep = false;
            }
            ui.add_space(12.);
            ui.add_enabled_ui(!f.modified() && !f.history.changed() && !f.remove, |ui| {
                self.formula_button(
                    ui,
                    tamus::formula::Target::Cell {
                        element: f.id,
                        attribute: f.attr,
                    },
                );
            });
        });
        keep
    }

    #[cfg(feature = "screenshot")]
    pub(in crate::desktop) fn test_prices(&mut self) {
        self.switch(View::Catalog);
        if let Some(r) = self.project().db.rows("prices").first() {
            let id = r.element();
            let a = r.attr();
            let q = self.project().db.element(id).unwrap().qualifier();
            self.select_data_source(q);
            self.catalog.item = id;
            self.edit_cell(id, a);
        }
    }
}
