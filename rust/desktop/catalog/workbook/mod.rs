//! Import a frozen file snapshot. All parsing, sampling and project changes
//! are prepared off the UI thread. A detached job never writes to the editor.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use tamus::tabular::{TableFile, Worksheet};

mod form;
#[cfg(test)]
mod tests;

struct Choice {
    sheet: Worksheet,
    checked: bool,
    name: String,
    types: BTreeMap<usize, String>,
}

struct Selection {
    matrix: bool,
    source: TableFile,
    choices: Vec<Choice>,
    group: String,
    current: usize,
    // Grid indices use the source's physical tab index, not its position in
    // this list. Chart and other non-tabular tabs are deliberately absent.
    grids: BTreeMap<usize, Grid>,
    samples: BTreeMap<usize, Vec<usize>>,
    error: String,
}

fn available(base: &str, names: &mut BTreeSet<String>) -> String {
    let base = base.trim();
    if names.insert(base.into()) {
        return base.into();
    }
    for n in 2.. {
        let alternative = format!("{base} ({n})");
        if names.insert(alternative.clone()) {
            return alternative;
        }
    }
    unreachable!()
}

fn names(project: &Project) -> BTreeSet<String> {
    project
        .db
        .rows("qualifiers")
        .iter()
        .filter(|r| r.live())
        .map(|r| r.get("QUALIFIER_NAME").to_owned())
        .collect()
}

impl Selection {
    fn open(path: &Path, used: BTreeSet<String>) -> Result<Self> {
        Self::read_source(path, used, false)
    }
    fn read_source(path: &Path, mut used: BTreeSet<String>, matrix: bool) -> Result<Self> {
        let source = TableFile::open(path)?;
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let current = source
            .sheets()
            .iter()
            .position(|s| !s.hidden)
            .unwrap_or_default();
        let choices = source
            .sheets()
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let base = if source.sheets().len() == 1 {
                    stem.as_ref()
                } else {
                    &s.title
                };
                Choice {
                    sheet: s.clone(),
                    checked: i == current && !s.hidden,
                    name: available(base, &mut used),
                    types: Default::default(),
                }
            })
            .collect();
        let group = available(&stem, &mut used);
        let mut selection = Self {
            matrix,
            source,
            choices,
            group,
            current,
            grids: Default::default(),
            samples: Default::default(),
            error: String::new(),
        };
        selection.reload();
        Ok(selection)
    }
    fn reload(&mut self) {
        self.grids.clear();
        self.samples.clear();
        self.error.clear();
        if self.matrix {
            let index = self.choices[self.current].sheet.index;
            match self.source.matrix_grid(index) {
                Ok(g) => {
                    self.grids.insert(index, g);
                }
                Err(e) => self.error = format!("{e:#}"),
            }
            return;
        }
        let selected = self
            .choices
            .iter()
            .filter(|c| c.checked)
            .map(|c| c.sheet.index)
            .collect::<Vec<_>>();
        if selected.is_empty() {
            return;
        }
        if !self.choices[self.current].checked {
            self.current = self
                .choices
                .iter()
                .position(|c| c.checked)
                .unwrap_or_default();
        }
        let items = match self.source.read(&selected) {
            Ok(items) => items,
            Err(e) => {
                self.error = format!("{e:#}");
                return;
            }
        };
        for (index, grid) in selected.into_iter().zip(items) {
            let samples = (0..grid.headers.len())
                .map(|i| {
                    grid.rows
                        .iter()
                        .position(|r| !r[i].trim().is_empty())
                        .unwrap_or_default()
                })
                .collect();
            self.samples.insert(index, samples);
            self.grids.insert(index, grid);
        }
    }
    fn check(&self, project: &Project) -> Result<()> {
        ensure!(self.error.is_empty(), "{}", self.error);
        ensure!(!self.grids.is_empty(), "Выберите лист для импорта");
        let mut used = names(project);
        let mut check = |value: &str| -> Result<()> {
            let name = value.trim();
            ensure!(!name.is_empty(), "Введите название");
            ensure!(
                used.insert(name.to_string()),
                "Имя «{name}» уже занято. Укажите другое название."
            );
            Ok(())
        };
        if self.grids.len() > 1 {
            check(&self.group)?;
        }
        for c in self.choices.iter().filter(|c| c.checked) {
            ensure!(
                self.grids.contains_key(&c.sheet.index),
                "Обновите список листов"
            );
            check(&c.name)?
        }
        Ok(())
    }
    fn import(&mut self, mut project: Project) -> Result<Change> {
        self.check(&project)?;
        let mut grids = Vec::new();
        for c in self.choices.iter().filter(|c| c.checked) {
            let mut grid = self
                .grids
                .remove(&c.sheet.index)
                .context("Не найден выбранный лист")?;
            grid.title = c.name.trim().into();
            for (&index, kind) in &c.types {
                if let Some(k) = grid.kinds.get_mut(index) {
                    *k = kind.clone();
                }
            }
            grids.push(grid);
        }
        let q = if let [single] = grids.as_slice() {
            project.import_grid(single, &single.title)?
        } else {
            project.import_grids(&grids, self.group.trim())?
        };
        Ok(Change {
            project,
            q,
            count: grids.len(),
            rows: grids.iter().map(|g| g.rows.len()).sum(),
        })
    }
}

