//! Price is a time series in Ramus. The Java converter sorts timestamps,
//! puts undated entries first and displays the last non-null amount.
//! Row positions identify records in storage. They are not timestamps.
use super::{check_branch, numeric};
use crate::{Database, Id, Row, dates};
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, FixedOffset};

fn order(row: &Row) -> (Option<DateTime<FixedOffset>>, Id) {
    (dates::instant(row.get("START_DATE")), row.id("POSITION"))
}

fn input_price(value: &str) -> Result<String> {
    let s = value.trim().replace(',', ".");
    let spaces = [' ', '\u{a0}', '\u{202f}'];
    if s.contains(spaces) {
        let number = s.strip_prefix(['+', '-']).unwrap_or(&s);
        let (whole, decimal) = number.split_once('.').unwrap_or((number, ""));
        let mut parts = whole.split(spaces);
        let digits = |p: &str| p.bytes().all(|b| b.is_ascii_digit());
        let head = parts.next().unwrap_or_default();
        ensure!(
            (1..=3).contains(&head.len())
                && digits(head)
                && parts.all(|p| p.len() == 3 && digits(p))
                && digits(decimal),
            "Разделяйте пробелами только группы из трёх цифр, например 1 250,50"
        );
    }
    let text = s.replace(spaces, "");
    let v = text.parse::<f64>().context("Введите цену числом")?;
    ensure!(v.is_finite(), "Некорректная цена");
    ensure!(
        v != 0. || numeric::comparable(&text) == "0",
        "Слишком маленькое значение цены"
    );
    Ok(v.to_string())
}

fn populated(row: &Row) -> bool {
    row.live() && !row.get("VALUE").trim().is_empty()
}

/// Sorted copy for the history editor. Unchanged rows retain metadata,
/// timestamp spelling and precision. No mutation reaches the source until
/// validation and the recalculation of dependent formulas both succeed.
#[derive(Clone, Debug)]
pub struct PriceHistory {
    element: Id,
    attribute: Id,
    original: Vec<Row>,
    records: Vec<Row>,
}
impl PriceHistory {
    pub fn rows(&self) -> &[Row] {
        &self.records
    }
    pub fn latest(&self) -> Option<&str> {
        self.records
            .iter()
            .rev()
            .find(|row| populated(row))
            .map(|r| r.get("VALUE"))
    }
    /// Compare decimal spellings at their common precision. This is a label,
    /// never a rounded amount written back to storage. Suppress the label
    /// instead of losing significant digits outside the fixed-point range.
    pub fn delta(&self, index: usize) -> Option<String> {
        fn parts(raw: &str) -> Option<(i128, u32)> {
            let decimal = numeric::comparable(raw);
            let scale = decimal.split_once('.').map_or(0, |(_, frac)| frac.len());
            Some((
                decimal.replace('.', "").parse().ok()?,
                scale.try_into().ok()?,
            ))
        }
        let current = self.records.get(index)?;
        let prior = self.records[..index].iter().rev().find(|r| populated(r))?;
        let (a, left) = parts(current.get("VALUE"))?;
        let (b, right) = parts(prior.get("VALUE"))?;
        let precision = left.max(right);
        let x = a.checked_mul(10_i128.checked_pow(precision - left)?)?;
        let y = b.checked_mul(10_i128.checked_pow(precision - right)?)?;
        let delta = x.checked_sub(y)?;
        if precision == 0 {
            return Some(delta.to_string());
        }
        let scale = usize::try_from(precision).ok()?;
        if scale > 400 {
            return None;
        }
        let mut result = format!("{:0width$}", delta.unsigned_abs(), width = scale + 1);
        result.insert(result.len() - scale, '.');
        if delta < 0 {
            result.insert(0, '-');
        }
        Some(numeric::comparable(&result))
    }

    pub fn changed(&self) -> bool {
        self.original != self.records
    }
    /// A price without a start date applies until the first dated entry.
    pub fn on(&self, day: &str) -> Result<Option<&str>> {
        let d = dates::day(day).context("Укажите дату в формате ДД.ММ.ГГГГ или ГГГГ-ММ-ДД")?;
        Ok(self.at_day(d).map(|i| self.records[i].get("VALUE")))
    }

