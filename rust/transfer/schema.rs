use super::*;

impl Copy<'_> {
    pub(super) fn schema(&mut self, model: Option<Id>) -> Result<()> {
        let existing_links = self
            .dst
            .db
            .rows("other_element_properties")
            .iter()
            .filter(|r| r.live())
            .map(|r| r.id("ATTRIBUTE"))
            .collect::<BTreeSet<_>>();
        // Create all qualifier shells before resolving a reference. Catalogs
        // can refer to each other in both directions.
        for &q in &self.plan.groups {
            if Some(q) == model {
                continue;
            }
            let r = self
                .src
                .qualifier(q)
                .context("Нет классификатора источника")?;
            if r.flag("QUALIFIER_SYSTEM") {
                continue;
            }
            let base = r.get("QUALIFIER_NAME");
            let mut matches = self
                .dst
                .catalogs()
                .into_iter()
                .filter(|r| r.get("QUALIFIER_NAME") == base);
            let reuse = if self.options.reuse {
                let first = matches.next().map(Row::qualifier);
                ensure!(
                    matches.next().is_none(),
                    "Неоднозначное имя классификатора «{base}»"
                );
                first
            } else {
                None
            };
            let dest = if let Some(id) = reuse {
                self.existing_groups.insert(q);
                id
            } else {
                let base = if base.trim().is_empty() {
                    "Классификатор"
                } else {
                    base
                };
                let title = unique(base, |name| {
                    self.dst
                        .db
                        .rows("qualifiers")
                        .iter()
                        .any(|r| r.live() && r.get("QUALIFIER_NAME") == name)
                });
                self.dst.add_catalog(&title)?
            };
            self.groups.insert(q, dest);
        }
        let groups = self.groups.keys().copied().collect::<Vec<_>>();
        for &q in &groups {
            let src = self.src.qualifier(q).unwrap().id("ATTRIBUTE_FOR_NAME");
            let dst = self
                .dst
                .db
                .qualifier(self.groups[&q])
                .unwrap()
                .id("ATTRIBUTE_FOR_NAME");
            if src >= 0
                && dst >= 0
                && (self.existing_groups.contains(&q)
                    || (self.src.dfds_title(q).is_some()
                        && self.dst.db.dfds_title(self.groups[&q]).is_some()
                        && self.src.attribute(src).map(|a| a.get("ATTRIBUTE_NAME"))
                            == self.dst.db.attribute(dst).map(|a| a.get("ATTRIBUTE_NAME")))
                    || self
                        .src
                        .attribute(src)
                        .is_some_and(|a| matches!(a.get("ATTRIBUTE_NAME"), "Name" | "Название")))
            {
                self.attrs.insert(src, dst);
            }
        }
        for q in groups {
            self.fields(q)?;
        }
        for q in self.plan.groups.clone() {
            if self
                .src
                .qualifier(q)
                .is_some_and(|r| r.flag("QUALIFIER_SYSTEM"))
                && self.groups.contains_key(&q)
            {
                self.fields(q)?;
            }
        }
        // A caption can refer to an attribute declared in a later
        // classifier. Both sides must have their final keys by now.
        self.reference_captions(&existing_links)
    }

    fn reference_captions(&mut self, existing: &BTreeSet<Id>) -> Result<()> {
        for setting in self
            .src
            .rows("other_element_properties")
            .iter()
            .filter(|r| r.live())
        {
            let a = setting.id("ATTRIBUTE");
            let Some(&dest) = self.attrs.get(&a) else {
                continue;
            };
            let q = setting.id("QUALIFIER");
            let shown = setting.id("QUALIFIER_ATTRIBUTE");
            let Some((new_q, old)) = self.dst.db.reference_setting(dest) else {
                continue;
            };
            let title = self
                .dst
                .db
                .qualifier(new_q)
                .context("Нет цели ссылки в новом проекте")?
                .id("ATTRIBUTE_FOR_NAME");
            let mapped = if shown < 0
                || self
                    .src
                    .qualifier(q)
                    .is_some_and(|r| r.id("ATTRIBUTE_FOR_NAME") == shown)
            {
                title
            } else if let Some(&m) = self.attrs.get(&shown) {
                m
            } else {
                self.stats.external += 1;
                continue;
            };
            if existing.contains(&dest) {
                ensure!(
                    old == mapped || old < 0 && mapped == title,
                    "В проекте поле ссылки «{}» отображает другой атрибут. Отключите повторное использование записей.",
                    self.src
                        .attribute(a)
                        .map_or("", |r| r.get("ATTRIBUTE_NAME"))
                );
            } else if mapped >= 0 {
                self.dst.db.set_reference_caption(dest, mapped)?;
            }
        }
        Ok(())
    }

    fn fields(&mut self, q: Id) -> Result<()> {
        let dst_q = self.groups[&q];
        let title = self.src.qualifier(q).unwrap().id("ATTRIBUTE_FOR_NAME");
        let mut order = vec![];
        for attr in self.src.columns(q) {
            let a = attr.attr();
            let kind = self.src.kind(a);
            if kind == "Table" && self.plan.omit_tables {
                continue;
            }
            let name = attr.get("ATTRIBUTE_NAME");
            let mut existing = self
                .dst
                .db
                .columns(dst_q)
                .into_iter()
                .filter(|r| r.get("ATTRIBUTE_NAME") == name)
                .map(Row::attr);
            let by_name = existing.next();
            ensure!(
                existing.next().is_none(),
                "Несколько полей «{name}» в целевом классификаторе"
            );
            let Some(dest) = self
                .field(q, attr, by_name)
                .with_context(|| format!("Поле «{name}»"))?
            else {
                continue;
            };
            self.attrs.insert(a, dest);
            if !self.dst.db.columns(dst_q).iter().any(|r| r.attr() == dest) {
                ensure!(
                    !matches!(kind, "Table" | "ElementList"),
                    "Проверьте владельца «{name}»"
                );
                self.dst.db.attach_column(dst_q, dest)?;
            }
            if kind == "Table" {
                let src_table = self.src.table_group(a);
                let dst_table = self.dst.db.table_group(dest);
                ensure!(
                    src_table >= 0 && dst_table >= 0,
                    "Нет схемы таблицы «{name}»"
                );
                self.groups.insert(src_table, dst_table);
                if by_name.is_some() {
                    self.existing_groups.insert(src_table);
                }
            }
            if !order.contains(&dest) {
                order.push(dest);
            }
        }
        if !self.existing_groups.contains(&q) {
            if let Some(&mapped) = self.attrs.get(&title) {
                let r = self
                    .dst
                    .db
                    .edit("qualifiers")
                    .iter_mut()
                    .find(|r| r.qualifier() == dst_q)
                    .unwrap();
                let default = r.id("ATTRIBUTE_FOR_NAME");
                r.set("ATTRIBUTE_FOR_NAME", mapped);
                if default >= 0 && !order.contains(&default) && mapped != default {
                    self.dst.db.unlink_field_node(dst_q, default)?;
                    self.dst
                        .db
                        .edit("qualifiers_attributes")
                        .retain(|r| r.qualifier() != dst_q || r.attr() != default);
                }
            }
            for r in self.dst.db.columns(dst_q) {
                if !order.contains(&r.attr()) {
                    order.push(r.attr());
                }
            }
            if !order.is_empty() {
                self.dst.db.set_column_order(dst_q, &order)?;
            }
        }
        Ok(())
    }

    fn field(&mut self, q: Id, attr: &Row, by_name: Option<Id>) -> Result<Option<Id>> {
        let name = attr.get("ATTRIBUTE_NAME");
        let a = attr.attr();
        let kind = self.src.kind(a);
        // Reusing a name must not skip the module check. A chart ID only
        // identifies an object in its own project. Never silently omit the
        // link or bind to a different chart with the same numeric ID.
        if attr.get("ATTRIBUTE_TYPE_PLUGIN_NAME") == "Chart" {
            return self.chart_field(q, attr, by_name).map(Some);
        }
        let mut left = self.groups[&q];
        let mut target = -1;
        if kind == "ElementList" {
            let pair = self
                .src
                .rows("element_list_properties")
                .iter()
                .find(|r| r.attr() == a)
                .context("Отсутствуют параметры матрицы")?;
            let (Some(&l), Some(&r)) = (
                self.groups.get(&pair.id("QUALIFIER1")),
                self.groups.get(&pair.id("QUALIFIER2")),
            ) else {
                self.stats.external += 1;
                return Ok(None);
            };
            left = l;
            target = r;
        } else if kind == "OtherElement" {
            let rel = self
                .src
                .rows("other_element_properties")
                .iter()
                .find(|r| r.id("ATTRIBUTE") == a)
                .context("Нет параметров ссылки")?;
            let Some(&t) = self.groups.get(&rel.id("QUALIFIER")) else {
                self.stats.external += 1;
                return Ok(None);
            };
            target = t;
        }
        if let Some(&id) = self.attrs.get(&a) {
            ensure!(by_name.is_none_or(|d| d == id), "Конфликт общих атрибутов");
            return Ok(Some(id));
        }
        if let Some(id) = by_name {
            ensure!(
                kind == self.dst.db.kind(id),
                "В проекте уже есть поле с другим типом"
            );
            if kind == "Currency" {
                ensure!(
                    self.src.currency_code(a) == self.dst.db.currency_code(id),
                    "У поля «{name}» разные валюты. Отключите повторное использование записей."
                );
            }
            if kind == "ElementList" {
                ensure!(
                    self.dst
                        .db
                        .rows("element_list_properties")
                        .iter()
                        .any(|r| r.attr() == id
                            && r.id("QUALIFIER1") == left
                            && r.id("QUALIFIER2") == target),
                    "Матрица связана с другими классификаторами"
                );
            }
            if kind == "OtherElement" {
                ensure!(
                    self.dst
                        .db
                        .rows("other_element_properties")
                        .iter()
                        .any(|r| r.id("ATTRIBUTE") == id && r.id("QUALIFIER") == target),
                    "Ссылка ведёт в другой классификатор"
                );
            }
            return Ok(Some(id));
        }
        if kind == "DFDSName" && attr.get("ATTRIBUTE_TYPE_PLUGIN_NAME") == "IDEF0" {
            let id = self.dst.db.dfds_attribute(name);
            self.dst.db.associate(left, id, false);
            return Ok(Some(id));
        }
        ensure!(
            attr.get("ATTRIBUTE_TYPE_PLUGIN_NAME") == "Core",
            "Нужен модуль {}",
            attr.get("ATTRIBUTE_TYPE_PLUGIN_NAME")
        );
        let dest = if kind == "Table" {
            self.dst.table_shell(left, name)?
        } else {
            self.dst.add_column(left, name, kind, target)?
        };
        if kind == "Currency" {
            // New fields default to RUB, but an older source can be unitless.
            if let Some(code) = self.src.currency_code(a) {
                self.dst.db.upsert(
                    "currency_properties",
                    &["ATTRIBUTE"],
                    row! {"ATTRIBUTE":dest,"CODE":code},
                );
            } else {
                self.dst
                    .db
                    .edit("currency_properties")
                    .retain(|r| r.id("ATTRIBUTE") != dest);
            }
        }
        if kind == "Variant" {
            let mut options = self
                .src
                .rows("variant_properties")
                .iter()
                .filter(|r| r.id("ATTRIBUTE") == a)
                .collect::<Vec<_>>();
            options.sort_by_key(|r| r.id("POSITION"));
            for r in options {
                let id = self.dst.db.next("variant_properties", "VARIANT_ID");
                self.dst.db.push("variant_properties",row!{"ATTRIBUTE":dest,"VARIANT_ID":id,"VALUE":r.get("VALUE"),"POSITION":r.id("POSITION")});
            }
        }
        Ok(Some(dest))
    }

    pub(super) fn catalog_elements(&mut self) -> Result<()> {
        for (&q, &newq) in &self.groups {
            if !self
                .src
                .qualifier(q)
                .is_some_and(|r| !r.flag("QUALIFIER_SYSTEM"))
                || self.dst.models.iter().any(|m| m.qualifier == newq)
            {
                continue;
            }
            let mut last = BTreeMap::new();
            let mut by_parent = BTreeMap::<(Id, String), Vec<Id>>::new();
            if self.existing_groups.contains(&q) {
                for r in self.dst.db.items(newq) {
                    by_parent
                        .entry((
                            self.dst.db.parent(r.element()),
                            r.get("ELEMENT_NAME").to_string(),
                        ))
                        .or_default()
                        .push(r.element());
                }
            }
            let mut used = BTreeSet::new();
            for (id, _) in self.src.item_tree(q) {
                if !self.plan.rows.contains(&id) {
                    continue;
                }
                let name = self.src.label(id);
                let old_parent = self.src.parent(id);
                let parent = if old_parent >= 0
                    && self
                        .src
                        .element(old_parent)
                        .is_some_and(|r| r.qualifier() == q)
                {
                    *self
                        .ids
                        .get(&old_parent)
                        .context("Нарушена иерархия классификатора")?
                } else {
                    -1
                };
                if let Some(matches) = by_parent.get(&(parent, name.to_owned())) {
                    ensure!(
                        matches.len() == 1 && used.insert(matches[0]),
                        "Неоднозначный элемент «{name}». Отключите объединение классификаторов"
                    );
                    self.ids.insert(id, matches[0]);
                    self.existing.insert(id);
                    self.stats.reused += 1;
                    continue;
                }
                let dest = self.dst.allocate();
                let prev = last.entry(parent).or_insert_with(|| {
                    self.dst
                        .db
                        .children(newq, parent)
                        .last()
                        .copied()
                        .unwrap_or(-1)
                });
                self.dst.db.put_element(dest, newq, name, parent, *prev);
                *prev = dest;
                self.ids.insert(id, dest);
                self.stats.items += 1;
            }
        }
        Ok(())
    }

    pub(super) fn nested(&mut self) -> Result<()> {
        // Ramus reads table rows in storage order. The keys of plan.nested
        // sort by ID and can differ from this order after an import.
        if self.plan.nested.is_empty() {
            return Ok(());
        }
        let marker = self.dst.db.attr("TableElementIdAttribute");
        let mut pending = self.plan.nested.clone();
        for element in self.src.rows("elements").iter().filter(|r| r.live()) {
            let row = element.element();
            let Some((parent, attr)) = pending.remove(&row) else {
                continue;
            };
            if self.existing.contains(&parent) {
                continue;
            }
            let Some(&parent) = self.ids.get(&parent) else {
                continue;
            };
            let &a = self.attrs.get(&attr).context("Нет атрибута таблицы")?;
            let q = self.dst.db.table_group(a);
            ensure!(q >= 0, "Не найден классификатор таблицы");
            let id = self.dst.allocate();
            self.dst.db.put_element(id, q, self.src.label(row), -1, -1);
            self.dst
                .db
                .put_value("longs", id, marker, row! {"VALUE":parent});
            self.ids.insert(row, id);
        }
        ensure!(
            pending.is_empty(),
            "Не все выбранные строки таблицы присутствуют в источнике"
        );
        Ok(())
    }
}
