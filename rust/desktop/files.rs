use super::*;
mod export;
mod source;
use directories::ProjectDirs;
pub(super) use export::{Export, Saved, check_destination, filename, native_available};
use serde::{Deserialize, Serialize};
pub(super) use source::{Opening, Source, SourceKind};
use std::fs;
use tamus::{storage::write_file, templates::Example, working::WorkingCopy};

#[derive(Clone, Debug)]
pub(super) enum Request {
    Open(PathBuf),
    Shared,
    Recover(PathBuf),
    New(String, Notation),
    Demo,
    Assistant,
    Example(Example),
    Home,
    Quit,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FileTask {
    Open,
    Compare,
    RamusCopy,
    Ramus202Copy,
    RamusDecimalCopy,
    Save,
    Print,
    Export(&'static str, bool),
    Idl(tamus::idl::Encoding),
    Import(Option<Id>),
    ImportCatalogs,
    Branch(Id, tamus::transfer::Options),
}
impl FileTask {
    fn is_ramus_copy(self) -> bool {
        matches!(
            self,
            Self::RamusCopy | Self::RamusDecimalCopy | Self::Ramus202Copy
        )
    }
    fn is_open(self) -> bool {
        matches!(
            self,
            Self::Open | Self::Compare | Self::Import(_) | Self::ImportCatalogs
        )
    }
    fn ext(self) -> &'static str {
        match self {
            Self::Open
            | Self::Compare
            | Self::RamusCopy
            | Self::Ramus202Copy
            | Self::RamusDecimalCopy
            | Self::Import(_)
            | Self::ImportCatalogs
            | Self::Branch(..) => "rsf",
            Self::Save => "tamus",
            Self::Print => "pdf",
            Self::Export(ext, _) => ext,
            Self::Idl(_) => "idl",
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::Open => "Открыть проект",
            Self::Compare => "Выберите предыдущую версию проекта",
            Self::Import(_) => "Вставить из файла",
            Self::ImportCatalogs => "Классификаторы из другого проекта",
            Self::Branch(..) => "Копировать в файл",
            Self::Save => "Сохранить проект Tamus",
            Self::Export("tamus", _) => "Экспортировать копию проекта Tamus",
            Self::RamusCopy => "Сохранить новую копию для Java Ramus",
            Self::Ramus202Copy => "Ramus 2.0.2 · даты с точностью до минуты",
            Self::RamusDecimalCopy => "Сохранить копию с явным разделителем дробей",
            Self::Print => "Сохранить выбранные листы в PDF",
            Self::Export(_, _) | Self::Idl(_) => "Экспортировать",
        }
    }
}

pub(super) enum Dialog {
    Model {
        create: bool,
        parent: Id,
        name: String,
        notation: Notation,
    },
    Confirm(Request),
    DiscardCopy(autosave::Candidate),
    DeleteTree,
    Decompose(decompose::Form),
    Templates(Box<templates::Browse>),
    Images(Box<images::Form>),
    SaveSheet(Box<templates::Save>),
    Processes(Box<processes::Form>),
    Readers(readers::Form),
    Dates(Box<dates::Form>),
    Owners(owners::Form),
    CheckCopy(Box<trial::Form>),
    RamusCopy(Box<tamus::compatibility::Review>),
    H2(Box<h2::Form>),
    Version(versions::Action),
    Team,
    Admin(Box<admin::Desk>),
    Print,
    Web(bool),
    Browser(Box<browser::Form>),
    Preview(preview::Form),
    Settings(Box<settings::Form>),
    ProjectOptions(Box<project_options::Form>),
    Idl(tamus::idl::Encoding),
    Path {
        task: FileTask,
        text: String,
    },
    Overwrite {
        task: FileTask,
        path: PathBuf,
    },
    ExportPath(Box<Export>),
    Error(String),
    Help(guide::Guide),
    Quick,
    About,
    Update,
    Data(catalog::Form),
    CombineItems(Box<catalog::Combine>),
    RelocateItems(Box<catalog::Relocation>),
    CatalogIcons(Box<catalog::IconDraft>),
    CatalogGroup(Box<catalog::GroupDraft>),
    CatalogOptions(Box<catalog::CatalogOptions>),
    Grouping(Box<catalog::HierarchyDraft>),
    Attributes(Box<catalog::AttributeLibrary>),
    Names(Box<catalog::NameDraft>),
    RemoveCatalogs(Box<catalog::RemovalDraft>),
    Unlinked(Box<catalog::Unlinked>),
    CellHistory(Box<catalog::CellHistory>),
    TransformCatalog(Box<catalog::CatalogTransformDraft>),
    MatrixManager(Box<catalog::matrix::Manager>),
    MatrixLabels(Box<catalog::matrix::Labels>),
    MatrixPaste(Box<catalog::matrix::Paste>),
    Raci(Box<catalog::matrix::Raci>),
    ImportWorkbook(Box<catalog::WorkbookDraft>),
    Description(Box<catalog::DescriptionDraft>),
    Attachment(Box<catalog::Attachment>),
    Reference(Box<catalog::ReferenceSelector>),
    ChartCell(Box<catalog::ChartCell>),
    Prices(Box<catalog::PriceDraft>),
    PriceList(Box<catalog::PriceList>),
    Formula(formulas::FormulaEditor),
    Console(Box<console::Console>),
    Script(Box<scripts::Draft>),
    ReportSource(Source),
    Report(Box<reports::ReportDialog>),
    ReportLinks(Box<reports::LinkDialog>),
    ReportTable(Box<reports::TablePicker>),
    ChartSource(Source),
    Chart(Box<charts::ChartAction>),
    Levels(hierarchy::Action),
    Transfer(Box<transfer::Form>),
    Exchange(Box<exchange::Form>),
    TableRows(Box<catalog::TableTransfer>),
    Organize(organize::Form),
    Stream(Box<streams::Draft>),
    StreamRegister(Box<streams::Register>),
    JoinArrows(Box<streams::Join>),
    Appearance(style_copy::Form),
}

impl Dialog {
    pub(super) fn guard_draft(&mut self) -> bool {
        match self {
            Dialog::Admin(d) => d.guard(),
            Dialog::H2(d) => d.writing(),
            Dialog::MatrixManager(d) => d.guard(),
            Dialog::MatrixLabels(d) => d.guard(),
            Dialog::Console(d) => d.guard(),
            Dialog::Script(d) => d.guard(),
            Dialog::Templates(f) => f.guard(),
            Dialog::Settings(f) => f.guard(),
            Dialog::ProjectOptions(f) => f.guard(),
            Dialog::Images(f) => f.busy(),
            Dialog::Stream(d) => d.guard(),
            Dialog::Grouping(d) => d.guard(),
            Dialog::CatalogOptions(d) => d.guard(),
            Dialog::Attributes(d) => d.guard(),
            Dialog::RemoveCatalogs(d) => d.guard(),
            Dialog::Readers(f) => f.guard(),
            Dialog::Dates(f) => f.guard(),
            Dialog::Description(f) => f.guard(),
            Dialog::Attachment(f) => f.guard(),
            Dialog::Prices(f) => f.guard(),
            Dialog::Data(f) => f.guard(),
            _ => false,
        }
    }

