use super::*;
use crate::desktop::picker::OptionsMenu as _;
use tamus::validate::{Issue, Severity};

pub(super) struct Review {
    pub(super) draft: Workspace,
    pub(super) from_inbox: bool,
    pages: Vec<(Id, String)>,
    issues: Vec<Issue>,
    details: bool,
    image: Option<Result<egui::TextureHandle>>,
}

fn property(key: &str) -> &str {
    match key {
        "title" => "Название",
        "notation" => "Нотация",
        "page" => "Лист",
        "block" => "Блок",
        "arrow" => "Стрелка",
        "name" => "Имя",
        "size" => "Размер",
        "status" => "Статус",
        "custom_status" => "Свой статус",
        "author" => "Автор листа",
        "model_author" => "Автор модели",
        "model_title" => "Модель",
        "description" => "Описание",
        "prefix" => "Префикс",
        "leader" => "Выноска",
        "transparent" => "Прозрачный фон",
        "project" => "Проект",
        "used_at" => "Используется",
        "created" => "Создан",
        "revised" => "Изменён",
        "readers" => "Читатели",
        "date" => "Дата",
        "blocks" => "Блоки",
        "flows" => "Потоки",
        "width" => "Ширина",
        "height" => "Высота",
        "ink" => "Текст",
        "fill" => "Заливка",
        "font" => "Шрифт",
        "bold" => "Полужирный",
        "italic" => "Курсив",
        "line" => "Линия",
        "color" => "Цвет",
        "show_label" => "Подпись",
        "names" => "Работы",
        "transitions" => "Связи",
        "from" => "От",
        "to" => "К",
        "from_block" => "Из блока",
        "to_block" => "В блок",
        "boundary" => "Граница",
        "interfaces" => "Привязки",
        "kind" => "Тип",
        "layout" => "Размещение",
        "position" => "Позиция",
        other => other,
    }
}
fn value(v: &serde_json::Value) -> String {
    use serde_json::Value;
    match v {
        Value::Array(a) => a.iter().map(value).collect::<Vec<_>>().join("  •  "),
        Value::Object(o) => o
            .iter()
            .map(|(k, v)| format!("{} — {}", property(k), value(v)))
            .collect::<Vec<_>>()
            .join(", "),
        Value::String(s) => s.clone(),
        Value::Bool(true) => "Да".into(),
        Value::Bool(false) => "Нет".into(),
        other => other.to_string(),
    }
}
impl Review {
    pub fn new(draft: Workspace) -> Self {
        let pages = draft
            .project()
            .models
            .iter()
            .flat_map(|m| {
                tamus::printing::sheets(m)
                    .into_iter()
                    .map(|p| (p.id, format!("{} · {}  {}", m.name, p.code, p.name)))
            })
            .collect();
        Self {
            pages,
            issues: draft.issues(),
            draft,
            from_inbox: false,
            details: false,
            image: None,
        }
    }
    pub fn summary(&self) -> String {
        let errors = self
            .issues
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .count();
        let kind = if self.draft.edits_original() {
            "Правки проекта"
        } else {
            "Новая модель"
        };
        format!(
            "{kind}   ·   Изменения {}   ·   Ошибки {errors}   ·   Подсказки {}",
            self.draft.changes().count(),
            self.issues.len() - errors
        )
    }
    fn contents(&mut self, ui: &mut Ui, height: f32) {
        let Some(mut page) = self.draft.page() else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            let title = self
                .pages
                .iter()
                .find(|(id, _)| *id == page)
                .map_or("Лист", |(_, s)| s);
            egui::ComboBox::from_id_salt("review-pages")
                .width((ui.available_width() - 190.).clamp(125., 525.))
                .truncate()
                .selected_text(title)
                .choices(ui, crate::desktop::theme::Glyph::Report, |ui| {
                    for (id, label) in &self.pages {
                        if ui.selectable_value(&mut page, *id, label).changed() {
                            let _ = self.draft.focus(page);
                            self.image = None;
                        }
                    }
                });
            ui.selectable_value(&mut self.details, false, "Лист");
            ui.selectable_value(&mut self.details, true, "Изменения");
        });
        ui.add_space(6.);
        if self.details {
            ScrollArea::vertical()
                .id_salt("draft-details")
                .max_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for (i, (name, args)) in self.draft.changes().enumerate() {
                        ui.label(bold(format!("{}. {}", i + 1, action_label(name)), 15.));
                        if let Some(fields) = args.as_object() {
                            for (key, v) in fields {
                                ui.horizontal_top(|ui| {
                                    ui.add_sized(
                                        [115., 20.],
                                        egui::Label::new(subtle(property(key))).halign(Align::Min),
                                    );
                                    ui.add(egui::Label::new(value(v)).wrap());
                                });
                            }
                        }
                        ui.add_space(6.);
                        ui.separator();
                    }
                });
        } else if let Some(m) = self.draft.project().model(page) {
            sheets::preview(ui, height, &mut self.image, || render::svg(m, page));
        }
        if self.issues.is_empty() {
            ui.colored_label(palette().ocean, "Структурных ошибок не обнаружено");
        } else {
            ScrollArea::vertical()
                .id_salt("draft-issues")
                .max_height(68.)
                .show(ui, |ui| {
                    for issue in &self.issues {
                        let page = self
                            .pages
                            .iter()
                            .find(|(id, _)| *id == issue.page)
                            .map_or("", |(_, p)| p.as_str());
                        let color = if issue.severity == Severity::Error {
                            palette().danger
                        } else {
                            palette().amber
                        };
                        ui.colored_label(
                            color,
                            format!(
                                "{}  ·  {page}  ·  {}",
                                issue.severity.title(),
                                issue.message
                            ),
                        )
                        .on_hover_text(issue.rule.advice());
                    }
                });
        }
    }
}

