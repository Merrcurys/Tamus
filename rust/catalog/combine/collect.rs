use super::*;

// The two original endpoints distinguish links that become the same edge.
// For a scalar only the first ID is used.
type Candidates = BTreeMap<Slot, BTreeMap<(Id, Id), Payload>>;

fn label(db: &Database, id: Id) -> String {
    format!("{} · #{id}", db.label(id))
}
fn attr(db: &Database, a: Id) -> String {
    db.attribute(a)
        .map_or_else(|| format!("#{a}"), |r| r.get("ATTRIBUTE_NAME").to_owned())
}
impl Slot {
    fn title(&self, db: &Database) -> String {
        match self {
            Self::Name => "Название".into(),
            Self::Icon => "Значок".into(),
            Self::Field(a) => attr(db, *a),
            Self::Price(a, date) => {
                let when = crate::dates::instant(date).map_or_else(
                    || {
                        if date.is_empty() {
                            "без даты".to_owned()
                        } else {
                            date.clone()
                        }
                    },
                    |stamp| {
                        if stamp.time() == chrono::NaiveTime::MIN {
                            stamp.format("%d.%m.%Y").to_string()
                        } else {
                            stamp.format("%d.%m.%Y %T%.f UTC").to_string()
                        }
                    },
                );
                format!("{} · {when}", attr(db, *a))
            }
            Self::Matrix(a, x, y) => {
                format!("{} · {} → {}", attr(db, *a), label(db, *x), label(db, *y))
            }
            Self::Relation(a, x, y) if *a == db.attr("F_STREAM_ADDED") => {
                format!("Статус потока #{x} · {}", label(db, *y))
            }
            Self::Relation(a, x, y) => {
                format!("{} · {} → {}", attr(db, *a), label(db, *x), label(db, *y))
            }
        }
    }
}
impl Payload {
    /// Compare the exact contents, sharing blobs and all non-numeric rows.
    /// Keep the original payload for preview and for the final write.
    fn comparison_key(&self) -> Self {
        let mut key = self.clone();
        for (table, row) in &mut key.rows {
            if table == "prices" && row.contains("START_DATE") {
                row.set(
                    "START_DATE",
                    crate::dates::comparable(row.get("START_DATE")),
                );
            }
            if matches!(table.as_str(), "doubles" | "prices" | "currencies")
                && row.contains("VALUE")
            {
                row.set("VALUE", numeric::comparable(row.get("VALUE")));
            }
        }
        key
    }

