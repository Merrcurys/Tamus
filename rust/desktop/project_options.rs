//! ProjectOptionsPanel operates on the base function of the selected
//! model, including its readers. Applying it should never switch sheets.
use super::*;
use crate::desktop::picker::OptionsMenu as _;
use tamus::{
    Model,
    paper::{self, Resize, Summary},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Data,
    Paper,
    Readers,
}

#[derive(Clone, PartialEq, Eq)]
struct Fields {
    project: String,
    used: String,
    author: String,
    description: String,
    prefix: String,
    status: i32,
    other: String,
}

impl Fields {
    fn new(model: &Model) -> Self {
        let context = &model.pages[&model.root];
        Self {
            project: model.project.clone(),
            used: model.used_at.clone(),
            author: model.author.clone(),
            description: model.description.clone(),
            prefix: model.letter.clone(),
            status: context.status,
            other: context.other_status.clone(),
        }
    }

    fn set(&self, model: &mut Model) {
        model.project.clone_from(&self.project);
        model.used_at.clone_from(&self.used);
        model.author.clone_from(&self.author);
        model.description.clone_from(&self.description);
        model.letter.clone_from(&self.prefix);
        let context = model.pages.get_mut(&model.root).unwrap();
        context.status = self.status;
        context.other_status.clone_from(&self.other);
    }

    fn data(&mut self, ui: &mut Ui) {
        let width = (ui.available_width() - 148.).max(250.);
        egui::Grid::new("info")
            .num_columns(2)
            .spacing(vec2(12., 9.))
            .show(ui, |ui| {
                for (name, value) in [
                    ("Проект", &mut self.project),
                    ("Автор", &mut self.author),
                    ("Используется в", &mut self.used),
                ] {
                    ui.label(subtle(name));
                    ui.add(egui::TextEdit::singleline(value).desired_width(width));
                    ui.end_row();
                }
                ui.label(subtle("Префикс"));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.prefix)
                            .desired_width(86.)
                            .char_limit(16),
                    );
                    ui.label(subtle(format!(
                        "{}-0   /   {}0   /   {}1",
                        self.prefix, self.prefix, self.prefix
                    )));
                });
                ui.end_row();
                ui.label(subtle("Статус проекта"));
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("status")
                        .width(176.)
                        .selected_text(model::STATUSES[self.status.clamp(0, 4) as usize])
                        .choices(ui, crate::desktop::theme::Glyph::Check, |ui| {
                            for (i, title) in model::STATUSES.iter().enumerate() {
                                ui.selectable_value(&mut self.status, i as i32, *title);
                            }
                        });
                    if self.status == 4 {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.other)
                                .desired_width(width - 205.)
                                .hint_text("Свой статус"),
                        );
                    }
                });
                ui.end_row();
            });
        ui.label(subtle("Описание"));
        ui.add(
            egui::TextEdit::multiline(&mut self.description)
                .desired_rows(4)
                .desired_width(f32::INFINITY),
        );
    }
}

struct Sample {
    summary: Summary,
    title: String,
    model: Model,
    image: Option<Result<egui::TextureHandle>>,
}

pub(super) struct Form {
    root: Id,
    revision: u64,
    sheet: Id,
    child: Option<Id>,
    tab: Tab,
    fields: Fields,
    original: Fields,
    readers: readers::Form,
    original_size: String,
    size: String,
    changes: Resize,
    sample: Option<Sample>,
    discard: bool,
    error: String,
}

impl Form {
    fn new(doc: &Session) -> Option<Self> {
        let m = doc.model()?;
        let fields = Fields::new(m);
        Some(Self {
            root: m.root,
            revision: doc.revision(),
            sheet: doc.page_id(),
            child: if doc.page_id() != m.root {
                Some(doc.page_id())
            } else {
                m.tree()
                    .into_iter()
                    .skip(1)
                    .find(|row| m.pages.contains_key(&row.id))
                    .map(|row| row.id)
            },
            tab: Tab::Data,
            original: fields.clone(),
            fields,
            readers: readers::Form::project(&m.pages[&m.root]),
            original_size: m.default_size.clone(),
            size: m.default_size.clone(),
            changes: Resize::default(),
            sample: None,
            discard: false,
            error: String::new(),
        })
    }

