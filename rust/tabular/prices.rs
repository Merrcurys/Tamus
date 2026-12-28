//! Price reports are read-only views. Using a different date must not
//! change any of the project's live prices or its calculated amounts.
use super::{Grid, Id, MAX_CELLS, Project};
use crate::{Row, dates};
use anyhow::{Context, Result, ensure};
use chrono::{NaiveDate, SecondsFormat};

fn date_parts(row: &Row) -> (String, String) {
    let raw = row.get("START_DATE");
    let Some(stamp) = dates::instant(raw) else {
        return (raw.to_owned(), String::new());
    };
    let text = stamp.to_rfc3339_opts(SecondsFormat::AutoSi, true);
    (
        stamp.date_naive().to_string(),
        text.split_once('T').map_or("", |(_, time)| time).to_owned(),
    )
}

fn empty_grid(day: Option<NaiveDate>) -> Grid {
    let mut grid = Grid {
        title: day.map_or_else(
            || "История цен".to_owned(),
            |d| format!("Цены на {}", d.format("%d.%m.%Y")),
        ),
        headers: [
            "Элемент",
            "Поле",
            "Цена",
            "Изменение",
            "Действует с",
            "Время и пояс",
            "Классификатор",
            "№ элемента",
            "№ поля",
        ]
        .map(String::from)
        .into(),
        kinds: [
            "Text", "Text", "Price", "Price", "Date", "Text", "Text", "Long", "Long",
        ]
        .map(String::from)
        .into(),
        rows: Vec::new(),
    };
    if day.is_some() {
        grid.headers.push("На дату".into());
        grid.kinds.push("Date".into());
    }
    grid
}

impl Project {
    /// With a date, include every product and price field, even when no
    /// value was in effect yet. Without a date, retain every history row.
    pub fn price_grid(&self, root: Option<Id>, on: Option<&str>) -> Result<Grid> {
        let day = on
            .map(|s| dates::day(s).context("Укажите дату в формате ДД.ММ.ГГГГ или ГГГГ-ММ-ДД"))
            .transpose()?;
        let mut grid = empty_grid(day);
        let mut found = false;
        for q in self.selected_catalogs(root)? {
            let catalog = self
                .db
                .qualifier(q)
                .context("Нет классификатора")?
                .get("QUALIFIER_NAME");
            let columns = self
                .db
                .columns(q)
                .into_iter()
                .filter(|r| self.db.kind(r.attr()) == "Price")
                .collect::<Vec<_>>();
            if columns.is_empty() {
                continue;
            }
            found = true;
            for (id, _) in self.db.item_tree(q) {
                let title = self.db.label(id);
                for col in &columns {
                    let field = col.get("ATTRIBUTE_NAME");
                    let history = self
                        .db
                        .price_history(id, col.attr())
                        .with_context(|| format!("«{catalog}» · {title} · {field}"))?;
                    let mut append = |pos: Option<usize>| -> Result<()> {
                        ensure!(
                            grid.rows.len() < MAX_CELLS / grid.headers.len(),
                            "Для одного отчёта слишком много цен. Выберите отдельную группу или классификатор."
                        );
                        let step = pos.and_then(|i| history.rows().get(i));
                        let (date, time) = step.map(date_parts).unwrap_or_default();
                        let mut row = vec![
                            title.to_owned(),
                            field.to_owned(),
                            step.map_or("", |r| r.get("VALUE")).to_owned(),
                            pos.and_then(|i| history.delta(i)).unwrap_or_default(),
                            date,
                            time,
                            catalog.to_owned(),
                            id.to_string(),
                            col.attr().to_string(),
                        ];
                        if let Some(d) = day {
                            row.push(d.to_string());
                        }
                        grid.rows.push(row);
                        Ok(())
                    };
                    if let Some(d) = day {
                        ensure!(
                            !history.rows().iter().any(|r| {
                                let raw = r.get("START_DATE");
                                !raw.is_empty() && dates::instant(raw).is_none()
                            }),
                            "Неизвестная дата цены в «{catalog}» · {title} · {field}. Проверьте историю."
                        );
                        append(history.at_day(d))?;
                    } else {
                        for i in 0..history.rows().len() {
                            append(Some(i))?;
                        }
                    }
                }
            }
        }
        ensure!(found, "В выбранных классификаторах нет полей типа «Цена»");
        ensure!(
            !grid.rows.is_empty(),
            "В выбранных классификаторах ещё нет записей для выгрузки"
        );
        Ok(grid)
    }
}