struct Change {
    project: Project,
    q: Id,
    count: usize,
    rows: usize,
}

enum Reply {
    Preview(Box<Selection>, String),
    Ready(Box<Change>),
}

enum Action {
    Open(PathBuf),
    Reload,
    Import,
    Close,
    None,
}

#[derive(Default)]
pub(in crate::desktop) struct Draft {
    matrix: Option<Id>,
    revision: u64,
    path: String,
    focused: bool,
    selection: Option<Box<Selection>>,
    busy: Option<Receiver<Result<Reply>>>,
    message: String,
    error: String,
}

impl Draft {
    fn start(&mut self, ctx: &Context, job: impl FnOnce() -> Result<Reply> + Send + 'static) {
        self.error.clear();
        let ctx = ctx.clone();
        let (send, recv) = channel();
        match std::thread::Builder::new()
            .name("tamus-workbook".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                let _ = send.send(job());
                ctx.request_repaint();
            }) {
            Ok(_) => self.busy = Some(recv),
            Err(e) => self.error = format!("Не удалось начать импорт · {e}"),
        }
    }
    fn poll(&mut self) -> Option<Change> {
        let reply = match self.busy.as_ref()?.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("Обработчик таблиц остановлен")),
            Ok(r) => r,
        };
        self.busy = None;
        match reply {
            Ok(Reply::Preview(s, error)) => {
                self.selection = Some(s);
                self.error = error;
            }
            Ok(Reply::Ready(change)) => return Some(*change),
            Err(e) => self.error = format!("{e:#}"),
        }
        None
    }
    fn action(&mut self, ctx: &Context, action: Action, project: &Project) {
        match action {
            Action::Open(path) => {
                self.path = path.display().to_string();
                self.selection = None;
                self.message = "Чтение таблицы…".into();
                let matrix = self.matrix.is_some();
                let used = if matrix {
                    BTreeSet::new()
                } else {
                    names(project)
                };
                self.start(ctx, move || {
                    Ok(Reply::Preview(
                        Box::new(if matrix {
                            Selection::read_source(&path, used, true)?
                        } else {
                            Selection::open(&path, used)?
                        }),
                        String::new(),
                    ))
                });
            }
            Action::Reload => {
                let Some(mut s) = self.selection.take() else {
                    return;
                };
                self.message = "Чтение выбранных листов…".into();
                self.start(ctx, move || {
                    s.reload();
                    Ok(Reply::Preview(s, String::new()))
                });
            }
            Action::Import => {
                let Some(mut s) = self.selection.take() else {
                    return;
                };
                let p = project.clone();
                self.message = "Подготовка классификаторов…".into();
                self.start(ctx, move || match s.import(p) {
                    Ok(change) => Ok(Reply::Ready(Box::new(change))),
                    Err(e) => {
                        s.reload();
                        Ok(Reply::Preview(s, format!("{e:#}")))
                    }
                });
            }
            Action::None | Action::Close => {}
        }
    }
}

