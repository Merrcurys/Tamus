//! Copy only charts directly referenced by fields of separate classifiers.
//! Reserve independent IDs before resolving references. Never expand the
//! user's selection to make a chart work.
use super::*;
use crate::{catalog::check_branch, chart::Source};

impl Copy<'_> {
    fn reserve_chart(&mut self, old: Id) -> Result<Id> {
        let charts = self.charts.as_mut().context("Не выбран перенос графиков")?;
        if let Some(&id) = charts.get(&old) {
            return Ok(id);
        }
        self.src.check_chart_ref(old)?;
        let item = self.src.element(old).context("График удалён")?;
        check_branch(item, "elements")?;
        let title = self.src.chart_name(old).trim();
        ensure!(!title.is_empty(), "Нет названия графика #{old}");
        let used = self.dst.db.charts();
        let name = unique(title, |s| used.iter().any(|e| e.name == s));
        let id = self.dst.chart_shell(&name)?;
        charts.insert(old, id);
        Ok(id)
    }

    pub(super) fn chart_field(&mut self, q: Id, field: &Row, by_name: Option<Id>) -> Result<Id> {
        ensure!(
            self.charts.is_some(),
            "Включите «Графики полей» для переноса этого графика или выберите «Сохранить как»."
        );
        check_branch(field, "attributes")?;
        let attr = field.attr();
        if let Some(&id) = self.attrs.get(&attr) {
            ensure!(
                by_name.is_none_or(|a| a == id),
                "Конфликт общих полей графиков"
            );
            return Ok(id);
        }
        ensure!(
            by_name.is_none(),
            "В новом классификаторе уже есть поле с таким именем"
        );
        let src = self.src;
        let kind = src.kind(attr);
        let target = match kind {
            "Link" => -1,
            "TableChart" => {
                let rows = src.rows("table_charts");
                let mut settings = rows.iter().filter(|r| r.attr() == attr);
                let setting = settings.next().context("Не задан график таблицы")?;
                check_branch(setting, "table_charts")?;
                ensure!(
                    settings.next().is_none(),
                    "У поля несколько графиков таблицы"
                );
                self.reserve_chart(setting.id("OTHER_ELEMENT_ID"))?
            }
            _ => anyhow::bail!("Неизвестный тип графика «{kind}»"),
        };
        let name = field.get("ATTRIBUTE_NAME");
        self.dst.add_column(self.groups[&q], name, kind, target)
    }

    pub(super) fn chart_values(
        &mut self,
        batch: &CatalogBatch,
        roots: &BTreeSet<Id>,
    ) -> Result<Vec<ChartChoice>> {
        if self.charts.is_none() {
            return Ok(Vec::new());
        }
        let mut seen = BTreeSet::new();
        let src = self.src;
        for r in src.rows("chart_links") {
            let item = r.element();
            if !self.plan.rows.contains(&item) {
                continue;
            }
            let attr = self.chart_attr(r.attr())?;
            check_branch(r, "chart_links")?;
            ensure!(
                seen.insert((item, attr)),
                "У записи #{item} несколько ссылок в одном поле"
            );
            let id = self.chart_item(item, roots)?;
            let row = self.dst.db.element(id).context("Нет записи графика")?;
            let fields = self.dst.db.columns(row.qualifier());
            ensure!(
                fields.iter().any(|f| f.attr() == attr),
                "Поле графика отсутствует у записи #{item}"
            );
            let target = self.reserve_chart(r.id("OTHER_ELEMENT_ID"))?;
            let db = &mut self.dst.db;
            db.write_chart_link(id, attr, &format!("#{target}"))?;
        }
        let charts = self.charts.take().unwrap_or_default();
        let mut choices = Vec::with_capacity(charts.len());
        for (old, new) in charts {
            let name = self.dst.db.chart_name(new).to_owned();
            self.copy_chart(old, new, &name, batch, roots)
                .with_context(|| format!("График «{name}»"))?;
            choices.push(ChartChoice {
                source: old,
                destination: new,
                original: self.src.chart_name(old).to_owned(),
                name,
            });
        }
        Ok(choices)
    }

    fn copy_chart(
        &mut self,
        old: Id,
        new: Id,
        name: &str,
        batch: &CatalogBatch,
        roots: &BTreeSet<Id>,
    ) -> Result<()> {
        let mut chart = self.src.chart_for_transfer(old)?;
        let expected = chart.data(self.src)?;
        for source in &mut chart.sources {
            self.chart_source(source, batch, roots)?;
        }
        chart.key = self.chart_attr(chart.key)?;
        for value in &mut chart.values {
            *value = self.chart_attr(*value)?;
        }
        self.dst.update_chart(new, name, &chart)?;
        let saved = self.dst.db.chart(new)?;
        ensure!(saved == chart, "Изменились настройки графика");
        ensure!(
            saved.data(&self.dst.db)? == expected,
            "После переноса изменились данные графика"
        );
        Ok(())
    }

    fn chart_item(&self, id: Id, roots: &BTreeSet<Id>) -> Result<Id> {
        let owner = self.plan.nested.get(&id).map_or(id, |p| p.0);
        if !roots.contains(&owner) {
            // The plan keeps only selected rows. Look up an omitted row's
            // parent in the original database solely to describe the error.
            // Never use this fallback to add records or allow a transfer.
            let marker = self.src.attr("TableElementIdAttribute");
            let parent = self.src.value("longs", owner, marker);
            let missing = parent.map_or(owner, |row| row.id("VALUE"));
            let label = self.src.label(missing).trim();
            if label.is_empty() {
                anyhow::bail!("Отметьте запись #{missing} с данными графика");
            }
            anyhow::bail!("Отметьте запись «{label}» (#{missing}) с данными графика");
        }
        self.ids
            .get(&id)
            .copied()
            .with_context(|| format!("Не перенесена запись графика #{id}"))
    }

    fn chart_attr(&self, attr: Id) -> Result<Id> {
        self.attrs
            .get(&attr)
            .copied()
            .with_context(|| format!("Не перенесено поле графика #{attr}"))
    }

    fn chart_source(
        &self,
        s: &mut Source,
        batch: &CatalogBatch,
        roots: &BTreeSet<Id>,
    ) -> Result<()> {
        let q = s.qualifier;
        let group = self.src.qualifier(q).context("Нет источника графика")?;
        let title = group.get("QUALIFIER_NAME");
        let message = format!("Выберите источник «{title}» и включите его таблицы");
        let mapped = self.groups.get(&q).copied().context(message)?;
        let original = s.items(self.src)?;
        if group.flag("QUALIFIER_SYSTEM") {
            self.table_source(s, title, mapped, roots)?;
        } else {
            ensure!(
                batch.selected.contains_key(&q),
                "Отметьте источник графика «{title}»"
            );
            ensure!(
                !s.all || batch.selected[&q].is_none(),
                "Выберите классификатор «{title}» целиком"
            );
            let scalar = ["Text", "Long", "Double", "Boolean", "Date", "Currency"];
            for (a, _) in &mut s.filters {
                let kind = self.src.kind(*a);
                ensure!(
                    scalar.contains(&kind),
                    "Неподдерживаемый тип фильтра графика в поле #{a}"
                );
                *a = self.chart_attr(*a)?;
            }
        }
        let expected = original
            .into_iter()
            .map(|id| self.chart_item(id, roots))
            .collect::<Result<Vec<_>>>()?;
        for item in &mut s.elements {
            let row = self.src.element(*item).context("Запись графика удалена")?;
            ensure!(
                row.live() && row.qualifier() == q,
                "Запись #{item} не относится к источнику «{title}»"
            );
            *item = self.chart_item(*item, roots)?;
        }
        for attr in &mut s.attributes {
            *attr = self.chart_attr(*attr)?;
        }
        s.qualifier = mapped;
        ensure!(
            s.items(&self.dst.db)? == expected,
            "Изменился состав или порядок записей источника «{title}»"
        );
        Ok(())
    }

    fn table_source(
        &self,
        s: &mut Source,
        title: &str,
        mapped: Id,
        roots: &BTreeSet<Id>,
    ) -> Result<()> {
        let table = title
            .strip_prefix("TableQualifier_")
            .and_then(|v| v.parse::<Id>().ok())
            .context("Для графика требуется пользовательская таблица")?;
        let new = self.chart_attr(table)?;
        ensure!(
            self.src.table_group(table) == s.qualifier && self.dst.db.table_group(new) == mapped,
            "Не удалось сопоставить таблицу графика"
        );
        if !s.all && s.filters.is_empty() {
            return Ok(());
        }
        let [(a, value)] = s.filters.as_mut_slice() else {
            anyhow::bail!("Укажите одного владельца таблицы графика");
        };
        let marker = self.src.attr("TableElementIdAttribute");
        ensure!(
            *a == marker && marker >= 0,
            "Неизвестный фильтр таблицы графика"
        );
        let owner = value
            .parse::<Id>()
            .context("Проверьте владельца таблицы графика")?;
        let parent = self.src.element(owner).context("Владелец таблицы удалён")?;
        let fields = self.src.columns(parent.qualifier());
        ensure!(
            fields.iter().any(|x| x.attr() == table),
            "У записи #{owner} нет исходной таблицы графика"
        );
        *a = self.dst.db.attr("TableElementIdAttribute");
        *value = self.chart_item(owner, roots)?.to_string();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{Chart, Kind};

    #[test]
    fn copied_charts_reject_unmapped_xml_extensions_without_changing_either_file() {
        let mut p = Project::empty();
        let q = p.add_catalog("Этапы").unwrap();
        let row = p.add_item(q, -1, "Начало").unwrap();
        let key = p.db.qualifier(q).unwrap().id("ATTRIBUTE_FOR_NAME");
        let value = p.add_column(q, "Размер", "Long", -1).unwrap();
        p.set_user_cell(row, value, "25").unwrap();
        let src = Source::new(&p.db, q).unwrap();
        let chart = Chart::new(Kind::Bar, src, key, vec![value]);
        let id = p.add_chart("Этап", &chart).unwrap();
        let link = p.add_column(q, "Схема", "Link", -1).unwrap();
        p.set_user_cell(row, link, &format!("#{id}")).unwrap();
        let path = p.db.chart_path(id);
        let xml = String::from_utf8(chart.xml().unwrap()).unwrap();
        let batch = CatalogBatch {
            charts: true,
            selected: [(q, None)].into(),
            ..Default::default()
        };
        let mut target = Project::demo();
        let before = target.rsf().unwrap();
        for changed in [
            xml.replace("<elements>", r#"<elements plugin="7">"#),
            xml.replace("<elements>", r#"<elements xmlns="urn:external">"#),
            xml.replace("bar-orientation-vertical", "plugin-layout"),
            xml.replace("bar-attribute-value-0", "bar-attribute-value-note"),
            xml.replace("bar-attribute-value-0", "bar-attribute-value-1"),
            xml.replace(
                "</preferences>",
                r#"<property key="owner" value="8"/></preferences>"#,
            ),
        ] {
            assert_ne!(changed, xml);
            p.db.put_file(&path, changed.into_bytes()).unwrap();
            assert!(p.db.chart(id).is_ok());
            let original = p.rsf().unwrap();
            let error = target.import_catalogs(&p, &batch).unwrap_err();
            assert!(format!("{error:#}").contains("График «Этап»"));
            assert_eq!(p.rsf().unwrap(), original);
            assert_eq!(target.rsf().unwrap(), before);
        }
    }

    #[test]
    fn omitted_static_table_rows_report_the_owner_without_importing_it() {
        let mut p = Project::empty();
        let q = p.add_catalog("Рейсы").unwrap();
        let a = p.add_column(q, "Остановки", "Table", -1).unwrap();
        let group = p.db.table_group(a);
        let key = p.add_column(group, "Пункт", "Text", -1).unwrap();
        let value = p.add_column(group, "Время", "Long", -1).unwrap();
        let owner = p.add_item(q, -1, "Утренний").unwrap();
        let other = p.add_item(q, -1, "Вечерний").unwrap();
        let row = p.add_table_row(owner, a).unwrap();
        p.db.set_cell(row, key, "Омск").unwrap();
        p.db.set_cell(row, value, "25").unwrap();
        let mut src = Source::table(&p.db, owner, a).unwrap();
        src.all = false;
        src.filters.clear();
        src.elements = vec![row];
        let chart = Chart::new(Kind::Bar, src, key, vec![value]);
        let id = p.add_chart("В пути", &chart).unwrap();
        let link = p.add_column(q, "Схема", "Link", -1).unwrap();
        p.set_user_cell(other, link, &format!("#{id}")).unwrap();
        let mut batch = CatalogBatch {
            charts: true,
            selected: [(q, Some([other].into()))].into(),
            ..Default::default()
        };
        let mut dst = Project::empty();
        let before = dst.rsf().unwrap();
        let original = p.rsf().unwrap();
        let error = dst.import_catalogs(&p, &batch).unwrap_err();
        let expected = format!("«Утренний» (#{owner})");
        assert!(format!("{error:#}").contains(&expected), "{error:#}");
        assert_eq!(dst.rsf().unwrap(), before);
        batch.selected.insert(q, Some([owner, other].into()));
        let copied = dst.import_catalogs(&p, &batch).unwrap();
        assert_eq!((copied.rows, copied.charts.len()), (1, 1));
        let new = copied.charts[0].destination;
        let saved = dst.db.chart(new).unwrap();
        assert_eq!(saved.data(&dst.db).unwrap(), chart.data(&p.db).unwrap());
        assert_eq!(p.rsf().unwrap(), original);
    }

    #[test]
    fn nested_record_order_follows_the_source_file_instead_of_numeric_ids() {
        let mut p = Project::empty();
        let q = p.add_catalog("Рейсы").unwrap();
        let a = p.add_column(q, "Остановки", "Table", -1).unwrap();
        let group = p.db.table_group(a);
        let key = p.add_column(group, "Пункт", "Text", -1).unwrap();
        let value = p.add_column(group, "Время", "Long", -1).unwrap();
        let owner = p.add_item(q, -1, "Маршрут").unwrap();
        let mut ids = vec![];
        for (city, hours) in [("Омск", "3"), ("Тула", "8")] {
            let row = p.add_table_row(owner, a).unwrap();
            p.db.set_cell(row, key, city).unwrap();
            p.db.set_cell(row, value, hours).unwrap();
            ids.push(row);
        }
        let src = Source::table(&p.db, owner, a).unwrap();
        let chart = Chart::new(Kind::Bar, src, key, vec![value]);
        let id = p.add_chart("Часы", &chart).unwrap();
        p.add_column(q, "Путь", "TableChart", id).unwrap();
        let rows = p.db.rows("elements");
        let i = rows.iter().position(|r| r.element() == ids[0]).unwrap();
        let j = rows.iter().position(|r| r.element() == ids[1]).unwrap();
        p.db.edit("elements").swap(i, j);
        let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        assert_eq!(p.db.table_rows(owner, a), [ids[1], ids[0]]);
        let batch = CatalogBatch {
            charts: true,
            selected: [(q, None)].into(),
            ..Default::default()
        };
        let (part, summary) = p.copy_catalogs(&batch).unwrap();
        assert_eq!((summary.rows, summary.charts.len()), (2, 1));
        let copy = Project::from_rsf(&part.rsf().unwrap()).unwrap();
        let db = &copy.db;
        let saved = db.chart(db.chart_id("Часы").unwrap()).unwrap();
        let data = saved.data(db).unwrap();
        assert_eq!(data.categories, ["Тула", "Омск"]);
        assert_eq!(data.values, [vec![Some(8.0)], vec![Some(3.0)]]);
    }
}
