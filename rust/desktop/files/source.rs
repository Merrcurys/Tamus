//! Open a report or module. Keep OS paths intact and let the user
//! enter a path directly, including on desktops without an XDG portal.
use super::*;
use std::io::Read;

#[derive(Clone, Copy)]
pub(in crate::desktop) enum SourceKind {
    Report,
    Chart,
    Jssp,
    Module,
}

impl SourceKind {
    fn ext(self) -> &'static str {
        match self {
            Self::Chart | Self::Report => "xml",
            Self::Jssp => "jssp",
            Self::Module => "js",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Report => "Шаблон отчёта XML",
            Self::Chart => "Настройки графика XML",
            Self::Jssp => "Текст шаблона JSSP",
            Self::Module => "Модуль JavaScript",
        }
    }

    fn limit(self) -> (u64, &'static str) {
        match self {
            Self::Report => (2 * 1024 * 1024, "Файл отчёта превышает 2 МиБ"),
            Self::Chart => (4 * 1024 * 1024, "Настройки графика превышают 4 МиБ"),
            Self::Module | Self::Jssp => (256 * 1024, "Файл больше 256 КиБ"),
        }
    }
}

pub(in crate::desktop) enum Opening<T> {
    Pending,
    Cancelled,
    Ready(String, T),
}

pub(in crate::desktop) struct Source {
    kind: SourceKind,
    text: String,
    native: Option<PathBuf>,
    error: String,
    focus: bool,
}

fn browse(ext: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Открыть файл")
        .add_filter(ext.to_uppercase(), &[ext])
        .pick_file()
}

fn limited(path: &Path, kind: SourceKind) -> Result<Vec<u8>> {
    let (limit, message) = kind.limit();
    let info = fs::metadata(path).context("Не удалось найти файл")?;
    ensure!(info.is_file(), "Укажите путь к обычному файлу");
    ensure!(info.len() <= limit, "{message}");
    let file = fs::File::open(path).context("Не удалось открыть файл")?;
    let mut bytes = vec![];
    file.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "{message}");
    Ok(bytes)
}

impl Source {
    pub(in crate::desktop) fn pick(kind: SourceKind, manual: bool) -> Option<Self> {
        let native = if manual || !native_available() {
            None
        } else {
            Some(browse(kind.ext())?)
        };
        Some(Self {
            kind,
            text: String::new(),
            native,
            error: String::new(),
            focus: true,
        })
    }

    fn read_source<T>(
        &mut self,
        path: &Path,
        decode: impl FnOnce(Vec<u8>) -> Result<T>,
    ) -> Opening<T> {
        match limited(path, self.kind).and_then(decode) {
            Ok(value) => {
                let name = path.file_stem().unwrap_or_default().to_string_lossy();
                Opening::Ready(name.into_owned(), value)
            }
            Err(error) => {
                self.text = path.to_str().unwrap_or_default().to_owned();
                self.error = format!("{error:#}");
                self.focus = true;
                Opening::Pending
            }
        }
    }

    pub(in crate::desktop) fn show<T>(
        &mut self,
        ui: &mut Ui,
        decode: impl FnOnce(Vec<u8>) -> Result<T>,
    ) -> Opening<T> {
        if let Some(path) = self.native.take() {
            ui.ctx().request_repaint();
            return self.read_source(&path, decode);
        }
        let width = (ui.ctx().screen_rect().width() - 90.).clamp(265., 540.);
        ui.set_width(width);
        ui.heading(self.kind.title());
        ui.label("Путь к файлу в кодировке UTF-8");
        let field = egui::TextEdit::singleline(&mut self.text).desired_width(width);
        let response = ui.add(field);
        if std::mem::take(&mut self.focus) {
            response.request_focus();
        }
        if response.changed() {
            self.error.clear();
        }
        let enter = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if self.error.is_empty() {
            ui.label(subtle("Проверьте содержимое перед внесением в проект."));
        } else {
            ui.colored_label(palette().danger, &self.error);
        }
        ui.separator();
        let mut path = None;
        let mut cancel = false;
        ui.horizontal_wrapped(|ui| {
            let valid = !self.text.trim().is_empty();
            let button = ui.add_enabled_ui(valid, |ui| primary(ui, "Загрузить"));
            if valid && (enter || button.inner.clicked()) {
                path = Some(PathBuf::from(&self.text));
            }
            if native_available() && ui.button("Обзор…").clicked() {
                path = browse(self.kind.ext());
            }
            cancel = ui.button("Отмена").clicked();
        });
        if cancel {
            return Opening::Cancelled;
        }
        match path {
            Some(path) => self.read_source(&path, decode),
            None => Opening::Pending,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_and_script_readers_bound_the_data_before_conversion() {
        use SourceKind::{Chart, Jssp, Module, Report};
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("Входной файл");
        assert!(limited(temp.path(), Module).is_err());
        assert!(limited(&file, Report).is_err());
        for (kind, cap) in [
            (Module, 256 * 1024),
            (Jssp, 256 * 1024),
            (Report, 2 * 1024 * 1024),
            (Chart, 4 * 1024 * 1024),
        ] {
            let input = fs::File::create(&file).unwrap();
            input.set_len(cap).unwrap();
            assert_eq!(limited(&file, kind).unwrap().len() as u64, cap);
            input.set_len(cap + 1).unwrap();
            let mut reader = Source::pick(kind, true).unwrap();
            let mut called = false;
            let state = reader.read_source(&file, |_| {
                called = true;
                Ok(())
            });
            assert!(matches!(state, Opening::Pending));
            assert!(!called && !reader.error.is_empty());
            assert_eq!(Path::new(&reader.text), file);
        }
    }
}
