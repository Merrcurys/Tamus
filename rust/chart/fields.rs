//! Two different Ramus fields refer to *single* charts. Link belongs to a
//! record. TableChart is a shared column setting whose table filter follows
//! the record being viewed, without editing the saved chart source.
use super::{CHARTS, Chart, Data, Database, Id, draw};
use crate::{Row, catalog::check_branch};
use anyhow::{Context, Result, ensure};

impl Database {
    fn chart_field(&self, attr: Id) -> Option<&str> {
        let row = self.attribute(attr)?;
        (row.get("ATTRIBUTE_TYPE_PLUGIN_NAME") == "Chart").then(|| row.get("ATTRIBUTE_TYPE_NAME"))
    }

    pub(crate) fn check_chart_ref(&self, chart: Id) -> Result<()> {
        self.check_chart_kind(chart, CHARTS)
            .context("Выберите отдельный график в проекте")
    }

    /// The table property has no ELEMENT_ID. Never write a fake row for it.
    pub fn table_chart_id(&self, attr: Id) -> Option<Id> {
        (self.chart_field(attr) == Some("TableChart")).then_some(())?;
        self.rows("table_charts")
            .iter()
            .find(|r| r.attr() == attr && r.live())
            .map(|r| r.id("OTHER_ELEMENT_ID"))
    }

    pub fn cell_chart_id(&self, item: Id, attr: Id) -> Option<Id> {
        match self.chart_field(attr)? {
            "Link" => self
                .value("chart_links", item, attr)
                .map(|r| r.id("OTHER_ELEMENT_ID")),
            "TableChart" => self.table_chart_id(attr),
            _ => None,
        }
    }

    pub(crate) fn chart_caption(&self, item: Id, attr: Id) -> String {
        let Some(id) = self.cell_chart_id(item, attr) else {
            return String::new();
        };
        if self.check_chart_ref(id).is_err() {
            return format!("Нет графика #{id}");
        }
        self.chart_name(id).to_owned()
    }

    fn sole_chart_value<'a>(mut rows: impl Iterator<Item = &'a Row>, table: &str) -> Result<()> {
        if let Some(first) = rows.next() {
            ensure!(
                rows.next().is_none(),
                "Здесь несколько ссылок на графики. Проверьте копию в Ramus."
            );
            check_branch(first, table)?;
        }
        Ok(())
    }

    /// A Link can also be pasted by unique name or by #id. The caller has
    /// already checked that this column is attached to the record.
    pub(crate) fn write_chart_link(&mut self, item: Id, attr: Id, text: &str) -> Result<()> {
        ensure!(
            self.chart_field(attr) == Some("Link"),
            "Неизвестный тип ссылки"
        );
        Self::sole_chart_value(
            self.rows("chart_links")
                .iter()
                .filter(|r| r.element() == item && r.attr() == attr),
            "chart_links",
        )?;
        if text.trim().is_empty() {
            self.edit("chart_links")
                .retain(|r| r.element() != item || r.attr() != attr);
        } else {
            let target = self.chart_id(text.trim())?;
            self.check_chart_ref(target)?;
            self.put_value("chart_links", item, attr, row! {"OTHER_ELEMENT_ID":target});
        }
        Ok(())
    }

    /// Rebinding is deliberately separate from editing a record.
    pub fn set_table_chart(&mut self, attr: Id, chart: Id) -> Result<()> {
        ensure!(
            self.chart_field(attr) == Some("TableChart"),
            "Выберите поле с графиком таблицы"
        );
        self.check_chart_ref(chart)?;
        check_branch(self.attribute(attr).context("Поле удалено")?, "attributes")?;
        Self::sole_chart_value(
            self.rows("table_charts")
                .iter()
                .filter(|r| r.attr() == attr),
            "table_charts",
        )?;
        self.upsert(
            "table_charts",
            &["ATTRIBUTE_ID"],
            row! {"ATTRIBUTE_ID":attr,"OTHER_ELEMENT_ID":chart},
        );
        Ok(())
    }

    pub(crate) fn ensure_chart_unused(&self, id: Id) -> Result<()> {
        for table in ["chart_links", "table_charts"] {
            if let Some(row) = self
                .rows(table)
                .iter()
                .find(|r| r.id("OTHER_ELEMENT_ID") == id)
            {
                let name = self
                    .attribute(row.attr())
                    .map_or("", |r| r.get("ATTRIBUTE_NAME"));
                let field = row.attr();
                if table == "chart_links" {
                    let owner = row.element();
                    let title = self.label(owner);
                    anyhow::bail!(
                        "График указан в поле «{name}» (#{field}) записи «{title}» (#{owner}). Сначала снимите ссылку."
                    );
                }
                anyhow::bail!(
                    "В поле «{name}» (#{field}) используется этот график. Сначала выберите другой график в настройках поля."
                );
            }
        }
        Ok(())
    }

    /// Bind an unmodified template for one preview only. Explicit selections
    /// stay fixed, as in TableChartAttributePlugin.getElements in Ramus.
    pub fn record_chart(&self, item: Id, chart: Id) -> Result<Chart> {
        let q = self.element(item).context("Запись удалена")?.qualifier();
        let mut c = self.chart(chart)?;
        for src in &mut c.sources {
            if !src.all {
                continue;
            }
            let Some(table) = self
                .qualifier(src.qualifier)
                .and_then(|r| r.get("QUALIFIER_NAME").strip_prefix("TableQualifier_"))
                .and_then(|s| s.parse::<Id>().ok())
            else {
                continue;
            };
            ensure!(
                self.kind(table) == "Table"
                    && self.table_group(table) == src.qualifier
                    && self.columns(q).iter().any(|r| r.attr() == table),
                "В этой записи нет исходной таблицы графика"
            );
            let [(a, value)] = src.filters.as_mut_slice() else {
                anyhow::bail!("Нужен один фильтр по владельцу строк таблицы");
            };
            ensure!(
                *a >= 0 && *a == self.attr("TableElementIdAttribute"),
                "Проверьте фильтр строк таблицы графика"
            );
            *value = item.to_string();
        }
        Ok(c)
    }

    pub fn cell_chart(&self, item: Id, attr: Id) -> Result<(Chart, Data)> {
        let group = self.element(item).context("Запись удалена")?.qualifier();
        ensure!(
            self.columns(group).iter().any(|r| r.attr() == attr),
            "Поля нет в записи"
        );
        let chart = self.cell_chart_id(item, attr).context("График не выбран")?;
        let source = if self.chart_field(attr) == Some("TableChart") {
            self.record_chart(item, chart)?
        } else {
            self.chart(chart)?
        };
        let data = source.data(self)?;
        Ok((source, data))
    }

    pub fn cell_chart_svg(&self, item: Id, attr: Id) -> Result<String> {
        let (source, data) = self.cell_chart(item, attr)?;
        draw::svg(&self.chart_caption(item, attr), &source, &data)
    }
}
