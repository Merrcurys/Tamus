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
            Self::Price(a, date) => format!(
                "{} · {}",
                attr(db, *a),
                date.split('T').next().unwrap_or(date)
            ),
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
    fn equivalent(&self, other: &Self) -> bool {
        if self == other {
            return true;
        }
        if self.label != other.label
            || self.files != other.files
            || self.rows.len() != other.rows.len()
        {
            return false;
        }
        self.rows
            .iter()
            .zip(&other.rows)
            .all(|((key, a), (other_key, b))| {
                if key != other_key {
                    return false;
                }
                if a == b {
                    return true;
                }
                if !matches!(key.as_str(), "doubles" | "prices" | "currencies")
                    || !a.contains("VALUE")
                    || !b.contains("VALUE")
                {
                    return false;
                }
                let normalized = |r: &Row| {
                    let mut result = r.clone();
                    result.set("VALUE", numeric::comparable(r.get("VALUE")));
                    result
                };
                normalized(a) == normalized(b)
            })
    }

    fn preview(&self, db: &Database, slot: &Slot, id: Id) -> String {
        let get = |field| self.rows.first().map_or("", |(_, r)| r.get(field));
        let text = match *slot {
            Slot::Name | Slot::Icon => self.label.clone(),
            Slot::Matrix(..) => get("CONNECTION_TYPE").into(),
            Slot::Relation(..) => get("ELEMENT_STATUS").into(),
            Slot::Price(..) => get("VALUE").into(),
            Slot::Field(a) => {
                let mut value = db.display_cell(id, a);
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
pub(super) fn check_branch(r: &Row, table: &str) -> Result<()> {
    ensure!(
        r.live()
            && r.id("BRANCH_ID") <= 0
            && r.id("CREATED_BRANCH_ID") <= 0
            && r.id("VALUE_BRANCH_ID") <= 0,
        "В таблице «{table}» есть история веток. Нужна ручная проверка."
    );
    Ok(())
}
pub(super) const META: &[&str] = &[
    "attributes_data_metadata",
    "formulas_data_metadata",
    "formula_dependences_data_metadata",
];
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
                        Slot::Price(a, raw.get("START_DATE").to_owned())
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
                inputs
                    .entry(slot)
                    .or_default()
                    .entry((id, -1))
                    .or_default()
                    .rows
                    .push((key.clone(), row));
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
            for ((a, b), data) in candidates {
                if options.iter().any(|v| v.data.equivalent(&data)) {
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