    pub fn model(create: bool) -> Self {
        Self::Model {
            create,
            parent: -1,
            name: String::new(),
            notation: Notation::Idef0,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub providers: Vec<tamus::assistant::provider::Profile>,
    pub dark: bool,
    pub options: settings::Options,
    pub panels: panels::LayoutState,
    // Settings saved before this choice existed retain their explicit mode.
    #[serde(default)]
    pub follow_system: bool,
    pub tree: bool,
    pub inspector: bool,
    pub grid: bool,
    pub original_sheet: bool,
    pub ramus_keys: bool,
    pub snap: bool,
    pub guides: bool,
    pub recent: Vec<PathBuf>,
    pub pinned: Vec<PathBuf>,
    pub opened: std::collections::BTreeMap<PathBuf, i64>,
    pub author: String,
    pub keep_versions: bool,
    pub html_editor: Option<PathBuf>,
    #[serde(skip)]
    pub dir: Option<PathBuf>,
    #[serde(skip)]
    pub recovery: Vec<autosave::Candidate>,
    #[serde(skip, default = "nonce")]
    pub(super) recovery_id: u64,
}
fn nonce() -> u64 {
    fastrand::u64(..)
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            providers: vec![],
            dark: false,
            options: Default::default(),
            panels: Default::default(),
            follow_system: true,
            tree: true,
            inspector: true,
            grid: true,
            original_sheet: false,
            ramus_keys: false,
            snap: true,
            guides: true,
            recent: vec![],
            pinned: vec![],
            opened: Default::default(),
            author: String::new(),
            keep_versions: true,
            html_editor: None,
            dir: None,
            recovery: vec![],
            recovery_id: nonce(),
        }
    }
}
impl Preferences {
    pub(super) fn grid_key(&self) -> Key {
        if self.ramus_keys { Key::N } else { Key::G }
    }
    pub(super) fn tool_keys(&self) -> [(Key, Tool, Glyph, &'static str); 6] {
        let choose = |native, ramus| if self.ramus_keys { ramus } else { native };
        [
            (
                choose(Key::V, Key::Z),
                Tool::Select,
                Glyph::Select,
                "Выбор и перемещение",
            ),
            (choose(Key::B, Key::X), Tool::Block(3), Glyph::Block, "Блок"),
            (choose(Key::A, Key::C), Tool::Arrow, Glyph::Arrow, "Стрелка"),
            (
                choose(Key::L, Key::V),
                Tool::Leader,
                Glyph::Leader,
                "Выноска подписи",
            ),
            (choose(Key::T, Key::B), Tool::Note, Glyph::Note, "Надпись"),
            (Key::H, Tool::Pan, Glyph::Hand, "Панорамирование"),
        ]
    }
    pub fn load() -> Self {
        let Some(dirs) = ProjectDirs::from("org", "Tamus", "Tamus") else {
            return Self::default();
        };
        Self::from_dir(dirs.data_local_dir().to_owned())
    }
    pub(super) fn from_dir(dir: PathBuf) -> Self {
        let mut prefs = fs::read(dir.join("preferences.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Self>(&b).ok())
            .unwrap_or_default();
        if fs::create_dir_all(&dir).is_ok() {
            prefs.dir = Some(dir);
            prefs.refresh_copies();
        }
        prefs
    }
    pub(super) fn refresh_copies(&mut self) {
        let Some(dir) = self.dir.as_ref() else {
            return;
        };
        self.recovery = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter_map(autosave::Candidate::read)
            .collect();
        self.recovery.sort_by_key(|p| std::cmp::Reverse(p.modified));
    }
    fn remember(&mut self, path: &Path) {
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_owned());
        self.recent.retain(|p| p != &canonical);
        self.opened
            .insert(canonical.clone(), chrono::Utc::now().timestamp());
        self.recent.insert(0, canonical);
        self.trim_recent();
    }
    fn trim_recent(&mut self) {
        let mut count = 0;
        self.recent.retain(|p| {
            if self.pinned.contains(p) {
                return true;
            }
            count += 1;
            count <= 12
        });
        self.opened.retain(|p, _| self.recent.contains(p));
        self.persist();
    }
    pub fn home_files(&self) -> Vec<PathBuf> {
        self.pinned
            .iter()
            .chain(self.recent.iter().filter(|p| !self.pinned.contains(p)))
            .cloned()
            .collect()
    }
    pub fn toggle_pin(&mut self, path: &Path) {
        if self.pinned.iter().any(|p| p == path) {
            self.pinned.retain(|p| p != path);
            self.recent.retain(|p| p != path);
            self.recent.insert(0, path.to_owned());
        } else if self.recent.iter().any(|p| p == path) {
            self.pinned.insert(0, path.to_owned());
        }
        self.trim_recent();
    }
    pub fn forget(&mut self, path: &Path) {
        self.pinned.retain(|p| p != path);
        self.recent.retain(|p| p != path);
        self.opened.remove(path);
        self.persist();
    }
    pub fn persist(&self) {
        let _ = self.try_persist();
    }
    pub(super) fn try_persist(&self) -> Result<()> {
        if let Some(dir) = &self.dir {
            write_file(
                &dir.join("preferences.json"),
                &serde_json::to_vec_pretty(self)?,
            )
            .context("Не удалось записать настройки Tamus")?;
        }
        Ok(())
    }
    pub(super) fn backup(&self) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| {
            d.join(format!(
                "recovery-{}-{:016x}.rsf",
                std::process::id(),
                self.recovery_id
            ))
        })
    }
}

impl Editor {
    pub(super) fn display_name(&self) -> String {
        self.file
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .or_else(|| self.team.title())
            .or_else(|| self.doc.model().map(|m| m.name.clone()))
            .unwrap_or_else(|| "Новый проект".into())
    }
    pub(super) fn request(&mut self, action: Request) {
        if self.doc.dirty() {
            self.dialog = Some(Dialog::Confirm(action));
        } else {
            self.accept(action);
        }
    }
    fn close_local_views(&mut self) {
        self.chat.close_project();
        self.saved_at = None;
        self.stop_preview();
        // Another project may also start at revision zero. Drop the
        // receiver before changing the editor session.
        if matches!(self.dialog, Some(Dialog::CheckCopy(_))) {
            self.dialog = None;
        }
    }