impl Editor {
    pub(super) fn open_matrix_import(&mut self, a: Id) {
        self.dialog = Some(Dialog::ImportWorkbook(Box::new(Draft {
            matrix: Some(a),
            revision: self.doc.revision(),
            ..Default::default()
        })));
    }
    fn preview_matrix_sheet(&mut self, d: &mut Draft, a: Id) -> Result<()> {
        ensure!(
            d.revision == self.doc.revision(),
            "Проект изменился. Откройте импорт заново."
        );
        let s = d
            .selection
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("Выберите файл"))?;
        ensure!(s.matrix && s.error.is_empty(), "Проверьте выбранный лист");
        let index = s.choices[s.current].sheet.index;
        let grid = s
            .grids
            .remove(&index)
            .ok_or_else(|| anyhow::anyhow!("Сначала выберите лист"))?;
        let block = tamus::tabular::MatrixBlock::from_grid(grid)?;
        self.preview_matrix_file(a, block, std::mem::take(d));
        Ok(())
    }
    pub(super) fn return_to_matrix_book(&mut self, ctx: &Context, mut d: Box<Draft>) {
        d.action(ctx, Action::Reload, self.project());
        self.dialog = Some(Dialog::ImportWorkbook(d));
    }
    pub(super) fn open_workbook_import(&mut self) {
        self.dialog = Some(Dialog::ImportWorkbook(Box::new(Draft {
            revision: self.doc.revision(),
            ..Default::default()
        })));
    }
    fn finish_workbook(&mut self, rev: u64, change: Change) -> Result<()> {
        ensure!(
            self.doc.revision() == rev,
            "Проект изменился. Откройте импорт заново."
        );
        self.doc.edit("Импорт таблиц", move |p| {
            *p = change.project;
            Ok(())
        })?;
        self.tree_filter.clear();
        self.select_data_source(change.q);
        self.catalog_entries();
        self.sync_catalog();
        self.notify(format!(
            "Импорт завершён · листов {} · записей {}",
            change.count, change.rows
        ));
        Ok(())
    }
    pub(in crate::desktop) fn workbook_dialog(&mut self, ui: &mut Ui, d: &mut Draft) -> bool {
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            return false;
        }
        if let Some(change) = d.poll() {
            if let Err(e) = self.finish_workbook(d.revision, change) {
                self.result::<()>(Err(e));
            }
            return false;
        }
        let action = d.form(ui, self.project());
        if matches!(action, Action::Close) {
            return false;
        }
        if matches!(action, Action::Import)
            && let Some(a) = d.matrix
        {
            match self.preview_matrix_sheet(d, a) {
                Ok(()) => return false,
                Err(err) => d.error = format!("{err:#}"),
            }
            return true;
        }
        d.action(ui.ctx(), action, self.project());
        true
    }
    #[cfg(feature = "screenshot")]
    pub(in crate::desktop) fn test_import_workbook(&mut self, step: &str) {
        self.switch(View::Catalog);
        self.open_workbook_import();
        if step == "workbook-selection"
            && let Some(path) = std::env::var_os("TAMUS_TEST_WORKBOOK")
        {
            let mut s = Selection::open(Path::new(&path), names(self.project())).unwrap();
            for c in &mut s.choices {
                c.checked = !c.sheet.hidden;
            }
            s.reload();
            if let Some(Dialog::ImportWorkbook(d)) = &mut self.dialog {
                d.path = path.to_string_lossy().to_string();
                d.selection = Some(Box::new(s));
            }
        }
    }
}
