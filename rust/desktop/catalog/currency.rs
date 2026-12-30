use super::*;
use tamus::{
    Database,
    catalog::currency::{self as units, CODES},
};

const COMMON: &[(&str, &str)] = &[
    ("RUB", "Российский рубль"),
    ("USD", "Доллар США"),
    ("EUR", "Евро"),
    ("CNY", "Китайский юань"),
    ("BYN", "Белорусский рубль"),
    ("KZT", "Казахстанский тенге"),
    ("UAH", "Украинская гривна"),
    ("AMD", "Армянский драм"),
    ("KGS", "Киргизский сом"),
    ("UZS", "Узбекский сум"),
    ("GEL", "Грузинский лари"),
    ("AZN", "Азербайджанский манат"),
    ("GBP", "Фунт стерлингов"),
    ("JPY", "Японская иена"),
    ("CHF", "Швейцарский франк"),
    ("INR", "Индийская рупия"),
    ("TRY", "Турецкая лира"),
    ("AED", "Дирхам ОАЭ"),
    ("CAD", "Канадский доллар"),
    ("AUD", "Австралийский доллар"),
];

pub(in crate::desktop) struct Draft {
    old: String,
    code: String,
    uses: usize,
    confirmed: bool,
    search: String,
}
impl Default for Draft {
    fn default() -> Self {
        Self {
            old: "RUB".into(),
            code: "RUB".into(),
            uses: 0,
            confirmed: false,
            search: String::new(),
        }
    }
}
impl Draft {
    pub(super) fn read(db: &Database, a: Id) -> Option<Box<Self>> {
        if db.kind(a) != "Currency" {
            return None;
        }
        let code = db.currency_code(a).unwrap_or_default().to_owned();
        let uses = db
            .rows("currencies")
            .iter()
            .filter(|r| r.live() && r.attr() == a)
            .count();
        Some(Box::new(Self {
            old: code.clone(),
            code,
            uses,
            confirmed: false,
            search: String::new(),
        }))
    }
    fn ready(&self) -> bool {
        self.old == self.code
            || (units::available(&self.code) && (self.uses == 0 || self.confirmed))
    }
    pub(super) fn changed(&self) -> Option<&str> {
        (self.ready() && self.old != self.code).then_some(self.code.as_str())
    }
    fn options(&self) -> Vec<(&'static str, &'static str)> {
        let term = self.search.trim().to_lowercase();
        COMMON
            .iter()
            .copied()
            .chain(
                CODES
                    .iter()
                    .copied()
                    .filter(|code| !COMMON.iter().any(|(s, _)| s == code))
                    .map(|code| (code, "")),
            )
            .filter(|(code, name)| {
                term.is_empty()
                    || code.to_lowercase().contains(&term)
                    || name.to_lowercase().contains(&term)
            })
            .collect()
    }
    pub(super) fn show(&mut self, ui: &mut Ui) -> bool {
        ui.label(subtle("Валюта"));
        let previous = self.code.clone();
        ui.horizontal(|ui| {
            let input = ui.add(
                TextEdit::singleline(&mut self.code)
                    .desired_width(62.)
                    .hint_text("Код")
                    .char_limit(3),
            );
            if input.changed() {
                self.code.make_ascii_uppercase();
            }
            let title = COMMON
                .iter()
                .find(|(code, _)| *code == self.code)
                .map_or("Выбрать из списка…", |v| v.1);
            let combo = ComboBox::from_id_salt("currency-code")
                .width(ui.available_width())
                .height(235.)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .truncate()
                .selected_text(title)
                .show_ui(ui, |ui| {
                    ui.add(
                        TextEdit::singleline(&mut self.search)
                            .hint_text("Код или название")
                            .desired_width(295.),
                    );
                    ui.separator();
                    let options = self.options();
                    if options.is_empty() {
                        ui.label(subtle("Ничего не найдено."));
                    }
                    for (code, name) in options {
                        if crate::desktop::picker::icon_button(
                            ui,
                            egui::Button::selectable(
                                code == self.code,
                                (crate::desktop::picker::mark(), format!("{code}    {name}")),
                            ),
                            Glyph::Rows,
                            code == self.code,
                        )
                        .clicked()
                        {
                            self.code = code.into();
                            self.search.clear();
                            ui.close();
                        }
                    }
                });
            if combo.inner.is_none() {
                self.search.clear();
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (s, _) in &COMMON[..6] {
                ui.selectable_value(&mut self.code, (*s).into(), *s);
            }
        });
        if self.code != previous {
            self.confirmed = false;
        }
        if units::available(&self.code) {
            ui.label(subtle(format!(
                "Пример суммы   {}",
                units::display("12345", &self.code)
            )));
        } else if self.old == self.code {
            ui.label(subtle("Исходный код можно оставить без изменений."));
        } else {
            ui.colored_label(
                palette().danger,
                "Введите код валюты из списка, например EUR.",
            );
        }
        if self.uses > 0 && self.old != self.code && units::available(&self.code) {
            let old = if self.old.is_empty() {
                "без кода"
            } else {
                &self.old
            };
            ui.checkbox(
                &mut self.confirmed,
                format!(
                    "Заменить {old} на {} без пересчёта сумм во всех записях этого поля ({})",
                    self.code, self.uses
                ),
            );
        }
        self.ready()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_offers_unique_supported_choices_and_never_treats_unknown_units_as_rubles() {
        let mut d = Draft::default();
        let mut codes = d.options().into_iter().map(|(s, _)| s).collect::<Vec<_>>();
        codes.sort();
        assert_eq!(codes, CODES);
        d.search = "евро".into();
        assert_eq!(d.options(), [("EUR", "Евро")]);
        d.search = "Kwd".into();
        assert_eq!(d.options(), [("KWD", "")]);
        d.code = "ABC".into();
        assert!(!d.ready());
        d.old = d.code.clone();
        assert!(d.ready() && d.changed().is_none());
    }
    #[test]
    fn a_change_to_a_shared_currency_needs_confirmation_and_is_undoable() {
        let mut app = Editor::new(Preferences::default());
        let mut p = Project::demo();
        let q = p.add_catalog("Продажи").unwrap();
        let q2 = p.add_catalog("Оплаты").unwrap();
        let a = p.add_column(q, "Итого", "Currency", -1).unwrap();
        p.db.attach_column(q2, a).unwrap();
        let id = p.add_item(q2, -1, "Монтаж").unwrap();
        p.db.set_cell(id, a, "12600,25").unwrap();
        let original = p.rsf().unwrap();
        app.doc = Session::new(p, true);
        let mut draft = Draft::read(&app.project().db, a).unwrap();
        assert_eq!(draft.uses, 1);
        draft.code = "EUR".into();
        assert!(!draft.ready());
        assert_eq!(draft.changed(), None);
        draft.confirmed = true;
        assert_eq!(draft.changed(), Some("EUR"));
        app.apply_data(&Form::Attribute {
            attr: a,
            q,
            rank: 2,
            name: "Итого".into(),
            caption: None,
            chart: None,
            variants: None,
            currency: Some(draft),
        });
        assert_eq!(app.project().db.currency_code(a), Some("EUR"));
        assert_eq!(app.project().db.cell(id, a), "12600.25");
        assert!(app.doc.undo());
        assert_eq!(app.project().rsf().unwrap(), original);
        assert!(app.doc.redo());
        assert_eq!(app.project().db.currency_code(a), Some("EUR"));
    }
}
