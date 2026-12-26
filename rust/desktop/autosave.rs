//! Crash recovery is independent of manual saves. A worker only produces
//! a synced temporary file. Only the editor holding the matching receiver
//! may publish it, so a late worker cannot overwrite another document.
use super::*;
use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use tempfile::NamedTempFile;

const EVERY: Duration = Duration::from_secs(60);
const MARKER: &str = "Tamus recovery 1\n";

/// Different windows can edit different projects with the same account.
/// A sidecar stays locked even while the snapshot is atomically replaced.
struct Lease {
    marker: PathBuf,
    lock: Option<File>,
}
impl Lease {
    fn new(path: &Path, label: &str) -> Result<Self> {
        let marker = path.with_extension("busy");
        let mut options = OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let file = options
            .read(true)
            .write(true)
            .create_new(true)
            .open(&marker)?;
        let lease = Self {
            marker,
            lock: Some(file),
        };
        let mut file = lease.lock.as_ref().unwrap();
        file.try_lock()?;
        let title = label
            .chars()
            .filter(|c| !c.is_control())
            .take(140)
            .collect::<String>();
        write!(file, "{MARKER}{title}")?;
        Ok(lease)
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        drop(self.lock.take());
        if !self.marker.with_extension("rsf").exists() {
            let _ = std::fs::remove_file(&self.marker);
        }
    }
}

fn recoverable(path: &Path) -> bool {
    if !path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|s| s.starts_with("recovery-") && s.ends_with(".rsf"))
        || !path.symlink_metadata().is_ok_and(|m| m.is_file())
    {
        return false;
    }
    let marker = path.with_extension("busy");
    match marker.symlink_metadata() {
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        Ok(m) if m.is_file() => OpenOptions::new()
            .read(true)
            .write(true)
            .open(marker)
            .is_ok_and(|f| f.try_lock().is_ok()),
        _ => false,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Candidate {
    pub path: PathBuf,
    pub name: String,
    pub bytes: u64,
    pub modified: Option<std::time::SystemTime>,
}
fn label(path: &Path) -> Option<String> {
    let marker = path.with_extension("busy");
    let meta = marker.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 1024 {
        return None;
    }
    Some(
        std::fs::read_to_string(marker)
            .ok()?
            .strip_prefix(MARKER)?
            .to_owned(),
    )
}
impl Candidate {
    pub fn read(path: PathBuf) -> Option<Self> {
        if !recoverable(&path) {
            return None;
        }
        let meta = path.symlink_metadata().ok()?;
        let name = label(&path)
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "Несохранённая копия".into());
        Some(Self {
            path,
            name,
            bytes: meta.len(),
            modified: meta.modified().ok(),
        })
    }
    pub fn size(&self) -> String {
        if self.bytes >= 1024 * 1024 {
            format!("{:.1} МиБ", self.bytes as f64 / 1048576.)
        } else {
            format!("{} КиБ", self.bytes.div_ceil(1024))
        }
    }
}

impl Preferences {
    pub(super) fn discard_copy(&mut self, entry: &Candidate) -> Result<()> {
        ensure!(
            entry.path.parent() == self.dir.as_deref()
                && self.recovery.contains(entry)
                && Candidate::read(entry.path.clone()).as_ref() == Some(entry),
            "Список копий изменился. Откройте начальный экран снова."
        );
        std::fs::remove_file(&entry.path).context("Не удалось удалить копию")?;
        if label(&entry.path).is_some() {
            let _ = std::fs::remove_file(entry.path.with_extension("busy"));
        }
        self.recovery.retain(|c| c.path != entry.path);
        Ok(())
    }
}

struct Pending {
    revision: u64,
    path: PathBuf,
    result: Receiver<Result<NamedTempFile>>,
}

#[derive(Default)]
pub(super) struct Recovery {
    pending: Option<Pending>,
    written: Option<u64>,
    lease: Option<Lease>,
}