    fn paper_changed(&self) -> bool {
        self.size != self.original_size || self.changes.include_custom
    }
    fn changed(&self) -> bool {
        self.fields != self.original || self.paper_changed() || self.readers.changed()
    }

    pub(super) fn guard(&mut self) -> bool {
        self.discard = self.changed();
        self.discard
    }

    fn validate(&self) -> Result<()> {
        if self.fields.prefix != self.original.prefix {
            let code = self.fields.prefix.trim();
            ensure!(
                !code.is_empty()
                    && code == self.fields.prefix
                    && !code.contains(char::is_whitespace),
                "Укажите непустой префикс без пробелов"
            );
        }
        if self.fields.status == 4
            && (self.fields.status != self.original.status
                || self.fields.other != self.original.other)
        {
            ensure!(
                !self.fields.other.trim().is_empty(),
                "Укажите свой статус проекта"
            );
        }
        if self.paper_changed() {
            ensure!(paper::valid(&self.size), "Выберите формат листа");
        }
        Ok(())
    }

    fn update(&self, m: &mut Model) -> Result<Summary> {
        self.fields.set(m);
        if let Some(rows) = self.readers.changes()? {
            m.pages
                .get_mut(&self.root)
                .context("Нет контекстной диаграммы")?
                .readers = rows;
        }
        if self.paper_changed() {
            return m.set_default_paper(&self.size, self.changes);
        }
        Ok(Summary::default())
    }

    fn apply(&self, doc: &mut Session) -> Result<Summary> {
        ensure!(
            doc.model().is_some_and(|m| m.root == self.root) && doc.revision() == self.revision,
            "Модель изменилась. Откройте её параметры заново"
        );
        if !self.changed() {
            return Ok(Summary::default());
        }
        self.validate()?;
        doc.edit("Параметры проекта", |p| {
            self.update(p.model_mut(self.root).context("Нет модели")?)
        })
    }

    fn sample(&mut self, model: &Model) -> Result<&mut Sample> {
        if self.sample.is_none() {
            let mut model = model.clone();
            let summary = self.update(&mut model)?;
            let title = model
                .tree()
                .into_iter()
                .find(|row| row.id == self.sheet)
                .map(|row| row.code)
                .unwrap_or_default();
            self.sample = Some(Sample {
                summary,
                model,
                title,
                image: None,
            });
        }
        Ok(self.sample.as_mut().unwrap())
    }

