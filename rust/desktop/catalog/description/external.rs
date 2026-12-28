//! Only the explicit “Open copy” button starts the locally chosen program.
//! Project bytes, metadata and file names are never command-line arguments.
use super::*;
use std::fs;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use tempfile::TempDir;

const MAX: u64 = 8 * 1024 * 1024;

fn application(input: &str) -> Result<PathBuf> {
    let program = PathBuf::from(input.trim());
    ensure!(program.is_absolute(), "Выберите приложение по полному пути");
    let program = program.canonicalize().context("Приложение не найдено")?;
    let info = program.metadata()?;
    #[cfg(target_os = "macos")]
    if program
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("app"))
        && info.is_dir()
    {
        ensure!(
            program.join("Contents/Info.plist").is_file(),
            "Это не пакет приложения macOS"
        );
        return Ok(program);
    }
    ensure!(
        info.is_file(),
        "Выберите исполняемый файл текстового редактора"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            info.permissions().mode() & 0o111 != 0,
            "У приложения нет права на запуск"
        );
    }
    #[cfg(windows)]
    ensure!(
        program
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("exe")),
        "В Windows выберите приложение с расширением EXE"
    );
    Ok(program)
}
fn command(program: &Path, path: &Path) -> Command {
    #[cfg(target_os = "macos")]
    if program.is_dir() {
        let mut command = Command::new("/usr/bin/open");
        command.arg("-a").arg(program).arg(path);
        return command;
    }
    let mut command = Command::new(program);
    command.arg(path);
    command
}

pub(super) struct CopyFile {
    dir: TempDir,
    opened: String,
}
impl CopyFile {
    fn new(source: &str) -> Result<Self> {
        ensure!(source.len() as u64 <= MAX, "Исходный текст больше 8 МиБ");
        let mut builder = tempfile::Builder::new();
        builder.prefix("tamus-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let dir = builder
            .tempdir()
            .context("Не удалось создать временную папку")?;
        let copy = Self {
            dir,
            opened: source.to_owned(),
        };
        let mut file = fs::File::create_new(copy.path())?;
        file.write_all(source.as_bytes())?;
        file.sync_all()?;
        Ok(copy)
    }
    // A plain text suffix also keeps shell integrations from mistaking a
    // possibly active legacy page for a document to display in the browser.
    fn path(&self) -> PathBuf {
        self.dir.path().join("description.html.txt")
    }
    fn start(program: &str, source: &str) -> Result<Self> {
        let program = application(program)?;
        let copy = Self::new(source)?;
        let path = copy.path().canonicalize()?;
        let mut child = command(&program, &path)
            .current_dir(copy.dir.path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("Не удалось открыть выбранный редактор")?;
        // A running editor may immediately return and hand the file off to an
        // existing window. Process lifetime is not a document-save signal.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(copy)
    }
    fn read(&self) -> Result<String> {
        let path = self.path();
        let data = fs::symlink_metadata(&path)
            .context("Не найдена рабочая копия. Сохраните изменения по прежнему пути.")?;
        ensure!(
            data.file_type().is_file(),
            "Нужен обычный файл в папке копии"
        );
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                data.file_attributes() & 0x400 == 0,
                "Нужен исходный файл без перенаправления"
            );
        }
        let file = fs::File::open(&path)?;
        let mut buf = Vec::new();
        file.take(MAX + 1).read_to_end(&mut buf)?;
        ensure!(buf.len() as u64 <= MAX, "Файл больше 8 МиБ");
        let value = html::decode(&buf)?;
        ensure!(!value.contains('\0'), "Файл содержит двоичные данные");
        Description::parse(&value)?;
        Ok(value)
    }
}

#[derive(Default)]
pub(super) struct External {
    pub(super) program: String,
    pub(super) active: bool,
    file: Option<CopyFile>,
    review: Option<String>,
    discard: bool,
    error: String,
}