    fn accept(&mut self, action: Request) {
        let mut example = None;
        let mut working = None;
        let shared = matches!(action, Request::Shared);
        let assistant = matches!(action, Request::Assistant);
        let (project, path, clean) = match action {
            Request::Open(path) => {
                let Some((p, binding)) = self.result(
                    WorkingCopy::open(&path)
                        .with_context(|| format!("Не удалось открыть {}", path.display())),
                ) else {
                    return;
                };
                let path = if let Some(copy) = binding.as_ref().filter(|b| b.is_directory()) {
                    copy.path().to_owned()
                } else {
                    path
                };
                self.prefs.remember(&path);
                working = binding;
                (p, working.is_some().then_some(path), true)
            }
            Request::Shared => {
                let Some(project) = self.team.take_staged() else {
                    return;
                };
                (project, None, true)
            }
            Request::Recover(path) => {
                let Some(p) = self.result(Project::open(&path)) else {
                    return;
                };
                (p, None, false)
            }
            Request::New(name, kind) => {
                let mut p = Project::new(&name, kind);
                p.models[0].author = self.prefs.author.clone();
                (p, None, false)
            }
            Request::Demo => (Project::demo(), None, true),
            Request::Assistant => (Project::empty(), None, true),
            Request::Example(ex) => {
                let Some(p) = self.result(ex.build()) else {
                    return;
                };
                example = Some(ex);
                (p, None, true)
            }
            Request::Home => {
                self.clear_backup();
                self.prefs.refresh_copies();
                self.close_local_views();
                self.windows.clear();
                self.doc = Session::new(Project::empty(), true);
                self.file = None;
                self.working = None;
                self.versions = Default::default();
                self.team = Default::default();
                self.view = View::Home;
                self.finder = Default::default();
                self.flow = None;
                self.visited = Default::default();
                self.map = Default::default();
                return;
            }
            Request::Quit => {
                self.clear_backup();
                self.close_local_views();
                self.quitting = true;
                return;
            }
        };
        self.clear_backup();
        if !shared {
            self.team = Default::default();
        }
        self.close_local_views();
        self.windows.clear();
        self.doc = Session::new(project, clean);
        if shared {
            self.team.record_version(self.doc.revision());
        }
        self.file = path;
        self.working = working;
        self.versions = Default::default();
        self.view = if self.doc.page().is_some() {
            View::Diagram
        } else {
            View::Catalog
        };
        self.canvas = Canvas::default();
        self.checks = Default::default();
        self.owners = Default::default();
        self.tabs = Default::default();
        self.board = Default::default();
        self.status = None;
        self.clip = None;
        self.pending_move = None;
        self.tree_filter.clear();
        self.finder = Default::default();
        self.flow = None;
        self.folded.clear();
        self.tree_focus = None;
        self.catalog = Default::default();
        self.report = Default::default();
        self.charts = Default::default();
        self.sync_catalog();
        if assistant {
            self.switch(View::Diagram);
            self.board.assistant = true;
            self.set_side(true, true);
        }
        match example {
            Some(Example::Team) => self.switch(View::Matrix),
            Some(Example::Cost) => {
                self.switch(View::Charts);
                if let Some(item) = self.project().db.charts().into_iter().min_by_key(|e| e.id) {
                    self.charts.select(item.id);
                }
            }
            Some(Example::Order) => {
                if let Some(b) = self.doc.page().and_then(|d| d.blocks.first()) {
                    self.show_sheet(b.id, true);
                }
            }
            _ => {}
        }
        self.visited = Default::default();
        self.map = Default::default();
        self.last_save = Instant::now();
    }
    pub(super) fn save(&mut self, save_as: bool) -> bool {
        self.saved_at = None;
        if !save_as && let Some(path) = self.file.clone() {
            return self.save_current(path);
        }
        self.file_task(FileTask::Save)
    }
    fn save_current(&mut self, path: PathBuf) -> bool {
        let Some(copy) = self.working.as_mut() else {
            return false;
        };
        let directory = copy.is_directory();
        let result = copy.save(self.doc.project());
        let Some(saved) = self.result(result) else {
            return false;
        };
        let label = if directory {
            format!(
                "Проект сохранён · Изменено файлов {} · {}",
                saved.changed.len(),
                path.display()
            )
        } else {
            format!("Сохранено · {}", path.display())
        };
        // A failure in local history must not make an already saved
        // document appear unsaved or invalidate its baseline.
        let archive = if self.prefs.keep_versions
            && let Some(data) = saved.previous
            && let Some(store) = self.version_store()
        {
            store.record(&data)
        } else {
            Ok(())
        };
        self.finish_save(path);
        if let Err(e) = archive {
            self.notify(format!("Проект сохранён. История недоступна · {e}"));
        } else {
            self.notify(label);
        }
        true
    }
    fn finish_save(&mut self, path: PathBuf) {
        self.doc.mark_saved();
        self.saved_at = Some((
            Instant::now(),
            chrono::Local::now().format("%H:%M:%S").to_string(),
        ));
        self.prefs.remember(&path);
        self.file = Some(path);
        self.clear_backup();
        self.versions = Default::default();
        if self.view == View::Versions {
            self.open_versions();
        }
    }
    pub(super) fn pick_task(&mut self, ui: &Ui, task: FileTask) {
        if ui.input(|i| i.modifiers.shift) {
            self.path_dialog(task);
        } else {
            self.file_task(task);
        }
    }

