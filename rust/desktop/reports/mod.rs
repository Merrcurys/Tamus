//! Native report browser and form editor. The preview and exported PDF
//! use exactly the same paginated drawing commands.
mod compatibility;
pub(in crate::desktop) use compatibility::LinkDialog;
mod form;
mod picker;
pub(in crate::desktop) use picker::TablePicker;
mod links;
pub(in crate::desktop) use links::ReportDialog;
mod source;
mod tree;
use super::*;
use crate::desktop::picker::OptionsMenu as _;
use egui::{ComboBox, ScrollArea, TextEdit};
use std::collections::BTreeSet;
use tamus::report::{self, Template};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Tab {
    #[default]
    Preview,
    Form,
    Filter,
    Xml,
    Html,
    Overview,
}

struct Preview {
    pages: Vec<String>,
    texture: Option<(usize, egui::TextureHandle)>,
}

#[derive(Default)]
pub(in crate::desktop) struct ReportUi {
    tree: tree::ReportTree,
    pub(in crate::desktop) id: Id,
    tab: Tab,
    selected: BTreeSet<Id>,
    filter: String,
    page: usize,
    fit: bool,
    section: usize,
    column: usize,
    hints: picker::HintCache,
    cache: Option<(u64, Result<Preview, String>)>,
    source: Option<(u64, Result<source::Source, String>)>,
    focus_source: bool,
}
impl ReportUi {
    #[cfg(feature = "screenshot")]
    pub(in crate::desktop) fn open_form(&mut self, view: &str) {
        self.tab = match view {
            "report-form" => Tab::Form,
            "report-html" => Tab::Html,
            _ => Tab::Preview,
        };
    }
    pub(in crate::desktop) fn find_source(&mut self) -> bool {
        self.focus_source = self.tab == Tab::Html;
        self.focus_source
    }
    pub(in crate::desktop) fn preview(&mut self, id: Id) {
        self.select(id, Tab::Preview)
    }
    fn select(&mut self, id: Id, tab: Tab) {
        let mut tree = std::mem::take(&mut self.tree);
        tree.reveal = Some(id);
        *self = Self {
            tree,
            id,
            tab,
            ..Default::default()
        };
    }
    pub(in crate::desktop) fn clear(&mut self) {
        self.cache = None;
        self.source = None;
        self.page = 0;
    }
    fn selection(&self) -> Vec<Id> {
        self.selected.iter().copied().collect()
    }
}
enum ReportAction {
    Create {
        name: String,
        q: Id,
        template: Option<Template>,
        parent: Id,
    },
    Rename {
        id: Id,
        name: String,
        parent: Id,
    },
    Delete(Id),
}