    pub(crate) fn at_day(&self, day: chrono::NaiveDate) -> Option<usize> {
        self.records.iter().rposition(|r| {
            let raw = r.get("START_DATE");
            populated(r) && (raw.is_empty() || dates::calendar(raw).is_some_and(|v| v <= day))
        })
    }
    /// Add a price or change one exact row, even in old books containing
    /// several intraday prices. Editing an amount preserves the saved clock.
    pub fn change(&mut self, at: Option<usize>, day: &str, value: &str) -> Result<usize> {
        let mut row = if let Some(i) = at {
            self.records.get(i).context("Цена не найдена")?.clone()
        } else {
            row! {"ELEMENT_ID":self.element,"ATTRIBUTE_ID":self.attribute,"VALUE_BRANCH_ID":0}
        };
        let raw = row.get("START_DATE");
        if !(at.is_some() && day.trim().is_empty() && raw.is_empty()) {
            let d = dates::day(day).context("Укажите дату в формате ДД.ММ.ГГГГ или ГГГГ-ММ-ДД")?;
            if dates::calendar(raw) != Some(d) {
                ensure!(
                    !self
                        .records
                        .iter()
                        .any(|r| dates::calendar(r.get("START_DATE")) == Some(d)),
                    "На эту дату уже есть цена. Выберите её в истории."
                );
                row.set("START_DATE", dates::with_day(raw, d));
            }
        }
        let text = input_price(value)?;
        if numeric::comparable(row.get("VALUE")) != numeric::comparable(&text) {
            row.set("VALUE", text);
        }
        let pos = if let Some(i) = at {
            self.records[i] = row;
            i
        } else {
            row.set("POSITION", self.records.len());
            self.records.push(row);
            self.records.len() - 1
        };
        // Stable sort so existing duplicate steps from Ramus keep their order.
        let key = order(&self.records[pos]).0;
        let new_index = self
            .records
            .iter()
            .enumerate()
            .filter(|(i, r)| {
                let other = order(r).0;
                other < key || (other == key && *i < pos)
            })
            .count();
        let row = self.records.remove(pos);
        self.records.insert(new_index, row);
        Ok(new_index)
    }
    pub fn remove(&mut self, index: usize) -> Result<()> {
        ensure!(index < self.records.len(), "Цена не найдена");
        self.records.remove(index);
        Ok(())
    }

    fn store(&self, db: &mut Database) {
        db.edit("prices")
            .retain(|r| r.element() != self.element || r.attr() != self.attribute);
        for (i, mut row) in self.records.iter().cloned().enumerate() {
            row.set("POSITION", i);
            db.push("prices", row);
        }
    }

    pub fn apply(&self, db: &mut Database) -> Result<()> {
        let fresh = db.price_history(self.element, self.attribute)?;
        ensure!(
            fresh.original == self.original,
            "История изменилась. Откройте её заново."
        );
        if !self.changed() {
            return Ok(());
        }
        db.update_sources(&[(self.element, self.attribute)], |target| {
            self.store(target);
            Ok(())
        })
    }
}

impl Database {
    fn check_price(&self, id: Id, attr: Id) -> Result<()> {
        let q = self.element(id).context("Элемент не найден")?.qualifier();
        ensure!(
            self.kind(attr) == "Price" && self.columns(q).iter().any(|r| r.attr() == attr),
            "У записи нет такого поля цены"
        );
        Ok(())
    }

    pub(super) fn latest_price(&self, id: Id, attr: Id) -> &str {
        self.cell_rows("prices", id, attr)
            .into_iter()
            .filter(|r| populated(r))
            .max_by_key(|r| order(r))
            .map_or("", |r| r.get("VALUE"))
    }

    pub fn price_history(&self, id: Id, attr: Id) -> Result<PriceHistory> {
        self.check_price(id, attr)?;
        let mut records = self
            .cell_rows("prices", id, attr)
            .into_iter()
            .cloned()
            .collect::<Vec<_>>();
        for row in &records {
            check_branch(row, "prices")?;
        }
        records.sort_by_cached_key(order);
        Ok(PriceHistory {
            element: id,
            attribute: attr,
            original: records.clone(),
            records,
        })
    }

