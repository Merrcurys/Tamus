use super::*;
use crate::{chart::Entry, tabular::Grid};

fn grid(out: &mut String, data: &Grid) -> Result<()> {
    out.push_str("<div class=\"scroll\"><table><thead><tr>");
    for col in &data.headers {
        write!(out, "<th>{}</th>", escape(col))?;
    }
    out.push_str("</tr></thead><tbody>");
    for row in &data.rows {
        out.push_str("<tr>");
        for value in row {
            write!(out, "<td>{}</td>", escape(value))?;
        }
        out.push_str("</tr>");
        budget(out.len())?;
    }
    out.push_str("</tbody></table></div>");
    Ok(())
}

impl Viewer<'_> {
    fn chart(&self, out: &mut String, c: &Entry, entries: &[Entry]) -> Result<()> {
        let svg = self.db.chart_svg(c.id)?;
        diagrams::zoom(out, &format!("plot-{}", c.id), &svg)?;
        if c.set {
            out.push_str("<div class=\"line-links\">");
            for placement in self.db.placements(c.id)? {
                if let Some(item) = entries.iter().find(|r| r.id == placement.chart) {
                    out.push_str(&link(&format!("chart-{}", item.id), &item.name));
                }
            }
            out.push_str("</div>");
        } else {
            let chart = self.db.chart(c.id)?;
            out.push_str("<div class=\"line-links\">");
            for src in &chart.sources {
                if self
                    .db
                    .qualifier(src.qualifier)
                    .is_some_and(|q| !q.flag("QUALIFIER_SYSTEM"))
                {
                    out.push_str(&self.group(src.qualifier));
                } else {
                    for (attr, f) in &src.filters {
                        if *attr == self.db.attr("TableElementIdAttribute")
                            && let Ok(parent) = f.parse()
                        {
                            out.push_str(&self.item(parent));
                        }
                    }
                }
            }
            out.push_str("</div><h2>Данные</h2>");
            grid(out, &chart.data(self.db)?.grid(&c.name))?;
        }
        Ok(())
    }

    pub(super) fn results(&self, b: &mut Book) -> Result<()> {
        let reports = self.db.reports();
        if !reports.is_empty() {
            b.section("Отчёты");
        }
        for report in reports {
            let id = report.id;
            let target = format!("report-{id}");
            b.entry(&target, &report.name, report.depth, &report.kind);
            b.begin(&target, "Отчёт", &report.name, "")?;
            let result = if matches!(report.kind.as_str(), "JSSP" | "DOC_BOOK") {
                self.p.generate_report(id, &[])
            } else {
                self.db.report_template(id).and_then(|t| {
                    let doc = self.p.generate(&report.name, &t, &[])?;
                    if let Some(q) = t.qualifier().filter(|&q| {
                        self.db
                            .qualifier(q)
                            .is_some_and(|r| !r.flag("QUALIFIER_SYSTEM"))
                    }) {
                        write!(b.html, "<div class=\"line-links\">{}</div>", self.group(q))?;
                    }
                    Ok(doc)
                })
            };
            match result {
                Ok(doc) if doc.blocks.is_empty() => b.html.push_str("<p>В отчёте нет данных.</p>"),
                Ok(doc) => {
                    b.html.push_str("<div class=\"report\">");
                    doc.write_html(&mut b.html);
                    b.html.push_str("</div>");
                }
                Err(error) => write!(
                    b.html,
                    "<p class=\"alert\">Отчёт недоступен. {}</p>",
                    escape(&format!("{error:#}"))
                )?,
            }
            b.end()?;
        }
        let charts = self.db.charts();
        if !charts.is_empty() {
            b.section("Графики");
        }
        for c in &charts {
            let target = format!("chart-{}", c.id);
            let kind = if c.set {
                "Набор графиков"
            } else {
                "График"
            };
            b.entry(&target, &c.name, c.depth, kind);
            b.begin(&target, kind, &c.name, "")?;
            let mut view = String::new();
            if let Err(e) = self.chart(&mut view, c, &charts) {
                write!(
                    b.html,
                    "<p class=\"alert\">График недоступен. {}</p>",
                    escape(&format!("{e:#}"))
                )?;
            } else {
                budget(b.html.len() + view.len())?;
                b.html.push_str(&view);
            }
            b.end()?;
        }
        Ok(())
    }
}