impl External {
    pub(super) fn guard(&mut self) -> bool {
        if !self.active {
            return false;
        }
        if self.file.is_some() {
            self.discard = !self.discard;
        } else {
            self.active = false;
        }
        true
    }
    fn remember(&self, prefs: &mut Preferences) -> Result<()> {
        let next = if self.program.trim().is_empty() {
            None
        } else {
            application(&self.program)?;
            Some(PathBuf::from(self.program.trim()))
        };
        let old = std::mem::replace(&mut prefs.html_editor, next);
        if let Err(e) = prefs.try_persist() {
            prefs.html_editor = old;
            return Err(e);
        }
        Ok(())
    }
    fn review(&mut self) -> Result<()> {
        self.review = None;
        let copy = self.file.as_ref().context("Нет рабочей копии")?;
        let incoming = copy.read()?;
        ensure!(
            incoming != copy.opened,
            "Копия не изменилась. Сохраните файл во внешней программе."
        );
        self.review = Some(incoming);
        Ok(())
    }
    fn checked_text(&self) -> Result<&str> {
        let value = self
            .review
            .as_deref()
            .context("Сначала проверьте изменения")?;
        let file = self.file.as_ref().context("Нет рабочей копии")?;
        ensure!(
            file.read()? == value,
            "Файл снова изменился. Обновите просмотр перед применением."
        );
        Ok(value)
    }
}

