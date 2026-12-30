//! A save is anchored to the exact input read at open time. Editing the
//! document, moving around and undoing changes do not advance that baseline.
use crate::{
    Project,
    directory::{Snapshot, digest, snapshot},
    storage::{read_file, write_file},
};
use anyhow::{Context, Result, ensure};
use std::fs;
use std::path::{Path, PathBuf};

// On Unix the current inode stays valid across an atomic replacement.
// Windows can reject replacement of a locked destination. Hold an
// exclusive, delete-on-close sidecar there, including on process exit.
#[cfg(not(windows))]
fn writer_guard(path: &Path) -> std::io::Result<fs::File> {
    let file = fs::OpenOptions::new().read(true).write(true).open(path)?;
    file.try_lock()?;
    Ok(file)
}

#[cfg(windows)]
fn writer_guard(path: &Path) -> std::io::Result<fs::File> {
    use sha2::{Digest, Sha256};
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let key = Sha256::digest(name.as_bytes());
    fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(path.with_file_name(format!(".tamus-{key:x}.lock")))
}

#[derive(Debug)]
enum Origin {
    File { expected: [u8; 32], native: bool },
    Folder(Snapshot),
}

#[derive(Debug)]
pub struct WorkingCopy {
    path: PathBuf,
    origin: Origin,
}

/// Previous project bytes are available to the local history only after
/// the save has completed. They are never put inside the shared document.
#[derive(Debug, Default)]
pub struct Saved {
    pub previous: Option<Vec<u8>>,
    pub changed: Vec<String>,
}

impl WorkingCopy {
    /// Imported IDL and Tamus JSON start as detached copies. Neither is
    /// overwritten by Ctrl+S. Folders and project.ramus are equivalent.
    pub fn open(path: &Path) -> Result<(Project, Option<Self>)> {
        if path.is_dir() || path.file_name().is_some_and(|s| s == "project.ramus") {
            let (project, root, files) = snapshot(path)?;
            return Ok((
                project,
                Some(Self {
                    path: root,
                    origin: Origin::Folder(files),
                }),
            ));
        }
        let extension = path.extension().unwrap_or_default();
        let native = extension.eq_ignore_ascii_case("tamus");
        if native || extension.eq_ignore_ascii_case("rsf") {
            let path = path.canonicalize()?;
            let data = read_file(&path)?;
            if (native && data.starts_with(crate::native::MAGIC))
                || (!native && data.starts_with(b"PK"))
            {
                let project = if native {
                    Project::from_tamus(&data)?
                } else {
                    Project::from_rsf(&data)?
                };
                return Ok((
                    project,
                    Some(Self {
                        path,
                        origin: Origin::File {
                            expected: digest(&data),
                            native,
                        },
                    }),
                ));
            }
        }
        Ok((Project::open(path)?, None))
    }
    /// Explicit Save As. The caller handles the overwrite prompt for a
    /// different document and calls save() when this is the current one.
    pub fn save_as_rsf(path: &Path, project: &Project) -> Result<Self> {
        ensure!(
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("rsf")),
            "Укажите имя файла с расширением .rsf"
        );
        Self::publish(path, project.desktop_rsf()?, false)
    }
    pub fn save_as_tamus(path: &Path, project: &Project) -> Result<Self> {
        ensure!(
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("tamus")),
            "Укажите имя файла с расширением .tamus"
        );
        Self::publish(path, project.native_bytes()?, true)
    }
    fn publish(path: &Path, bytes: Vec<u8>, native: bool) -> Result<Self> {
        write_file(path, &bytes)?;
        Ok(Self {
            path: path.canonicalize()?,
            origin: Origin::File {
                expected: digest(&bytes),
                native,
            },
        })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn is_directory(&self) -> bool {
        matches!(self.origin, Origin::Folder(_))
    }
    pub fn matches_path(&self, path: &Path) -> bool {
        self.path == path || path.canonicalize().is_ok_and(|p| p == self.path)
    }
    pub fn save(&mut self, project: &Project) -> Result<Saved> {
        ensure!(
            self.path.canonicalize().is_ok_and(|p| p == self.path),
            "Проект удалён или перемещён. Используйте «Сохранить как…»."
        );
        match &mut self.origin {
            Origin::Folder(files) => crate::directory::save_changes(&self.path, files, project),
            Origin::File { expected, native } => {
                let bytes = if *native {
                    project.native_bytes()?
                } else {
                    project.desktop_rsf()?
                };
                let _guard = writer_guard(&self.path)
                    .context("Проект занят или нет прав на запись. Повторите сохранение или выберите другое имя.")?;
                let old = read_file(&self.path)?;
                ensure!(
                    digest(&old) == *expected,
                    "Файл изменился на диске. Чтобы сохранить обе версии, используйте «Сохранить как…»."
                );
                if bytes == old {
                    return Ok(Saved::default());
                }
                // Local version storage expects the original database ZIP.
                let previous = if *native {
                    crate::native::snapshot(&old)?.to_vec()
                } else {
                    old
                };
                write_file(&self.path, &bytes)?;
                *expected = digest(&bytes);
                Ok(Saved {
                    previous: Some(previous),
                    changed: vec![
                        self.path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                    ],
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclusive_while_saving_then_no_sidecar() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Проект.rsf");
        fs::write(&file, b"project").unwrap();
        {
            let _guard = writer_guard(&file).unwrap();
            assert!(writer_guard(&file).is_err());
        }
        drop(writer_guard(&file).unwrap());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
