//! Import is staged in the same draft as a manual edit. Exports are
//! generated only from passive text and marks, even on the source tab.
use super::*;
use files::Saved;
use std::io::Read;
use tamus::report::Document;

pub(super) fn read(path: &Path) -> Result<String> {
    const LIMIT: u64 = 8 * 1024 * 1024;
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    ensure!(
        matches!(ext.as_str(), "htm" | "html" | "txt" | "docx"),
        "Выберите файл DOCX, HTML, HTM или TXT"
    );
    let file = std::fs::File::open(path)
        .with_context(|| format!("Не удалось открыть {}", path.display()))?;
    ensure!(file.metadata()?.is_file(), "Выберите обычный файл");
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= LIMIT, "Файл описания больше 8 МиБ");
    if ext == "docx" {
        return Ok(Description::from_docx(&bytes)?.html());
    }
    let s = html::decode(&bytes)?;
    ensure!(!s.contains('\0'), "Файл содержит двоичные данные");
    if ext == "txt" {
        Ok(Description::plain(&s.replace("\r\n", "\n").replace('\r', "\n")).html())
    } else {
        Ok(s)
    }
}

impl Draft {
    pub(super) fn export_data(&self, ext: &str) -> Result<Vec<u8>> {
        let parsed;
        let page = if self.mode == Mode::Source {
            parsed = Description::parse(&self.code)?;
            &parsed
        } else {
            self.field.page().as_ref()
        };
        ensure!(!page.text().is_empty(), "В описании нет текста");
        Ok(match ext {
            "html" => page.html().into_bytes(),
            "txt" => page.text().as_bytes().to_vec(),
            "docx" => Document::from_description(&self.name, page).docx()?,
            "pdf" => Document::from_description(&self.name, page).pdf()?,
            _ => anyhow::bail!("Неизвестный формат описания"),
        })
    }
    fn finish(&mut self, export: files::Export, result: Saved) {
        match result {
            Saved::Pending => self.export = Some(export),
            Saved::Done(path) => {
                self.error.clear();
                self.message = format!("Описание сохранено в {}", path.display());
            }
            Saved::Cancelled => {}
        }
    }
    pub(super) fn exchange_buttons(&mut self, ui: &mut Ui) {
        if ui
            .add_enabled(!self.dirty(), egui::Button::new("Из файла…"))
            .on_disabled_hover_text("Сначала сохраните набранный текст или отмените правки")
            .clicked()
        {
            self.import = Some((String::new(), true));
            self.error.clear();
        }
        let mut selected = None;
        ui.menu_button("В файл…", |ui| {
            ui.set_max_width(262.);
            ui.label(subtle(
                "Текст с основным оформлением, без ссылок и вложений",
            ));
            ui.separator();
            for (name, ext) in [
                ("Документ Word", "docx"),
                ("Документ PDF", "pdf"),
                ("Страница HTML", "html"),
                ("Простой текст", "txt"),
            ] {
                if ui.button(name).clicked() {
                    selected = Some(ext);
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text("Удерживайте Shift при выборе формата, чтобы задать путь вручную");
        if let Some(ext) = selected {
            match self.export_data(ext) {
                Ok(data) => {
                    let mut save = files::Export::new(&self.name, ext, data, None);
                    let result = save.pick(ui.input(|i| i.modifiers.shift));
                    self.finish(save, result);
                }
                Err(e) => self.error = format!("{e:#}"),
            }
        }
    }
    pub(super) fn exchange_dialog(&mut self, ui: &mut Ui) -> bool {
        if let Some(mut pending) = self.export.take() {
            let result = pending.show(ui);
            self.finish(pending, result);
            return true;
        }
        let Some((mut path, focus)) = self.import.take() else {
            return false;
        };
        ui.set_width((ui.ctx().screen_rect().width() - 90.).clamp(380., 580.));
        ui.heading("Прочитать описание из файла");
        ui.label("Текст заменит содержимое редактора. Чтобы записать его в проект, нажмите «Сохранить» после проверки.");
        ui.add_space(6.);
        ui.label(subtle("Из Word читаются основной текст и базовые выделения. Таблицы станут текстом. Рисунки, поля страницы и вложения не переносятся."));
        ui.add_space(6.);
        ui.label(subtle("Путь к файлу DOCX, HTML, HTM или TXT до 8 МиБ"));
        let mut closed = false;
        let mut load = false;
        ui.horizontal(|ui| {
            let native = files::native_available();
            let input = ui.add(
                TextEdit::singleline(&mut path)
                    .desired_width(ui.available_width() - if native { 94. } else { 2. }),
            );
            if focus {
                input.request_focus();
            }
            load = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if native
                && ui.button("Обзор…").clicked()
                && let Some(picked) = rfd::FileDialog::new()
                    .set_title("Выберите описание")
                    .add_filter("Описание", &["docx", "html", "htm", "txt"])
                    .pick_file()
            {
                path = picked.to_string_lossy().into_owned();
                self.error.clear();
            }
        });
        if !self.error.is_empty() {
            ui.label(RichText::new(&self.error).color(palette().danger));
        }
        ui.add_space(8.);
        ui.horizontal(|ui| {
            load |= primary(ui, "Прочитать").clicked();
            if ui.button("Назад").clicked() {
                closed = true;
                self.error.clear();
            }
        });
        if load {
            match read(Path::new(path.trim().trim_matches('"'))).and_then(|s| self.load(s)) {
                Ok(()) => {
                    self.message = "Файл прочитан. Проверьте текст перед сохранением.".into();
                    closed = true;
                }
                Err(e) => self.error = format!("{e:#}"),
            }
        }
        if !closed {
            self.import = Some((path, load));
        }
        true
    }
}