impl Chat {
    pub(super) fn reject(&mut self) {
        self.screen = Screen::Chat;
        self.review = None;
        self.active
            .entries
            .push(Entry::Info("Черновик отклонён. Проект не изменён.".into()));
        self.error = None;
    }
    pub(super) fn review_view(&mut self, ui: &mut Ui, editor: &mut Editor) {
        let Some(r) = &mut self.review else {
            self.screen = Screen::Chat;
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(bold("Проверка черновика", 21.));
            ui.label(subtle(r.summary()));
        });
        ui.add_space(8.);
        let mut apply = false;
        let mut reject = false;
        egui::TopBottomPanel::bottom("review-actions").frame(Frame::NONE).resizable(false).show_inside(ui,|ui|{
            if let Some(e)=&self.error{ui.colored_label(palette().danger,e);}
            ui.label(subtle("Проверьте смысл диаграммы вручную. Все изменения можно отменить одним действием."));
            ui.add_space(4.);
            ui.horizontal_wrapped(|ui|{
                apply=primary(ui,if r.draft.edits_original(){"Применить изменения"}else{"Добавить модель"}).clicked();
                if ui.button("К чату").clicked(){self.screen=Screen::Chat;}
                reject=ui.button("Отклонить").clicked();
            });
        });
        let height = (ui.available_height() - 138.).max(100.);
        card(ui, |ui| r.contents(ui, height));
        if apply {
            match editor
                .doc
                .edit("Изменения из чата", |p| r.draft.apply_to(p))
            {
                Ok(page) => {
                    self.active.entries.push(Entry::Info(
                        "Применено. Для сохранения файла нажмите «Сохранить».".into(),
                    ));
                    editor.go_tab(page, None, true);
                    editor.canvas.fit();
                    editor.checks.open = !r.issues.is_empty();
                    editor
                        .notify("Изменения из чата применены. Их можно отменить одним действием.");
                    self.screen = Screen::Chat;
                    self.error = None;
                    self.review = None;
                }
                Err(e) => self.error = Some(format!("{e:#}")),
            }
        } else if reject {
            self.reject();
        }
    }
}
