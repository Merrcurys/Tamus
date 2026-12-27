//! Classifier-only RSF exchange. Never write the source or the destination
//! in place. Omitting --output is a full dry run, including formula checks.
use super::{load, save_transfer};
use anyhow::{Context, Result, ensure};
use clap::{Args, Subcommand, ValueEnum};
use std::io::Write;
use std::path::PathBuf;
use tamus::{
    Id, Project,
    transfer::{CatalogBatch, MatchMode},
};

#[derive(Subcommand)]
pub(super) enum Task {
    /// Показать номера классификаторов и, по выбору, их записей
    List {
        input: PathBuf,
        #[arg(long)]
        catalog: Option<Id>,
    },
    /// Выгрузить данные без диаграмм, с нужными ссылками и предками
    Export {
        input: PathBuf,
        #[command(flatten)]
        selection: Selection,
    },
    /// Добавить данные к существующему проекту, записать результат в новый файл
    Import {
        input: PathBuf,
        source: PathBuf,
        #[arg(long, value_enum, default_value = "separate")]
        on_match: Policy,
        #[command(flatten)]
        selection: Selection,
    },
}
#[derive(Clone, Copy, ValueEnum)]
pub(super) enum Policy {
    /// Создать отдельные классификаторы
    Separate,
    /// Оставить значения совпадающих записей
    Keep,
    /// Обновить заполненные значения по полному пути
    Update,
}
#[derive(Args)]
pub(super) struct Selection {
    /// Номер из catalogs list. Для выбора нескольких укажите флаг несколько раз
    #[arg(long, required_unless_present = "all", conflicts_with = "all")]
    catalog: Vec<Id>,
    /// Ограничить указанный классификатор выбранными номерами записей
    #[arg(long, requires = "catalog")]
    row: Vec<Id>,
    /// Выбрать все пользовательские классификаторы
    #[arg(long)]
    all: bool,
    /// Пропустить вложенные таблицы
    #[arg(long)]
    without_tables: bool,
    /// Включить файлы и иллюстрации HTML
    #[arg(long)]
    files: bool,
    /// Включить графики полей. Выберите все их источники и режим separate
    #[arg(long)]
    with_charts: bool,
    /// Новый файл RSF или каталог .ramus. Без этого флага выполняется только проверка
    #[arg(long)]
    output: Option<PathBuf>,
}
impl Selection {
    fn batch(&self, p: &Project, mode: MatchMode) -> Result<CatalogBatch> {
        let mut batch = CatalogBatch {
            tables: !self.without_tables,
            files: self.files,
            charts: self.with_charts,
            mode,
            ..Default::default()
        };
        if self.all {
            batch
                .selected
                .extend(p.catalogs().into_iter().map(|q| (q.qualifier(), None)));
        } else {
            for &q in &self.catalog {
                ensure!(
                    batch.selected.insert(q, None).is_none(),
                    "Классификатор №{q} указан дважды"
                );
            }
        }
        for &id in &self.row {
            let q =
                p.db.element(id)
                    .with_context(|| format!("Нет записи №{id}"))?
                    .qualifier();
            let sel = batch
                .selected
                .get_mut(&q)
                .with_context(|| format!("Запись №{id} вне выбранных классификаторов"))?;
            ensure!(
                sel.get_or_insert_with(Default::default).insert(id),
                "Запись №{id} указана дважды"
            );
        }
        Ok(batch)
    }
}
impl Task {
    pub(super) fn run(self, w: &mut impl Write) -> Result<()> {
        let (p, stats, output) = match self {
            Self::List { input, catalog } => {
                let p = load(&input)?;
                let choices = p.catalogs();
                if let Some(q) = catalog {
                    ensure!(
                        choices.iter().any(|e| e.qualifier() == q),
                        "Нет пользовательского классификатора №{q}"
                    );
                    for (id, depth) in p.db.item_tree(q) {
                        writeln!(w, "{id}\t{}{}", "  ".repeat(depth.min(24)), p.db.label(id))?;
                    }
                } else {
                    for c in choices {
                        writeln!(
                            w,
                            "{}\t{}\t{}",
                            c.qualifier(),
                            p.db.items(c.qualifier()).len(),
                            c.get("QUALIFIER_NAME")
                        )?;
                    }
                }
                return Ok(());
            }
            Self::Export { input, selection } => {
                let src = load(&input)?;
                let (p, stats) = src.copy_catalogs(&selection.batch(&src, MatchMode::Separate)?)?;
                (p, stats, selection.output)
            }
            Self::Import {
                input,
                source,
                on_match,
                selection,
            } => {
                let mut p = load(&input)?;
                let src = load(&source)?;
                let mode = match on_match {
                    Policy::Separate => MatchMode::Separate,
                    Policy::Keep => MatchMode::Keep,
                    Policy::Update => MatchMode::Update,
                };
                let stats = p.import_catalogs(&src, &selection.batch(&src, mode)?)?;
                (p, stats, selection.output)
            }
        };
        for q in &stats.catalogs {
            writeln!(
                w,
                "#{} → #{} · {} · выбрано {} · по связям {} · совпадений {} · к обновлению {}",
                q.source, q.destination, q.name, q.explicit, q.linked, q.matched, q.updated
            )?;
        }
        for chart in &stats.charts {
            writeln!(
                w,
                "График #{} «{}» → #{} «{}»",
                chart.source, chart.original, chart.destination, chart.name
            )?;
        }
        writeln!(w, "{stats}")?;
        if let Some(path) = output {
            save_transfer(&p, &path)?;
        } else {
            writeln!(w, "Только проверка. Для записи копии укажите --output.")?;
        }
        Ok(())
    }
}
