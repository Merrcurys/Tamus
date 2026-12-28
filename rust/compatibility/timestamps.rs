//! Java XmlDates accepts UTC with exactly three fractional digits and a few
//! older local spellings. Inspect only the schema's TIMESTAMP fields. Text
//! fields, attachment bytes and script sources are deliberately out of scope.
use crate::{Database, dates};
use chrono::{Datelike, SecondsFormat};
use serde::Serialize;

#[derive(Default, Debug, Clone, Copy, Serialize)]
pub struct Timestamps {
    pub converted: usize,
    pub legacy: usize,
    pub blocked: usize,
}
impl Timestamps {
    pub fn explanation(&self) -> String {
        let mut lines = vec![];
        if self.converted > 0 {
            lines.push(format!("Для Java Ramus нужно записать в UTC с миллисекундами {} значений. Момент времени сохранится. Отображаемый день зависит от часового пояса.",self.converted));
        }
        if self.legacy > 0 {
            lines.push(format!("Дат старого формата без часового пояса — {}. Оставляем их как в исходном проекте. Сверьте местное время в Ramus.",self.legacy));
        }
        if self.blocked > 0 {
            lines.push(format!("Не удалось передать в Ramus без потерь {} значений даты и времени. Проверьте формат дат, смену дня и точность до миллисекунд. Копия не создана.",self.blocked));
        }
        lines.join("\n")
    }
}

enum Action {
    Original,
    Local,
    Utc(String),
    Unsafe,
}
fn action(value: &str, calendar_key: bool) -> Action {
    let Some(t) = dates::instant(value) else {
        return Action::Unsafe;
    };
    if dates::day(value).is_none() && chrono::DateTime::parse_from_rfc3339(value.trim()).is_err() {
        // Java interprets these wall-clock times in the recipient's timezone.
        // Assigning an implicit offset would change their meaning.
        return Action::Local;
    }
    let utc = t.to_utc();
    let nanos = utc.timestamp_subsec_nanos();
    if !dates::exact_millis(value)
        || nanos >= 1_000_000_000
        || !nanos.is_multiple_of(1_000_000)
        || !(1..=9999).contains(&utc.year())
        || (calendar_key && t.date_naive() != utc.date_naive())
    {
        return Action::Unsafe;
    }
    let normalized = utc.to_rfc3339_opts(SecondsFormat::Millis, true);
    if value == normalized {
        Action::Original
    } else {
        Action::Utc(normalized)
    }
}