// Bound the amount of source laid out even when a large generated page has
// no newlines. Show the common starting position of the first difference.
fn preview(text: &str, index: usize) -> String {
    let start = index.saturating_sub(72);
    let mut value = if start > 0 {
        "…".to_owned()
    } else {
        String::new()
    };
    let mut chars = text.chars().skip(start);
    value.extend(chars.by_ref().take(2400));
    if chars.next().is_some() {
        value.push('…');
    }
    value
}
impl Draft {
    pub(super) fn external_options(&mut self, prefs: &Preferences) {
        self.external = External {
            active: true,
            program: prefs
                .html_editor
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            ..Default::default()
        };
    }
    fn choose_external(&mut self, ui: &mut Ui, prefs: &mut Preferences) {
        ui.label("Выберите доверенный текстовый редактор. Ему будет передан один временный файл с исходным HTML в UTF-8. Проверьте путь перед запуском.");
        let native = files::native_available();
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.external.program)
                    .desired_width(ui.available_width() - if native { 90. } else { 1. })
                    .hint_text(if cfg!(target_os = "macos") {
                        "Путь к приложению .app или программе"
                    } else {
                        "Полный путь к программе"
                    }),
            );
            if native && ui.button("Обзор…").clicked() {
                let picker = rfd::FileDialog::new().set_title("Выберите текстовый редактор");
                #[cfg(windows)]
                let picker = picker.add_filter("Приложение", &["exe"]);
                if let Some(path) = picker.pick_file() {
                    self.external.program = path.to_string_lossy().into_owned();
                    self.external.error.clear();
                }
            }
        });
        let app = self.external.program.trim();
        let launch = !app.is_empty();
        let changed = prefs.html_editor.as_deref() != launch.then(|| Path::new(app));
        ui.label(subtle("Путь хранится на этом компьютере. Чтобы забыть выбор, очистите поле и сохраните настройку."));
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(launch, egui::Button::new("Открыть копию"))
                .clicked()
            {
                match CopyFile::start(&self.external.program, &self.value()) {
                    Ok(copy) => {
                        self.external.file = Some(copy);
                        self.external.error.clear();
                    }
                    Err(e) => self.external.error = format!("{e:#}"),
                }
            }
            if ui
                .add_enabled(
                    changed,
                    egui::Button::new(if launch {
                        "Запомнить выбор"
                    } else {
                        "Забыть выбор"
                    }),
                )
                .clicked()
            {
                match self.external.remember(prefs) {
                    Ok(()) => self.external.error.clear(),
                    Err(e) => self.external.error = format!("{e:#}"),
                }
            }
            if ui.button("Назад").clicked() {
                self.external.active = false;
            }
        });
    }
    pub(super) fn take_external(&mut self) -> Result<()> {
        let text = self.external.checked_text()?.to_owned();
        self.load(text)?;
        self.external = External::default();
        self.message =
            "Изменения перенесены в черновик. Проверьте описание и нажмите «Сохранить».".into();
        Ok(())
    }
    pub(super) fn external_dialog(&mut self, ui: &mut Ui, prefs: &mut Preferences) {
        let size = ui.ctx().screen_rect().size();
        ui.set_width((size.x - 88.).clamp(380., 720.));
        ui.heading("Внешний редактор HTML");
        if self.external.discard {
            ui.label("Удалить временную копию? Несохранённые в Tamus изменения из внешнего редактора будут потеряны. Сначала закройте файл в другой программе.");
            ui.horizontal_wrapped(|ui| {
                if primary(ui, "Вернуться").clicked() {
                    self.external.discard = false;
                }
                if ui
                    .button(RichText::new("Удалить копию").color(palette().danger))
                    .clicked()
                {
                    self.external = External::default();
                }
            });
            return;
        }
        if let Some(file) = self.external.file.as_ref() {
            ui.label("Сохраните файл во внешней программе и закройте его. Затем проверьте изменения здесь.");
            let label = file.path().display().to_string();
            ui.horizontal(|ui| {
                if ui.button("Копировать путь").clicked() {
                    ui.ctx().copy_text(label.clone());
                }
                ui.add(egui::Label::new(subtle(&label)).truncate())
                    .on_hover_text(label);
            });
            if let Some(incoming) = self.external.review.as_ref() {
                let index = file
                    .opened
                    .chars()
                    .zip(incoming.chars())
                    .take_while(|(a, b)| a == b)
                    .count();
                ui.label(subtle(format!(
                    "Фрагмент у первого отличия  ·  символ {}",
                    index + 1
                )));
                ui.columns(2, |cols| {
                    for (i, (title, text)) in [("Черновик", &file.opened), ("Изменения", incoming)]
                        .into_iter()
                        .enumerate()
                    {
                        cols[i].label(bold(format!("{title}  ·  {} Б", text.len()), 14.));
                        ScrollArea::vertical()
                            .id_salt(("external-source", i))
                            .max_height((size.y - 351.).clamp(65., 280.))
                            .show(&mut cols[i], |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(preview(text, index)).monospace(),
                                    )
                                    .wrap(),
                                );
                            });
                    }
                });
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(if self.external.review.is_some() {
                        "Обновить"
                    } else {
                        "Проверить изменения"
                    })
                    .clicked()
                {
                    self.external.error = self
                        .external
                        .review()
                        .err()
                        .map_or_else(String::new, |e| format!("{e:#}"));
                }
                if self.external.review.is_some()
                    && primary(ui, "В черновик").clicked()
                    && let Err(e) = self.take_external()
                {
                    self.external.error = format!("{e:#}");
                }
                if ui.button("Отменить…").clicked() {
                    self.external.discard = true;
                }
            });
        } else {
            self.choose_external(ui, prefs);
        }
        if !self.external.error.is_empty() {
            ui.add(
                egui::Label::new(RichText::new(&self.external.error).color(palette().danger))
                    .truncate(),
            )
            .on_hover_text(&self.external.error);
        }
    }
}