    fn paper(&mut self, ui: &mut Ui, m: &Model, height: f32) {
        let custom = m
            .pages
            .values()
            .filter(|sheet| sheet.size != m.default_size)
            .count();
        let before = (self.size.clone(), self.changes, self.sheet);
        let mut panels = self
            .size
            .split_once('x')
            .and_then(|(_, n)| n.parse::<u32>().ok())
            .unwrap_or(1);
        let mut large = self.size.starts_with("A3");
        let initial = (large, panels);
        ui.horizontal_wrapped(|ui| {
            ui.label("Формат модели");
            ui.selectable_value(&mut large, false, "A4");
            ui.selectable_value(&mut large, true, "A3");
            ui.separator();
            ui.label("По горизонтали");
            egui::ComboBox::from_id_salt("paper-panels")
                .selected_text(format!("× {panels}"))
                .width(65.)
                .choices(ui, crate::desktop::theme::Glyph::Grid, |ui| {
                    for i in 1..=10 {
                        ui.selectable_value(&mut panels, i, format!("× {i}"));
                    }
                });
            ui.separator();
            if ui.button("Сбросить").clicked() {
                large = self.original_size.starts_with("A3");
                panels = self
                    .original_size
                    .split_once('x')
                    .and_then(|(_, n)| n.parse().ok())
                    .unwrap_or(1);
                self.size.clone_from(&self.original_size);
                self.changes = Resize::default();
            }
        });
        if initial != (large, panels) {
            let base = if large { "A3" } else { "A4" };
            self.size = if panels == 1 {
                base.into()
            } else {
                format!("{base}x{panels}")
            };
        }
        ui.horizontal_top(|ui| {
            let layout = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(vec2(275., height), layout, |ui| {
                ui.set_width(275.);
                ui.label(bold("При смене A4 и A3", 14.));
                ui.checkbox(&mut self.changes.drawings, "Масштабировать рисунки")
                    .on_hover_text("Изменить размеры блоков, координаты и маршруты в 2 раза. При нехватке места схема уменьшится до границ листа.");
                ui.checkbox(&mut self.changes.fonts, "Масштабировать шрифты")
                    .on_hover_text("Изменить кегль блоков, стрелок и заметок в 2 раза.");
                ui.separator();
                let label = format!("Заменить особые форматы ({custom})");
                let check = egui::Checkbox::new(&mut self.changes.include_custom, label);
                ui.add_enabled(custom > 0, check)
                    .on_hover_text("Установить формат модели и на листах с собственным размером");
                ui.label(subtle("Новые листы получают формат модели. Размер можно переопределить в свойствах каждого листа."));
                if let Some(other) = self.child {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.sheet, self.root, "Контекст");
                        ui.selectable_value(&mut self.sheet, other, "Дочерний лист");
                    });
                }
            });
            if before != (self.size.clone(), self.changes, self.sheet) {
                self.sample = None;
            }
            let id = self.sheet;
            ui.vertical(|ui| match self.sample(m) {
                Err(e) => {
                    ui.colored_label(palette().danger, format!("{e:#}"));
                }
                Ok(sample) => {
                    let sheet = &sample.model.pages[&id];
                    ui.label(subtle(format!("{}   ·   {}", sample.title, sheet.size)));
                    sheets::preview(ui, height - 30., &mut sample.image, || {
                        Ok(render::display_sheet(&sample.model, sheet, sheet_style())?.0)
                    });
                }
            });
        });
        if let Some(sample) = &self.sample {
            let s = sample.summary;
            ui.label(subtle(format!(
                "Изменится листов {}   ·   Шрифтов {}   ·   Сжато до границ {}   ·   Сохранено особых форматов {}",
                s.changed, s.fonts, s.compressed, s.preserved
            )));
        }
    }
}

impl Editor {
    #[cfg(feature = "screenshot")]
    pub(super) fn test_project_options(&mut self, view: &str) {
        self.project_options();
        let Some(Dialog::ProjectOptions(f)) = &mut self.dialog else {
            return;
        };
        match view {
            "paper" => {
                f.tab = Tab::Paper;
                f.size = "A3".into();
                f.changes.drawings = true;
                f.changes.fonts = true;
            }
            "project-readers" => f.tab = Tab::Readers,
            _ => (),
        }
    }

    pub(super) fn project_options(&mut self) {
        if let Some(form) = Form::new(&self.doc) {
            self.canvas.stop();
            self.dialog = Some(Dialog::ProjectOptions(Box::new(form)));
        }
    }

