//! Ramus standard reports. Templates and bindings are project data. The
//! reader deliberately never instantiates the JVM or executes embedded code.
mod catalog_links;
mod compatibility;
mod docx;
mod format;
mod graph;
pub(crate) mod inline;
mod jssp;
mod links;
mod markup;
mod nested;
mod output;
mod print;
mod query;
mod route;
pub(crate) use compatibility::Index as ReportIndex;
pub use compatibility::{LinkReview, LinkState, TemplateLink};
pub use links::{Caller, ReportUsage};
pub(crate) use links::{editable as check_report_stream, number as report_number, rewrite_calls};
pub use query::escape_name;
pub(crate) use query::rename_qualifier;
pub use route::{QueryHints, QueryStep};
mod template;
mod tree;
mod xlsx;
use crate::{Database, Id, Project, Row};
use anyhow::{Context, Result, ensure};
pub use output::{Block, Document, Line, MergedCell, Table};
pub use template::{Column, Properties, Section, Template};
pub use tree::ReportDrop;

const GROUP: &str = "F_REPORTS_QUALIFIER";
const NAME: &str = "F_REPORT_NAME";
const BASE: &str = "F_REPORT_QUALIFIER";
const MODEL: &str = "F_REPORT_BASE_FUNCTION";
const TYPE: &str = "F_REPORT_TYPE";

#[derive(Clone, Debug)]
pub struct Report {
    pub id: Id,
    pub name: String,
    pub depth: usize,
    pub kind: String,
    pub parent: Id,
}

impl Database {
    /// Expected archive entry for a standard XML report, even when the
    /// registry entry survived but its contents were lost.
    pub fn report_path(&self, id: Id) -> String {
        format!("elements/{id}/{}/report.1.xml", self.attr(NAME))
    }
    fn check_report(&self, id: Id) -> Result<()> {
        ensure!(
            self.element(id).is_some_and(|r| r.live()
                && r.qualifier() == self.report_group()
                && self.report_group() >= 0),
            "Нет отчёта #{id}"
        );
        Ok(())
    }
    pub fn report_type(&self, id: Id) -> &str {
        match self
            .value("texts", id, self.attr(TYPE))
            .map(|r| r.get("VALUE"))
        {
            None | Some("") => "XML",
            Some(t) => t,
        }
    }
    pub fn reports(&self) -> Vec<Report> {
        self.item_tree(self.system(GROUP))
            .into_iter()
            .map(|(id, depth)| Report {
                name: self.label(id).to_owned(),
                id,
                depth,
                kind: self.report_type(id).to_owned(),
                parent: self.parent(id),
            })
            .collect()
    }
    pub fn report_xml(&self, id: Id) -> Result<&[u8]> {
        self.check_report(id)?;
        let kind = self.report_type(id);
        ensure!(
            kind == "XML",
            "Отчёт формата {kind} не содержит стандартного шаблона XML"
        );
        self.file(&self.report_path(id))
            .context("У отчёта нет стандартного шаблона XML версии 1")
    }
    // A rename keeps all qualifier IDs, the report's own name and the
    // stream record. Only the literal selectors in the existing XML change.
    pub(crate) fn update_report_bindings(&mut self, id: Id, template: &Template) -> Result<()> {
        let bytes = template.with_bindings(self.report_xml(id)?)?;
        self.streams.insert(self.report_path(id), bytes.into());
        Ok(())
    }
    pub fn report_template(&self, id: Id) -> Result<Template> {
        Template::parse(self.report_xml(id)?)
    }
    pub fn report_id(&self, name: &str) -> Result<Id> {
        let id = name.strip_prefix('#').and_then(|s| s.parse::<Id>().ok());
        let matches = self
            .reports()
            .into_iter()
            .filter(|r| id.map_or_else(|| r.name == name, |n| r.id == n))
            .collect::<Vec<_>>();
        ensure!(
            matches.len() <= 1,
            "Несколько отчётов с таким названием. Укажите номер в виде #123"
        );
        Ok(matches
            .first()
            .with_context(|| format!("Нет отчёта «{name}»"))?
            .id)
    }
}