    pub fn set_price(&mut self, id: Id, attr: Id, date: &str, value: f64) -> Result<()> {
        self.update_sources(&[(id, attr)], |db| db.set_price_raw(id, attr, date, value))
    }
    pub(super) fn set_price_raw(&mut self, id: Id, attr: Id, date: &str, value: f64) -> Result<()> {
        self.check_price(id, attr)?;
        ensure!(value.is_finite(), "Некорректная цена");
        let day = dates::day(date).context("Некорректная дата цены")?;
        let rows = self.cell_rows("prices", id, attr);
        let mut match_day = None;
        let mut position = -1;
        for row in rows {
            check_branch(row, "prices")?;
            position = position.max(row.id("POSITION"));
            if dates::calendar(row.get("START_DATE")) == Some(day) {
                if match_day.is_some() {
                    bail!("На эту дату несколько цен. Выберите нужную строку в истории.")
                }
                match_day = Some(row);
            }
        }
        if let Some(row) = match_day {
            if numeric::comparable(row.get("VALUE")) == numeric::comparable(&value.to_string()) {
                return Ok(());
            }
            let mut updated = row.clone();
            updated.set("VALUE", value);
            self.upsert(
                "prices",
                &["ELEMENT_ID", "ATTRIBUTE_ID", "START_DATE"],
                updated,
            );
        } else {
            let next = position.checked_add(1).context("Слишком много цен")?;
            self.push("prices",row!{"ELEMENT_ID":id,"ATTRIBUTE_ID":attr,"START_DATE":dates::with_day("",day),"VALUE":value,"POSITION":next});
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    fn sample() -> (Project, Id, Id) {
        let mut p = Project::empty();
        let q = p.add_catalog("Каталог").unwrap();
        let a = p.add_column(q, "Тариф", "Price", -1).unwrap();
        let item = p.add_item(q, -1, "Экспресс-доставка").unwrap();
        (p, item, a)
    }

    #[test]
    fn null_price_timezones_and_undated_rows_follow_java_order() {
        let (mut p, id, a) = sample();
        for (i, key, value) in [
            (0, None, Some("1374.50")),
            (1, Some("2025-08-03T00:00:00.000Z"), Some("1450.10")),
            (2, Some("2025-09-10T18:07:56.000Z"), Some("2100.54")),
            (3, Some("2026-03-01T04:30:00+05:00"), Some("1150.50")),
            (4, Some("2026-02-28T23:40:00.000Z"), Some("1800")),
            (5, Some("2026-12-01T00:00:00.000Z"), None),
        ] {
            let mut r = row! {"ATTRIBUTE_ID":a,"ELEMENT_ID":id,"POSITION":i,"VALUE_BRANCH_ID":0};
            if let Some(day) = key {
                r.set("START_DATE", day);
            }
            if let Some(v) = value {
                r.set("VALUE", v);
            }
            p.db.push("prices", r);
        }
        let mut h = p.db.price_history(id, a).unwrap();
        assert_eq!(h.latest(), Some("1800"));
        assert_eq!(h.on("01.01.2014").unwrap(), Some("1374.50"));
        assert_eq!(p.db.cell(id, a), "1800");
        assert_eq!(h.change(Some(2), "10.09.2025", "2101").unwrap(), 2);
        h.apply(&mut p.db).unwrap();
        let r = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        let h = r.db.price_history(id, a).unwrap();
        assert!(!h.rows()[0].contains("START_DATE"));
        assert_eq!(h.rows()[2].get("START_DATE"), "2025-09-10T18:07:56.000Z");
        assert_eq!(h.rows()[2].get("VALUE"), "2101");
        assert!(!h.rows()[5].contains("VALUE"));
    }

    #[test]
    fn duplicate_intraday_prices_are_individually_addressable() {
        let (mut p, id, a) = sample();
        for (i, key) in [
            (0, "04.05.26 18:12"),
            (1, "04.05.26 09:00"),
            (2, "04.05.26 18:12"),
        ] {
            p.db.push(
                "prices",
                row! {"ATTRIBUTE_ID":a,"ELEMENT_ID":id,"POSITION":i,"START_DATE":key,"VALUE":i},
            );
        }
        let mut h = p.db.price_history(id, a).unwrap();
        assert_eq!(h.latest(), Some("2"));
        assert_eq!(p.db.cell(id, a), "2");
        assert!(p.db.set_price(id, a, "2026-05-04", 10.).is_err());
        assert_eq!(h.change(Some(1), "04.05.2026", "12,45").unwrap(), 1);
        h.remove(2).unwrap();
        h.apply(&mut p.db).unwrap();
        assert_eq!(p.db.cell(id, a), "12.45");
        assert_eq!(
            p.db.price_history(id, a).unwrap().rows()[1].get("START_DATE"),
            "04.05.26 18:12"
        );
    }

    #[test]
    fn untouched_rate_drafts_are_byte_identical_and_branch_history_is_read_only() {
        let (mut p, id, a) = sample();
        p.db.set_price(id, a, "2026-01-07", 12.1).unwrap();
        let mut h = p.db.price_history(id, a).unwrap();
        h.change(Some(0), "07.01.2026", "12,10").unwrap();
        let before = p.rsf().unwrap();
        assert!(!h.changed());
        h.apply(&mut p.db).unwrap();
        assert_eq!(p.rsf().unwrap(), before);
        p.db.edit("prices")[0].set("VALUE_BRANCH_ID", 3);
        let before = p.rsf().unwrap();
        assert!(p.db.price_history(id, a).is_err());
        assert!(p.db.set_price(id, a, "2026-01-07", 19.).is_err());
        assert_eq!(p.rsf().unwrap(), before);
    }

    #[test]
    fn multirow_indices_survive_snapshot_append_edit_and_delete() {
        let (mut p, id, a) = sample();
        for i in 1..=42 {
            p.db.set_price(id, a, &format!("20{i:02}-01-01"), i as f64)
                .unwrap();
        }
        let earlier = p.clone();
        assert_eq!(earlier.db.cell(id, a), "42");
        let first = earlier.db.value("prices", id, a).unwrap().clone();
        p.db.set_price(id, a, "2045-01-01", 8000.).unwrap();
        assert_eq!(p.db.cell(id, a), "8000");
        p.db.set_price(id, a, "2045-01-01", 9800.).unwrap();
        assert_eq!(p.db.cell(id, a), "9800");
        assert_eq!(p.db.value("prices", id, a), Some(&first));
        assert_eq!(earlier.db.cell(id, a), "42");
        let mut h = p.db.price_history(id, a).unwrap();
        h.remove(42).unwrap();
        h.remove(41).unwrap();
        h.apply(&mut p.db).unwrap();
        assert_eq!(p.db.cell(id, a), "41");
        assert_eq!(earlier.db.price_history(id, a).unwrap().rows().len(), 42);
    }
}
