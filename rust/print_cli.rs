//! Print a selection to a vector PDF without entering the desktop application.
use anyhow::{Context, Result, ensure};
use clap::Args;
use std::path::PathBuf;
use tamus::{
    Project,
    printing::{self, Margins, Options, Orientation, Paper},
    storage::write_new,
    tabular::extension,
};

#[derive(Args)]
pub(super) struct Print {
    input: PathBuf,
    output: PathBuf,
    /// Номер модели, начиная с 1
    #[arg(long, default_value_t = 1)]
    model: usize,
    /// Коды заполненных листов через запятую, например A-0,A0,A12
    #[arg(long, value_delimiter = ',', conflicts_with = "branch")]
    sheets: Vec<String>,
    /// Код листа вместе со всеми дочерними диаграммами
    #[arg(long)]
    branch: Option<String>,
    /// Размер бумаги в готовом PDF
    #[arg(long,value_enum,default_value_t=Paper::Original,ignore_case=true)]
    paper: Paper,
    /// Ориентация бумаги
    #[arg(long,value_enum,default_value_t=Orientation::Landscape)]
    orientation: Orientation,
    /// Целиком, по частям слева направо или по две части на книжной странице
    #[arg(long, value_enum, default_value_t=printing::Pagination::Whole)]
    layout: printing::Pagination,
    /// Цветная печать на белой бумаге, чёрно-белая или с кремовым фоном листа
    #[arg(long, value_enum, default_value_t=printing::ColorMode::Color)]
    color: printing::ColorMode,
    /// Все поля в миллиметрах
    #[arg(long, default_value_t = 10.)]
    margin: f32,
    /// Левое поле в миллиметрах
    #[arg(long)]
    left: Option<f32>,
    /// Правое поле в миллиметрах
    #[arg(long)]
    right: Option<f32>,
    /// Верхнее поле в миллиметрах
    #[arg(long)]
    top: Option<f32>,
    /// Нижнее поле в миллиметрах
    #[arg(long)]
    bottom: Option<f32>,
}
impl Print {
    pub fn run(self, out: &mut impl std::io::Write) -> Result<()> {
        ensure!(
            extension(&self.output) == "pdf",
            "Укажите выходной файл PDF"
        );
        ensure!(!self.output.try_exists()?, "Файл уже существует");
        let project = Project::open(&self.input)?;
        let model = project
            .models
            .get(self.model.wrapping_sub(1))
            .context("Нет такой модели")?;
        let ids = printing::select(model, &self.sheets, self.branch.as_deref())?;
        let settings = Options {
            paper: self.paper,
            orientation: self.orientation,
            color: self.color,
            margins: Margins {
                left: self.left.unwrap_or(self.margin),
                right: self.right.unwrap_or(self.margin),
                top: self.top.unwrap_or(self.margin),
                bottom: self.bottom.unwrap_or(self.margin),
            },
        };
        let count = settings.output(model, &ids, self.layout)?.len();
        write_new(
            &self.output,
            &settings.pdf_with_layout(model, &ids, self.layout)?,
        )?;
        writeln!(
            out,
            "Сохранено листов · {} · {}",
            count,
            self.output.display()
        )?;
        Ok(())
    }
}