    pub(super) fn file_task(&mut self, task: FileTask) -> bool {
        // XDG portals need a desktop bus. Headless/minimal desktops still
        // get a usable path entry, also available via Ctrl+L.
        if !native_available() {
            self.path_dialog(task);
            return false;
        }
        let mut d = rfd::FileDialog::new().set_title(task.title());
        if let Some(dir) = self.file.as_deref().and_then(Path::parent) {
            d = d.set_directory(dir);
        }
        let picked = if task.is_open() {
            d.add_filter(
                "Проекты Tamus, Ramus и IDL",
                &["tamus", "rsf", "ramus", "idl"],
            )
            .add_filter("Проект Tamus", &["tamus"])
            .add_filter("Проект Ramus", &["rsf", "ramus"])
            .add_filter("Диаграммы IDEF0", &["idl"])
            .add_filter("Все файлы", &["*"])
            .pick_file()
        } else {
            d.set_file_name(self.default_name(task))
                .add_filter(task.ext().to_uppercase(), &[task.ext()])
                .save_file()
        };
        if let Some(path) = picked {
            self.choose_path(task, path, true)
        } else {
            false
        }
    }
    fn default_name(&self, task: FileTask) -> String {
        let mut stem = self
            .file
            .as_ref()
            .and_then(|f| f.file_stem())
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| self.display_name());
        stem.retain(|c| !c.is_control() && !"\\/:*?\"<>|".contains(c));
        if stem.trim().is_empty() {
            stem = "Проект".into();
        }
        if task.is_ramus_copy() {
            stem.push_str(" — для Ramus");
        }
        if matches!(task, FileTask::Branch(..) | FileTask::Export("tamus", _)) {
            stem.push_str(" — копия");
        }
        format!("{stem}.{}", task.ext())
    }
    pub(super) fn path_dialog(&mut self, task: FileTask) {
        let mut dir = self
            .file
            .as_ref()
            .and_then(|f| f.parent().map(PathBuf::from))
            .or_else(|| {
                directories::UserDirs::new()
                    .map(|u| u.document_dir().unwrap_or(u.home_dir()).to_owned())
            })
            .unwrap_or_default();
        if !task.is_open() {
            dir.push(self.default_name(task));
        }
        self.dialog = Some(Dialog::Path {
            task,
            text: dir.to_string_lossy().into(),
        });
    }
    fn choose_path(&mut self, task: FileTask, mut path: PathBuf, native: bool) -> bool {
        if !task.is_open() {
            let extended = path.extension().is_none();
            if extended {
                path.set_extension(task.ext());
            }
            if !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case(task.ext()))
            {
                self.dialog = Some(Dialog::Error(format!(
                    "Требуется расширение .{}",
                    task.ext()
                )));
                return false;
            }
            if task.is_ramus_copy()
                && (path.exists()
                    || self
                        .working
                        .as_ref()
                        .is_some_and(|copy| copy.matches_path(&path))
                    || self.file.as_ref() == Some(&path))
            {
                self.dialog = Some(Dialog::Error(
                    "Выберите новое имя. Копия для Java Ramus не заменяет существующий файл."
                        .into(),
                ));
                return false;
            }
            if path.exists() && task.ext() != "ramus" && (!native || extended) {
                self.dialog = Some(Dialog::Overwrite { task, path });
                return false;
            }
        }
        self.execute(task, path)
    }
    fn execute(&mut self, task: FileTask, path: PathBuf) -> bool {
        if task == FileTask::Open {
            self.request(Request::Open(path));
            return true;
        }
        if matches!(
            task,
            FileTask::Export(..) | FileTask::Idl(_) | FileTask::Print
        ) && self
            .result(check_destination(self.file.as_deref(), &path))
            .is_none()
        {
            return false;
        }
        if task.is_ramus_copy() {
            let result = if task == FileTask::Ramus202Copy {
                self.project().write_ramus202_copy(&path)
            } else if task == FileTask::RamusDecimalCopy {
                self.project().write_ramus_decimal_copy(&path)
            } else {
                self.project().write_ramus_copy(&path)
            };
            if self.result(result).is_none() {
                return false;
            }
            self.notify(format!("Копия для Ramus сохранена · {}", path.display()));
            return true;
        }
        if task == FileTask::Compare {
            return self.compare_file(path);
        }
        if task == FileTask::ImportCatalogs {
            return self.begin_exchange(Some(path));
        }
        if let FileTask::Import(under) = task {
            return self.import_dialog(path, under);
        }
        if let FileTask::Branch(id, options) = task {
            if self.file.as_deref().is_some_and(|open| {
                open == path
                    || fs::canonicalize(open)
                        .is_ok_and(|f| fs::canonicalize(&path).is_ok_and(|p| f == p))
            }) {
                self.dialog = Some(Dialog::Error(
                    "Выберите отдельный файл для копии. Открытый проект останется без изменений."
                        .into(),
                ));
                return false;
            }
            let result = self
                .project()
                .copy_branch(id, options)
                .and_then(|(out, _)| write_file(&path, &out.desktop_rsf()?));
            if self.result(result).is_none() {
                return false;
            }
            self.notify(format!("Копия сохранена · {}", path.display()));
            return true;
        }
        if let FileTask::Export("ramus", _) = task {
            let result = self.project().write_directory(&path);
            if self.result(result).is_none() {
                return false;
            }
            self.notify(format!("Сохранено · {}", path.display()));
            return true;
        }
        if task == FileTask::Save {
            if self
                .working
                .as_ref()
                .is_some_and(|copy| copy.matches_path(&path))
                || self.file.as_ref() == Some(&path)
            {
                return self.save_current(path);
            }
            let Some(copy) = self.result(WorkingCopy::save_as_tamus(&path, self.project())) else {
                return false;
            };
            self.working = Some(copy);
            self.finish_save(path.clone());
            self.notify(format!("Сохранено · {}", path.display()));
            return true;
        }
        let result = match task {
            FileTask::Idl(encoding) => self
                .doc
                .model()
                .context("Выберите модель")
                .and_then(|m| m.idl(encoding)),
            FileTask::Print => self
                .doc
                .model()
                .context("Выберите модель")
                .and_then(|m| self.printing.pdf(m)),
            FileTask::Export(ext, all) => self.export(ext, all),
            _ => unreachable!(),
        }
        .and_then(|b| write_file(&path, &b));
        if self.result(result).is_none() {
            return false;
        }
        self.notify(format!("Сохранено · {}", path.display()));
        true
    }
    fn export(&self, ext: &str, all: bool) -> Result<Vec<u8>> {
        if ext == "tamus" {
            return self.project().native_bytes();
        }
        if ext == "html" {
            return Ok(self
                .project()
                .web(tamus::web::WebOptions { attachments: all })?
                .into_bytes());
        }
        let m = self
            .doc
            .model()
            .context("Выберите диаграмму для экспорта")?;
        if all {
            let ids = m
                .tree()
                .iter()
                .filter(|n| n.id == m.root || m.pages.get(&n.id).is_some_and(Page::has_content))
                .map(|n| n.id)
                .collect::<Vec<_>>();
            return render::pdf(m, &ids);
        }
        render::export(m, self.doc.page_id(), ext, 3.)
    }
    pub(super) fn show_dialog(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut keep = true;
        let modal = if matches!(dialog, Dialog::Settings(_)) {
            egui::Modal::new("settings-modal".into())
                .frame(
                    egui::Frame::NONE
                        .fill(palette().paper)
                        .stroke(Stroke::new(1_f32, palette().edge))
                        .corner_radius(11),
                )
                .backdrop_color(Color::from_black_alpha(if palette().dark {
                    105
                } else {
                    78
                }))
        } else {
            egui::Modal::new("dialog".into())
        };
        let modal=modal.show(ctx,|ui|{
            ui.set_width(420.);
            // A modal area remembers its *previous* size. A short progress
            // message or confirmation must not cap the next scroll area at
            // a single line when a larger form replaces it.
            ui.set_max_height((ctx.screen_rect().height()-40.).max(80.));
            ui.style_mut().spacing.item_spacing.y=9.;
            match &mut dialog{
                Dialog::Model{create,name,notation,parent}=>{
                    ui.heading(if *create{"Новый проект"}else{"Добавить модель"});
                    if !*create {organize::folder_picker(ui,self.project(),parent,None);}
                    ui.label("Название модели");
                    let field=ui.add(egui::TextEdit::singleline(name).hint_text("Например, обработка заказа").desired_width(f32::INFINITY));
                    if !ui.ctx().wants_keyboard_input(){field.request_focus();}
                    ui.horizontal(|ui|{
                        ui.label("Нотация");
                        for n in [Notation::Idef0,Notation::Dfd,Notation::Dfds]{ui.selectable_value(notation,n,n.title());}
                    });
                    ui.horizontal(|ui|{
                        if primary(ui,"Создать").clicked()||ctx.input(|i|i.key_pressed(Key::Enter)){
                            let name=if name.trim().is_empty(){"Новая модель"}else{name.trim()};
                            if *create {self.request(Request::New(name.to_owned(),*notation));}
                            else if let Some(id)=self.edit("Добавление модели",|p| {
                                let id=p.add_model(name,*notation)?;
                                if *parent>=0{p.move_model_entry(id,*parent,usize::MAX)?;}
                                Ok(id)
                            }){self.go(id,None);}
                            keep=false;
                        }
                        if ui.button("Отмена").clicked(){keep=false;}
                    });
                }
                Dialog::DiscardCopy(entry)=>{
                    ui.heading("Удалить копию восстановления?");
                    ui.label(format!("{} · {}",entry.name,entry.size()));
                    ui.label("Исходный проект и история сохранений останутся на месте. Несохранённые изменения в этой копии будут потеряны.");
                    ui.horizontal(|ui|{
                        if ui.button(RichText::new("Удалить копию").color(palette().danger)).clicked(){
                            let result=self.prefs.discard_copy(entry);
                            self.result(result);
                            keep=false;
                        }
                        if ui.button("Отмена").clicked(){keep=false;}
                    });
                }
                Dialog::Confirm(request)=>{
                    ui.heading("Сохранить изменения?");
                    ui.label(format!("В проекте «{}» есть несохранённые изменения.",self.display_name()));
                    ui.horizontal(|ui|{
                        if primary(ui,"Сохранить").clicked(){
                            // With the fallback path modal the next action is
                            // deliberately deferred until a successful save.
                            if self.save(false){self.accept(request.clone());keep=false;}
                            else if matches!(self.dialog,Some(Dialog::Path{task:FileTask::Save,..})|Some(Dialog::Overwrite{task:FileTask::Save,..})){
                                self.after_save=Some(request.clone());keep=false;
                            }
                        }
                        if ui.button(RichText::new("Не сохранять").color(palette().danger)).clicked(){self.accept(request.clone());keep=false;}
                        if ui.button("Отмена").clicked(){keep=false;}
                    });
                }
                Dialog::Idl(encoding)=>{
                    use tamus::idl::Encoding;
                    ui.heading("Диаграммы IDEF0 в формате IDL");
                    ui.label("В файл войдут блоки, стрелки и структура модели. Классификаторы, документы, отдельные надписи и сквозные переходы между ветками в IDL не передаются. Палитра цветов ограничена.");
                    ui.horizontal(|ui|{
                        ui.label("Кодировка");
                        egui::ComboBox::from_id_salt("idl-encoding").width(208.)
                            .selected_text(encoding.label()).show_ui(ui,|ui|{
                                for e in [Encoding::Utf8, Encoding::Windows1251, Encoding::Windows1252]{
                                    ui.selectable_value(encoding,e,e.label());
                                }
                            });
                    });
                    ui.label("Ramus читает IDL в Windows-1251. Для символов других алфавитов выберите UTF-8.");
                    ui.horizontal(|ui|{
                        if primary(ui,"Сохранить IDL…").on_hover_text("С Shift можно ввести путь вручную").clicked(){
                            self.pick_task(ui,FileTask::Idl(*encoding));
                            keep=false;
                        }
                        if ui.button("Отмена").clicked(){keep=false;}
                    });
                }
                Dialog::Browser(f)=>{keep=f.show(ui,self.project());}
                Dialog::Preview(form)=>{keep=self.preview_dialog(ui,form);}
                Dialog::Web(attachments)=>{
                    ui.heading("Копия проекта для браузера");
                    ui.label("В один HTML-файл войдут все модели, таблицы и связи, доступные отчёты и графики. Файл откроется без интернета.");
                    ui.checkbox(attachments,"Добавить вложения для скачивания");
                    if *attachments{ui.colored_label(palette().danger,"Получатель сможет скачать прикреплённые документы.");}
                    ui.horizontal(|ui|{
                        if primary(ui,"Сохранить HTML…").on_hover_text("С Shift можно ввести путь вручную").clicked(){
                            self.pick_task(ui,FileTask::Export("html",*attachments));
                            keep=false;
                        }
                        if ui.button("Отмена").clicked(){keep=false;}
                    });
                }
                Dialog::Print=>{
                    // Button height determines the area left to fit the paper.
                    // Keep the original subpixel placement at every DPI.
                    ui.spacing_mut().button_padding = vec2(9., 5.);
                    keep = self.print_dialog(ui);
                }
                Dialog::H2(f)=>{keep=self.h2_dialog(ui,f);}
                Dialog::CheckCopy(f)=>{keep=f.show(ui,self.doc.revision());}
                Dialog::RamusCopy(f)=>{keep=self.ramus_copy_dialog(ui,f);}
                Dialog::Owners(f)=>{keep=self.owners_dialog(ui,f);}
                Dialog::Readers(f)=>{keep=self.reader_dialog(ui,f);}
                Dialog::Dates(f)=>{keep=self.date_dialog(ui,f);}
                Dialog::Console(d)=>{keep=d.show(ui,self.project(),self.file.as_deref());}
                Dialog::Script(d)=>{keep=self.script_dialog(ui,d);}
                Dialog::Processes(f)=>{keep=self.process_dialog(ui,f);}
                Dialog::Decompose(f)=>{keep=self.decomposition_dialog(ui,f);}
                Dialog::Templates(f)=>{keep=self.templates_form(ui,f);}
                Dialog::SaveSheet(f)=>{keep=self.save_sheet_form(ui,f);}
                Dialog::Settings(f)=>{keep=self.settings_dialog(ui,f);}
                Dialog::ProjectOptions(f)=>{keep=self.project_dialog(ui,f);}
                Dialog::Images(f)=>{keep=self.images_dialog(ui,f);}
                Dialog::Team=>{keep=self.team_dialog(ui);}
                Dialog::Admin(d)=>{keep=d.show(ui);}
                Dialog::Version(action)=>{keep=self.version_dialog(ui,*action);}
                Dialog::DeleteTree=>{
                    ui.heading("Удалить блок с декомпозицией?");
                    ui.label("Выбранные блоки, их дочерние листы и связанные стрелки будут удалены. Действие можно отменить.");
                    ui.horizontal(|ui|{
                        if ui.button(RichText::new("Удалить").color(palette().danger)).clicked(){let r=self.doc.remove();self.result(r);keep=false;}
                        if ui.button("Отмена").clicked(){keep=false;}
                    });
                }
                Dialog::Path{task,text}=>{
                    ui.heading(task.title());
                    ui.label("Путь к файлу");
                    let field=ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));field.request_focus();
                    ui.horizontal(|ui|{
                        if primary(ui,task.title()).clicked()||ctx.input(|i|i.key_pressed(Key::Enter)){
                            self.choose_path(*task,PathBuf::from(text.trim()),false);keep=false;
                        }
                        if ui.button("Отмена").clicked(){keep=false;}
                    });
                }
                Dialog::Overwrite{task,path}=>{
                    ui.heading("Заменить существующий файл?");
                    ui.label(path.display().to_string());
                    ui.horizontal(|ui|{
                        if primary(ui,"Заменить").clicked(){self.execute(*task,path.clone());keep=false;}
                        if ui.button("Отмена").clicked(){keep=false;}
                    });
                }
                Dialog::ReportSource(source)=>{keep=self.report_source_dialog(ui,source);}
                Dialog::Report(action)=>{keep=self.report_dialog(ui,action);}
                Dialog::ReportLinks(d)=>{keep=self.report_links_dialog(ui,d);}
                Dialog::ReportTable(d)=>{keep=self.report_table_dialog(ui,d);}
                Dialog::ChartSource(source)=>{keep=self.chart_source_dialog(ui,source);}
                Dialog::Chart(action)=>{keep=self.chart_dialog(ui,action);}
                Dialog::Organize(action)=>{keep=self.organize_dialog(ui,action);}
                Dialog::Transfer(form)=>{keep=self.transfer_dialog(ui,form);}
                Dialog::Exchange(form)=>{keep=self.exchange_dialog(ui,form);}
                Dialog::TableRows(form)=>{keep=self.table_rows_dialog(ui,form);}
                Dialog::Levels(action)=>{keep=self.level_dialog(ui,action);}
                Dialog::Data(form)=>{keep=self.data_form(ui,form);}
                Dialog::CombineItems(form)=>{keep=self.combine_dialog(ui,form);}
                Dialog::RelocateItems(form)=>{keep=self.relocate_dialog(ui,form);}
                Dialog::CatalogIcons(form)=>{keep=self.icons_dialog(ui,form);}
                Dialog::CatalogGroup(form)=>{keep=self.catalog_group_dialog(ui,form);}
                Dialog::CatalogOptions(form)=>{keep=self.catalog_options_dialog(ui,form);}
                Dialog::Grouping(form)=>{keep=self.grouping_dialog(ui,form);}
                Dialog::Attributes(form)=>{keep=self.library_dialog(ui,form);}
                Dialog::Names(form)=>{keep=self.catalog_names_dialog(ui,form);}
                Dialog::RemoveCatalogs(form)=>{keep=self.catalog_removal_dialog(ui,form);}
                Dialog::CellHistory(form)=>{keep=self.cell_history_dialog(ui,form);}
                Dialog::Unlinked(form)=>{keep=self.unlinked_dialog(ui,form);}
                Dialog::TransformCatalog(form)=>{keep=self.catalog_transform_dialog(ui,form);}
                Dialog::MatrixManager(form)=>{keep=self.matrices_dialog(ui,form);}
                Dialog::MatrixLabels(form)=>{keep=self.matrix_labels_dialog(ui,form);}
                Dialog::MatrixPaste(form)=>{keep=self.matrix_paste_dialog(ui,form);}
                Dialog::Raci(form)=>{keep=self.raci_dialog(ui,form);}
                Dialog::ImportWorkbook(form)=>{keep=self.workbook_dialog(ui,form);}
                Dialog::Attachment(form)=>{keep=self.attachment_dialog(ui,form);}
                Dialog::Reference(form)=>{keep=form.dialog(ui,&mut self.doc);}
                Dialog::ChartCell(form)=>{keep=form.dialog(ui,&mut self.doc);}
                Dialog::Description(form)=>{keep=self.description_dialog(ui,form);}
                Dialog::Prices(form)=>{keep=self.price_dialog(ui,form);}
                Dialog::PriceList(form)=>{keep=self.price_list_dialog(ui,form);}
                Dialog::Formula(f)=>{ui.set_width(490.);keep=self.formula_dialog(ui,f);}
                Dialog::ExportPath(file)=>match file.show(ui) {
                    Saved::Pending=>{},
                    Saved::Done(path)=>{self.notify(format!("Сохранено · {}",path.display()));keep=false;},
                    Saved::Cancelled=>keep=false,
                },
                Dialog::Error(e)=>{
                    ui.heading(RichText::new("Не удалось выполнить действие").color(palette().danger));
                    egui::ScrollArea::vertical().max_height(280.).show(ui,|ui|{ui.label(e.as_str());});
                    if primary(ui,"Закрыть").clicked(){keep=false;}
                }
                Dialog::Quick=>{keep=self.quick_dialog(ui);}
                Dialog::Help(f)=>{keep=f.show(ui);}
                Dialog::About=>{keep=about::show(ui);}
                Dialog::Update=>{keep=self.update_dialog(ui);}
                Dialog::Stream(d)=>{keep=self.stream_dialog(ui,d);}
                Dialog::StreamRegister(d)=>{keep=self.register_dialog(ui,d);}
                Dialog::JoinArrows(d)=>{keep=self.join_dialog(ui,d);}
                Dialog::Appearance(d)=>{keep=self.appearance_dialog(ui,d);}
            }
        });
        if keep
            && (!modal.should_close()
                || (matches!(dialog, Dialog::Update) && self.updater.installing())
                || (matches!(dialog, Dialog::Team) && self.team.writing())
                || (matches!(dialog, Dialog::Print) && self.printing.busy())
                || dialog.guard_draft())
            && self.dialog.is_none()
        {
            self.dialog = Some(dialog);
        } else if keep
            && self.dialog.is_none()
            && let Dialog::Templates(f) = &mut dialog
        {
            self.dialog = f.previous();
        }
        if !matches!(
            self.dialog,
            Some(Dialog::Path {
                task: FileTask::Save,
                ..
            }) | Some(Dialog::Overwrite {
                task: FileTask::Save,
                ..
            })
        ) && let Some(request) = self.after_save.take()
            && !self.doc.dirty()
        {
            self.accept(request);
        }
        if self.windows.nested {
            return;
        }
        self.clean_team_dialog();
        if !matches!(self.dialog, Some(Dialog::Print)) {
            self.printing.release_preview();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_scrollable_dialog_grows_again_after_a_short_message() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut editor = Editor::new(Preferences::default());
        let screen = egui::Rect::from_min_size(Pos2::ZERO, vec2(820., 560.));
        let mut draw = |dialog| {
            editor.dialog = Some(dialog);
            for _ in 0..4 {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| editor.show_dialog(ctx),
                );
            }
            ctx.memory(|m| m.area_rect(egui::Id::new("dialog")))
                .unwrap()
        };
        let short = draw(Dialog::Error("Выполнено".into()));
        let full = draw(Dialog::Team);
        assert!(short.height() < 180., "{short:?}");
        assert!(full.height() > 230., "{short:?} -> {full:?}");
        assert!(screen.contains_rect(full), "{full:?}");
        let other = draw(Dialog::Error("Готово".into()));
        assert!(other.height() < 180., "{other:?}");
    }

    #[test]
    fn theme_switch_preserves_user_settings_files_and_original_diagram() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("preferences.json"),
            br#"{"author":"Tamus","grid":true}"#,
        )
        .unwrap();
        let prefs = Preferences::from_dir(dir.path().into());
        assert!(!prefs.dark);
        let mut editor = Editor::new(prefs);
        editor.request(Request::Demo);
        let source = editor.project().rsf().unwrap();
        let ctx = Context::default();
        theme::install(&ctx);
        for dark in [true, false] {
            editor.toggle_theme(&ctx);
            let restored = Preferences::from_dir(dir.path().into());
            assert_eq!(restored.dark, dark);
            assert!(restored.grid && restored.author == "Tamus");
            let _ = ctx.run(egui::RawInput::default(), |ctx| editor.frame(ctx));
            assert_eq!(ctx.style().visuals.dark_mode, dark);
            assert_eq!(palette().dark, dark);
            assert_eq!(ctx.style().visuals.panel_fill, palette().paper);
            assert_eq!(theme::sheet_style(), render::SheetStyle::Original);
            assert_eq!(source, editor.project().rsf().unwrap());
            assert!(!editor.doc.dirty());
        }
    }

    #[test]
    fn appearance_tracks_the_os_until_an_explicit_choice_and_migrates_existing_preferences() {
        use egui::{Theme, ThemePreference};
        let dir = tempfile::tempdir().unwrap();
        let fresh = Preferences::from_dir(dir.path().into());
        assert!(fresh.follow_system);
        let mut editor = Editor::new(fresh);
        editor.request(Request::Demo);
        let bytes = editor.project().rsf().unwrap();
        let ctx = Context::default();
        theme::install(&ctx);
        let draw = |editor: &mut Editor, theme: Theme, expected| {
            let input = egui::RawInput {
                system_theme: Some(theme),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| editor.frame(ctx));
            assert_eq!(ctx.system_theme(), Some(theme));
            assert_eq!(palette().dark, expected);
            assert_eq!(ctx.style().visuals.dark_mode, expected);
            assert_eq!(editor.project().rsf().unwrap(), bytes);
            assert!(!editor.doc.dirty());
        };
        draw(&mut editor, Theme::Dark, true);
        draw(&mut editor, Theme::Light, false);
        draw(&mut editor, Theme::Dark, true);
        editor.toggle_theme(&ctx);
        draw(&mut editor, Theme::Dark, false);
        assert!(!Preferences::from_dir(dir.path().into()).follow_system);
        editor.choose_theme(ThemePreference::System);
        assert!(Preferences::from_dir(dir.path().into()).follow_system);
        draw(&mut editor, Theme::Dark, true);
        fs::write(
            dir.path().join("preferences.json"),
            br#"{"dark":true,"author":"Tamus"}"#,
        )
        .unwrap();
        let restored = Preferences::from_dir(dir.path().into());
        assert!(!restored.follow_system && restored.dark);
        editor.prefs = restored;
        draw(&mut editor, Theme::Light, true);
        editor.choose_theme(ThemePreference::Light);
        draw(&mut editor, Theme::Dark, false);
    }

    #[test]
    fn pinned_files_survive_rotation_and_removal_leaves_disk_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Демо.rsf");
        fs::write(&file, b"project").unwrap();
        let mut prefs = Preferences::from_dir(dir.path().into());
        prefs.remember(&file);
        let canonical = file.canonicalize().unwrap();
        prefs.toggle_pin(&canonical);
        for n in 0..15 {
            prefs.remember(&dir.path().join(format!("{n}.rsf")));
        }
        let mut prefs = Preferences::from_dir(dir.path().into());
        assert_eq!(prefs.home_files().len(), 13);
        assert_eq!(prefs.home_files()[0], canonical);
        assert_eq!(prefs.opened.len(), 13);
        prefs.remember(&file);
        assert_eq!(prefs.home_files().len(), 13);
        prefs.toggle_pin(&canonical);
        assert_eq!(prefs.home_files()[0], canonical);
        assert_eq!(prefs.home_files().len(), 12);
        prefs.forget(&canonical);
        let prefs = Preferences::from_dir(dir.path().into());
        assert!(!prefs.opened.contains_key(&canonical));
        assert!(!prefs.home_files().contains(&canonical));
        assert_eq!(fs::read(&file).unwrap(), b"project");
    }

    #[test]
    fn decimal_copy_includes_live_edits_and_preserves_the_original_session() {
        use tamus::formula::Target;
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Preferences::from_dir(dir.path().into()));
        editor.request(Request::Demo);
        let source = dir.path().join("Модель.tamus");
        assert!(editor.choose_path(FileTask::Save, source.clone(), false));
        let before = fs::read(&source).unwrap();
        let target = editor
            .doc
            .edit("Дробь", |p| {
                let q = p.add_catalog("Продажи")?;
                let attribute = p.add_column(q, "Итого", "Double", -1)?;
                let element = p.add_item(q, -1, "Чай")?;
                let target = Target::Cell { element, attribute };
                p.set_formula(target, "1.25", true)?;
                Ok(target)
            })
            .unwrap();
        editor.open_ramus_copy();
        let screen = test_window::Window::new(&mut editor, vec2(996., 742.));
        assert!(screen.shows("Дроби в формулах Eval"));
        assert!(screen.shows("Копия с явным разделителем"));
        assert!(screen.shows("Копия с исходными формулами"));
        let small = test_window::Window::new(&mut editor, vec2(706., 505.));
        assert!(small.shows("Копия с явным разделителем"));
        assert!(small.shows("Копия с исходными формулами"));
        assert!(small.shows("Закрыть"));
        editor.dialog = None;
        let task = FileTask::RamusDecimalCopy;
        assert!(!editor.choose_path(task, source.clone(), true));
        editor.dialog = None;
        let output = dir.path().join(editor.default_name(task));
        assert!(editor.choose_path(task, output.clone(), false));
        let copy = Project::open(&output).unwrap();
        assert_eq!(copy.db.formula(target).unwrap().source, "N('1.25';'.')");
        assert_eq!(editor.project().db.formula(target).unwrap().source, "1.25");
        assert!(!editor.choose_path(task, output, false));
        assert_eq!(fs::read(&source).unwrap(), before);
        assert_eq!(editor.file, Some(source));
        assert!(editor.doc.dirty() && editor.doc.can_undo().is_some());
        editor.history(false);
        assert!(!editor.doc.dirty());
    }

    #[test]
    fn ramus_copy_includes_pending_edits_keeps_the_open_session_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Preferences::from_dir(dir.path().into()));
        let source = dir.path().join("Модель.rsf");
        WorkingCopy::save_as_rsf(&source, &Project::demo()).unwrap();
        editor.request(Request::Open(source.clone()));
        let before = fs::read(&source).unwrap();
        editor.edit_page("Черновик", |d| d.status = 1);
        editor.open_ramus_copy();
        assert!(matches!(editor.dialog, Some(Dialog::RamusCopy(_))));
        editor.dialog = None;
        let task = FileTask::RamusCopy;
        assert!(!editor.choose_path(task, source.clone(), true));
        assert!(matches!(editor.dialog, Some(Dialog::Error(_))));
        editor.dialog = None;
        let output = dir.path().join(editor.default_name(task));
        assert_ne!(source, output);
        assert!(editor.choose_path(task, output.clone(), false));
        let copy = Project::open(&output).unwrap();
        assert_eq!(copy.models[0].pages[&copy.models[0].root].status, 1);
        assert!(!editor.choose_path(task, output, false));
        assert!(matches!(editor.dialog, Some(Dialog::Error(_))));
        assert_eq!(fs::read(&source).unwrap(), before);
        assert_eq!(editor.file, Some(source));
        assert!(editor.doc.dirty() && editor.doc.can_undo().is_some());
    }
    #[test]
    fn copy_does_not_replace_open_file_or_mark_project_saved() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Preferences::from_dir(dir.path().into()));
        editor.request(Request::Demo);
        let file = dir.path().join("Модель.tamus");
        assert!(editor.choose_path(FileTask::Save, file.clone(), false));
        let content = fs::read(&file).unwrap();
        editor.edit_page("Черновик", |d| d.status = 1);
        let task = FileTask::Branch(editor.doc.page_id(), Default::default());
        assert!(!editor.choose_path(task, file.clone(), true));
        assert_eq!(fs::read(&file).unwrap(), content);
        editor.dialog = None;
        let copy = dir.path().join(editor.default_name(task));
        assert!(editor.choose_path(task, copy.clone(), false));
        assert_eq!(editor.file, Some(file));
        assert!(editor.doc.dirty());
        let p = Project::open(&copy).unwrap();
        assert_eq!(p.models[0].pages[&p.models[0].root].status, 1);
    }
    #[test]
    fn folder_save_tracks_the_opened_tree_and_save_as_detaches() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Закупки.ramus");
        Project::demo().write_directory(&folder).unwrap();
        let mut editor = Editor::new(Preferences::from_dir(dir.path().into()));
        editor.request(Request::Open(folder.join("project.ramus")));
        assert_eq!(editor.display_name(), "Закупки.ramus");
        let page = editor.doc.page_id();
        editor.edit_page("Статус", |p| p.status = 2);
        assert!(editor.save(false));
        assert_eq!(
            Project::open(&folder).unwrap().page(page).unwrap().status,
            2
        );
        assert!(!editor.doc.dirty());
        editor.history(false);
        assert!(editor.doc.dirty());
        let target = dir.path().join("Копия.tamus");
        assert!(editor.choose_path(FileTask::Save, target.clone(), false));
        assert_eq!(
            Project::open(&target).unwrap().page(page).unwrap().status,
            0
        );
        assert_eq!(
            Project::open(&folder).unwrap().page(page).unwrap().status,
            2
        );
        editor.edit_page("Статус", |p| p.status = 1);
        assert!(editor.save(false));
        assert_eq!(
            Project::open(&target).unwrap().page(page).unwrap().status,
            1
        );
        assert_eq!(
            Project::open(&folder).unwrap().page(page).unwrap().status,
            2
        );
        editor.request(Request::Home);
        assert!(editor.working.is_none());
    }

    #[test]
    fn lost_update_conflict_and_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Preferences::from_dir(dir.path().into()));
        editor.request(Request::Demo);
        let path = dir.path().join("Пример.tamus");
        assert!(editor.choose_path(FileTask::Save, path.clone(), false));
        assert!(editor.file.as_ref() == Some(&path) && !editor.doc.dirty());
        editor.edit_page("Черновик", |d| d.status = 1);
        editor.last_save = Instant::now() - Duration::from_secs(90);
        editor.autosave(&Context::default());
        editor.complete_backup();
        let recovered = editor.prefs.backup().unwrap();
        assert!(Preferences::from_dir(dir.path().into()).recovery.is_empty());
        let backup = Project::open(&recovered).unwrap();
        assert_eq!(backup.page(editor.doc.page_id()).unwrap().status, 1);
        editor.request(Request::Home);
        assert!(matches!(
            editor.dialog,
            Some(Dialog::Confirm(Request::Home))
        ));
        let original = fs::read(&path).unwrap();
        let mut external = Project::open(&path).unwrap();
        external.models[0].author = "Другой редактор".into();
        fs::write(&path, external.native_bytes().unwrap()).unwrap();
        assert!(!editor.save(false));
        assert!(matches!(editor.dialog, Some(Dialog::Error(_))));
        assert_eq!(
            Project::open(&path)
                .unwrap()
                .page(editor.doc.page_id())
                .unwrap()
                .status,
            0
        );
        assert!(!editor.choose_path(FileTask::Save, path.clone(), true));
        assert_eq!(
            Project::open(&path).unwrap().models[0].author,
            "Другой редактор"
        );
        fs::write(&path, original).unwrap();
        editor.dialog = None;
        assert!(editor.save(false) && !editor.doc.dirty());
        assert!(!recovered.exists());
        assert_eq!(
            Project::open(&path)
                .unwrap()
                .page(editor.doc.page_id())
                .unwrap()
                .status,
            1
        );
    }
}