pub(super) fn prepare(db: &mut Database) -> Timestamps {
    let mut result = Timestamps::default();
    let sources = db
        .tables
        .iter()
        .filter(|(_, table)| !table.rows().is_empty())
        .filter_map(|(key, table)| {
            let fields = table.timestamps().cloned().collect::<Vec<_>>();
            (!fields.is_empty()).then(|| (key.clone(), fields))
        })
        .collect::<Vec<_>>();
    for (key, fields) in sources {
        let calendar_key = matches!(key.as_str(), "readers" | "prices");
        for i in 0..db.rows(&key).len() {
            for field in &fields {
                let r = &db.rows(&key)[i];
                if !r.contains(field) {
                    continue;
                }
                match action(r.get(field), calendar_key) {
                    Action::Original => {}
                    Action::Local => result.legacy += 1,
                    Action::Unsafe => result.blocked += 1,
                    Action::Utc(text) => {
                        db.edit(&key)[i].set(field, text);
                        result.converted += 1;
                    }
                }
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Id, Project, formula::Target};

    const UTC: &str = "2024-02-29T22:15:40.123Z";
    const LOCAL: &str = "2024-03-01T01:15:40.123+03:00";

    fn sample() -> (Project, Id, Id, Id) {
        let mut p = Project::empty();
        let q = p.add_catalog("Продажи").unwrap();
        let date = p.add_column(q, "Дата", "Date", -1).unwrap();
        let comment = p.add_column(q, "Примечание", "Text", -1).unwrap();
        let item = p.add_item(q, -1, "Чай").unwrap();
        p.db.set_cell(item, date, UTC).unwrap();
        p.db.set_cell(item, comment, LOCAL).unwrap();
        (p, item, date, comment)
    }

    #[test]
    fn java_copy_converts_only_typed_instants_and_preserves_every_millisecond() {
        let (mut p, item, date, comment) = sample();
        let dir = tempfile::tempdir().unwrap();
        for (i, (source, want, converted)) in [
            (UTC, UTC, 0),
            (LOCAL, UTC, 1),
            ("2024-02-29T22:15:40.123000Z", UTC, 1),
            ("2024-02-29T22:15:40.1Z", "2024-02-29T22:15:40.100Z", 1),
            ("2024-02-29T22:15:40Z", "2024-02-29T22:15:40.000Z", 1),
            ("2024-02-29", "2024-02-29T00:00:00.000Z", 1),
        ]
        .into_iter()
        .enumerate()
        {
            p.db.edit("dates")[0].set("VALUE", source);
            let before = p.rsf().unwrap();
            let review = p.ramus_review().unwrap();
            assert!(review.can_export());
            assert_eq!(review.timestamps.converted, converted);
            let path = dir.path().join(format!("{i}.rsf"));
            p.write_ramus_copy(&path).unwrap();
            let copy = Project::open(&path).unwrap();
            assert_eq!(copy.db.rows("dates")[0].get("VALUE"), want);
            assert_eq!(copy.db.cell(item, comment), LOCAL);
            assert_eq!(copy.ramus_review().unwrap().timestamps.converted, 0);
            assert_eq!(p.rsf().unwrap(), before);
            assert_eq!(
                dates::instant(&copy.db.cell(item, date)),
                dates::instant(source)
            );
        }
    }

    #[test]
    fn java_copy_rejects_loss_of_precision_or_a_different_reader_day() {
        let (mut p, item, date, _) = sample();
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("Нельзя.rsf");
        for raw in [
            "2024-02-29T22:15:40.123456Z",
            "2024-02-29T22:15:40.1230000001Z",
            "2023-02-29",
            "не заданы часы",
        ] {
            let saved = p.rsf().unwrap();
            assert!(p.db.set_cell(item, date, raw).is_err());
            assert_eq!(p.rsf().unwrap(), saved);
            let mut older = p.clone();
            older.db.edit("dates")[0].set("VALUE", raw);
            let review = older.ramus_review().unwrap();
            assert_eq!(review.timestamps.blocked, 1);
            assert!(!review.can_export());
            assert!(!review.summary().contains(raw));
            assert!(older.write_ramus_copy(&target).is_err());
            assert!(!target.exists());
        }
        assert!(matches!(action(LOCAL, true), Action::Unsafe));
        assert!(matches!(
            action("2024-03-01T04:15:40.123+03:00", true),
            Action::Utc(_)
        ));
        assert!(matches!(
            action("2024-01-01T23:59:60.000Z", false),
            Action::Unsafe
        ));
    }

    #[test]
    fn formulas_read_all_four_ramus_local_spellings_without_replacing_the_source() {
        let (mut p, item, _, comment) = sample();
        let tmp = tempfile::tempdir().unwrap();
        for (i, raw) in [
            "03.09.09 17:23",
            "03.09.09, 17:23",
            "9/3/09, 5:23 PM",
            "9/3/09 5:23 PM",
        ]
        .into_iter()
        .enumerate()
        {
            p.db.edit("dates")[0].set("VALUE", raw);
            p.set_formula(
                Target::Cell {
                    element: item,
                    attribute: comment,
                },
                "S([Дата])",
                true,
            )
            .unwrap();
            assert_eq!(p.db.cell(item, comment), "03.09.2009");
            assert_eq!(p.ramus_review().unwrap().timestamps.legacy, 1);
            let path = tmp.path().join(format!("{i}.rsf"));
            p.write_ramus_copy(&path).unwrap();
            let copy = Project::open(&path).unwrap();
            assert_eq!(copy.db.rows("dates")[0].get("VALUE"), raw);
        }
    }
}
