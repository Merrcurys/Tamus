//! A generated file is not a project. Exporting it must not change the
//! active document, its dirty flag or the list of recently opened models.
use super::*;
use tamus::storage::write_new;

pub(in crate::desktop) enum Saved {
    Pending,
    Done(PathBuf),
    Cancelled,
}

pub(in crate::desktop) struct Export {
    text: String,
    ext: String,
    data: Vec<u8>,
    project: Option<PathBuf>,
    confirm: Option<PathBuf>,
    error: String,
    focus: bool,
}

pub(in crate::desktop) fn filename(title: &str, ext: &str) -> String {
    let clean = title[..title.floor_char_boundary(200.min(title.len()))]
        .chars()
        .take(100)
        .map(|c| {
            if c.is_control() || "\\/:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect::<String>();
    let title = clean.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let stem = if title.is_empty() {
        "Таблица"
    } else {
        title
    };
    // Windows reserves device names even when they have an extension.
    let first = stem
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(
        first.as_str(),
        "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        first.strip_prefix(prefix).is_some_and(|tail| {
            matches!(
                tail,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    });
    let prefix = if reserved { "_" } else { "" };
    if ext.is_empty() {
        format!("{prefix}{stem}")
    } else {
        format!("{prefix}{stem}.{ext}")
    }
}
pub(in crate::desktop) fn native_available() -> bool {
    !cfg!(target_os = "linux")
        || std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some_and(|s| !s.is_empty())
}

pub(in crate::desktop) fn check_destination(project: Option<&Path>, path: &Path) -> Result<()> {
    let Some(source) = project else {
        return Ok(());
    };
    let resolved = |path: &Path| -> Result<PathBuf> {
        if path.try_exists()? {
            return Ok(path.canonicalize()?);
        }
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        Ok(parent
            .canonicalize()?
            .join(path.file_name().context("Укажите имя файла")?))
    };
    let source = resolved(source)?;
    let dest = resolved(path)?;
    ensure!(
        dest != source && !(source.is_dir() && dest.starts_with(&source)),
        "Выберите путь вне открытого проекта"
    );
    Ok(())
}

impl Export {
    pub(in crate::desktop) fn new(
        title: &str,
        ext: &str,
        data: Vec<u8>,
        dir: Option<&Path>,
    ) -> Self {
        let dir = dir
            .map(Path::to_owned)
            .or_else(|| {
                directories::UserDirs::new()
                    .map(|u| u.document_dir().unwrap_or(u.home_dir()).to_owned())
            })
            .unwrap_or_default();
        Self {
            text: dir.join(filename(title, ext)).to_string_lossy().into(),
            ext: ext.to_owned(),
            project: None,
            data,
            confirm: None,
            error: String::new(),
            focus: true,
        }
    }
    // An attachment has its own file name and may have no extension.
    // Even an absolute name from a foreign archive is only a suggested leaf.
    pub(in crate::desktop) fn attachment(name: &str, data: &[u8], project: Option<&Path>) -> Self {
        let name = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
        let name = if name.trim_matches('.').is_empty() {
            "Вложение"
        } else {
            name
        };
        let mut file = Self::new(name, "", data.to_vec(), project.and_then(Path::parent));
        file.project = project.map(Path::to_owned);
        file
    }
    pub(in crate::desktop) fn classifier_file(data: Vec<u8>, project: Option<&Path>) -> Self {
        let mut f = Self::new(
            "Классификаторы",
            "rsf",
            data,
            project.and_then(Path::parent),
        );
        f.project = project.map(Path::to_owned);
        f
    }
    pub(in crate::desktop) fn into_bytes(self) -> Vec<u8> {
        self.data
    }
    pub(in crate::desktop) fn pick(&mut self, manual: bool) -> Saved {
        if manual || !native_available() {
            return Saved::Pending;
        }
        self.browse()
    }
    fn browse(&mut self) -> Saved {
        let initial = Path::new(&self.text);
        let mut picker = if self.ext.is_empty() {
            rfd::FileDialog::new().set_title("Сохранить копию вложения")
        } else {
            rfd::FileDialog::new()
                .set_title("Экспорт")
                .add_filter(self.ext.to_uppercase(), &[&self.ext])
        };
        if let Some(dir) = initial.parent().filter(|d| d.is_dir()) {
            picker = picker.set_directory(dir);
        }
        if let Some(name) = initial.file_name() {
            picker = picker.set_file_name(name.to_string_lossy());
        }
        let Some(path) = picker.save_file() else {
            return Saved::Cancelled;
        };
        self.text = path.to_string_lossy().into();
        self.commit(path, true, false)
    }

    fn commit(&mut self, mut path: PathBuf, native: bool, confirmed: bool) -> Saved {
        let result = (|| -> Result<Saved> {
            ensure!(
                path.file_name().is_some() && !path.is_dir(),
                "Укажите путь и имя файла"
            );
            let added = !self.ext.is_empty() && path.extension().is_none();
            if added {
                path.set_extension(&self.ext);
            }
            ensure!(
                self.ext.is_empty()
                    || path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case(&self.ext)),
                "Укажите расширение .{}",
                self.ext
            );
            check_destination(self.project.as_deref(), &path)?;
            ensure!(!path.is_dir(), "Укажите имя файла, а не каталог");
            if path.try_exists()? {
                if !confirmed && (!native || added) {
                    self.confirm = Some(path);
                    return Ok(Saved::Pending);
                }
                write_file(&path, &self.data)?;
            } else {
                write_new(&path, &self.data)?;
            }
            Ok(Saved::Done(path))
        })();
        result.unwrap_or_else(|e| {
            self.error = format!("{e:#}");
            self.focus = true;
            Saved::Pending
        })
    }

    pub(in crate::desktop) fn show(&mut self, ui: &mut Ui) -> Saved {
        ui.set_width((ui.ctx().screen_rect().width() - 90.).clamp(380., 580.));
        let mut action = Saved::Pending;
        if let Some(path) = self.confirm.clone() {
            ui.heading("Заменить существующий файл?");
            ui.label(path.display().to_string());
            ui.horizontal(|ui| {
                if ui
                    .button(RichText::new("Заменить").color(palette().danger))
                    .clicked()
                {
                    self.confirm = None;
                    action = self.commit(path, false, true);
                }
                if ui.button("Изменить путь").clicked() {
                    self.confirm = None;
                    self.focus = true;
                }
                if ui.button("Отмена").clicked() {
                    action = Saved::Cancelled;
                }
            });
            return action;
        }
        if self.ext.is_empty() {
            ui.heading("Сохранить копию вложения");
        } else {
            ui.heading(format!("Экспорт в {}", self.ext.to_uppercase()));
        }
        ui.label("Путь к файлу");
        let text = ui.add(egui::TextEdit::singleline(&mut self.text).desired_width(f32::INFINITY));
        if self.focus {
            text.request_focus();
            self.focus = false;
        }
        if text.changed() {
            self.error.clear();
        }
        if !self.error.is_empty() {
            ui.add(egui::Label::new(RichText::new(&self.error).color(palette().danger)).truncate())
                .on_hover_text(&self.error);
        }
        ui.horizontal(|ui| {
            if primary(ui, "Сохранить").clicked() || ui.input(|i| i.key_pressed(Key::Enter))
            {
                action = self.commit(PathBuf::from(self.text.trim()), false, false);
            }
            if native_available() && ui.button("Обзор…").clicked() {
                let result = self.browse();
                if !matches!(result, Saved::Cancelled) {
                    action = result;
                }
            }
            if ui.button("Отмена").clicked() {
                action = Saved::Cancelled;
            }
        });
        action
    }
}

impl Editor {
    pub(in crate::desktop) fn export_bytes(
        &mut self,
        title: &str,
        ext: &str,
        data: Vec<u8>,
        manual: bool,
    ) -> bool {
        let mut file = Export::new(
            title,
            ext,
            data,
            self.file.as_deref().and_then(Path::parent),
        );
        match file.pick(manual) {
            Saved::Pending => self.dialog = Some(Dialog::ExportPath(Box::new(file))),
            Saved::Done(path) => self.notify(format!("Сохранено · {}", path.display())),
            Saved::Cancelled => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generated_stems_are_portable_across_all_platforms() {
        assert_eq!(filename("Nul .итог", "pdf"), "_Nul .итог.pdf");
        assert_eq!(filename("com1", "xlsX"), "_com1.xlsX");
        assert_eq!(filename("..  /модель:?  ", "csv"), "_модель__.csv");
        assert_eq!(filename("...", "xlsx"), "Таблица.xlsx");
        let text = filename(&"受信箱".repeat(90), "xlsx");
        assert!(text.len() <= 210 && text.ends_with(".xlsx"));
    }
    #[test]
    fn copying_an_attachment_keeps_the_extension_optional_and_protects_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("Модель.rsf");
        fs::write(&project, b"old").unwrap();
        let mut file = Export::attachment(r"..\..\README", b"data", Some(&project));
        let out = dir.path().join("README");
        assert_eq!(Path::new(&file.text), out);
        assert!(matches!(
            file.commit(project.clone(), true, true),
            Saved::Pending
        ));
        assert!(file.error.contains("вне открытого проекта"));
        assert_eq!(fs::read(&project).unwrap(), b"old");
        assert!(matches!(
            file.commit(out.clone(), false, false),
            Saved::Done(_)
        ));
        assert_eq!(fs::read(out).unwrap(), b"data");
        let project = dir.path().join("Данные.ramus");
        fs::create_dir(&project).unwrap();
        let mut file = Export::attachment("../../NUL.csv", b"csv", Some(&project));
        assert_eq!(Path::new(&file.text), dir.path().join("_NUL.csv"));
        let bad = project.join("files.yaml");
        assert!(matches!(
            file.commit(bad.clone(), false, true),
            Saved::Pending
        ));
        assert!(!bad.exists());
        let target = dir.path().join("Файл.csv");
        fs::write(&target, b"keep").unwrap();
        assert!(matches!(
            file.commit(target.clone(), false, false),
            Saved::Pending
        ));
        assert_eq!(file.confirm.as_ref(), Some(&target));
        assert_eq!(fs::read(target).unwrap(), b"keep");
    }
    #[test]
    fn classifier_export_checks_the_final_name_after_adding_the_rsf_extension() {
        let dir = tempfile::tempdir().unwrap();
        let stem = dir.path().join("Проект");
        let open = stem.with_extension("rsf");
        fs::write(&open, b"project").unwrap();
        let mut f = Export::classifier_file(b"fragment".to_vec(), Some(&open));
        for path in [stem, open.clone()] {
            assert!(matches!(f.commit(path, false, false), Saved::Pending));
            assert!(f.confirm.is_none() && f.error.contains("вне открытого проекта"));
            assert_eq!(fs::read(&open).unwrap(), b"project");
        }
    }

    #[test]
    fn disabled_picker_no_extension_and_overwrite_require_a_separate_choice() {
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("Цены");
        let path = other.with_extension("xlsx");
        fs::write(&path, b"old").unwrap();
        let mut f = Export::new("Цены", "xlsx", b"new".to_vec(), Some(dir.path()));
        assert!(matches!(f.pick(true), Saved::Pending));
        assert_eq!(Path::new(&f.text), path);
        for (where_, native) in [(other, true), (path.clone(), false)] {
            assert!(matches!(f.commit(where_, native, false), Saved::Pending));
            assert_eq!(f.confirm.take().unwrap(), path);
            assert_eq!(fs::read(&path).unwrap(), b"old");
        }
        assert!(matches!(
            f.commit(path.clone(), false, true),
            Saved::Done(_)
        ));
        assert_eq!(fs::read(&path).unwrap(), b"new");
    }
    #[test]
    fn invalid_paths_preserve_other_files_and_the_export_can_be_retried() {
        let dir = tempfile::tempdir().unwrap();
        let mut f = Export::new("../Файл/Юг?", "csv", b"abc".to_vec(), Some(dir.path()));
        assert_eq!(Path::new(&f.text).parent(), Some(dir.path()));
        let rsf = dir.path().join("Проект.rsf");
        fs::write(&rsf, b"source").unwrap();
        for path in [
            rsf.clone(),
            dir.path().to_owned(),
            PathBuf::new(),
            dir.path().join("missing/123.csv"),
        ] {
            assert!(matches!(f.commit(path, false, false), Saved::Pending));
            assert!(!f.error.is_empty() && f.confirm.is_none());
        }
        assert_eq!(fs::read(&rsf).unwrap(), b"source");
        let leaf = dir.path().join("Таблица");
        assert!(matches!(
            f.commit(leaf.clone(), false, false),
            Saved::Done(_)
        ));
        assert_eq!(fs::read(leaf.with_extension("csv")).unwrap(), b"abc");
        let upper = dir.path().join("Таблица 2.CSV");
        assert!(matches!(
            f.commit(upper.clone(), false, false),
            Saved::Done(_)
        ));
        assert_eq!(fs::read(upper).unwrap(), b"abc");
    }
    #[test]
    fn manual_export_keeps_the_open_project_and_generated_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let mut e = Editor::new(Preferences::default());
        let project = dir.path().join("Модель.rsf");
        e.file = Some(project.clone());
        let dirty = e.doc.dirty();
        assert!(e.export_bytes("Паспорт", "docx", vec![34, 12, 9], true));
        let Some(Dialog::ExportPath(mut f)) = e.dialog.take() else {
            panic!()
        };
        let path = dir.path().join("Паспорт.docx");
        assert_eq!(Path::new(&f.text), path);
        assert!(matches!(
            f.commit(path.clone(), false, false),
            Saved::Done(_)
        ));
        assert_eq!(fs::read(path).unwrap(), vec![34, 12, 9]);
        assert_eq!(e.file.as_ref(), Some(&project));
        assert_eq!(e.doc.dirty(), dirty);
    }
}
