use super::*;

pub(super) fn split_file(path: &str) -> Option<(Id, Id, &str)> {
    let (id, rest) = path.strip_prefix("elements/")?.split_once('/')?;
    let (attr, tail) = rest.split_once('/')?;
    Some((id.parse().ok()?, attr.parse().ok()?, tail))
}

fn compatible(db: &Database, from: Id, to: Id) -> bool {
    let kind = db.kind(from);
    kind == db.kind(to)
        && (kind != "Link"
            || [from, to].into_iter().all(|attr| {
                db.attribute(attr)
                    .is_some_and(|r| r.get("ATTRIBUTE_TYPE_PLUGIN_NAME") == "Chart")
            }))
        && (kind != "Currency" || db.currency_code(from) == db.currency_code(to))
        && matches!(
            kind,
            "Text"
                | "Date"
                | "Double"
                | "Long"
                | "Boolean"
                | "Currency"
                | "Price"
                | "File"
                | "HTMLText"
                | "Link"
        )
}

impl ItemMove {
    pub(super) fn describe_fields(&mut self, db: &Database) -> Result<()> {
        let source = db.columns(self.from);
        let target = db.columns(self.to);
        let src = db
            .qualifier(self.from)
            .context("Нет исходного классификатора")?
            .id("ATTRIBUTE_FOR_NAME");
        let dst = db
            .qualifier(self.to)
            .context("Нет целевого классификатора")?
            .id("ATTRIBUTE_FOR_NAME");
        let attrs = source.iter().map(|r| r.attr()).collect::<BTreeSet<_>>();
        let dest = target.iter().map(|r| r.attr()).collect::<BTreeSet<_>>();
        ensure!(
            attrs.contains(&src) && dest.contains(&dst),
            "Проверьте поля названий классификаторов"
        );
        let mut values = BTreeMap::<Id, BTreeSet<Id>>::new();
        let hierarchy = db.attr("HierarchicalAttribute");
        let mut present = BTreeSet::new();
        for (key, t) in &db.tables {
            if !t.fields.iter().any(|f| f == "ELEMENT_ID") {
                continue;
            }
            for r in t
                .rows()
                .iter()
                .filter(|r| self.items.contains(&r.element()))
            {
                let id = r.element();
                let a = r.attr();
                check_branch(r, key)?;
                self.snapshot.push((key.clone(), r.clone()));
                if key == "elements" {
                    ensure!(present.insert(id), "Повторяется номер записи #{id}");
                    values.entry(src).or_default().insert(id);
                    continue;
                }
                if key == "hierarchicals" && a == hierarchy {
                    continue;
                }
                ensure!(
                    crate::storage::BASE
                        .tables
                        .get(key)
                        .is_some_and(|known| t.fields.iter().all(|f| known.fields.contains(f)))
                        && attrs.contains(&a)
                        && (scalar(db.kind(a)) == Some(key)
                            || META.contains(&key.as_str())
                            || matches!(key.as_str(), "formulas" | "formula_dependences")),
                    "Дополнительные данные «{key}» у записи #{id}. Перенос остановлен."
                );
                values.entry(a).or_default().insert(id);
            }
        }
        ensure!(self.items == present, "Не найдены все записи ветки");
        for (path, bytes) in &db.streams {
            let Some((id, _)) = path
                .strip_prefix("elements/")
                .and_then(|s| s.split_once('/'))
            else {
                continue;
            };
            if !id.parse::<Id>().is_ok_and(|n| self.items.contains(&n)) {
                continue;
            }
            let (item, a, tail) = split_file(path).context("Неизвестный путь вложения")?;
            ensure!(
                attrs.contains(&a)
                    && matches!(db.kind(a), "File" | "HTMLText")
                    && tail.starts_with("Core/"),
                "У записи #{id} есть вложения дополнительного модуля"
            );
            values.entry(a).or_default().insert(item);
            self.blobs.insert(path.clone(), bytes.clone());
            self.files += 1;
        }
        // A stored expression may read an empty field of a specific row.
        // Leave that column available even though no current value is present.
        let mut referenced = BTreeSet::new();
        if self.policy == MovePolicy::Preserve && db.contains_formulas() {
            let library = crate::script::Library::load(db);
            for (_, text, _) in db.stored_rules() {
                if let Ok(expr) = library.parse(text) {
                    for r in expr.references() {
                        if let Reference::Cell(id, a) = r
                            && self.items.contains(&id)
                        {
                            referenced.insert(a);
                        }
                    }
                }
            }
        }
        let mut claimed = BTreeSet::new();
        for column in source {
            let a = column.attr();
            let name = column.get("ATTRIBUTE_NAME");
            let kind = db.kind(a);
            let count = values.get(&a).map_or(0, BTreeSet::len);
            let action = if a == src && a != dst {
                ensure!(compatible(db, a, dst), "Несовместимые типы названий");
                FieldAction::Map(dst)
            } else if dest.contains(&a) {
                FieldAction::Shared
            } else if self.policy == MovePolicy::Shared || (count == 0 && !referenced.contains(&a))
            {
                FieldAction::Discard
            } else if let Some(other) = target.iter().find(|r| r.get("ATTRIBUTE_NAME") == name) {
                if kind == "Currency" && db.kind(other.attr()) == kind {
                    ensure!(
                        db.currency_code(a) == db.currency_code(other.attr()),
                        "В поле «{name}» другая валюта. Дайте полям разные названия, чтобы не смешать суммы."
                    );
                }
                ensure!(
                    other.attr() != dst && compatible(db, a, other.attr()),
                    "Поле «{name}» в целевом классификаторе имеет другое назначение или тип. Переименуйте одно из полей."
                );
                FieldAction::Map(other.attr())
            } else {
                ensure!(
                    !column.flag("ATTRIBUTE_SYSTEM")
                        && KINDS.iter().any(|(k, _)| *k == kind)
                        && !matches!(kind, "Table" | "ElementList"),
                    "Не удаётся перенести поле «{name}» без потери данных"
                );
                FieldAction::Attach
            };
            let field = MoveField {
                id: a,
                name: name.to_owned(),
                kind: kind.to_owned(),
                count,
                action,
            };
            if let Some(out) = field.target() {
                ensure!(
                    claimed.insert(out),
                    "Несколько полей попадают в один столбец. Проверьте «{name}»."
                );
            }
            self.fields.push(field);
        }
        Ok(())
    }

    pub(super) fn check_links(&mut self, p: &Project) -> Result<()> {
        let db = &p.db;
        let usage = CatalogUsage::new(p);
        for &id in &self.items {
            let count = usage.get(id);
            ensure!(
                count.matrices == 0,
                "Запись «{}» (#{id}) связана с матрицей. Сначала перенесите или снимите эти связи.",
                db.label(id)
            );
            ensure!(
                count.rows == 0,
                "У записи «{}» (#{id}) есть вложенные строки. Сначала перенесите строки таблицы.",
                db.label(id)
            );
            ensure!(
                count.charts == 0,
                "Запись «{}» (#{id}) выбрана в графике. Сначала исправьте источник графика.",
                db.label(id)
            );
            self.streams += count.streams;
            self.blocks += count.blocks;
        }
        for r in db.rows("other_elements").iter().filter(|r| r.live()) {
            let key = r.id("OTHER_ELEMENT");
            if self.items.contains(&key)
                && !(self.items.contains(&r.element()) && self.map(r.attr()).is_none())
            {
                bail!(
                    "Запись #{} ссылается на «{}» (#{key}). Сначала исправьте ссылку.",
                    r.element(),
                    db.label(key)
                );
            }
        }
        Ok(())
    }
}
