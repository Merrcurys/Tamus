#![forbid(unsafe_code)]
#![cfg_attr(all(windows, feature = "windowed"), windows_subsystem = "windows")]
mod catalog_cli;
#[cfg(feature = "desktop")]
mod desktop;
mod print_cli;
mod script_cli;
mod team_cli;
use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use tamus::{
    Notation, Project,
    storage::write_new,
    tabular::{Grid, MatrixBlock, MatrixOptions, TableFile, extension},
};

#[derive(Parser)]
#[command(version, about = "Tamus · редактор моделей IDEF0 и DFD")]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Command>,
    /// Открыть проект в редакторе
    file: Option<PathBuf>,
}
#[derive(Clone, Copy, clap::ValueEnum)]
enum ReflowMode {
    /// Переразместить подписи стрелок
    Labels,
    /// Центрировать точки подключения, сохранив ручные подписи
    Ports,
    /// Развести наложенные линии без перемещения точек подключения
    Lines,
    /// Центрировать точки, развести линии и переразместить все подписи
    All,
}
impl ReflowMode {
    fn apply(self, page: &mut tamus::Page) -> Result<()> {
        if matches!(self, Self::Ports | Self::All) {
            page.center_all_ports();
        }
        if matches!(self, Self::Lines | Self::All) {
            ensure!(
                matches!(self, Self::All) || page.can_separate_routes(),
                "Лист #{} слишком большой для разведения линий",
                page.id
            );
            page.separate_routes();
        }
        if matches!(self, Self::Labels | Self::All) {
            page.reflow_captions();
        }
        Ok(())
    }
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum LevelOperation {
    /// Перенести содержимое выбранного листа под один новый процесс, включая лист A-0
    Wrap,
    /// Вставить промежуточную диаграмму
    Insert,
    /// Удалить промежуточную диаграмму с одним процессом
    Remove,
    /// Согласовать граничные стрелки с родительским листом
    Sync,
    /// Равномерно расставить стрелки на сторонах блока
    Center,
    /// Передать оформление дочерним процессам
    Style,
    /// Передать дочерним процессам только шрифт
    StyleFont,
    /// Передать дочерним процессам только заливку
    StyleBackground,
    /// Передать дочерним процессам только цвет текста
    StyleForeground,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum TreeOperation {
    /// Добавить модель
    Add,
    /// Создать папку
    Folder,
    /// Перенести модель или папку в другой раздел дерева
    Move,
    /// Изменить название модели или папки
    Rename,
    /// Удалить пустую папку или модель без блоков
    Remove,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum IdlEncoding {
    #[value(name = "utf-8", alias = "utf8")]
    Utf8,
    #[value(name = "windows-1251", alias = "cp1251")]
    Cyrillic,
    #[value(name = "windows-1252", alias = "cp1252")]
    Western,
}
impl From<IdlEncoding> for tamus::idl::Encoding {
    fn from(v: IdlEncoding) -> Self {
        match v {
            IdlEncoding::Utf8 => Self::Utf8,
            IdlEncoding::Cyrillic => Self::Windows1251,
            IdlEncoding::Western => Self::Windows1252,
        }
    }
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum ExampleName {
    Order,
    Helpdesk,
    Team,
    Cost,
}
impl From<ExampleName> for tamus::templates::Example {
    fn from(v: ExampleName) -> Self {
        match v {
            ExampleName::Order => Self::Order,
            ExampleName::Helpdesk => Self::Helpdesk,
            ExampleName::Team => Self::Team,
            ExampleName::Cost => Self::Cost,
        }
    }
}

#[derive(clap::Args)]
struct TransferFlags {
    /// Включить также классификаторы и строки без связей с выбранной моделью
    #[arg(long)]
    all_catalogs: bool,
    /// Исключить вложения, оставив текстовые описания
    #[arg(long)]
    omit_files: bool,
}
impl TransferFlags {
    fn options(self, reuse: bool) -> tamus::transfer::Options {
        tamus::transfer::Options {
            all_catalogs: self.all_catalogs,
            omit_files: self.omit_files,
            reuse,
        }
    }
}

// Clap builds each group in a separate stack frame. A single large derive
// exceeded the 1 MiB main stack of a debug Windows executable before parsing
// even --version. Flattening keeps the public command line unchanged.
#[derive(Subcommand)]
enum Command {
    /// Запустить MCP-сервер для создания и редактирования схем через стандартные потоки ввода и вывода
    Mcp {
        /// Каталог новых проектов и предложений для редактора
        #[arg(long)]
        output_dir: Option<PathBuf>,
        /// Открыть копию проекта для редактирования без перезаписи исходника
        #[arg(long, conflicts_with = "channel")]
        project: Option<PathBuf>,
        /// Временная папка чата, созданная редактором Tamus
        #[arg(long)]
        channel: Option<PathBuf>,
    },
    /// Обмен выбранными классификаторами через RSF
    Catalogs {
        #[command(subcommand)]
        action: catalog_cli::Task,
    },
    /// Подготовить PDF для печати с выбором листов, бумаги и полей
    Print(print_cli::Print),
    /// Управление модулями формул Ramus
    Module {
        #[command(subcommand)]
        action: script_cli::Task,
    },
    /// Локальное управление общим проектом
    Server {
        #[command(subcommand)]
        action: team_cli::Admin,
    },
    /// Подключиться к серверу Tamus с персональным ключом
    Team(team_cli::Team),
    #[command(flatten)]
    ProjectFiles(ProjectFilesCmd),
    #[command(flatten)]
    Inspect(InspectCmd),
    #[command(flatten)]
    Structure(StructureCmd),
    #[command(flatten)]
    Reports(ReportsCmd),
    #[command(flatten)]
    Charts(ChartsCmd),
    #[command(flatten)]
    Calculate(CalculateCmd),
}

#[derive(Subcommand)]
enum ProjectFilesCmd {
    /// Создать учебный проект
    Demo {
        output: PathBuf,
        /// Пример со стартового экрана, по умолчанию базовый учебный проект
        #[arg(long, value_enum)]
        example: Option<ExampleName>,
    },
    /// Создать пустую модель
    New {
        output: PathBuf,
        #[arg(long, default_value = "Новая модель")]
        name: String,
        #[arg(long)]
        dfd: bool,
    },
    /// Проверить текстовую выгрузку H2 из Ramus и создать новую копию RSF
    ImportH2 {
        /// Файл SCRIPT NOPASSWORDS NOSETTINGS в UTF-8
        input: PathBuf,
        /// Смещение времени при выгрузке, например UTC или +03:00
        #[arg(long, allow_hyphen_values = true)]
        offset: String,
        /// ZIP с потоками, если их нет в таблице binary_data
        #[arg(long)]
        files: Option<PathBuf>,
        /// Новый локальный RSF. Без выходного пути выполняется только проверка
        #[arg(long)]
        output: Option<PathBuf>,
        /// Новая папка для совместной работы. Все участники начинают без доступа
        #[arg(long, conflicts_with = "output", requires = "title")]
        team_dir: Option<PathBuf>,
        /// Название общего проекта при переносе из серверной базы
        #[arg(long, requires = "team_dir")]
        title: Option<String>,
        /// Сверить права в JSON с именами участников и групп без записи проекта
        #[arg(long, conflicts_with_all = ["output", "team_dir"])]
        review_access: bool,
        #[arg(long)]
        json: bool,
    },
    /// Проверить модули Java Ramus, при желании записать новую проверенную копию RSF
    RamusCopy {
        input: PathBuf,
        /// Новый файл. Без этого параметра только проверка, без записи
        #[arg(long)]
        output: Option<PathBuf>,
        /// Сохранить дробные константы Eval с явным разделителем для разных языков Ramus
        #[arg(long, requires = "output")]
        safe_decimals: bool,
        /// Ramus 2.0.2 на Java 8. Время в копии с точностью до минуты, без часового пояса.
        #[arg(long, requires = "output", conflicts_with = "safe_decimals")]
        ramus_202: bool,
        /// Добавить классификатор ответственных в проверку и копию (имя или #номер). Можно повторять.
        #[arg(long = "owner-catalog", value_name = "КЛАССИФИКАТОР")]
        owner_catalogs: Vec<String>,
        /// Машиночитаемая сводка без имён объектов и путей
        #[arg(long)]
        json: bool,
    },
    /// Проверить пробное сохранение в памяти без записи файлов
    CheckCopy {
        input: PathBuf,
        /// Только счётчики и результат проверки, без имён и путей
        #[arg(long)]
        json: bool,
    },
    /// Показать дерево и статистику
    Info { input: PathBuf },
    /// Объединить изменения двух редакторов от общей версии в новый файл
    Merge {
        base: PathBuf,
        local: PathBuf,
        remote: PathBuf,
        output: PathBuf,
        /// Выбор стороны для конфликтующих полей, иначе потребуется ручная проверка
        #[arg(long, value_enum)]
        prefer: Option<team_cli::Preference>,
    },
    /// Показать изменения двух сохранений одного проекта
    Compare {
        before: PathBuf,
        after: PathBuf,
        #[arg(long)]
        json: bool,
        /// Только количество изменений
        #[arg(long, conflicts_with = "json")]
        summary: bool,
    },
}

#[derive(Subcommand)]
enum InspectCmd {
    /// Найти лист, блок, поток или данные по проекту
    Find {
        input: PathBuf,
        query: String,
        #[arg(long)]
        json: bool,
        /// Показать первые N совпадений
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Показать связанные объекты или отыскать цепочку между ними
    Links {
        input: PathBuf,
        /// Название, код или номер в кавычках
        query: String,
        /// Если задано, вывести кратчайшую цепочку до этого объекта
        #[arg(long)]
        to: Option<String>,
        /// Разрешить поиск пути через общие листы и папки
        #[arg(long, requires = "to")]
        structure: bool,
        #[arg(long)]
        json: bool,
    },
    /// Проследить выбранную стрелку от источников до получателей
    Trace {
        input: PathBuf,
        /// Номер модели, начиная с 1
        #[arg(long, default_value_t = 1)]
        model: usize,
        /// Код листа, например A0. По умолчанию контекстная диаграмма
        #[arg(long)]
        page: Option<String>,
        /// Название стрелки или её номер со знаком #
        #[arg(long)]
        arrow: String,
        #[arg(long)]
        json: bool,
    },
    /// Вывести замечания по всем диаграммам
    Check {
        input: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Создать автономный HTML-файл для просмотра всего проекта
    Web {
        input: PathBuf,
        output: PathBuf,
        /// Включить вложенные файлы для скачивания
        #[arg(long)]
        attachments: bool,
    },
    /// Вывести выбранные изображения в новую папку или в архив .zip
    Images {
        input: PathBuf,
        output: PathBuf,
        #[arg(long, default_value_t = 1)]
        model: usize,
        /// Код листа. Повторите для нескольких листов или пропустите для всей модели
        #[arg(long, conflicts_with = "branch")]
        page: Vec<String>,
        /// Лист и все его непустые потомки
        #[arg(long)]
        branch: Option<String>,
        /// png, jpg, bmp, svg или emf
        #[arg(long, default_value = "png")]
        format: tamus::render::batch::Format,
        /// Ширина каждого изображения в пикселях
        #[arg(long, default_value_t = 1600)]
        width: u32,
        /// Реальные размеры холста Java Ramus, белая бумага и отступ в один пиксель
        #[arg(long)]
        ramus_size: bool,
    },
    /// Вывести лист, все заполненные листы модели (--all, PDF) или весь проект (HTML)
    Export {
        input: PathBuf,
        output: PathBuf,
        #[arg(long)]
        model: Option<usize>,
        #[arg(long)]
        page: Option<String>,
        #[arg(long, conflicts_with = "page")]
        all: bool,
        #[arg(long, default_value_t = 3.)]
        scale: f32,
    },
}

#[derive(Subcommand)]
enum StructureCmd {
    /// Управление деревом моделей
    Organize {
        #[arg(value_enum)]
        action: TreeOperation,
        input: PathBuf,
        output: PathBuf,
        /// Название объекта или #номер для существующего объекта
        #[arg(long)]
        name: String,
        /// Новое название при переименовании
        #[arg(long)]
        to: Option<String>,
        /// Название или #номер папки назначения, по умолчанию корень
        #[arg(long)]
        parent: Option<String>,
        /// Позиция с единицы, по умолчанию последняя
        #[arg(long)]
        position: Option<usize>,
        #[arg(long)]
        dfd: bool,
    },
    /// Скопировать модель или ветку процесса в новый файл RSF или каталог Ramus
    Copy {
        input: PathBuf,
        output: PathBuf,
        /// Код процесса из info, без него копируется вся модель
        #[arg(long)]
        node: Option<String>,
        #[arg(long, default_value_t = 1)]
        model: usize,
        #[command(flatten)]
        flags: TransferFlags,
    },
    /// Вставить модель из другого проекта и записать результат в новый файл
    Paste {
        input: PathBuf,
        source: PathBuf,
        output: PathBuf,
        /// Код пустого процесса назначения, по умолчанию создать новую модель
        #[arg(long)]
        node: Option<String>,
        #[arg(long, requires = "node")]
        model: Option<usize>,
        #[arg(long, default_value_t = 1)]
        source_model: usize,
        /// Связать с существующими элементами по имени классификатора и полному пути
        #[arg(long)]
        reuse: bool,
        #[command(flatten)]
        flags: TransferFlags,
    },
    /// Расставить подписи, развести линии или центрировать стрелки на листе либо во всей модели
    Reflow {
        input: PathBuf,
        output: PathBuf,
        /// Что расставить заново
        #[arg(long, value_enum, default_value_t=ReflowMode::Labels)]
        mode: ReflowMode,
        /// Код листа. Если не указан, обработать все листы модели.
        #[arg(long)]
        page: Option<String>,
        #[arg(long, default_value_t = 1)]
        model: usize,
    },
    /// Изменить иерархию модели и записать отдельный проект
    Level {
        #[arg(value_enum)]
        action: LevelOperation,
        input: PathBuf,
        output: PathBuf,
        /// Код процесса, например A0 или A11. Для wrap также доступен корневой лист A-0
        #[arg(long)]
        node: String,
        #[arg(long, default_value_t = 1)]
        model: usize,
    },
}

#[derive(Subcommand)]
enum ReportsCmd {
    /// Проверить или перенести связи из матрицы с заголовками в RSF или .ramus
    MatrixImport {
        input: PathBuf,
        table: PathBuf,
        /// Номер существующей матрицы
        #[arg(long)]
        matrix: i64,
        /// Номер листа в исходной книге. Нумерация с 1
        #[arg(long, default_value_t = 1)]
        sheet: usize,
        /// Заменить метки на существующих связях
        #[arg(long)]
        replace: bool,
        /// Удалить связи, которым соответствуют пустые ячейки
        #[arg(long)]
        clear_blanks: bool,
        /// Записать новый проект. Без этого параметра выполняется только проверка
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Импортировать таблицу в новый классификатор
    Import {
        input: PathBuf,
        output: PathBuf,
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        name: Option<String>,
        /// Номер листа в исходной книге. Нумерация с 1
        #[arg(long, default_value_t = 1)]
        sheet: usize,
        /// Все видимые листы в новую группу. Название группы задаётся через --name
        #[arg(long, conflicts_with = "sheet")]
        all_sheets: bool,
    },
    /// Вывести классификатор, группу или матрицу в Excel, отдельную таблицу в CSV/TSV
    Table {
        input: PathBuf,
        output: PathBuf,
        #[arg(long, conflicts_with = "matrix")]
        catalog: Option<String>,
        #[arg(long)]
        matrix: Option<i64>,
        /// Вывести отдельную строку для каждого периода цены
        #[arg(long, conflicts_with_all = ["matrix","prices_on"])]
        price_history: bool,
        /// Вывести цены на указанный день (ДД.ММ.ГГГГ или ГГГГ-ММ-ДД)
        #[arg(long, conflicts_with = "matrix")]
        prices_on: Option<String>,
    },
    /// Проверить ссылки между отчётами для Ramus, при желании записать копию со ссылками по имени
    ReportLinks {
        input: PathBuf,
        /// Новый RSF или каталог .ramus. Без этого параметра проект не меняется
        #[arg(long)]
        output: Option<PathBuf>,
        /// В копии заменить только связи Qualifiers на Catalogs в стандартных XML
        #[arg(long, requires = "output")]
        xml_catalogs: bool,
    },
    /// Сформировать HTML, PDF, Word, Excel, XML DocBook или выгрузить шаблон XML или JSSP
    Report {
        input: PathBuf,
        output: PathBuf,
        /// Название или #номер отчёта из команды info
        #[arg(long)]
        name: String,
        /// Оставить выбранные элементы базы при раздельной печати
        #[arg(long, value_delimiter = ',')]
        elements: Vec<i64>,
    },
    /// Добавить отчёт по классификатору или из шаблона XML или JSSP
    AddReport {
        input: PathBuf,
        output: PathBuf,
        #[arg(long)]
        name: String,
        #[arg(long, required_unless_present = "template")]
        catalog: Option<String>,
        #[arg(long)]
        template: Option<PathBuf>,
        /// Создать паспорт процессов выбранной модели
        #[arg(long, requires = "catalog", conflicts_with = "template")]
        passport: bool,
        /// Формат DocBook в файле JSSP
        #[arg(long, requires = "template")]
        docbook: bool,
    },
}

#[derive(Subcommand)]
enum ChartsCmd {
    /// Экспортировать график или набор по названию или #номеру
    Chart {
        input: PathBuf,
        output: PathBuf,
        #[arg(long)]
        name: String,
    },
    /// Создать график по выбранным столбцам классификатора
    AddChart {
        input: PathBuf,
        output: PathBuf,
        #[arg(long)]
        name: String,
        #[arg(long)]
        catalog: String,
        #[arg(long)]
        key: String,
        /// Поле значений. Для нескольких рядов повторите --value
        #[arg(long, required = true)]
        value: Vec<String>,
        #[arg(long,default_value="bar",value_parser=["pie","bar","horizontal"])]
        kind: String,
        #[arg(long, default_value = "")]
        x_label: String,
        #[arg(long, default_value = "")]
        y_label: String,
    },
    /// Объединить графики на листе
    AddChartSet {
        input: PathBuf,
        output: PathBuf,
        #[arg(long)]
        name: String,
        #[arg(long, required = true)]
        chart: Vec<String>,
    },
}

#[derive(Subcommand)]
enum CalculateCmd {
    /// Вычислить выражение Ramus, при необходимости с функциями проекта
    Eval {
        expression: String,
        #[arg(long)]
        project: Option<PathBuf>,
    },
    /// Задать формулу столбца или ячейки. Пустая строка удаляет правило
    Formula {
        input: PathBuf,
        output: PathBuf,
        expression: String,
        #[arg(long)]
        catalog: String,
        #[arg(long)]
        column: String,
        /// Название элемента или #номер. По умолчанию весь столбец
        #[arg(long)]
        element: Option<String>,
        /// Отключить автопересчёт
        #[arg(long)]
        manual: bool,
    },
    /// Пересчитать все формулы проекта, включая ручные
    Recalculate { input: PathBuf, output: PathBuf },
    /// Преобразовать формат проекта или сохранить новую копию
    Convert {
        input: PathBuf,
        output: PathBuf,
        /// Кодировка при импорте или экспорте IDL
        #[arg(long, value_enum)]
        encoding: Option<IdlEncoding>,
    },
}
fn load(path: &Path) -> Result<Project> {
    Project::open(path)
}
fn save(p: &Project, path: &Path) -> Result<()> {
    if path.exists() {
        bail!("Файл уже существует: {}", path.display())
    }
    match path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_lowercase()
        .as_str()
    {
        "rsf" => write_new(path, &p.desktop_rsf()?),
        "ramus" => p.write_directory(path),
        "tamus" => write_new(path, &p.native_bytes()?),
        _ => bail!("Укажите расширение .rsf, .ramus или .tamus"),
    }
}
fn selected_node(p: &Project, model: usize, code: Option<&str>) -> Result<tamus::Id> {
    let m = p
        .models
        .get(model.wrapping_sub(1))
        .context("Нет такой модели")?;
    let Some(code) = code else { return Ok(m.root) };
    Ok(tamus::model::TreeNode::by_code(&m.tree(), code)?
        .context("Укажите код процесса из дерева модели")?
        .id)
}

fn save_transfer(p: &Project, output: &Path) -> Result<()> {
    if !matches!(extension(output).as_str(), "tamus" | "rsf" | "ramus") {
        bail!("Для переноса данных нужен .tamus, .rsf или .ramus")
    }
    save(p, output)
}

/// Extend the set for this preview or copy only. Existing assignments and
/// unavailable catalogs in legacy files must survive the round trip.
fn add_owner_catalogs(p: &mut Project, names: &[String]) -> Result<usize> {
    if names.is_empty() {
        return Ok(0);
    }
    let mut groups = p.owner_catalogs()?;
    let before = groups.len();
    let catalogs = p.catalogs();
    for name in names {
        let mut ids = catalogs.iter().filter_map(|row| {
            let id = row.qualifier();
            (row.get("QUALIFIER_NAME") == name || format!("#{id}") == *name).then_some(id)
        });
        let id = ids
            .next()
            .context("Не найден классификатор ответственных. Проверьте имя или номер.")?;
        ensure!(
            ids.next().is_none(),
            "Неоднозначный классификатор ответственных. Уточните имя или номер."
        );
        groups.insert(id);
    }
    p.set_owner_catalogs(&groups)?;
    Ok(groups.len() - before)
}

fn main() -> Result<()> {
    execute(Cli::parse(), std::io::stdout())
}

/// A consumer such as `head` may stop reading in the middle of a JSON
/// document. Only a closed stdout is normal. File and network write
/// failures still need to reach the user, even if they are also EPIPE.
fn execute(cli: Cli, writer: impl std::io::Write) -> Result<()> {
    struct Output<W> {
        inner: W,
        closed: bool,
    }

    impl<W: std::io::Write> Output<W> {
        fn track<T>(&mut self, result: std::io::Result<T>) -> std::io::Result<T> {
            if let Err(e) = &result {
                self.closed = e.kind() == std::io::ErrorKind::BrokenPipe;
            }
            result
        }
    }

    impl<W: std::io::Write> std::io::Write for Output<W> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let result = self.inner.write(bytes);
            self.track(result)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            let result = self.inner.flush();
            self.track(result)
        }
    }
    let mut output = Output {
        inner: writer,
        closed: false,
    };
    let result = run(cli, &mut output);
    if output.closed { Ok(()) } else { result }
}

#[cfg(test)]
mod cli_tests;

fn run(cli: Cli, mut output_stream: impl std::io::Write) -> Result<()> {
    match cli.cmd {
        Some(Command::Mcp {
            output_dir,
            project,
            channel,
        }) => {
            let dir = tamus::assistant::output_directory(output_dir)?;
            tamus::assistant::mcp::serve_project(
                std::io::stdin().lock(),
                &mut output_stream,
                &dir,
                project.as_deref(),
                channel.as_deref(),
            )
        }
        Some(Command::Catalogs { action }) => action.run(&mut output_stream),
        Some(Command::Print(job)) => job.run(&mut output_stream),
        Some(Command::Module { action }) => script_cli::run(action, &mut output_stream),
        Some(Command::Server { action }) => action.run(&mut output_stream),
        Some(Command::Team(team)) => team.run(&mut output_stream),
        Some(Command::ProjectFiles(ProjectFilesCmd::Demo { output, example })) => {
            let p = if let Some(kind) = example {
                tamus::templates::Example::from(kind).build()?
            } else {
                Project::demo()
            };
            save(&p, &output)
        }
        Some(Command::ProjectFiles(ProjectFilesCmd::New { output, name, dfd })) => save(
            &Project::new(&name, if dfd { Notation::Dfd } else { Notation::Idef0 }),
            &output,
        ),
        Some(Command::ProjectFiles(ProjectFilesCmd::Merge {
            base,
            local,
            remote,
            output,
            prefer,
        })) => team_cli::merge_into(
            &load(&base)?,
            &load(&local)?,
            &load(&remote)?,
            &output,
            prefer,
            &mut output_stream,
        ),
        Some(Command::ProjectFiles(ProjectFilesCmd::ImportH2 {
            input,
            offset,
            files,
            output,
            team_dir,
            title,
            review_access,
            json,
        })) => {
            let snapshot = tamus::h2::load(&input, files.as_deref(), &offset)?;
            if review_access {
                let plan = snapshot
                    .access_plan()
                    .context("В выгрузке нет таблиц участников и групп Ramus")?;
                serde_json::to_writer_pretty(&mut output_stream, plan)?;
                writeln!(output_stream)?;
                return Ok(());
            }
            if let Some(path) = &output {
                snapshot.save(path)?;
            } else if let Some(path) = &team_dir {
                snapshot.create_team(path, title.as_deref().context("Укажите --title")?)?;
            }
            if json {
                writeln!(
                    output_stream,
                    "{}",
                    serde_json::to_string_pretty(&snapshot.review)?
                )?;
            } else {
                writeln!(output_stream, "{}", snapshot.review.summary())?;
                if let Some(path) = output {
                    writeln!(output_stream, "Копия сохранена · {}", path.display())?;
                } else if let Some(folder) = team_dir {
                    writeln!(
                        output_stream,
                        "Создан общий проект без действующих ключей · {}",
                        folder.display()
                    )?;
                } else {
                    writeln!(
                        output_stream,
                        "Только проверка. Для локальной копии укажите --output, для общего проекта из серверной базы — --team-dir и --title."
                    )?;
                }
            }
            Ok(())
        }
        Some(Command::ProjectFiles(ProjectFilesCmd::RamusCopy {
            input,
            output,
            safe_decimals,
            ramus_202,
            owner_catalogs,
            json,
        })) => {
            let mut p = load(&input)?;
            let added = add_owner_catalogs(&mut p, &owner_catalogs)?;
            let review = p.ramus_review()?;
            if let Some(path) = &output {
                if ramus_202 {
                    p.write_ramus202_copy(path)?;
                } else if safe_decimals {
                    p.write_ramus_decimal_copy(path)?;
                } else {
                    p.write_ramus_copy(path)?;
                }
            }
            if json {
                writeln!(output_stream, "{}", serde_json::to_string_pretty(&review)?)?;
            } else {
                writeln!(output_stream, "{}", review.summary())?;
                if !owner_catalogs.is_empty() {
                    writeln!(
                        output_stream,
                        "Добавлено классификаторов ответственных для проверки · {added}"
                    )?;
                }
                if review.manual_owners > 0 {
                    writeln!(
                        output_stream,
                        "Чтобы проверить назначение по механизмам, укажите --owner-catalog и имя классификатора."
                    )?;
                }
                if let Some(path) = output {
                    if safe_decimals {
                        writeln!(
                            output_stream,
                            "В копии задан разделитель для дробных констант Eval · {}",
                            review.decimals.literals
                        )?;
                    }
                    writeln!(output_stream, "Копия сохранена · {}", path.display())?;
                } else {
                    writeln!(
                        output_stream,
                        "Только проверка. Для записи копии укажите --output."
                    )?;
                }
            }
            Ok(())
        }
        Some(Command::ProjectFiles(ProjectFilesCmd::CheckCopy { input, json })) => {
            let trial = load(&input)?.check_copy()?;
            if json {
                let report = serde_json::json!({
                    "intact": trial.intact(),
                    "details": &trial,
                });
                serde_json::to_writer_pretty(&mut output_stream, &report)?;
                writeln!(output_stream)?;
            } else {
                writeln!(output_stream, "{}", trial.summary())?;
            }
            ensure!(trial.intact(), "Данные пробной копии не совпадают");
            Ok(())
        }
        Some(Command::ProjectFiles(ProjectFilesCmd::Info { input })) => {
            let p = load(&input).with_context(|| format!("Ошибка в {}", input.display()))?;
            for entry in p.model_tree() {
                let indent = "  ".repeat(entry.depth.min(50));
                let Some(m) = p.model(entry.key) else {
                    writeln!(
                        output_stream,
                        "{indent}Папка #{}  {}",
                        entry.key, entry.name
                    )?;
                    continue;
                };
                writeln!(
                    output_stream,
                    "{indent}Модель #{}  {} · {} · {}",
                    m.root, m.name, m.project, m.author
                )?;
                for n in m.tree() {
                    let stats = m
                        .pages
                        .get(&n.id)
                        .map(|p| {
                            format!(
                                "{} · блоков {} · стрелок {}",
                                p.notation.title(),
                                p.blocks.len(),
                                p.arrows.len()
                            )
                        })
                        .unwrap_or_default();
                    writeln!(
                        output_stream,
                        "{}{}  {}  {stats}",
                        "  ".repeat((n.depth + entry.depth).min(50)),
                        n.code,
                        n.name
                    )?;
                }
            }
            for q in p.catalogs() {
                writeln!(
                    output_stream,
                    "Классификатор #{}  {}  ·  элементов {}",
                    q.qualifier(),
                    q.get("QUALIFIER_NAME"),
                    p.db.items(q.qualifier()).len()
                )?;
            }
            for a in p.db.rows("attributes").iter().filter(|a| {
                !a.flag("ATTRIBUTE_SYSTEM") && a.get("ATTRIBUTE_TYPE_NAME") == "ElementList"
            }) {
                writeln!(
                    output_stream,
                    "Матрица #{}  {}",
                    a.attr(),
                    a.get("ATTRIBUTE_NAME")
                )?;
            }
            for e in p.db.charts() {
                writeln!(
                    output_stream,
                    "{} #{}  {}",
                    if e.set {
                        "Набор графиков"
                    } else {
                        "График"
                    },
                    e.id,
                    e.name
                )?;
            }
            for r in p.db.reports() {
                writeln!(output_stream, "Отчёт #{}  {}  ·  {}", r.id, r.name, r.kind)?;
            }
            let data = p.to_database()?;
            writeln!(
                output_stream,
                "Моделей: {} · элементов: {} · вложенных файлов: {}",
                p.models.len(),
                data.rows("elements").len(),
                data.files().count()
            )?;
            Ok(())
        }
        Some(Command::Charts(ChartsCmd::Chart {
            input,
            output,
            name,
        })) => {
            let p = load(&input)?;
            if output.exists() {
                bail!("Файл уже существует: {}", output.display())
            }
            let id = p.db.chart_id(&name)?;
            write_new(&output, &p.db.export_chart(id, &extension(&output))?)
        }
        Some(Command::Charts(ChartsCmd::AddChart {
            input,
            output,
            name,
            catalog,
            key,
            value,
            kind,
            x_label,
            y_label,
        })) => {
            use tamus::chart::{Chart, Kind, Source};
            let mut p = load(&input)?;
            let q = p
                .report_sources()
                .into_iter()
                .find(|r| {
                    r.get("QUALIFIER_NAME") == catalog || format!("#{}", r.qualifier()) == catalog
                })
                .context("Нет классификатора")?
                .qualifier();
            let field = |s: &str| {
                p.db.columns(q)
                    .into_iter()
                    .find(|a| a.get("ATTRIBUTE_NAME") == s || format!("#{}", a.attr()) == s)
                    .map(|a| a.attr())
                    .with_context(|| format!("Нет поля «{s}»"))
            };
            let source = Source::new(&p.db, q)?;
            let mut chart = Chart::new(
                Kind::parse(&kind)?,
                source,
                field(&key)?,
                value.iter().map(|s| field(s)).collect::<Result<Vec<_>>>()?,
            );
            chart.x_label = x_label;
            chart.y_label = y_label;
            let id = p.add_chart(&name, &chart)?;
            p.db.chart_svg(id)?;
            save(&p, &output)
        }
        Some(Command::Charts(ChartsCmd::AddChartSet {
            input,
            output,
            name,
            chart,
        })) => {
            let mut p = load(&input)?;
            let ids = chart
                .iter()
                .map(|s| p.db.chart_id(s))
                .collect::<Result<Vec<_>>>()?;
            p.add_chart_set(&name, &tamus::chart::layout(&ids))?;
            save(&p, &output)
        }
        Some(Command::Reports(ReportsCmd::ReportLinks {
            input,
            output,
            xml_catalogs,
        })) => {
            let mut p = load(&input)?;
            let review = p.review_report_links()?;
            println!(
                "JSSP по имени {}   ·   Можно заменить в JSSP {}   ·   Проверьте вручную {}",
                review.named, review.replacements, review.warnings
            );
            for item in &review.items {
                println!(
                    "{} (#{})   ·   {}   ×{}",
                    p.db.label(item.caller),
                    item.caller,
                    item.detail(&p.db),
                    item.count
                );
            }
            if !xml_catalogs && review.xml_catalogs() > 0 {
                println!(
                    "XML · Qualifiers → Catalogs · {} · для отдельной копии добавьте --xml-catalogs --output ФАЙЛ",
                    review.xml_catalogs()
                );
            }
            if let Some(path) = output {
                if xml_catalogs {
                    let count = p.use_xml_catalogs()?;
                    save_transfer(&p, &path)?;
                    println!("Заменено связей XML в копии {count}");
                } else {
                    let count = p.use_report_names()?;
                    save_transfer(&p, &path)?;
                    println!("Заменено ссылок в копии {count}");
                }
            }
            Ok(())
        }
        Some(Command::Reports(ReportsCmd::Report {
            input,
            output,
            name,
            elements,
        })) => {
            let p = load(&input)?;
            if output.exists() {
                bail!("Файл уже существует: {}", output.display())
            }
            let id = p.db.report_id(&name)?;
            let ext = extension(&output);
            let bytes = if ext == "xml" {
                p.report_xml_output(id, &elements)?
            } else if ext == "jssp" {
                p.db.jssp(id)?.as_bytes().to_vec()
            } else {
                p.generate_report(id, &elements)?.export(&ext)?
            };
            write_new(&output, &bytes)
        }
        Some(Command::Reports(ReportsCmd::AddReport {
            input,
            output,
            name,
            catalog,
            template,
            passport,
            docbook,
        })) => {
            let mut p = load(&input)?;
            let q = catalog
                .map(|name| {
                    p.report_sources()
                        .into_iter()
                        .find(|r| {
                            r.get("QUALIFIER_NAME") == name || format!("#{}", r.qualifier()) == name
                        })
                        .map(|r| r.qualifier())
                        .context("Не найден источник отчёта")
                })
                .transpose()?;
            if passport {
                let body = p.process_passport(q.context("Укажите модель")?)?;
                p.add_jssp(-1, &name, &body, q, false)?;
                return save(&p, &output);
            }
            let form = if let Some(source) = template {
                let bytes = tamus::storage::read_file(&source)?;
                if extension(&source) == "jssp" {
                    p.add_jssp(
                        -1,
                        &name,
                        std::str::from_utf8(&bytes).context("Нужен шаблон UTF-8")?,
                        q,
                        docbook,
                    )?;
                    return save(&p, &output);
                }
                ensure!(
                    !docbook && q.is_none(),
                    "В XML-шаблоне источник задан внутри файла. Параметры --catalog и --docbook вместе с шаблоном применимы только к JSSP"
                );
                tamus::report::Template::parse(&bytes)?
            } else {
                p.standard_report(q.context("Укажите источник данных")?)?
            };
            p.add_report(-1, &name, &form)?;
            save(&p, &output)
        }
        Some(Command::ProjectFiles(ProjectFilesCmd::Compare {
            before,
            after,
            json,
            summary,
        })) => {
            let old = load(&before)?;
            let new = load(&after)?;
            let diff = old.compare(&new)?;
            if json {
                serde_json::to_writer_pretty(&mut output_stream, &diff)?;
                writeln!(output_stream)?;
            } else {
                writeln!(output_stream, "{}", diff.summary())?;
                if !summary {
                    for change in diff.changes {
                        writeln!(
                            output_stream,
                            "{} · {} #{} · {} · {}",
                            change.state.title(),
                            change.kind.title(),
                            change.id,
                            change.title,
                            change.context
                        )?;
                        for field in change.fields {
                            let text = |v: Option<String>| {
                                v.unwrap_or_else(|| "—".into()).replace(['\n', '\r'], " ")
                            };
                            writeln!(
                                output_stream,
                                "    {}   {} → {}",
                                field.name,
                                text(field.before),
                                text(field.after)
                            )?;
                        }
                    }
                }
            }
            Ok(())
        }
        Some(Command::Inspect(InspectCmd::Links {
            input,
            query,
            to,
            structure,
            json,
        })) => {
            let p = load(&input)?;
            let n = tamus::navigator::Navigator::new(&p);
            let start = n.resolve(&query)?;
            let from = n.entry(start).context("Нет исходного объекта")?;
            let steps = if let Some(target) = to.as_deref() {
                let end = n.resolve(target)?;
                n.path(start, end, structure)
                    .context("Цепочка связей не найдена")?
            } else {
                n.links(start).collect::<Vec<_>>()
            };
            if json {
                let result = serde_json::json!({"origin":from,"path":to.is_some(),"links":steps.iter().map(|l|serde_json::json!({
                    "relation":l.relation,"role":l.role,"inbound":l.inbound,"entry":n.entry(l.target),
                })).collect::<Vec<_>>()});
                writeln!(output_stream, "{}", serde_json::to_string_pretty(&result)?)?;
            } else {
                writeln!(output_stream, "{}  ·  {}", from.label(), from.context)?;
                for (i, link) in steps.iter().enumerate() {
                    if let Some(item) = n.entry(link.target) {
                        let prefix = if to.is_some() {
                            format!("{}.", i + 1)
                        } else {
                            if link.inbound { "←" } else { "→" }.to_owned()
                        };
                        writeln!(
                            output_stream,
                            "  {prefix}  {}  ·  {}  ·  {}",
                            link.role,
                            item.label(),
                            item.context
                        )?;
                    }
                }
                writeln!(output_stream, "Связей {}", steps.len())?;
            }
            Ok(())
        }
        Some(Command::Inspect(InspectCmd::Trace {
            input,
            model,
            page,
            arrow,
            json,
        })) => {
            let project = load(&input)?;
            let code = page.map(|p| p.trim().replace(['А', 'а'], "A").to_ascii_uppercase());
            let sheet_id = selected_node(&project, model, code.as_deref())?;
            let m = &project.models[model - 1];
            let sheet = m
                .pages
                .get(&sheet_id)
                .context("У процесса нет дочернего листа")?;
            let needle = arrow.trim().to_lowercase();
            let id = needle
                .strip_prefix('#')
                .and_then(|n| n.parse::<tamus::Id>().ok());
            let mut matching = sheet.arrows.iter().filter(|a| {
                id.map_or_else(|| a.name.trim().to_lowercase() == needle, |n| n == a.id)
            });
            let first = matching.next().context("На листе нет такой стрелки")?;
            let other: Vec<_> = matching.map(|a| format!("#{}", a.id)).collect();
            if !other.is_empty() {
                bail!(
                    "На листе несколько таких стрелок. Укажите номер в кавычках — #{}, {}",
                    first.id,
                    other.join(", ")
                );
            }
            let trace = m.trace(sheet_id, first.id)?;
            if json {
                writeln!(output_stream, "{}", serde_json::to_string_pretty(&trace)?)?;
            } else {
                write!(output_stream, "{trace}")?;
            }
            Ok(())
        }
        Some(Command::Inspect(InspectCmd::Find {
            input,
            query,
            json,
            limit,
        })) => {
            let p = load(&input)?;
            let index = tamus::search::Index::new(&p);
            let hits = index.search(&query, None);
            let total = hits.len();
            let results = hits
                .iter()
                .take(limit.unwrap_or(total))
                .map(|h| &index.entries[h.index])
                .collect::<Vec<_>>();
            if json {
                writeln!(output_stream, "{}", serde_json::to_string_pretty(&results)?)?;
            } else {
                for entry in results {
                    writeln!(output_stream, "{}  ·  {}", entry.label(), entry.context)?;
                }
                writeln!(output_stream, "Найдено {total}")?;
            }
            Ok(())
        }
        Some(Command::Inspect(InspectCmd::Check { input, json })) => {
            let p = load(&input)?;
            let mut issues = p.models.iter().flat_map(|m| m.issues()).collect::<Vec<_>>();
            issues.sort_by_key(|i| i.severity == tamus::validate::Severity::Hint);
            if json {
                writeln!(output_stream, "{}", serde_json::to_string_pretty(&issues)?)?;
            } else {
                for i in &issues {
                    writeln!(
                        output_stream,
                        "Лист {} · {} · {}\n  {}",
                        i.page,
                        i.severity.title(),
                        i.message,
                        i.rule.advice()
                    )?;
                }
                writeln!(output_stream, "Замечаний: {}", issues.len())?;
            }
            Ok(())
        }
        Some(Command::Structure(StructureCmd::Organize {
            action,
            input,
            output,
            name,
            to,
            parent,
            position,
            dfd,
        })) => {
            let mut p = load(&input)?;
            let tree = p.model_tree();
            let resolve = |label: &str| -> Result<i64> {
                let mut entries = tree
                    .iter()
                    .filter(|e| e.name == label || format!("#{}", e.key) == label);
                let key = entries
                    .next()
                    .with_context(|| format!("Нет модели или папки «{label}»"))?
                    .key;
                if entries.next().is_some() {
                    bail!("Несколько совпадений, укажите номер в виде #123")
                }
                Ok(key)
            };
            let folder = parent.as_deref().map(resolve).transpose()?.unwrap_or(-1);
            let index = position
                .unwrap_or(usize::MAX)
                .checked_sub(1)
                .context("Нумерация с единицы")?;
            if !matches!(action, TreeOperation::Add) && dfd {
                bail!("Укажите --dfd только при добавлении модели")
            }
            if !matches!(action, TreeOperation::Rename) && to.is_some() {
                bail!("Укажите --to только при переименовании")
            }
            if matches!(action, TreeOperation::Remove | TreeOperation::Rename)
                && (position.is_some() || parent.is_some())
            {
                bail!("Для изменения положения используйте move")
            }
            match action {
                TreeOperation::Add => {
                    let key =
                        p.add_model(&name, if dfd { Notation::Dfd } else { Notation::Idef0 })?;
                    if folder >= 0 || position.is_some() {
                        p.move_model_entry(key, folder, index)?;
                    }
                }
                TreeOperation::Folder => {
                    let key = p.add_model_folder(folder, &name)?;
                    if position.is_some() {
                        p.move_model_entry(key, folder, index)?;
                    }
                }
                TreeOperation::Move => p.move_model_entry(resolve(&name)?, folder, index)?,
                TreeOperation::Rename => p.rename_model_entry(
                    resolve(&name)?,
                    &to.context("Укажите новое имя через --to")?,
                )?,
                TreeOperation::Remove => p.delete_model_entry(resolve(&name)?)?,
            }
            save(&p, &output)
        }
        Some(Command::Structure(StructureCmd::Copy {
            input,
            output,
            node,
            model,
            flags,
        })) => {
            let p = load(&input)?;
            let id = selected_node(&p, model, node.as_deref())?;
            let (out, stats) = p.copy_branch(id, flags.options(false))?;
            save_transfer(&out, &output)?;
            writeln!(output_stream, "{stats}")?;
            Ok(())
        }
        Some(Command::Structure(StructureCmd::Paste {
            input,
            source,
            output,
            node,
            model,
            source_model,
            reuse,
            flags,
        })) => {
            let mut p = load(&input)?;
            let src = load(&source)?;
            let source_root = selected_node(&src, source_model, None)?;
            let dest = node
                .as_deref()
                .map(|code| selected_node(&p, model.unwrap_or(1), Some(code)))
                .transpose()?;
            let stats = p.import_model(&src, source_root, dest, flags.options(reuse))?;
            save_transfer(&p, &output)?;
            writeln!(output_stream, "{stats}")?;
            Ok(())
        }
        Some(Command::Structure(StructureCmd::Reflow {
            input,
            output,
            mode,
            page,
            model,
        })) => {
            let mut p = load(&input)?;
            if let Some(code) = page {
                let id = selected_node(&p, model, Some(&code))?;
                mode.apply(p.page_mut(id).context("У процесса нет диаграммы")?)?;
            } else {
                let m = p
                    .models
                    .get_mut(model.wrapping_sub(1))
                    .context("Нет такой модели")?;
                for d in m.pages.values_mut() {
                    mode.apply(d)?;
                }
            }
            save_transfer(&p, &output)
        }
        Some(Command::Structure(StructureCmd::Level {
            action,
            input,
            output,
            node,
            model,
        })) => {
            let mut p = load(&input)?;
            let m = p
                .models
                .get(model.wrapping_sub(1))
                .context("Нет такой модели")?;
            let nodes = m.tree();
            let block = tamus::model::TreeNode::by_code(&nodes, &node)?
                .filter(|n| n.parent >= 0 || matches!(action, LevelOperation::Wrap))
                .context("Укажите код процесса из дерева модели")?;
            let (page, id) = (block.parent, block.id);
            match action {
                LevelOperation::Wrap => {
                    p.wrap_sheet(id)?;
                }
                LevelOperation::Insert => {
                    p.insert_level(page, id)?;
                }
                LevelOperation::Remove => p.remove_level(page, id)?,
                LevelOperation::Sync => {
                    p.sync_interfaces(page, id)?;
                }
                LevelOperation::Center => {
                    p.page_mut(page).context("Нет листа")?.center_ports(id)?;
                }
                LevelOperation::Style => {
                    p.apply_style(page, id)?;
                }
                LevelOperation::StyleFont => {
                    p.apply_process_style(page, id, tamus::hierarchy::BlockStyle::FONT)?;
                }
                LevelOperation::StyleBackground => {
                    p.apply_process_style(page, id, tamus::hierarchy::BlockStyle::BACKGROUND)?;
                }
                LevelOperation::StyleForeground => {
                    p.apply_process_style(page, id, tamus::hierarchy::BlockStyle::FOREGROUND)?;
                }
            }
            save(&p, &output)
        }
        Some(Command::Inspect(InspectCmd::Web {
            input,
            output,
            attachments,
        })) => {
            if output.exists() {
                bail!("Файл уже существует: {}", output.display())
            }
            if !matches!(extension(&output).as_str(), "html" | "htm") {
                bail!("Укажите расширение .html")
            }
            let html = load(&input)?.web(tamus::web::WebOptions { attachments })?;
            write_new(&output, html.as_bytes())
        }
        Some(Command::Inspect(InspectCmd::Images {
            input,
            output,
            model,
            page,
            branch,
            format,
            width,
            ramus_size,
        })) => {
            let p = load(&input)?;
            let m = p
                .models
                .get(model.wrapping_sub(1))
                .context("Нет такой модели")?;
            let sheets = tamus::printing::sheets(m);
            let selected = if let Some(code) = branch {
                tamus::printing::branch(&sheets, selected_node(&p, model, Some(&code))?)
            } else if page.is_empty() {
                sheets.into_iter().map(|n| n.id).collect()
            } else {
                page.iter()
                    .map(|code| selected_node(&p, model, Some(code)))
                    .collect::<Result<_>>()?
            };
            use tamus::render::batch::{Batch, Size};
            let size = if ramus_size {
                Size::ramus(width)?
            } else {
                Size::width(width)?
            };
            let batch = Batch::with_size(m, &selected, format, size)?;
            batch.write(m, &output, |_, _| true)?;
            println!("Сохранено изображений · {}", batch.images().len());
            Ok(())
        }
        Some(Command::Inspect(InspectCmd::Export {
            input,
            output,
            model,
            page,
            all,
            scale,
        })) => {
            let p = load(&input)?;
            if matches!(extension(&output).as_str(), "html" | "htm") {
                if model.is_some() || page.is_some() {
                    bail!("В HTML выводится весь проект. Уберите --model и --page")
                }
                if output.exists() {
                    bail!("Файл уже существует: {}", output.display())
                }
                return write_new(&output, p.web(Default::default())?.as_bytes());
            }
            let m = p
                .models
                .get(model.unwrap_or(1).wrapping_sub(1))
                .context("Нет такой модели")?;
            let ext = output
                .extension()
                .and_then(|v| v.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if output.exists() {
                bail!("Файл уже существует: {}", output.display())
            }
            let bytes = if ext == "idl" {
                if page.is_some() || all {
                    bail!("В IDL выводится одна модель целиком. Уберите --page и --all")
                }
                m.idl(Default::default())?
            } else if all {
                if ext != "pdf" {
                    bail!("Для --all выберите PDF")
                }
                let ids = m
                    .tree()
                    .into_iter()
                    .filter(|n| {
                        n.id == m.root || m.pages.get(&n.id).is_some_and(|d| d.has_content())
                    })
                    .map(|n| n.id)
                    .collect::<Vec<_>>();
                tamus::render::pdf(m, &ids)?
            } else {
                let id = match page {
                    None => m.root,
                    Some(code) => {
                        tamus::model::TreeNode::by_code(&m.tree(), &code)?
                            .context("Нет такого листа")?
                            .id
                    }
                };
                tamus::render::export(m, id, &ext, scale)?
            };
            write_new(&output, &bytes)
        }
        Some(Command::Reports(ReportsCmd::MatrixImport {
            input,
            table,
            matrix,
            sheet,
            replace,
            clear_blanks,
            output,
        })) => {
            let mut p = load(&input)?;
            let index = sheet
                .checked_sub(1)
                .context("Нумерация листов начинается с 1")?;
            let grid = TableFile::open(&table)?.matrix_grid(index)?;
            let block = MatrixBlock::from_grid(grid)?;
            let options = MatrixOptions {
                headers: true,
                replace,
                clear_blanks,
            };
            let plan = block.plan(&p.db, matrix, (-1, -1), options)?;
            // Exercise the same schema and formula validations in a dry run.
            plan.apply(&mut p.db)?;
            writeln!(
                output_stream,
                "Матрица #{matrix} · добавить {} · заменить {} · снять {} · защищено {}",
                plan.added, plan.replaced, plan.removed, plan.kept
            )?;
            if let Some(path) = output {
                save_transfer(&p, &path)?;
            } else {
                writeln!(
                    output_stream,
                    "Только проверка. Для записи копии укажите --output."
                )?;
            }
            Ok(())
        }
        Some(Command::Reports(ReportsCmd::Import {
            input,
            output,
            project,
            name,
            sheet,
            all_sheets,
        })) => {
            let mut p = project
                .as_deref()
                .map(load)
                .transpose()?
                .unwrap_or_else(Project::empty);
            if all_sheets {
                let tables = TableFile::open(&input)?.read_visible()?;
                let group = input.file_stem().unwrap_or_default().to_string_lossy();
                p.import_grids(&tables, name.as_deref().unwrap_or(&group))?;
            } else {
                let table = Grid::open(
                    &input,
                    sheet
                        .checked_sub(1)
                        .context("Нумерация листов начинается с 1")?,
                )?;
                p.import_grid(&table, name.as_deref().unwrap_or(&table.title))?;
            }
            save(&p, &output)
        }
        Some(Command::Reports(ReportsCmd::Table {
            input,
            output,
            catalog,
            matrix,
            price_history,
            prices_on,
        })) => {
            if output.exists() {
                bail!("Файл уже существует: {}", output.display())
            }
            let p = load(&input)?;
            let ext = extension(&output);
            let bytes = if let Some(attr) = matrix {
                Grid::matrix(&p.db, attr)?.bytes(&ext)?
            } else {
                let root = catalog
                    .map(|name| {
                        p.report_sources()
                            .into_iter()
                            .find(|q| {
                                q.get("QUALIFIER_NAME") == name
                                    || format!("#{}", q.qualifier()) == name
                            })
                            .map(|q| q.qualifier())
                            .context("Нет классификатора с таким именем")
                    })
                    .transpose()?;
                if price_history || prices_on.is_some() {
                    p.price_grid(root, prices_on.as_deref())?.bytes(&ext)?
                } else {
                    p.export_catalogs(root, &ext)?
                }
            };
            write_new(&output, &bytes)
        }
        Some(Command::Calculate(CalculateCmd::Eval {
            expression,
            project,
        })) => {
            writeln!(
                output_stream,
                "{}",
                if let Some(file) = project {
                    load(&file)?.db.evaluate(&expression)?
                } else {
                    tamus::formula::evaluate(&expression)?
                }
                .as_text()
            )?;
            Ok(())
        }
        Some(Command::Calculate(CalculateCmd::Recalculate { input, output })) => {
            let mut p = load(&input)?;
            let n = p.recalculate()?;
            save(&p, &output)?;
            writeln!(output_stream, "Пересчитано ячеек · {n}")?;
            Ok(())
        }
        Some(Command::Calculate(CalculateCmd::Formula {
            input,
            output,
            catalog,
            column,
            element,
            expression,
            manual,
        })) => {
            use tamus::formula::Target;
            let mut p = load(&input)?;
            let qualifier = p
                .report_sources()
                .into_iter()
                .find(|r| {
                    r.get("QUALIFIER_NAME") == catalog || format!("#{}", r.qualifier()) == catalog
                })
                .context("Нет такого классификатора")?
                .qualifier();
            let attribute = p
                .db
                .columns(qualifier)
                .into_iter()
                .find(|r| r.get("ATTRIBUTE_NAME") == column || format!("#{}", r.attr()) == column)
                .context("Нет такого столбца")?
                .attr();
            let target = if let Some(name) = element {
                let mut options = p.db.items(qualifier).into_iter().filter(|r| {
                    r.get("ELEMENT_NAME") == name || format!("#{}", r.element()) == name
                });
                let element = options.next().context("Нет такого элемента")?.element();
                if options.next().is_some() {
                    bail!("Несколько элементов с этим именем. Укажите #номер")
                }
                Target::Cell { element, attribute }
            } else {
                Target::Column {
                    qualifier,
                    attribute,
                }
            };
            let n = p.set_formula(target, &expression, !manual)?;
            save(&p, &output)?;
            writeln!(output_stream, "Пересчитано ячеек · {n}")?;
            Ok(())
        }
        Some(Command::Calculate(CalculateCmd::Convert {
            input,
            output,
            encoding,
        })) => {
            let from = extension(&input) == "idl";
            let to = extension(&output) == "idl";
            if encoding.is_some() && !from && !to {
                bail!("Параметр --encoding применим только к IDL")
            }
            let p = if from && !to && encoding.is_some() {
                Project::from_idl(
                    &tamus::storage::read_file(&input)?,
                    encoding.map(Into::into),
                )?
            } else {
                load(&input)?
            };
            if to {
                if output.exists() {
                    bail!("Файл уже существует: {}", output.display())
                }
                if p.models.len() != 1 {
                    bail!("Укажите одну модель через export --model")
                }
                let bytes = p.models[0].idl(encoding.map(Into::into).unwrap_or_default())?;
                write_new(&output, &bytes)
            } else {
                save(&p, &output)
            }
        }
        #[cfg(feature = "desktop")]
        None => desktop::run(cli.file),
        #[cfg(not(feature = "desktop"))]
        None => {
            use clap::CommandFactory;
            Cli::command().print_help()?;
            Ok(())
        }
    }
}