impl Editor {
    pub(in crate::desktop) fn report_dialog(
        &mut self,
        ui: &mut Ui,
        state: &mut ReportDialog,
    ) -> bool {
        let mut keep = true;
        if state.revision != self.doc.revision() {
            ui.label("Проект изменился. Откройте параметры отчёта заново.");
            return !ui.button("Закрыть").clicked();
        }
        let a = &mut state.action;
        if !state.usage.callers.is_empty() {
            ui.set_width((ui.ctx().screen_rect().width() - 110.).clamp(420., 560.));
        }
        match a {
            ReportAction::Delete(id) => {
                let id = *id;
                let blocked = state.usage.allow_delete(id).err();
                if let Some(reason) = &blocked {
                    ui.heading("Отчёт используется");
                    ui.add(egui::Label::new(self.project().db.label(id)).truncate());
                    ui.add(
                        egui::Label::new(RichText::new(reason.to_string()).color(palette().danger))
                            .wrap(),
                    );
                } else {
                    ui.heading("Удалить отчёт?");
                    ui.label(format!(
                        "«{}» и его шаблон будут удалены из проекта.",
                        self.project().db.label(id)
                    ));
                }
                if self.report_dependencies(ui, &state.usage, true) {
                    return false;
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            blocked.is_none(),
                            egui::Button::new(RichText::new("Удалить").color(palette().danger)),
                        )
                        .clicked()
                    {
                        if self
                            .edit("Удаление отчёта", |p| p.delete_report(id))
                            .is_some()
                        {
                            self.report = Default::default();
                        }
                        keep = false
                    }
                    if ui.button("Отмена").clicked() {
                        keep = false
                    }
                });
            }
            ReportAction::Create { .. } | ReportAction::Rename { .. } => {
                let creating = matches!(a, ReportAction::Create { .. });
                ui.heading(if creating {
                    "Новый отчёт"
                } else {
                    "Параметры отчёта"
                });
                let (name, parent, id) = match a {
                    ReportAction::Create {
                        q,
                        name,
                        template,
                        parent,
                    } => {
                        if template.is_none() {
                            ui.label("По классификатору или модели");
                            ComboBox::from_id_salt("report-create-source")
                                .width(410.)
                                .selected_text(
                                    self.project()
                                        .db
                                        .qualifier(*q)
                                        .map_or("Чистый лист", |r| {
                                            r.get("QUALIFIER_NAME")
                                        }),
                                )
                                .choices(ui, crate::desktop::theme::Glyph::Report, |ui| {
                                    ui.selectable_value(q, -1, "Чистый лист");
                                    for row in self.project().report_sources() {
                                        ui.selectable_value(
                                            q,
                                            row.qualifier(),
                                            row.get("QUALIFIER_NAME"),
                                        );
                                    }
                                });
                        }
                        (name, parent, -1)
                    }
                    ReportAction::Rename { name, parent, id } => (name, parent, *id),
                    _ => unreachable!(),
                };
                ui.label("Название");
                let field = ui.add(TextEdit::singleline(name).desired_width(f32::INFINITY));
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if std::mem::take(&mut state.focus) {
                    field.request_focus();
                }
                if field.changed() {
                    state.error.clear();
                }
                let db = &self.project().db;
                ui.label("Расположение");
                ComboBox::from_id_salt("report-loc")
                    .width(410.)
                    .selected_text(if *parent > 0 {
                        db.label(*parent)
                    } else {
                        "В корне"
                    })
                    .choices(ui, crate::desktop::theme::Glyph::Report, |ui| {
                        ui.selectable_value(parent, -1, "В корне");
                        for r in db.reports().into_iter().filter(|r| r.id != id) {
                            ui.selectable_value(
                                parent,
                                r.id,
                                format!("{}{}", "  ".repeat(r.depth.min(12)), r.name),
                            );
                        }
                    });
                if self.report_dependencies(ui, &state.usage, false) {
                    return false;
                }
                if !state.error.is_empty() {
                    ui.add(
                        egui::Label::new(RichText::new(&state.error).color(palette().danger))
                            .wrap(),
                    );
                }
                ui.separator();
                let valid = !name.trim().is_empty();
                let submit = ui
                    .horizontal(|ui| {
                        let apply = ui
                            .add_enabled_ui(valid, |ui| {
                                primary(
                                    ui,
                                    if creating {
                                        "Создать"
                                    } else {
                                        "Применить"
                                    },
                                )
                            })
                            .inner
                            .clicked();
                        if ui.button("Отмена").clicked() {
                            keep = false
                        }
                        valid && (apply || enter)
                    })
                    .inner;
                if submit {
                    let res = self.doc.edit(
                        if creating {
                            "Новый отчёт"
                        } else {
                            "Параметры отчёта"
                        },
                        |p| match a {
                            ReportAction::Create {
                                name,
                                parent,
                                q,
                                template,
                            } => {
                                let template = match template {
                                    Some(t) => t.clone(),
                                    None if *q >= 0 => p.standard_report(*q)?,
                                    None => Template::default(),
                                };
                                p.add_report(*parent, name.trim(), &template)
                            }
                            ReportAction::Rename { id, name, parent } => {
                                if *parent != p.db.parent(*id) {
                                    p.move_report(*id, report::ReportDrop::Into(*parent))?;
                                }
                                p.rename_report(*id, name.trim())?;
                                Ok(*id)
                            }
                            _ => unreachable!(),
                        },
                    );
                    match res {
                        Ok(id) => {
                            self.report
                                .select(id, if creating { Tab::Form } else { self.report.tab });
                            keep = false;
                        }
                        Err(error) => {
                            state.error = format!("{error:#}");
                            state.focus = true;
                        }
                    }
                }
            }
        }
        keep
    }
    pub(in crate::desktop) fn export_report(&mut self, ext: &str, manual: bool) {
        let id = self.report.id;
        let db = &self.project().db;
        let name = db.label(id).to_owned();
        let data = match ext {
            "jssp" => db.jssp(id).map(|s| s.as_bytes().to_vec()),
            "xml" => self
                .project()
                .report_xml_output(id, &self.report.selection()),
            _ => self
                .project()
                .generate_report(id, &self.report.selection())
                .and_then(|doc| doc.export(ext)),
        };
        if let Some(data) = self.result(data) {
            self.export_bytes(&name, ext, data, manual);
        }
    }
    fn import_report(&mut self, manual: bool) {
        if let Some(source) = files::Source::pick(files::SourceKind::Report, manual) {
            self.dialog = Some(Dialog::ReportSource(source));
        }
    }

    pub(in crate::desktop) fn report_source_dialog(
        &mut self,
        ui: &mut Ui,
        source: &mut files::Source,
    ) -> bool {
        match source.show(ui, |bytes| Template::parse(&bytes)) {
            files::Opening::Pending => true,
            files::Opening::Cancelled => false,
            files::Opening::Ready(name, template) => {
                self.ask_report(ReportAction::Create {
                    name,
                    q: -1,
                    parent: -1,
                    template: Some(template),
                });
                false
            }
        }
    }
    pub(in crate::desktop) fn reports(&mut self, ui: &mut Ui) {
        let list = self.report_list();
        if !list.iter().any(|r| r.id == self.report.id) {
            let id = list.first().map_or(-1, |r| r.id);
            let mode = self.report.tab;
            self.report.select(id, mode);
        }
        let mut current = self.report.id;
        let narrow = ui.available_width() < 844.;
        ui.horizontal_wrapped(|ui| {
            ui.heading("Отчёты");
            ui.add_space(6.);
            if primary(ui, "+ Создать").clicked() {
                self.create_report(-1);
            }
            if ui
                .button("+ JSSP")
                .on_hover_text("Шаблон JSSP или DocBook")
                .clicked()
            {
                self.open_jssp(None, false);
            }
            if let Some(model) = self.doc.model()
                && ui
                    .button("Паспорт")
                    .on_hover_text(format!(
                        "Подготовить паспорт процессов модели «{}»",
                        model.name
                    ))
                    .clicked()
            {
                self.open_passport(model.qualifier);
            }
            if ui
                .button("Импорт XML…")
                .on_hover_text("Шаблон Ramus. С Shift можно ввести путь вручную.")
                .clicked()
            {
                self.import_report(ui.input(|i| i.modifiers.shift));
            }
            if !list.is_empty() {
                if narrow {
                    ui.end_row();
                } else {
                    ui.separator();
                }
                ComboBox::from_id_salt("report-picker")
                    .width((ui.available_width() - 201.).clamp(105., 245.))
                    .truncate()
                    .selected_text(self.project().db.label(current))
                    .choices(ui, crate::desktop::theme::Glyph::Report, |ui| {
                        for r in list.iter() {
                            let prefix = if r.kind != "XML" {
                                format!("{} · ", r.kind)
                            } else {
                                String::new()
                            };
                            ui.selectable_value(
                                &mut current,
                                r.id,
                                format!("{}{prefix}{}", "    ".repeat(r.depth.min(10)), r.name),
                            );
                        }
                    });
                if current != self.report.id {
                    self.report.select(current, Tab::Preview);
                }
                if ui.button("Параметры…").clicked() {
                    self.report_settings(current);
                }
                if tool(ui, Glyph::Copy, "Создать копию отчёта", false).clicked()
                {
                    self.copy_report(current);
                }
                if tool(ui, Glyph::Remove, "Удалить отчёт", false).clicked() {
                    self.ask_report(ReportAction::Delete(current));
                }
            }
        });
        if list.is_empty() {
            ui.add_space(12.);
            ui.label("Создайте отчёт по классификатору или модели. Шаблон можно изменить и сохранить вместе с проектом.");
            ui.separator();
            ScrollArea::vertical().show(ui, |ui| self.report_overview(ui));
            return;
        }
        let scripted = matches!(self.project().db.report_type(current), "JSSP" | "DOC_BOOK");
        ui.add_space(5.);
        ui.horizontal_wrapped(|ui| {
            for (tab, label) in [
                (Tab::Preview, "Просмотр"),
                (
                    Tab::Form,
                    if scripted {
                        "Изменить…"
                    } else {
                        "Форма"
                    },
                ),
                (Tab::Filter, "Запрос"),
                (Tab::Html, "HTML"),
                (Tab::Xml, if scripted { "Шаблон" } else { "XML" }),
                (Tab::Overview, "Сводка"),
            ] {
                if scripted && tab == Tab::Form {
                    if ui.button(label).clicked() {
                        self.open_jssp(Some(current), false);
                    }
                } else {
                    ui.selectable_value(&mut self.report.tab, tab, label);
                }
            }
            ui.separator();
            ui.menu_button(
                RichText::new("Экспорт").color(palette().accent),
                |ui| {
                    if self.project().db.report_type(current) == "DOC_BOOK"
                        && ui
                            .button("Результат DocBook · XML")
                            .on_hover_text(
                                "Выполнить шаблон с текущим отбором и сохранить готовый XML",
                            )
                            .clicked()
                    {
                        ui.close();
                        self.export_report("xml", ui.input(|i| i.modifiers.shift));
                    }
                    for (ext, label) in [
                        ("pdf", "Печать в PDF"),
                        ("html", "Страница HTML"),
                        ("docx", "Документ Word"),
                        ("xlsx", "Книга Excel"),
                        ("csv", "CSV"),
                        ("tsv", "TSV"),
                        if scripted {
                            ("jssp", "Шаблон JSSP")
                        } else {
                            ("xml", "Шаблон XML")
                        },
                    ] {
                        if ui.button(label).clicked() {
                            ui.close();
                            self.export_report(ext, ui.input(|i| i.modifiers.shift));
                        }
                    }
                },
            );
        });
        ui.separator();
        if self.report.tab == Tab::Html {
            self.report_source(ui);
            return;
        }
        if self.report.tab == Tab::Overview {
            ScrollArea::vertical().show(ui, |ui| self.report_overview(ui));
            return;
        }
        if scripted {
            match self.report.tab {
                Tab::Filter => {
                    let q = self.project().db.report_base(current).unwrap_or(-1);
                    self.report_filter(ui, &Template::new(q, ""));
                }
                Tab::Xml => match self.project().db.jssp(current) {
                    Ok(text) => {
                        if ui.button("Копировать шаблон").clicked() {
                            ui.ctx().copy_text(text.to_owned());
                        }
                        ScrollArea::both().show(ui, |ui| {
                            ui.monospace(text);
                        });
                    }
                    Err(e) => {
                        ui.colored_label(palette().danger, format!("{e:#}"));
                    }
                },
                _ => self.preview_report(ui),
            }
            return;
        }
        let t = match self.project().db.report_template(current) {
            Ok(t) => t,
            Err(e) => {
                ui.colored_label(palette().amber, format!("{e:#}"));
                return;
            }
        };
        match self.report.tab {
            Tab::Preview => self.preview_report(ui),
            Tab::Form => self.report_form(ui, t),
            Tab::Filter => self.report_filter(ui, &t),
            Tab::Xml => {
                if let Ok(bytes) = self.project().db.report_xml(current) {
                    let xml = String::from_utf8_lossy(bytes).replace("><", ">\n<");
                    if ui.button("Копировать XML").clicked() {
                        ui.ctx()
                            .copy_text(String::from_utf8_lossy(bytes).to_string());
                    }
                    ScrollArea::both().show(ui, |ui| {
                        ui.monospace(xml);
                    });
                }
            }
            Tab::Overview | Tab::Html => {}
        }
    }
    fn report_filter(&mut self, ui: &mut Ui, t: &Template) {
        if t.props.yes("SameBaseQualifier") {
            ui.label("Включён единый базовый классификатор. Для отбора отдельных элементов отключите этот режим на вкладке «Форма».");
            return;
        }
        let Some(q) = t.qualifier() else {
            ui.label("Укажите базовый классификатор в форме отчёта.");
            return;
        };
        let Some(db) = self.result(self.project().to_database()) else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(bold(
                db.qualifier(q)
                    .map_or("Элементы", |r| r.get("QUALIFIER_NAME")),
                15.,
            ));
            ui.add(
                TextEdit::singleline(&mut self.report.filter)
                    .hint_text("Фильтр")
                    .desired_width(200.),
            );
            let count = self.report.selected.len();
            ui.label(subtle(if count == 0 {
                "Будут включены все".into()
            } else {
                format!("Выбрано · {count}")
            }));
            if ui.button("Снять отбор").clicked() {
                self.report.selected.clear();
                self.report.clear();
            }
        });
        let filter = self.report.filter.trim().to_lowercase();
        let items = db
            .item_tree(q)
            .into_iter()
            .filter(|(id, _)| filter.is_empty() || db.label(*id).to_lowercase().contains(&filter))
            .collect::<Vec<_>>();
        ScrollArea::vertical()
            .id_salt(("report-filters", q))
            .show_rows(ui, 25., items.len(), |ui, range| {
                for i in range {
                    let (id, depth) = items[i];
                    let mut selected = self.report.selected.contains(&id);
                    ui.horizontal(|ui| {
                        ui.add_space(depth.min(15) as f32 * 14.);
                        if ui.checkbox(&mut selected, db.label(id)).changed() {
                            if selected {
                                self.report.selected.insert(id);
                            } else {
                                self.report.selected.remove(&id);
                            }
                            self.report.clear();
                        }
                    });
                }
            });
    }

    fn preview_report(&mut self, ui: &mut Ui) {
        let revision = self.doc.revision();
        if self
            .report
            .cache
            .as_ref()
            .is_none_or(|(v, _)| *v != revision)
        {
            let result = self
                .project()
                .generate_report(self.report.id, &self.report.selection())
                .and_then(|doc| doc.pages())
                .map(|pages| Preview {
                    pages,
                    texture: None,
                })
                .map_err(|e| format!("{e:#}"));
            self.report.cache = Some((revision, result));
        }
        let r = &mut self.report;
        let cached = &mut r.cache.as_mut().unwrap().1;
        let preview = match cached {
            Ok(v) => v,
            Err(e) => {
                ui.colored_label(palette().amber, e.as_str());
                return;
            }
        };
        let count = preview.pages.len();
        r.page = r.page.min(count - 1);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(r.page > 0, egui::Button::new("← Назад"))
                .clicked()
            {
                r.page -= 1;
            }
            ui.label(format!("{} / {count}", r.page + 1));
            if ui
                .add_enabled(r.page + 1 < count, egui::Button::new("Далее →"))
                .clicked()
            {
                r.page += 1;
            }
            ui.separator();
            ui.selectable_value(&mut r.fit, false, "По ширине");
            ui.selectable_value(&mut r.fit, true, "Весь лист");
            if !r.selected.is_empty() {
                ui.label(subtle(format!("В отборе · {}", r.selected.len())));
            }
        });
        if preview.texture.as_ref().is_none_or(|(n, _)| *n != r.page) {
            let scale = ui.input(|i| (i.max_texture_side as f32 / 842.).min(2.5));
            match render::pixmap(&preview.pages[r.page], scale) {
                Ok(pix) => {
                    let image = egui::ColorImage::from_rgba_premultiplied(
                        [pix.width() as usize, pix.height() as usize],
                        pix.data(),
                    );
                    preview.texture = Some((
                        r.page,
                        ui.ctx()
                            .load_texture("report", image, egui::TextureOptions::LINEAR),
                    ));
                }
                Err(e) => {
                    ui.colored_label(palette().danger, e.to_string());
                    return;
                }
            }
        }
        let width = (ui.available_width() - 22.).clamp(120., 910.);
        let width = if r.fit {
            width.min((ui.available_height() - 6.).max(60.) * 595. / 842.)
        } else {
            width
        };
        let texture = &preview.texture.as_ref().unwrap().1;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .id_salt(("report-preview", r.id, r.page, r.fit))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.image((texture.id(), vec2(width, width * 842. / 595.)));
                });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_browser_draws_all_tabs_and_refreshes() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut p = Project::demo();
        let q = p.models[0].qualifier;
        let t = p.standard_report(q).unwrap();
        let id = p.add_report(-1, "Проверка", &t).unwrap();
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(p, true);
        app.switch(View::Reports);
        for tab in [
            Tab::Preview,
            Tab::Form,
            Tab::Filter,
            Tab::Html,
            Tab::Xml,
            Tab::Overview,
        ] {
            app.report.tab = tab;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(1024., 768.))),
                    focused: true,
                    ..Default::default()
                },
                |ctx| app.frame(ctx),
            );
            assert!(!output.shapes.is_empty());
            assert!(app.dialog.is_none());
            assert_eq!(app.report.id, id);
            if tab == Tab::Html {
                assert!(app.report.source.as_ref().unwrap().1.is_ok());
            }
            if tab == Tab::Preview
                && let Err(msg) = &app.report.cache.as_ref().unwrap().1
            {
                panic!("{msg}");
            }
        }
        assert!(!app.doc.dirty());
        app.doc
            .edit("Переименовать", |p| {
                p.rename_report(id, "Другой")
            })
            .unwrap();
        app.report.tab = Tab::Preview;
        let _ = ctx.run(Default::default(), |ctx| app.frame(ctx));
        assert_eq!(app.report.cache.as_ref().unwrap().0, app.doc.revision());
    }
}
