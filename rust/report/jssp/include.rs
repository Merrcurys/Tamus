//! data.getReport(name) evaluates a report in this project against the same
//! database snapshot. Resolve dependencies iteratively, so cycles and deeply
//! nested templates cannot consume the stack of a VM callback.
use super::*;
use crate::report::Block;
use std::cell::Cell;

pub(super) struct Fragment {
    doc: Document,
    pub(super) bytes: usize,
}

fn weight(doc: &Document) -> usize {
    let mut bytes = 128 + doc.title.len();
    for block in &doc.blocks {
        bytes += 128;
        match block {
            Block::Line(line) => bytes += line.text.len() + line.props.weight(),
            Block::Table(table) => {
                bytes += table.props.weight() + 32 * table.merged.len();
                for col in &table.columns {
                    bytes += col.title.weight() + col.body.weight();
                }
                for row in std::iter::once(&table.headers).chain(&table.rows) {
                    bytes += 24 + row.iter().map(|value| 32 + value.len()).sum::<usize>();
                }
            }
        }
    }
    bytes
}

/// The interpreter has no side effects on the project. Restart a caller
/// after producing a missing child. All passes share the same operation
/// budget. A reference in an untaken branch does not execute its target.
pub(super) fn render(
    project: &Project,
    db: &Database,
    title: &str,
    source: &str,
    base: Option<Id>,
    selection: &[Id],
) -> Result<Document> {
    let mut stack = Vec::<Id>::new();
    let mut reports = BTreeMap::<Id, Fragment>::new();
    let mut bytes = 0;
    let mut work = 2_000_000;
    let mut reads = 120_000;
    let budget = Cell::new(3_000_000);
    loop {
        let (name, code, base, filter) = if let Some(&id) = stack.last() {
            (db.label(id), db.jssp(id)?, db.report_base(id), &[][..])
        } else {
            (title, source, base, selection)
        };
        let graph = Graph::new(project, db, "")?;
        ensure!(
            filter.is_empty()
                || base.is_some() && filter.iter().all(|&id| Some(graph.group(id)) == base),
            "Выберите строки базового классификатора"
        );
        let mut view = View {
            db,
            project,
            model: String::new(),
            model_changes: 0,
            graph,
            base,
            selected: filter.iter().copied().collect(),
            handles: vec![Object::Data, Object::Output],
            collections: Vec::new(),
            tables: Vec::new(),
            known: BTreeMap::new(),
            output: String::new(),
            reports: &reports,
            requested: None,
            inserts: Vec::new(),
            inserted_bytes: 0,
            work,
            reads,
        };
        let result = script::run_template(code, &mut view, &budget);
        work = view.work;
        reads = view.reads;
        let (id, doc) = if let Some(id) = view.requested {
            ensure!(
                !stack.contains(&id),
                "Циклическая вставка отчёта «{}»",
                db.label(id)
            );
            ensure!(
                stack.len() < 8 && reports.len() + stack.len() < 32,
                "Слишком много вложенных отчётов"
            );
            match db.report_type(id) {
                "JSSP" | "DOC_BOOK" => {
                    stack.push(id);
                    continue;
                }
                "XML" => (
                    id,
                    query::generate(project, db, db.label(id), &db.report_template(id)?, &[])?,
                ),
                other => bail!("Неподдерживаемый тип вложенного отчёта «{other}»"),
            }
        } else {
            if stack.is_empty() {
                result?;
            } else if let Err(error) = result {
                bail!("Вложенный отчёт «{name}». {error:#}");
            }
            let doc = markup::document(
                name,
                &view.output,
                view.inserts.iter().map(|&(at, id)| (at, &reports[&id].doc)),
            )?;
            let Some(id) = stack.pop() else {
                return Ok(doc);
            };
            (id, doc)
        };
        let size = weight(&doc);
        bytes += size;
        ensure!(
            bytes <= PAGE_LIMIT,
            "Общий размер вложенных отчётов превышает 8 МиБ"
        );
        reports.insert(id, Fragment { doc, bytes: size });
    }
}