#[cfg(test)]
mod native_tests {
    use super::*;
    use crate::desktop::test_window::Window;

    #[test]
    fn new_file_defaults_to_tamus_and_exports_are_independent() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Preferences::from_dir(dir.path().into()));
        editor.request(Request::Demo);
        assert!(editor.default_name(FileTask::Save).ends_with(".tamus"));
        let source = dir.path().join("Проверка");
        assert!(editor.choose_path(FileTask::Save, source.clone(), false));
        let source = source.with_extension("tamus");
        let before = fs::read(&source).unwrap();
        assert!(before.starts_with(b"TAMUS"));
        editor.edit_page("Черновик", |d| d.status = 2);
        let copy = dir.path().join("Копия.tamus");
        let task = FileTask::Export("tamus", false);
        assert!(editor.choose_path(task, copy.clone(), false));
        assert_eq!(
            Project::open(&copy)
                .unwrap()
                .page(editor.doc.page_id())
                .unwrap()
                .status,
            2
        );
        assert!(!editor.choose_path(task, source.clone(), true));
        assert_eq!(fs::read(&source).unwrap(), before);
        assert_eq!(editor.file, Some(source));
        assert!(editor.doc.dirty());
    }

    #[test]
    fn shortcut_acknowledges_each_saved_file_and_keeps_its_format() {
        let dir = tempfile::tempdir().unwrap();
        for ext in ["rsf", "tamus"] {
            let path = dir.path().join("Заявки").with_extension(ext);
            let mut editor = Editor::new(Preferences::from_dir(dir.path().into()));
            if ext == "rsf" {
                WorkingCopy::save_as_rsf(&path, &Project::demo()).unwrap();
            } else {
                WorkingCopy::save_as_tamus(&path, &Project::demo()).unwrap();
            }
            editor.request(Request::Open(path.clone()));
            editor.edit_page("Статус", |d| d.status = 2);
            let mut w = Window::new(&mut editor, vec2(1024., 700.));
            w.key(&mut editor, Key::S, egui::Modifiers::COMMAND);
            assert!(w.shows("Сохранено в "));
            assert!(!editor.doc.dirty());
            assert_eq!(
                Project::open(&path)
                    .unwrap()
                    .page(editor.doc.page_id())
                    .unwrap()
                    .status,
                2
            );
            assert_eq!(fs::read(&path).unwrap().starts_with(b"PK"), ext == "rsf");
            editor.edit_page("Черновик", |d| d.status = 3);
            w.redraw(&mut editor);
            assert!(!w.shows("Сохранено в "));
            fs::write(&path, b"external").unwrap();
            w.key(&mut editor, Key::S, egui::Modifiers::COMMAND);
            assert!(editor.doc.dirty() && !w.shows("Сохранено в "));
            assert_eq!(fs::read(&path).unwrap(), b"external");
        }
    }
}
