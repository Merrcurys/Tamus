//! Convert the old English stream connector in standard XML reports.
//! Ramus print.properties uses Qualifiers = Catalogs. Only change the
//! literal token identified by both the form parser and the data schema.
use super::{
    Id, LinkReview, LinkState, Project, Properties, Result, Section, Template, TemplateLink,
    links::editable, query, route::Schema,
};
use anyhow::ensure;

fn rewrite(props: &mut Properties, key: &str, schema: &Schema<'_>) -> Result<usize> {
    let source = props.get(key);
    if !source.contains("Qualifiers") {
        return Ok(0);
    }
    let text = key == "Text";
    let paths = if text {
        query::fields(source)?
    } else {
        std::iter::once(0..source.len()).collect()
    };
    let mut edits = Vec::new();
    for span in paths {
        let path = &source[span.clone()];
        if !path.contains("Qualifiers") {
            continue;
        }
        let mut offsets = Vec::new();
        let mut names = query::visit_words(path, |r| offsets.push(r))?;
        if text {
            // The final word in a placeholder names a field.
            names.pop();
        }
        for i in schema.catalog_steps(&names)? {
            let raw = &path[offsets[i].clone()];
            ensure!(raw.trim() == "Qualifiers", "Нестандартное написание связи");
            let from = span.start + offsets[i].start + raw.len() - raw.trim_start().len();
            edits.push(from..from + "Qualifiers".len());
        }
    }
    if edits.is_empty() {
        return Ok(0);
    }
    let mut pos = 0;
    let mut value = String::with_capacity(source.len());
    for r in &edits {
        value.push_str(&source[pos..r.start]);
        value.push_str("Catalogs");
        pos = r.end;
    }
    value.push_str(&source[pos..]);
    props.set(key, value);
    Ok(edits.len())
}

fn catalog_steps(template: &mut Template, schema: &Schema<'_>) -> Result<usize> {
    let mut count = 0;
    for section in &mut template.sections {
        match section {
            Section::Label(properties) => count += rewrite(properties, "Text", schema)?,
            Section::Table { props, columns } => {
                count += rewrite(props, "Quary", schema)?;
                for col in columns {
                    count += rewrite(&mut col.title, "Text", schema)?;
                    count += rewrite(&mut col.body, "Text", schema)?;
                }
            }
        }
    }
    Ok(count)
}

impl Project {
    fn visit_xml_catalogs(
        &self,
        mut visit: impl FnMut(Id, Option<(Template, usize)>) -> Result<()>,
    ) -> Result<()> {
        let schema = self.report_schema();
        for row in self.db.reports().into_iter().filter(|r| r.kind == "XML") {
            let Ok(bytes) = self.db.report_xml(row.id) else {
                continue;
            };
            if !bytes
                .windows(b"Qualifiers".len())
                .any(|s| s == b"Qualifiers")
            {
                continue;
            }
            // Never partially rewrite a template whose paths cannot be verified.
            let plan = Template::parse(bytes).and_then(|mut form| {
                let count = catalog_steps(&mut form, &schema)?;
                Ok((form, count))
            });
            match plan {
                Ok((_, 0)) => {}
                Ok(change) => visit(row.id, Some(change))?,
                Err(_) => visit(row.id, None)?,
            }
        }
        Ok(())
    }

    /// Check JSSP links and XML paths without evaluating any report.
    pub fn review_report_links(&self) -> Result<LinkReview> {
        let mut review = self.db.review_report_links()?;
        self.visit_xml_catalogs(|caller, plan| {
            let (state, count) = if let Some((_, count)) = plan {
                (LinkState::XmlCatalogs, count)
            } else {
                (LinkState::XmlManual, 1)
            };
            review.push(TemplateLink {
                caller,
                selector: String::new(),
                state,
                target: None,
                count,
            });
            Ok(())
        })?;
        Ok(review)
    }

    /// Explicit XML-only edit. Keep the source, JSSP calls and unverified
    /// templates intact if one of the checked streams cannot be updated.
    pub fn use_xml_catalogs(&mut self) -> Result<usize> {
        let mut next = self.db.clone();
        let mut total = 0;
        self.visit_xml_catalogs(|id, plan| {
            if let Some((template, count)) = plan {
                editable(&self.db, id, &self.db.report_path(id))?;
                next.update_report_bindings(id, &template)?;
                total += count;
            }
            Ok(())
        })?;
        self.db = next;
        Ok(total)
    }
}
