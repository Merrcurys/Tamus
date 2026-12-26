//! Incremental saves for the schema 4 tree. Plan against what the encoder
//! would have produced before editing, not against raw YAML. Hand formatting
//! and comments in untouched files must survive. No recursive replacement.
use super::read::Source;
use crate::{
    Project,
    storage::{read_file, safe_path, write_file},
    working::Saved,
};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

type Hash = [u8; 32];
pub(crate) type Snapshot = BTreeMap<String, Hash>;
pub(crate) fn digest(data: &[u8]) -> Hash {
    Sha256::digest(data).into()
}
pub(crate) fn snapshot(path: &Path) -> Result<(Project, PathBuf, Snapshot)> {
    Project::read_directory(path, true)
}

/// A file referenced by a stream can live anywhere inside a foreign project.
/// Only update the directories owned by the standard Ramus encoder.
fn managed(name: &str) -> bool {
    if !safe_path(name)
        || name.split('/').any(|p| {
            p.eq_ignore_ascii_case(".git")
                || p.ends_with(['.', ' '])
                || p.chars().any(char::is_control)
        })
    {
        return false;
    }
    matches!(
        name,
        "project.ramus" | "attributes.yaml" | "streams.yaml" | ".local/streams.yaml"
    ) || name
        .strip_prefix("qualifiers/")
        .is_some_and(|s| !s.contains('/') && s.ends_with(".yaml"))
        || ["attachments/", "properties/", "streams/", ".local/user/"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

fn changes(before: &Snapshot, after: &Snapshot) -> Vec<String> {
    let names = before.keys().chain(after.keys()).collect::<BTreeSet<_>>();
    let mut names: Vec<_> = names
        .into_iter()
        .filter(|&key| before.get(key) != after.get(key))
        .cloned()
        .collect();
    // Data first, then its index and the manifest. Remove obsolete names last.
    names.sort_by_key(|name| {
        if !after.contains_key(name) {
            3
        } else {
            match name.as_str() {
                "project.ramus" => 2,
                "streams.yaml" | ".local/streams.yaml" => 1,
                _ => 0,
            }
        }
    });
    names
}

fn verify(expected: &Snapshot, actual: &Snapshot) -> Result<()> {
    if expected != actual {
        let list = changes(expected, actual);
        bail!(
            "Проект изменился на диске ({}). Используйте «Сохранить как…», чтобы сохранить свою версию.",
            list[0]
        );
    }
    Ok(())
}

fn ensure_folder(root: &Path, source: &Source, name: &str) -> Result<()> {
    let mut folder = String::new();
    for piece in name.split('/') {
        if !folder.is_empty() {
            folder.push('/');
        }
        folder.push_str(piece);
        if source.checked(&folder, true)?.is_none() {
            fs::create_dir(root.join(&folder))?;
            source
                .checked(&folder, true)?
                .context("Не удалось создать каталог")?;
        }
    }
    Ok(())
}

fn writer_lock(root: &Path, source: &Source) -> Result<fs::File> {
    ensure_folder(root, source, ".local")?;
    let lock = ".local/tamus-save.lock";
    source.checked(lock, false)?;
    let handle = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join(lock))?;
    handle
        .try_lock()
        .context("Проект уже сохраняется в другом окне. Повторите попытку.")?;
    Ok(handle)
}

/// For a rename that only changes case or Unicode normalization, do not
/// assume the volume distinguishes the old and new names.
fn check_destinations(
    source: &Source,
    files: &Snapshot,
    before: &Snapshot,
    names: &[String],
) -> Result<()> {
    for name in names {
        ensure!(
            managed(name),
            "Нестандартный путь {name}. Сохраните проект в отдельный каталог."
        );
        if before.contains_key(name) {
            ensure!(
                files.contains_key(name) && source.checked(name, false)?.is_some(),
                "В проекте другое имя файла {name}. Экспортируйте новый каталог."
            );
        } else {
            ensure!(
                source.checked(name, false)?.is_none(),
                "Файл {name} уже существует. Выберите другое имя или сохраните отдельную копию."
            );
        }
    }
    Ok(())
}

struct Step<'a> {
    name: &'a str,
    moved: bool,
    installed: bool,
}
struct Transaction<'a> {
    root: &'a Path,
    source: &'a Source,
    old: PathBuf,
    new: PathBuf,
    previous: &'a Snapshot,
    generated: &'a Snapshot,
    steps: Vec<Step<'a>>,
}