    pub(super) fn project_dialog(&mut self, ui: &mut Ui, f: &mut Form) -> bool {
        let Some(model) = self.doc.model().filter(|m| m.root == f.root) else {
            return false;
        };
        let screen = ui.ctx().screen_rect();
        let width = (screen.width() - 80.).clamp(580., 800.);
        let height = (screen.height() - 244.).clamp(221., 342.);
        ui.set_width(width);
        ui.horizontal(|ui| {
            ui.heading("Параметры проекта");
            ui.add(egui::Label::new(subtle(&model.name)).truncate());
        });
        let mut close = false;
        if f.discard {
            ui.label("Закрыть параметры без сохранения изменений?");
            ui.horizontal(|ui| {
                if primary(ui, "Продолжить правку").clicked() {
                    f.discard = false;
                }
                if ui.button("Закрыть без сохранения").clicked() {
                    close = true;
                }
            });
            return !close;
        }
        ui.horizontal(|ui| {
            for (tab, title) in [
                (Tab::Data, "Проект"),
                (Tab::Paper, "Формат и масштаб"),
                (Tab::Readers, "Читатели проекта"),
            ] {
                if ui.selectable_value(&mut f.tab, tab, title).changed() {
                    f.sample = None;
                    f.error.clear();
                }
            }
        });
        ui.separator();
        let mut valid = true;
        match f.tab {
            Tab::Readers => {
                valid = readers::table(ui, &mut f.readers, width, 330.) || !f.readers.changed();
            }
            Tab::Data => {
                egui::ScrollArea::vertical()
                    .id_salt("project-data")
                    .max_height(height + 52.)
                    .show(ui, |ui| f.fields.data(ui));
            }
            Tab::Paper => {
                egui::ScrollArea::vertical()
                    .id_salt("paper-data")
                    .max_height(height + 78.)
                    .show(ui, |ui| f.paper(ui, model, height));
            }
        }
        if !f.error.is_empty() {
            ui.colored_label(palette().danger, &f.error);
        }
        ui.separator();
        ui.horizontal(|ui| {
            let enter = ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter));
            if ui
                .add_enabled_ui(valid, |ui| primary(ui, "Применить"))
                .inner
                .clicked()
                || (enter && valid)
            {
                match f.apply(&mut self.doc) {
                    Ok(summary) => {
                        if summary.changed > 0 {
                            self.canvas.fit();
                            self.notify(format!(
                                "Изменено листов {} · Шрифтов {}",
                                summary.changed, summary.fonts
                            ));
                        }
                        close = true;
                    }
                    Err(e) => f.error = format!("{e:#}"),
                }
            }
            if ui.button("Отмена").clicked() {
                close = true;
            }
            ui.label(subtle("Ctrl+Enter   ·   Отмена всех изменений одним шагом"));
        });
        !close
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_options_target_the_base_function_from_a_child_and_undo_every_field_together() {
        let p = Project::demo();
        let m = &p.models[0];
        let root = m.root;
        let child = m.pages[&root].blocks[0].id;
        let mut doc = Session::new(p.clone(), true);
        doc.navigate(child);
        let mut f = Form::new(&doc).unwrap();
        assert!(!f.guard());
        assert_eq!(f.apply(&mut doc).unwrap(), Summary::default());
        assert!(!doc.dirty());
        f.fields.prefix = "П".to_owned();
        f.fields.author = "И. Иванова".into();
        f.fields.project = "Анализ".into();
        f.fields.used = "Отдел обработки".into();
        f.fields.description = "Проверка".into();
        f.fields.status = 4;
        f.fields.other = "Рассмотрено".into();
        f.size = "A3".into();
        f.changes.drawings = true;
        f.changes.fonts = true;
        assert!(f.guard());
        f.discard = false;
        let seen = f.sample(m).unwrap().model.clone();
        let summary = f.apply(&mut doc).unwrap();
        assert_eq!(doc.page_id(), child);
        assert_eq!(*doc.model().unwrap(), seen);
        assert_eq!(summary.changed, 2);
        let copy = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
        let stored = &copy.models[0];
        assert_eq!(stored.letter, "П");
        assert_eq!(stored.default_size, "A3");
        assert_eq!(stored.pages[&root].other_status, "Рассмотрено");
        assert_eq!(stored.pages[&root].status, 4);
        assert_eq!(stored.pages[&child].status, m.pages[&child].status);
        assert_eq!(stored.author, "И. Иванова");
        assert!(f.apply(&mut doc).is_err());
        assert!(doc.undo());
        assert_eq!(doc.project().models, p.models);
        assert!(!doc.dirty());
    }

    #[test]
    fn project_dialog_keeps_an_invalid_draft_out_of_history() {
        let mut doc = Session::new(Project::demo(), true);
        let mut f = Form::new(&doc).unwrap();
        f.fields.prefix = " ".into();
        f.fields.author = "Черновик".into();
        assert!(f.apply(&mut doc).is_err());
        assert!(f.guard());
        assert_eq!(doc.revision(), 0);
        assert!(!doc.undo());
    }
}
