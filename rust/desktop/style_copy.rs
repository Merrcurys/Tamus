//! Preview changes across all sheets before applying them in one transaction.
use super::*;
use tamus::appearance::{Appearance, Changes};
use tamus::hierarchy::BlockStyle;

pub(super) struct Form {
    source: Appearance,
    sheet: Id,
    revision: u64,
    preview: Result<Changes>,
}
impl Form {
    fn new(doc: &Session, source: Appearance) -> Self {
        let sheet = doc.page_id();
        Self {
            source,
            sheet,
            revision: doc.revision(),
            preview: doc.project().preview_appearance(sheet, source),
        }
    }

    fn apply(&self, doc: &mut Session) -> Result<usize> {
        ensure!(
            self.revision == doc.revision() && self.sheet == doc.page_id(),
            "Проект изменился. Откройте копирование оформления ещё раз."
        );
        doc.edit_counted("Копирование оформления", |p| {
            Ok(p.copy_appearance(self.sheet, self.source)?.count())
        })
    }
}

impl Editor {
    pub(super) fn role_appearance(&mut self, ui: &mut Ui, id: Id) {
        if ui.button("Копировать оформление роли…").clicked() {
            self.open_appearance(Appearance::Role {
                id,
                fields: BlockStyle::ALL,
                size: false,
            });
            ui.close();
        }
    }
    pub(super) fn arrow_appearance(&mut self, ui: &mut Ui, id: Id) {
        if ui.button("Копировать оформление стрелки…").clicked() {
            self.open_appearance(Appearance::Arrow(id));
            ui.close();
        }
    }

    pub(super) fn open_appearance(&mut self, source: Appearance) {
        self.canvas.stop();
        self.dialog = Some(Dialog::Appearance(Form::new(&self.doc, source)));
    }

    pub(super) fn appearance_dialog(&mut self, ui: &mut Ui, form: &mut Form) -> bool {
        ui.set_width((ui.ctx().screen_rect().width() - 90.).clamp(325., 460.));
        let before = form.source;
        match &mut form.source {
            Appearance::Arrow(_) => {
                ui.heading("Оформление стрелок");
                ui.label("Перенести цвет, стиль линии и шрифт на стрелки с общей записью в составе потока.");
                ui.label(subtle("Маршруты, подписи, выноски и статусы сохранятся."));
            }
            Appearance::Role { fields, size, .. } => {
                ui.heading("Оформление ролей");
                ui.label("Применить к другим ролям с общей записью в составе.");
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut fields.background, "Заливка");
                    ui.checkbox(&mut fields.foreground, "Цвет текста");
                    ui.checkbox(&mut fields.font, "Шрифт");
                    ui.checkbox(size, "Размер")
                        .on_hover_text("Сохранить левый верхний угол и перестроить стрелки");
                });
            }
        }
        if before != form.source {
            form.preview = self.project().preview_appearance(form.sheet, form.source);
        }
        ui.separator();
        let mut enabled = false;
        match &form.preview {
            Ok(changes) if changes.matches == 0 => {
                ui.label("Других объектов с общей записью в проекте нет.");
            }
            Ok(changes) if changes.count() == 0 => {
                ui.label("Нечего менять. Выбранные свойства уже совпадают.");
            }
            Ok(changes) => {
                enabled = true;
                ui.label(bold(
                    format!(
                        "Изменится объектов  {}  ·  Листов  {}",
                        changes.count(),
                        changes.sheets.len()
                    ),
                    15.,
                ));
                ui.label(subtle(
                    "Область действия — все модели проекта. Для отмены достаточно одного шага.",
                ));
            }
            Err(e) => {
                ui.label(RichText::new(e.to_string()).color(palette().danger));
            }
        }
        let mut keep = true;
        ui.horizontal(|ui| {
            if ui
                .add_enabled_ui(enabled, |ui| primary(ui, "Применить"))
                .inner
                .clicked()
            {
                let r = form.apply(&mut self.doc);
                match r {
                    Ok(n) => {
                        self.notify(format!("Оформление изменено · {n}"));
                        keep = false;
                    }
                    Err(e) => form.preview = Err(e),
                }
            }
            if ui.button("Отмена").clicked() {
                keep = false;
            }
        });
        keep
    }
}