    fn preview(&self, db: &Database, slot: &Slot, id: Id) -> String {
        let get = |field| self.rows.first().map_or("", |(_, r)| r.get(field));
        let text = match *slot {
            Slot::Name | Slot::Icon => self.label.clone(),
            Slot::Matrix(..) => get("CONNECTION_TYPE").into(),
            Slot::Relation(..) => {
                let raw = get("ELEMENT_STATUS");
                match raw.split_once('|') {
                    Some((code, title)) if !code.is_empty() && !title.is_empty() => {
                        format!("{title} · {code}")
                    }
                    _ => raw.into(),
                }
            }
            Slot::Price(..) => get("VALUE").into(),
            Slot::Field(a) => {
                // Unlike the table, a conflict must show the exact digits of
                // two distinct values, even when they round to the same text.
                let mut value = db.cell(id, a);
                if db.kind(a) == "Link"
                    && let Some(chart) = db.cell_chart_id(id, a)
                {
                    value = format!("{value} (#{chart})");
                }
                if db.kind(a) == "OtherElement"
                    && let Some(row) = db.value("other_elements", id, a)
                {
                    value = label(db, row.id("OTHER_ELEMENT"));
                }
                if let Some((_, row)) = self.rows.iter().find(|r| r.0 == "formulas") {
                    value = format!("{value}  ·  = {}", row.get("FORMULA"));
                }
                if !self.files.is_empty() {
                    let bytes = self.files.iter().map(|(_, data)| data.len()).sum::<usize>();
                    value = format!("{value}  ·  {bytes} Б");
                }
                value
            }
        };
        if text.is_empty() {
            "Без метки".into()
        } else {
            text
        }
    }
}
impl ItemMerge {
    fn scalar_values(&self, db: &Database, inputs: &mut Candidates) -> Result<()> {
        let q = db.qualifier(self.q).context("Нет классификатора")?;
        let name = q.id("ATTRIBUTE_FOR_NAME");
        let hierarchy = db.attr("HierarchicalAttribute");
        let columns = db
            .columns(self.q)
            .into_iter()
            .map(Row::attr)
            .collect::<BTreeSet<_>>();
        let mut present = BTreeSet::new();
        for (key, t) in &db.tables {
            if !t.fields.iter().any(|f| f == "ELEMENT_ID") || key == "any_to_any_elements" {
                continue;
            }
            for raw in t.rows().iter().filter(|r| self.contains(r.element())) {
                check_branch(raw, key)?;
                ensure!(
                    crate::storage::BASE
                        .tables
                        .get(key)
                        .is_some_and(|known| t.fields.iter().all(|f| known.fields.contains(f))),
                    "Дополнительная таблица «{key}» содержит данные записи. Объединение отменено."
                );
                let id = raw.element();
                let a = raw.attr();
                let mut row = raw.clone();
                row.set("ELEMENT_ID", self.keep);
                let slot = match key.as_str() {
                    "elements" => {
                        ensure!(present.insert(id), "Повторяется номер записи #{id}");
                        inputs
                            .entry(Slot::Name)
                            .or_default()
                            .entry((id, -1))
                            .or_default()
                            .label = db.label(id).to_owned();
                        continue;
                    }
                    "hierarchicals" if a == hierarchy => {
                        let icon = raw.id("ICON_ID");
                        if icon >= 0 {
                            inputs
                                .entry(Slot::Icon)
                                .or_default()
                                .entry((id, -1))
                                .or_default()
                                .label = icon.to_string();
                        }
                        continue;
                    }
                    table
                        if META.contains(&table)
                            || matches!(table, "formula_dependences" | "formulas") =>
                    {
                        if a == name {
                            Slot::Name
                        } else {
                            Slot::Field(a)
                        }
                    }
                    "prices" if db.kind(a) == "Price" && columns.contains(&a) => {
                        row.clear("POSITION");
                        Slot::Price(a, crate::dates::comparable(raw.get("START_DATE")))
                    }
                    table
                        if scalar(db.kind(a)) == Some(table)
                            && (columns.contains(&a) || a == name) =>
                    {
                        if key == "other_elements"
                            && self.retired.contains(&raw.id("OTHER_ELEMENT"))
                        {
                            row.set("OTHER_ELEMENT", self.keep);
                        }
                        if a == name {
                            Slot::Name
                        } else {
                            Slot::Field(a)
                        }
                    }
                    _ => bail!(
                        "У записи #{id} есть дополнительные данные «{key}» поля #{a}. Объединение отменено."
                    ),
                };
                let rows = &mut inputs
                    .entry(slot)
                    .or_default()
                    .entry((id, -1))
                    .or_default()
                    .rows;
                ensure!(
                    !matches!(key.as_str(), "prices" | "formulas")
                        && scalar(db.kind(a)) != Some(key)
                        || !rows.iter().any(|(table, _)| table == key),
                    "У записи #{id} повторяются значения поля «{}». Сначала исправьте их.",
                    attr(db, a)
                );
                rows.push((key.clone(), row));
            }
        }
        ensure!(
            present.len() == self.retired.len() + 1,
            "Состав записей изменился"
        );
        for (path, bytes) in &db.streams {
            let Some((id, part)) = path
                .strip_prefix("elements/")
                .and_then(|s| s.split_once('/'))
            else {
                continue;
            };
            let Ok(id) = id.parse::<Id>() else { continue };
            if !self.contains(id) {
                continue;
            }
            let (field, tail) = part.split_once('/').context("Неизвестный путь вложения")?;
            let a = field
                .parse::<Id>()
                .context("Неизвестный номер поля вложения")?;
            ensure!(
                columns.contains(&a)
                    && matches!(db.kind(a), "File" | "HTMLText")
                    && tail.starts_with("Core/"),
                "У записи #{id} есть вложения дополнительного модуля. Объединение отменено."
            );
            inputs
                .entry(Slot::Field(a))
                .or_default()
                .entry((id, -1))
                .or_default()
                .files
                .push((part.to_owned(), bytes.clone()));
        }
        Ok(())
    }

    fn connections(&self, db: &Database, inputs: &mut Candidates) -> Result<()> {
        for (table, left, right) in [
            ("element_lists", "ELEMENT1_ID", "ELEMENT2_ID"),
            ("any_to_any_elements", "ELEMENT_ID", "OTHER_ELEMENT"),
        ] {
            for raw in db.rows(table) {
                let a = raw.id(left);
                let b = raw.id(right);
                if !self.contains(a) && !self.contains(b) {
                    continue;
                }
                check_branch(raw, table)?;
                let x = self.map(a);
                let y = self.map(b);
                let key = if table == "element_lists" {
                    Slot::Matrix(raw.attr(), x, y)
                } else {
                    Slot::Relation(raw.attr(), x, y)
                };
                let mut row = raw.clone();
                row.set(left, x);
                row.set(right, y);
                let options = inputs.entry(key).or_default();
                if let Some(existing) = options.get(&(a, b)) {
                    ensure!(
                        existing.rows[0].1 == row,
                        "Связь #{a} → #{b} имеет разные метки. Сначала исправьте её."
                    );
                } else {
                    options.insert(
                        (a, b),
                        Payload {
                            rows: vec![(table.to_owned(), row)],
                            ..Default::default()
                        },
                    );
                }
            }
        }
        Ok(())
    }