impl<'a> Transaction<'a> {
    fn install(&mut self, name: &'a str) -> Result<()> {
        self.steps.push(Step {
            name,
            moved: false,
            installed: false,
        });
        let step = self.steps.last_mut().unwrap();
        let target = self.root.join(name);
        let backup = self.old.join(name);
        let candidate = self.new.join(name);
        let path = self.source.checked(name, false)?;
        if let Some(expected) = self.previous.get(name) {
            let from = path.with_context(|| format!("Файл {name} исчез"))?;
            fs::create_dir_all(backup.parent().unwrap())?;
            fs::rename(from, &backup)?;
            step.moved = true;
            let info = fs::symlink_metadata(&backup)?;
            ensure!(
                info.is_file()
                    && !super::read::linked(&info)
                    && digest(&read_file(&backup)?) == *expected,
                "Файл {name} изменился при сохранении"
            );
            if self.generated.contains_key(name) {
                fs::set_permissions(&candidate, info.permissions())?;
            }
        } else {
            ensure!(path.is_none(), "Путь уже занят: {name}");
        }
        if self.generated.contains_key(name) {
            if let Some((parent, _)) = name.rsplit_once('/') {
                ensure_folder(self.root, self.source, parent)?;
            }
            // Never replace a file another editor created since preflight.
            tempfile::TempPath::try_from_path(candidate)?.persist_noclobber(&target)?;
            step.installed = true;
        }
        Ok(())
    }
    fn revert(&self, step: &Step<'_>) -> Result<()> {
        let name = step.name;
        let target = self.root.join(name);
        if step.installed {
            let file = self
                .source
                .checked(name, false)?
                .context("Исчез новый файл")?;
            ensure!(
                self.generated.get(name) == Some(&digest(&read_file(&file)?)),
                "Файл успел измениться"
            );
            fs::rename(file, self.new.join(name))?;
        }
        if step.moved {
            ensure!(
                self.source.checked(name, false)?.is_none(),
                "Файл успел измениться"
            );
            fs::rename(self.old.join(name), target)?;
        }
        Ok(())
    }
    fn rollback(&self) -> Vec<String> {
        self.steps
            .iter()
            .rev()
            .filter_map(|s| self.revert(s).err().map(|e| format!("{} · {e}", s.name)))
            .collect()
    }
}

pub(crate) fn save_changes(root: &Path, files: &mut Snapshot, project: &Project) -> Result<Saved> {
    let source = Source::new(root.to_owned(), false);
    let (old, _, loaded) = snapshot(root)
        .context("Не удалось проверить файлы проекта. Сохраните изменения отдельно.")?;
    verify(files, &loaded)?;
    let before = old.render_directory(None)?;
    let after = project.render_directory(None)?;
    let names = changes(&before, &after);
    if names.is_empty() {
        return Ok(Saved::default());
    }
    check_destinations(&source, files, &before, &names)?;
    let _guard = writer_lock(root, &source)?;
    let work = tempfile::Builder::new()
        .prefix("tamus-save-")
        .tempdir_in(root.join(".local"))?;
    let previous = old.rsf()?;
    // The full pre-save model stays available in .local if the process dies.
    write_file(&work.path().join("before.rsf"), &previous)?;
    let stage = work.path().join("prepared");
    let generated = project.render_directory(Some(&stage))?;
    verify(&after, &generated)?;
    let (_, _, prepared) = snapshot(&stage)?;
    verify(&after, &prepared)?;
    let mut expected = files.clone();
    for name in &names {
        if let Some(hash) = after.get(name) {
            expected.insert(name.clone(), *hash);
        } else {
            expected.remove(name);
        }
    }
    let (_, _, current) = snapshot(root)?;
    verify(files, &current)?;
    let mut transaction = Transaction {
        root,
        source: &source,
        old: work.path().join("original"),
        new: stage,
        previous: files,
        generated: &after,
        steps: vec![],
    };
    let result = (|| -> Result<()> {
        for name in &names {
            transaction
                .install(name)
                .with_context(|| format!("Не удалось сохранить {name}"))?;
        }
        let (_, _, actual) = snapshot(root)?;
        verify(&expected, &actual)
    })();
    if let Err(e) = result {
        let errors = transaction.rollback();
        if errors.is_empty() {
            return Err(e.context("Изменения не записаны. Предыдущие файлы возвращены."));
        }
        let retained = work.keep();
        bail!(
            "Ошибка сохранения ({e:#}). Часть файлов изменилась во время отката. Резервная копия в {}. {}",
            retained.display(),
            errors.join(", ")
        );
    }
    *files = expected;
    Ok(Saved {
        previous: Some(previous),
        changed: names,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interruption_during_publication_returns_original_bytes_and_retains_concurrent_edit() {
        for concurrent in [false, true] {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path();
            let new = root.join("prepared");
            fs::create_dir(&new).unwrap();
            let a = "attributes.yaml";
            let b = "project.ramus";
            fs::write(root.join(a), b"before").unwrap();
            fs::write(root.join(b), b"manifest").unwrap();
            fs::write(new.join(a), b"after").unwrap();
            // b is absent from staging, simulating a volume error after a was replaced.
            let before = Snapshot::from([
                (a.into(), digest(b"before")),
                (b.into(), digest(b"manifest")),
            ]);
            let after = Snapshot::from([(a.into(), digest(b"after")), (b.into(), digest(b"next"))]);
            let source = Source::new(root.canonicalize().unwrap(), false);
            let mut tx = Transaction {
                root,
                source: &source,
                old: root.join("backup"),
                new,
                previous: &before,
                generated: &after,
                steps: vec![],
            };
            tx.install(a).unwrap();
            assert!(tx.install(b).is_err());
            if concurrent {
                fs::write(root.join(a), b"other").unwrap();
            }
            let errors = tx.rollback();
            assert_eq!(fs::read(root.join(b)).unwrap(), b"manifest");
            if concurrent {
                assert_eq!(errors.len(), 1);
                assert_eq!(fs::read(root.join(a)).unwrap(), b"other");
                assert_eq!(fs::read(root.join("backup").join(a)).unwrap(), b"before");
            } else {
                assert!(errors.is_empty());
                assert_eq!(fs::read(root.join(a)).unwrap(), b"before");
            }
        }
    }
}
