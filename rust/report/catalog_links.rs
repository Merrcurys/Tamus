//! Convert the old English stream connector in standard XML reports.
//! Ramus print.properties uses Qualifiers = Catalogs. Only change the
//! literal token identified by both the form parser and the data schema.
use super::{
    Id, LinkReview, LinkState, Project, Properties, Result, Section, Template, TemplateLink,
    links::editable, query, route::Schema,
};
use anyhow::ensure;
use std::collections::BTreeSet;

enum XmlPlan {
    Replace(Template, usize),
    Manual,
    Missing,
}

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
    fn visit_xml_catalogs(&self, mut visit: impl FnMut(Id, XmlPlan) -> Result<()>) -> Result<()> {
        let schema = self.report_schema();
        let mut registered = None;
        for row in self.db.reports().into_iter().filter(|r| r.kind == "XML") {
            let Ok(bytes) = self.db.report_xml(row.id) else {
                // Empty folders can have the implicit XML type. Only warn
                // when the RSF actually promises a version 1 template.
                let paths = registered.get_or_insert_with(|| {
                    self.db
                        .rows("streams")
                        .iter()
                        .map(|r| r.get("STREAM_ID").trim_start_matches('/'))
                        .collect::<BTreeSet<_>>()
                });
                if paths.contains(self.db.report_path(row.id).as_str()) {
                    visit(row.id, XmlPlan::Missing)?;
                }
                continue;
            };
            // XML character references, CDATA and comments can split a
            // connector. Check decoded property values, not the raw bytes.
            // Never partially rewrite a template whose paths cannot be verified.
            let plan = Template::parse(bytes).and_then(|mut form| {
                let count = catalog_steps(&mut form, &schema)?;
                Ok((form, count))
            });
            match plan {
                Ok((_, 0)) => {}
                Ok((form, count)) => visit(row.id, XmlPlan::Replace(form, count))?,
                Err(_) => visit(row.id, XmlPlan::Manual)?,
            }
        }
        Ok(())
    }

    /// Check JSSP links and XML paths without evaluating any report.
    pub fn review_report_links(&self) -> Result<LinkReview> {
        let mut review = self.db.review_report_links()?;
        self.visit_xml_catalogs(|caller, plan| {
            let (state, count) = match plan {
                XmlPlan::Replace(_, count) => (LinkState::XmlCatalogs, count),
                XmlPlan::Manual => (LinkState::XmlManual, 1),
                XmlPlan::Missing => (LinkState::XmlMissing, 1),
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
            if let XmlPlan::Replace(template, count) = plan {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::Section;

    fn report(p: &mut Project, name: &str) -> Id {
        let mut template = Template::new(p.models[0].qualifier, "");
        template
            .sections
            .push(Section::label("[Streams.Qualifiers.Name]"));
        template.sections.push(Section::label("Qualifiers"));
        p.add_report(-1, name, &template).unwrap()
    }

    #[test]
    fn xml_character_references_and_split_text_are_checked_after_parsing() {
        for encoded in [
            "Qu&#x61;lifiers",
            "&#81;ualifiers",
            "Qua<![CDATA[lif]]>iers",
            "Qua<!-- description -->lifiers",
        ] {
            let mut p = Project::demo();
            let id = report(&mut p, "Классификаторы");
            let path = p.db.report_path(id);
            let xml = String::from_utf8(p.db.report_xml(id).unwrap().to_vec())
                .unwrap()
                .replace("Qualifiers", encoded);
            assert!(!xml.contains("Qualifiers"));
            p.db.put_file(&path, xml.clone().into_bytes()).unwrap();
            let before = p.rsf().unwrap();
            assert_eq!(
                p.review_report_links().unwrap().xml_catalogs(),
                1,
                "{encoded}"
            );
            assert_eq!(p.rsf().unwrap(), before);
            assert_eq!(p.use_xml_catalogs().unwrap(), 1);
            let copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
            let saved = std::str::from_utf8(copy.db.report_xml(id).unwrap()).unwrap();
            assert!(saved.contains(encoded), "literal label changed · {encoded}");
            assert_eq!(saved.matches(encoded).count(), 1);
            if encoded.contains("<!--") {
                assert_eq!(saved.matches("<!-- description -->").count(), 2);
            }
            let form = Template::parse(saved.as_bytes()).unwrap();
            assert_eq!(
                form.sections[0].props().get("Text"),
                "[Streams.Catalogs.Name]"
            );
            assert_eq!(form.sections[1].props().get("Text"), "Qualifiers");
            assert_eq!(p.use_xml_catalogs().unwrap(), 0);
        }
    }

    #[test]
    fn missing_registered_xml_is_reported_without_creating_a_template() {
        let mut p = Project::demo();
        let missing = report(&mut p, "Старая форма");
        let blank = report(&mut p, "Папка");
        let valid = report(&mut p, "Остальные");
        let path = p.db.report_path(missing);
        let empty = p.db.report_path(blank);
        p.db.streams.remove(&path).unwrap();
        p.db.remove_file(&empty).unwrap();
        let before = p.rsf().unwrap();
        let review = p.review_report_links().unwrap();
        assert_eq!(review.xml_catalogs(), 1);
        assert!(review.items.iter().all(|i| i.caller != blank));
        let item = review.items.iter().find(|i| i.caller == missing).unwrap();
        assert!(item.detail(&p.db).contains("нет файла"));
        assert_eq!(p.rsf().unwrap(), before);
        assert_eq!(p.use_xml_catalogs().unwrap(), 1);
        let copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        assert!(copy.db.report_xml(missing).is_err());
        assert!(copy.db.report_xml(blank).is_err());
        assert!(
            std::str::from_utf8(copy.db.report_xml(valid).unwrap())
                .unwrap()
                .contains("[Streams.Catalogs.Name]")
        );
        assert!(
            copy.review_report_links()
                .unwrap()
                .items
                .iter()
                .any(|i| i.caller == missing)
        );
    }
}