impl Project {
    pub fn report_sources(&self) -> Vec<&Row> {
        self.db
            .rows("qualifiers")
            .iter()
            .filter(|r| r.live() && !r.flag("QUALIFIER_SYSTEM"))
            .collect()
    }
    /// A useful starting point for the form editor, using the source's
    /// visible attributes and names rather than internal IDs.
    pub fn standard_report(&self, q: Id) -> Result<Template> {
        let source = self
            .report_sources()
            .into_iter()
            .find(|r| r.qualifier() == q)
            .context("Нет базового классификатора")?;
        let name = source.get("QUALIFIER_NAME");
        let model = self.models.iter().find(|m| m.qualifier == q);
        let mut t = Template::new(q, model.or(self.models.first()).map_or("", |m| &m.name));
        t.props.set("SameBaseQualifier", true);
        let mut title = Properties::text(name);
        title.set("FontSize", 17);
        title.set("FontType", 1);
        t.sections.push(Section::Label(title));
        let path = query::escape_name(name);
        let mut cols = Vec::new();
        if !self
            .db
            .columns(q)
            .iter()
            .any(|a| a.get("ATTRIBUTE_NAME") == "Код")
        {
            cols.push(Column::new("Код", format!("[{path}.Код]")));
        }
        if model.is_some() {
            cols.push(Column::new("Узел", format!("[{path}.КодIDEF0]")));
        }
        let mut fields = self
            .db
            .columns(q)
            .into_iter()
            .filter(|a| self.db.kind(a.attr()) != "Table")
            .collect::<Vec<_>>();
        fields.sort_by_key(|a| a.attr() != source.id("ATTRIBUTE_FOR_NAME"));
        for a in fields.into_iter().take(12) {
            let label = a.get("ATTRIBUTE_NAME");
            cols.push(Column::new(
                label,
                format!("[{path}.{}]", query::escape_name(label)),
            ));
        }
        if !self
            .db
            .columns(q)
            .iter()
            .any(|a| a.attr() == source.id("ATTRIBUTE_FOR_NAME"))
        {
            cols.push(Column::new("Название", format!("[{path}.Название]")));
        }
        if model.is_some() {
            cols.push(Column::new("Входы", format!("[{path}.Входы.Название]")));
            cols.push(Column::new("Выходы", format!("[{path}.Выходы.Название]")));
        }
        t.sections.push(Section::table(&path, cols));
        Ok(t)
    }
    pub fn add_report(&mut self, parent: Id, name: &str, t: &Template) -> Result<Id> {
        let mut next = self.clone();
        next.db.expand_schema()?;
        let id = next.new_report_id(parent, name)?;
        next.set_report(id, name, t)?;
        *self = next;
        Ok(id)
    }
    fn new_report_id(&mut self, parent: Id, name: &str) -> Result<Id> {
        ensure!(!name.trim().is_empty(), "Укажите название отчёта");
        if parent > 0 {
            self.db.check_report(parent)?;
        }
        let group = self.db.system(GROUP);
        ensure!(group >= 0, "Не установлен классификатор отчётов");
        self.db.check_new_report_name(name.trim(), None)?;
        let prev = self
            .db
            .children(group, parent)
            .last()
            .copied()
            .unwrap_or(-1);
        let id = self.allocate();
        self.db.put_element(id, group, name.trim(), parent, prev);
        Ok(id)
    }
    pub fn set_report(&mut self, id: Id, name: &str, t: &Template) -> Result<()> {
        ensure!(!name.trim().is_empty(), "Укажите название отчёта");
        self.db.check_report(id)?;
        ensure!(
            self.db.report_type(id) == "XML",
            "Тип отчёта недоступен для изменения"
        );
        let bytes = t.xml()?;
        let mut db = self.db.clone();
        db.put_file(&db.report_path(id), bytes)?;
        db.rename_with_links(id, name.trim())?;
        let model = t.props.get("ReportFunction");
        let mq = self
            .models
            .iter()
            .find(|m| m.name == model)
            .map(|m| m.qualifier);
        for (attr, value) in [(BASE, t.qualifier()), (MODEL, mq)] {
            // Modern projects keep ReportFunction only in the XML. The
            // optional F_REPORT_BASE_FUNCTION field exists in older RSFs.
            if db.attr(attr) < 0 {
                continue;
            }
            if let Some(q) = value {
                db.set_simple("longs", id, attr, q);
            } else {
                let a = db.attr(attr);
                db.edit("longs")
                    .retain(|r| r.element() != id || r.attr() != a);
            }
        }
        self.db = db;
        Ok(())
    }
    pub fn rename_report(&mut self, id: Id, name: &str) -> Result<()> {
        self.db.check_report(id)?;
        ensure!(!name.trim().is_empty(), "Укажите название отчёта");
        let mut next = self.db.clone();
        next.rename_with_links(id, name.trim())?;
        self.db = next;
        Ok(())
    }
    pub fn delete_report(&mut self, id: Id) -> Result<()> {
        self.db.check_report(id)?;
        let group = self.db.system(GROUP);
        ensure!(
            self.db.children(group, id).is_empty(),
            "Сначала переместите дочерние отчёты"
        );
        self.db.report_usage(id)?.allow_delete(id)?;
        self.db.move_item(id, -1, usize::MAX)?;
        self.db.remove_elements(&[id].into_iter().collect());
        Ok(())
    }
    pub fn generate_report(&self, id: Id, selection: &[Id]) -> Result<Document> {
        if matches!(self.db.report_type(id), "JSSP" | "DOC_BOOK") {
            return self.preview_jssp(
                self.db.label(id),
                self.db.jssp(id)?,
                self.db.report_base(id),
                selection,
            );
        }
        self.generate(self.db.label(id), &self.db.report_template(id)?, selection)
    }
    pub fn generate(&self, title: &str, t: &Template, selection: &[Id]) -> Result<Document> {
        query::generate(self, &self.to_database()?, title, t, selection)
    }
}