#[cfg(feature = "screenshot")]
impl Draft {
    pub(super) fn test_comparison(&mut self) {
        let copy = CopyFile::new(&self.value()).unwrap();
        fs::write(
            copy.path(),
            format!("{}\n<p>Согласовать до пятницы</p>", self.value()),
        )
        .unwrap();
        self.external.file = Some(copy);
        self.external.review().unwrap();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn external_editor_is_an_explicit_local_option_with_a_single_literal_path() {
        let dir = tempfile::tempdir().unwrap();
        let executable = std::env::current_exe().unwrap();
        let mut prefs = Preferences::from_dir(dir.path().to_owned());
        let mut state = External {
            program: executable.display().to_string(),
            ..Default::default()
        };
        state.remember(&mut prefs).unwrap();
        let restored = Preferences::from_dir(dir.path().to_owned());
        assert_eq!(restored.html_editor, Some(executable.clone()));
        let path = dir.path().join("пример 1 & 2 'каталог'.txt");
        let cmd = command(&executable, &path);
        assert_eq!(cmd.get_program(), executable);
        assert_eq!(cmd.get_args().collect::<Vec<_>>(), [path.as_os_str()]);
        assert!(application("editor").is_err());
        assert!(application(dir.path().to_str().unwrap()).is_err());
        state.program = "не выбрано".into();
        assert!(state.remember(&mut prefs).is_err());
        assert_eq!(prefs.html_editor, restored.html_editor);
        state.program.clear();
        state.remember(&mut prefs).unwrap();
        assert!(
            Preferences::from_dir(dir.path().to_owned())
                .html_editor
                .is_none()
        );
    }
    #[test]
    fn copy_does_not_replace_a_draft_until_review_and_an_explicit_save() {
        use super::super::tests::setup;
        let (mut editor, mut f) = setup("<p>Исходник</p>");
        f.change_mode(Mode::Source).unwrap();
        f.code.push_str("<p>Не потерять</p>");
        let saved = editor.project().rsf().unwrap();
        f.external_options(&editor.prefs);
        let copy = CopyFile::new(&f.value()).unwrap();
        let path = copy.path();
        assert_eq!(fs::read_to_string(&path).unwrap(), f.code);
        f.external.file = Some(copy);
        assert!(f.external.review().is_err());
        assert!(f.guard() && f.external.discard);
        assert!(f.guard() && !f.external.discard);
        fs::write(&path, "<p>Черновик</p>").unwrap();
        assert!(f.take_external().is_err());
        f.external.review().unwrap();
        let updated = "<b>Согласовано &amp; подписано</b>";
        fs::write(&path, updated).unwrap();
        assert!(f.take_external().is_err());
        assert!(f.value().contains("Не потерять"));
        f.external.review().unwrap();
        f.take_external().unwrap();
        assert_eq!(f.value(), updated);
        assert!(!path.exists());
        assert_eq!(editor.project().rsf().unwrap(), saved);
        f.apply(&mut editor.doc).unwrap();
        let path = format!("elements/{}/{}/Core/index.html", f.id, f.attr);
        assert_eq!(editor.project().db.file(&path).unwrap(), updated.as_bytes());
        assert!(editor.doc.undo());
        assert!(!editor.doc.dirty());
        assert_eq!(editor.project().rsf().unwrap(), saved);
    }
    #[test]
    fn copy_rejects_binary_oversized_and_redirected_files() {
        let file = CopyFile::new("<p>Привет</p>").unwrap();
        let path = file.path();
        fs::write(&path, b"abc\0").unwrap();
        assert!(file.read().is_err());
        fs::File::create(&path).unwrap().set_len(MAX + 1).unwrap();
        assert!(file.read().is_err());
        fs::remove_file(&path).unwrap();
        assert!(file.read().is_err());
        #[cfg(unix)]
        {
            let another = file.dir.path().join("other.html");
            fs::write(&another, b"other").unwrap();
            std::os::unix::fs::symlink(&another, &path).unwrap();
            assert!(file.read().is_err());
        }
    }
    #[cfg(unix)]
    #[test]
    fn the_editor_receives_only_a_copy_and_saves_back_to_its_path() {
        use std::{
            os::unix::fs::PermissionsExt,
            time::{Duration, Instant},
        };
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Редактор & проверка");
        fs::write(
            &app,
            "#!/bin/sh\n[ \"$#\" = 1 ] || exit 1\nprintf 'Проверено' > \"$1\"\n",
        )
        .unwrap();
        fs::set_permissions(&app, fs::Permissions::from_mode(0o700)).unwrap();
        let copy = CopyFile::start(app.to_str().unwrap(), "Исходник").unwrap();
        let start = Instant::now();
        while copy.read().ok().as_deref() != Some("Проверено") {
            assert!(start.elapsed() < Duration::from_secs(8));
            std::thread::sleep(Duration::from_millis(15));
        }
    }
}
