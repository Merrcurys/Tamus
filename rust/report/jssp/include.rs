//! data.getReport(name) evaluates a report in this project against the same
//! database snapshot. Resolve dependencies iteratively, so cycles and deeply
//! nested templates cannot consume the stack of a VM callback.
use super::*;
use crate::report::Block;
use std::cell::Cell;

/// Children stay in their native representation until they are inserted.
/// The interpreter knows only the size of each one.
pub(super) trait Target: Sized {
    fn assemble(
        name: &str,
        output: &str,
        inserts: &[(usize, Id)],
        reports: &BTreeMap<Id, Self>,
    ) -> Result<Self>;
    fn standard(project: &Project, db: &Database, id: Id) -> Result<Self>;
    fn weight(&self) -> usize;
}

impl Target for Document {
    fn assemble(
        name: &str,
        output: &str,
        inserts: &[(usize, Id)],
        reports: &BTreeMap<Id, Self>,
    ) -> Result<Self> {
        markup::document(
            name,
            output,
            inserts.iter().map(|&(at, id)| (at, &reports[&id])),
        )
    }
    fn standard(project: &Project, db: &Database, id: Id) -> Result<Self> {
        query::generate(project, db, db.label(id), &db.report_template(id)?, &[])
    }
    fn weight(&self) -> usize {
        let doc = self;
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
}

/// The interpreter has no side effects on the project. Restart a caller
/// after producing a missing child. All passes share the same operation
/// budget. A reference in an untaken branch does not execute its target.
pub(super) fn render<T: Target>(
    project: &Project,
    db: &Database,
    title: &str,
    source: &str,
    base: Option<Id>,
    selection: &[Id],
) -> Result<T> {
    let mut stack = Vec::<Id>::new();
    let mut reports = BTreeMap::<Id, T>::new();
    let mut sizes = BTreeMap::new();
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
        let mut view = View::for_source(project, db, base, filter, &sizes, (work, reads))?;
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
                "XML" => (id, T::standard(project, db, id)?),
                other => bail!("Неподдерживаемый тип вложенного отчёта «{other}»"),
            }
        } else {
            if stack.is_empty() {
                result?;
            } else if let Err(error) = result {
                bail!("Вложенный отчёт «{name}». {error:#}");
            }
            let doc = T::assemble(name, &view.output, &view.inserts, &reports)?;
            let Some(id) = stack.pop() else {
                return Ok(doc);
            };
            (id, doc)
        };
        let size = doc.weight();
        bytes += size;
        ensure!(
            bytes <= PAGE_LIMIT,
            "Общий размер вложенных отчётов превышает 8 МиБ"
        );
        sizes.insert(id, size);
        reports.insert(id, doc);
    }
}