impl Recovery {
    fn start(&mut self, doc: &Session, path: PathBuf, label: &str, ctx: Context) -> Result<()> {
        if self.lease.is_none() {
            ensure!(
                !path.try_exists()?,
                "Уже существует другая копия восстановления"
            );
            self.lease = Some(Lease::new(&path, label)?);
        }
        let revision = doc.revision();
        let data = doc.project().clone();
        let target = path.clone();
        let (sender, result) = mpsc::channel();
        std::thread::Builder::new()
            .name("tamus-recovery".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                let staged = data
                    .rsf()
                    .and_then(|bytes| tamus::storage::stage_file(&target, &bytes));
                if sender.send(staged).is_ok() {
                    ctx.request_repaint();
                }
            })?;
        self.pending = Some(Pending {
            revision,
            path,
            result,
        });
        Ok(())
    }

    fn complete(&mut self, staged: Result<NamedTempFile>) -> Result<()> {
        let Some(pending) = self.pending.take() else {
            return Ok(());
        };
        staged?
            .persist(&pending.path)
            .context("Не удалось заменить копию восстановления")?;
        self.written = Some(pending.revision);
        Ok(())
    }

    fn poll(&mut self) -> Result<()> {
        if let Some(task) = &self.pending {
            match task.result.try_recv() {
                Ok(file) => self.complete(file)?,
                Err(TryRecvError::Disconnected) => {
                    self.complete(Err(anyhow::anyhow!("Поток сохранения остановлен")))?
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        Ok(())
    }
}

impl Editor {
    pub(super) fn clear_backup(&mut self) {
        // Dropping a receiver also drops any queued temporary file. If the
        // worker is still running, send() returns the file and drops it there.
        self.recovery.pending = None;
        if self.recovery.written.take().is_some()
            && let Some(file) = self.prefs.backup()
            && std::fs::remove_file(file).is_err()
        {
            // Keep future saves independent of a read-only or externally locked copy.
            self.prefs.recovery_id = fastrand::u64(..);
        }
        self.recovery.lease = None;
        self.last_save = Instant::now();
    }

    pub(super) fn autosave(&mut self, ctx: &Context) {
        if !self.doc.dirty() {
            if self.recovery.lease.is_some() {
                self.clear_backup();
            }
            return;
        }
        if let Err(e) = self.recovery.poll() {
            self.notify(format!("Ошибка автосохранения · {e}"));
            self.last_save = Instant::now();
        }
        if self.recovery.pending.is_some() {
            // The worker requests a repaint. Also handle unexpected thread exits.
            ctx.request_repaint_after(Duration::from_secs(2));
            return;
        }
        if self.recovery.written == Some(self.doc.revision()) {
            return;
        }
        let Some(file) = self.prefs.backup() else {
            return;
        };
        if self.last_save.elapsed() >= EVERY {
            let label = self
                .file
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .or_else(|| self.doc.model().map(|m| m.name.as_str()))
                .unwrap_or_default();
            match self.recovery.start(&self.doc, file, label, ctx.clone()) {
                Ok(()) => ctx.request_repaint_after(Duration::from_secs(2)),
                Err(e) => self.notify(format!("Ошибка автосохранения · {e}")),
            }
            self.last_save = Instant::now();
        }
        ctx.request_repaint_after(EVERY.saturating_sub(self.last_save.elapsed()));
    }

    #[cfg(test)]
    pub(super) fn complete_backup(&mut self) {
        let Some(task) = self.recovery.pending.as_ref() else {
            panic!("Нет задачи автосохранения")
        };
        let staged = task
            .result
            .recv_timeout(Duration::from_secs(45))
            .expect("Нет ответа");
        self.recovery.complete(staged).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn start(dir: &Path) -> Editor {
        let mut editor = Editor::new(Preferences::from_dir(dir.to_owned()));
        editor.request(Request::Demo);
        editor.edit_page("Черновик", |d| d.status = 1);
        editor
    }
    fn begin(editor: &mut Editor) {
        editor.last_save = Instant::now() - EVERY;
        editor.autosave(&Context::default());
        assert!(editor.recovery.pending.is_some());
    }

    #[test]
    fn old_snapshot_cannot_mark_newer_edits_as_backed_up() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = start(dir.path());
        let path = editor.prefs.backup().unwrap();
        let first = editor.doc.revision();
        begin(&mut editor);
        editor.edit_page("Поправка", |d| d.status = 2);
        // No actor can see a half-written recovery file.
        assert!(!path.exists());
        editor.complete_backup();
        assert_eq!(editor.recovery.written, Some(first));
        assert_eq!(
            Project::open(&path)
                .unwrap()
                .page(editor.doc.page_id())
                .unwrap()
                .status,
            1
        );
        begin(&mut editor);
        editor.complete_backup();
        assert_eq!(editor.recovery.written, Some(editor.doc.revision()));
        assert_eq!(
            Project::open(&path)
                .unwrap()
                .page(editor.doc.page_id())
                .unwrap()
                .status,
            2
        );
        editor.last_save = Instant::now() - EVERY;
        editor.autosave(&Context::default());
        assert!(editor.recovery.pending.is_none());
        assert!(editor.doc.undo() && editor.doc.undo());
        editor.autosave(&Context::default());
        assert!(!path.exists());
        assert!(!path.with_extension("busy").exists());
    }

    #[test]
    fn disconnection_and_write_failure_leave_last_good_copy_readable() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = start(dir.path());
        let path = editor.prefs.backup().unwrap();
        begin(&mut editor);
        editor.complete_backup();
        let bytes = fs::read(&path).unwrap();
        for disconnect in [true, false] {
            let (send, result) = mpsc::channel();
            editor.recovery.pending = Some(Pending {
                revision: 444,
                path: path.clone(),
                result,
            });
            if !disconnect {
                send.send(Err(anyhow::anyhow!("Нет места"))).unwrap();
            }
            drop(send);
            assert!(editor.recovery.poll().is_err());
            assert!(editor.recovery.pending.is_none());
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }

    #[test]
    fn explicit_save_cancels_the_receivers_before_an_old_worker_can_publish() {
        let dir = tempfile::tempdir().unwrap();
        let mut editor = Editor::new(Preferences::from_dir(dir.path().to_owned()));
        let path = editor.prefs.backup().unwrap();
        let output = dir.path().join("Проект.rsf");
        fs::write(&output, Project::demo().rsf().unwrap()).unwrap();
        editor.request(Request::Open(output.clone()));
        editor.edit_page("Черновик", |d| d.status = 1);
        begin(&mut editor);
        editor.complete_backup();
        let (send, result) = mpsc::channel();
        editor.recovery.pending = Some(Pending {
            revision: editor.doc.revision(),
            path: path.clone(),
            result,
        });
        let tmp = tamus::storage::stage_file(&path, b"old").unwrap();
        let staged = tmp.path().to_owned();
        assert!(editor.save(false));
        assert!(send.send(Ok(tmp)).is_err());
        assert!(!staged.exists() && !path.exists() && !path.with_extension("busy").exists());
        assert_eq!(
            Project::open(&output)
                .unwrap()
                .page(editor.doc.page_id())
                .unwrap()
                .status,
            1
        );
        editor.request(Request::New("Другая модель".into(), Notation::Dfd));
        begin(&mut editor);
        editor.complete_backup();
        assert_eq!(
            Project::open(&path).unwrap().models[0].name,
            "Другая модель"
        );
    }

    #[test]
    fn discard_is_limited_to_the_selected_unchanged_snapshot_in_the_local_folder() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let mut editor = start(dir.path());
        let file = editor.prefs.backup().unwrap();
        begin(&mut editor);
        editor.complete_backup();
        let name = editor.doc.model().unwrap().name.clone();
        let source = dir.path().join("Проект.rsf");
        fs::copy(&file, &source).unwrap();
        drop(editor);
        let mut prefs = Preferences::from_dir(dir.path().to_owned());
        let copy = prefs.recovery[0].clone();
        assert_eq!(copy.name, name);
        assert!(copy.bytes > 0);
        let external = other.path().join("recovery-old.rsf");
        fs::copy(&file, &external).unwrap();
        assert!(
            prefs
                .discard_copy(&Candidate::read(external.clone()).unwrap())
                .is_err()
        );
        let mut stale = copy.clone();
        stale.bytes += 1;
        assert!(prefs.discard_copy(&stale).is_err());
        assert!(file.exists() && external.exists() && source.exists());
        prefs.discard_copy(&copy).unwrap();
        assert!(!file.exists() && !file.with_extension("busy").exists());
        assert!(prefs.recovery.is_empty());
        assert!(source.exists() && external.exists());
    }

    #[test]
    fn only_a_closed_editor_can_offer_its_copy_for_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let mut left = start(dir.path());
        let mut right = start(dir.path());
        let a = left.prefs.backup().unwrap();
        let b = right.prefs.backup().unwrap();
        assert_ne!(a, b);
        begin(&mut left);
        begin(&mut right);
        left.complete_backup();
        right.complete_backup();
        let found = || {
            Preferences::from_dir(dir.path().to_owned())
                .recovery
                .into_iter()
                .map(|c| c.path)
                .collect::<Vec<_>>()
        };
        assert!(found().is_empty());
        drop(left);
        assert_eq!(found().as_slice(), std::slice::from_ref(&a));
        // A crash leaves a stale marker on disk but releases its OS lock.
        fs::write(a.with_extension("busy"), b"").unwrap();
        assert_eq!(found().as_slice(), std::slice::from_ref(&a));
        right.clear_backup();
        assert!(!b.exists());
        let mut next = Editor::new(Preferences::from_dir(dir.path().to_owned()));
        next.request(Request::Recover(a.clone()));
        assert!(next.file.is_none() && next.doc.dirty());
        assert_eq!(next.doc.page().unwrap().status, 1);
        assert_eq!(found(), [a]);
    }
}