    pub(super) fn collect_fields(&self, db: &Database) -> Result<Vec<MergeField>> {
        let mut inputs = Candidates::new();
        self.scalar_values(db, &mut inputs)?;
        self.connections(db, &mut inputs)?;
        let mut fields = Vec::new();
        for (slot, candidates) in inputs {
            let moved = |(a, b)| self.retired.contains(&a) || self.retired.contains(&b);
            if !candidates.keys().any(|&pair| moved(pair)) {
                continue;
            }
            let mut candidates = candidates.into_iter().collect::<Vec<_>>();
            candidates.sort_by_key(|(pair, _)| moved(*pair));
            let have_original = !moved(candidates[0].0);
            let mut options = Vec::<MergeValue>::new();
            // Keep the survivor first and the other items in source order.
            // Hashing is only used for lookup, never for presentation order.
            let mut seen = std::collections::HashSet::new();
            let multiple = candidates.len() > 1;
            for ((a, b), data) in candidates {
                if multiple && !seen.insert(data.comparison_key()) {
                    continue;
                }
                let item = if self.contains(a) { a } else { b };
                let source = if b >= 0 && self.contains(b) && self.contains(a) {
                    format!("{} → {}", label(db, a), label(db, b))
                } else {
                    label(db, item)
                };
                let text = data.preview(db, &slot, item);
                options.push(MergeValue {
                    item,
                    source,
                    text,
                    data,
                });
            }
            // Even equal edges need deduplication, handled by the edge sweep.
            if have_original && options.len() == 1 {
                continue;
            }
            let title = slot.title(db);
            fields.push(MergeField {
                slot,
                title,
                options,
            });
        }
        Ok(fields)
    }
}

#[cfg(test)]
mod tests {
    use crate::Project;

    #[test]
    fn ambiguous_values_in_one_cell_block_a_merge_without_discarding_history() {
        let mut p = Project::empty();
        let q = p.add_catalog("Магазины").unwrap();
        let a = p.add_item(q, -1, "Аптека").unwrap();
        let b = p.add_item(q, -1, "Аптека").unwrap();
        for (kind, table) in [("Price", "prices"), ("Long", "longs")] {
            let mut damaged = p.clone();
            let attr = damaged.add_column(q, "Цена", kind, -1).unwrap();
            damaged.db.set_cell(b, attr, "25").unwrap();
            let mut r = damaged.db.value(table, b, attr).unwrap().clone();
            r.set("VALUE", "30");
            damaged.db.push(table, r);
            let before = damaged.rsf().unwrap();
            let err = damaged.plan_item_merge(a, &[b]).unwrap_err();
            assert!(err.to_string().contains("повторяются значения"));
            assert_eq!(before, damaged.rsf().unwrap());
        }
    }
}

#[cfg(test)]
mod dated_prices {
    use crate::{Id, Project};

    fn sample() -> (Project, Id, Id, Id) {
        let mut p = Project::demo();
        let q = p.add_catalog("Магазины").unwrap();
        let a = p.add_item(q, -1, "Аптека").unwrap();
        let b = p.add_item(q, -1, "Аптека").unwrap();
        let price = p.add_column(q, "Тариф", "Price", -1).unwrap();
        p.db.set_price(a, price, "2026-03-05", 145.).unwrap();
        p.db.set_price(b, price, "2026-03-05", 145.).unwrap();
        p.db.edit("prices")[1].set("START_DATE", "2026-03-05T05:30:00+05:30");
        (p, a, b, price)
    }
    #[test]
    fn equal_instants_in_two_time_zones_use_one_entry() {
        let (mut p, a, b, price) = sample();
        p.db.edit("prices")[1].set("VALUE", "1.45E2");
        p.db.set_price(b, price, "2027-01-01", 190.).unwrap();
        let plan = p.plan_item_merge(a, &[b]).unwrap();
        assert_eq!(plan.conflicts().count(), 0);
        plan.apply(&mut p, &[]).unwrap();
        let h = p.db.price_history(a, price).unwrap();
        assert_eq!(h.rows().len(), 2);
        assert_eq!(h.rows()[0].get("START_DATE"), "2026-03-05T00:00:00.000Z");
        assert_eq!(h.latest(), Some("190"));
    }
    #[test]
    fn chosen_value_keeps_its_original_spelling_without_an_extra_date() {
        let (mut p, a, b, price) = sample();
        p.db.edit("prices")[1].set("VALUE", "151.00");
        let plan = p.plan_item_merge(a, &[b]).unwrap();
        assert_eq!(plan.conflicts().count(), 1);
        let c = plan.conflicts().next().unwrap();
        let index = c.options.iter().position(|v| v.item == b).unwrap();
        plan.apply(&mut p, &[index]).unwrap();
        let h = p.db.price_history(a, price).unwrap();
        assert_eq!(h.rows().len(), 1);
        assert_eq!(h.rows()[0].get("START_DATE"), "2026-03-05T05:30:00+05:30");
        assert_eq!(h.latest(), Some("151.00"));
    }
}
