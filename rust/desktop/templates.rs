//! Personal sheet library. A choice is previewed against a copy of the
//! destination. Applying it never repeats the import or rereads a file.
use super::*;
use tamus::{templates::Library, transfer::Summary};

pub(super) struct Save {
    library: Library,
    revision: u64,
    page: Id,
    name: String,
    records: bool,
    image: Option<Result<egui::TextureHandle>>,
    error: String,
}

struct Preview {
    project: Project,
    summary: Summary,
    image: Option<Result<egui::TextureHandle>>,
}

enum Action {
    Browse,
    Rename(String),
    Delete,
}

pub(super) struct Browse {
    library: Library,
    revision: u64,
    back: Option<decompose::Form>,
    selected: Option<usize>,
    query: String,
    reuse: bool,
    action: Action,
    preview: Option<Result<Preview>>,
    error: String,
}

fn library(prefs: &Preferences) -> Result<Library> {
    Library::open(
        prefs
            .dir
            .as_deref()
            .context("Нет доступа к папке приложения")?,
    )
}

fn picture(
    ui: &mut Ui,
    p: &Project,
    id: Id,
    height: f32,
    cache: &mut Option<Result<egui::TextureHandle>>,
) {
    let image = cache.get_or_insert_with(|| {
        let m = p.model(id).context("Нет модели")?;
        let (scene, _) = render::display_sheet(m, &m.pages[&id], sheet_style())?;
        let limit = ui.ctx().input(|i| i.max_texture_side.min(1400)) as u32;
        let pix = render::pixmap_bounded(&scene, 1.8, limit)?;
        let image = egui::ColorImage::from_rgba_premultiplied(
            [pix.width() as usize, pix.height() as usize],
            pix.data(),
        );
        Ok(ui
            .ctx()
            .load_texture("Шаблон листа", image, egui::TextureOptions::LINEAR))
    });
    let image = match image {
        Ok(image) => image,
        Err(e) => {
            ui.colored_label(palette().danger, format!("Просмотр недоступен. {e:#}"));
            return;
        }
    };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
    ui.painter().rect_filled(r, 6., palette().board);
    let factor = r.shrink(8.).size() / image.size_vec2();
    let dest = egui::Rect::from_center_size(r.center(), image.size_vec2() * factor.x.min(factor.y));
    ui.painter().image(
        image.id(),
        dest,
        egui::Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        Color::WHITE,
    );
}

impl Save {
    fn new(doc: &Session, library: Library) -> Result<Self> {
        let page = doc
            .page()
            .filter(|d| d.has_content())
            .context("Выберите непустой лист")?
            .id;
        let name = doc
            .model()
            .and_then(|m| m.tree().into_iter().find(|node| node.id == page))
            .map(|n| n.name)
            .unwrap_or_default();
        Ok(Self {
            library,
            revision: doc.revision(),
            page,
            name,
            records: false,
            image: None,
            error: String::new(),
        })
    }
    fn save(&mut self, doc: &Session) -> Result<()> {
        ensure!(
            self.revision == doc.revision() && self.page == doc.page_id(),
            "Лист изменился. Откройте его заново"
        );
        let sheet = doc
            .project()
            .sheet_template(self.page, &self.name, self.records)?;
        self.library.add(&sheet)
    }
}

impl Browse {
    fn new(doc: &Session, library: Library, back: Option<decompose::Form>) -> Self {
        let mut f = Self {
            library,
            revision: doc.revision(),
            back,
            selected: None,
            query: String::new(),
            reuse: true,
            action: Action::Browse,
            preview: None,
            error: String::new(),
        };
        f.filter(doc);
        f
    }
    pub(super) fn previous(&mut self) -> Option<Dialog> {
        self.back.take().map(Dialog::Decompose)
    }
    pub(super) fn guard(&mut self) -> bool {
        if matches!(self.action, Action::Browse) {
            return false;
        }
        self.action = Action::Browse;
        self.error.clear();
        true
    }
    fn visible(&self) -> Vec<usize> {
        let query = self.query.trim().to_lowercase();
        let mut rows = self
            .library
            .entries()
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                self.back.as_ref().is_none_or(|f| f.notation == r.notation)
                    && r.name.to_lowercase().contains(&query)
            })
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        rows.sort_by_cached_key(|&i| self.library.entries()[i].name.to_lowercase());
        rows
    }
    fn filter(&mut self, doc: &Session) {
        let shown = self.visible();
        if self.selected.is_none_or(|i| !shown.contains(&i)) {
            self.select(doc, shown.first().copied());
        }
    }
    fn select(&mut self, doc: &Session, i: Option<usize>) {
        self.selected = i;
        self.error.clear();
        self.action = Action::Browse;
        self.preview = i.map(|i| {
            ensure!(
                self.revision == doc.revision(),
                "Проект изменился. Откройте библиотеку заново"
            );
            let entry = self.library.entries().get(i).context("Выберите шаблон")?;
            let sheet = entry.sheet()?;
            let mut project = doc.project().clone();
            let summary = sheet.apply(
                &mut project,
                self.back.as_ref().map(|f| f.block),
                self.reuse,
            )?;
            Ok(Preview {
                project,
                summary,
                image: None,
            })
        });
    }
    fn manage(&mut self, doc: &Session) -> Result<()> {
        let index = self.selected.context("Выберите шаблон")?;
        match &self.action {
            Action::Rename(name) => self.library.rename(index, name)?,
            Action::Delete => {
                self.library.remove(index)?;
                self.selected = None;
            }
            Action::Browse => return Ok(()),
        }
        self.action = Action::Browse;
        self.query.clear();
        self.error.clear();
        self.select(doc, self.selected);
        self.filter(doc);
        Ok(())
    }
    fn apply(&self, app: &mut Editor) -> Result<()> {
        ensure!(
            self.revision == app.doc.revision(),
            "Проект изменился. Выберите шаблон ещё раз"
        );
        let Some(Ok(preview)) = &self.preview else {
            anyhow::bail!("Выберите доступный шаблон")
        };
        let keep = self.back.as_ref().is_none_or(|f| f.keep);
        app.doc.edit("Применение шаблона", |p| {
            *p = preview.project.clone();
            Ok(())
        })?;
        app.go_tab(preview.summary.root, None, keep);
        app.canvas.fit();
        app.notify(format!(
            "По шаблону создано блоков · {}   Стрелок · {}",
            preview.summary.blocks, preview.summary.arrows
        ));
        Ok(())
    }
}

impl Editor {
    pub(super) fn save_sheet_dialog(&mut self) {
        let result = library(&self.prefs).and_then(|lib| Save::new(&self.doc, lib));
        if let Some(f) = self.result(result) {
            self.canvas.stop();
            self.dialog = Some(Dialog::SaveSheet(Box::new(f)));
        }
    }
    pub(super) fn open_templates(&mut self, back: Option<decompose::Form>) -> Result<()> {
        let lib = library(&self.prefs)?;
        self.canvas.stop();
        self.dialog = Some(Dialog::Templates(Box::new(Browse::new(
            &self.doc, lib, back,
        ))));
        Ok(())
    }

    pub(super) fn save_sheet_form(&mut self, ui: &mut Ui, f: &mut Save) -> bool {
        let size = ui.ctx().screen_rect().size();
        ui.set_width((size.x - 88.).clamp(430., 630.));
        ui.heading("Сохранить лист как шаблон");
        ui.add(
            egui::TextEdit::singleline(&mut f.name)
                .desired_width(f32::INFINITY)
                .hint_text("Название шаблона"),
        );
        picture(
            ui,
            self.project(),
            f.page,
            (size.y - 355.).clamp(110., 330.),
            &mut f.image,
        );
        ui.label("Только этот рисунок с подписями, оформлением и заметками. Вложенные листы, данные рамки, поля и файлы останутся в проекте.");
        ui.checkbox(&mut f.records,"Добавить состав потоков и исполнителей")
            .on_hover_text("Сохранятся названия классификаторов, пути к записям и статусы. Значения дополнительных полей в шаблон не попадут.");
        if f.records {
            ui.label(subtle(
                "В библиотеку попадут имена записей и их родителей, в том числе имена людей.",
            ));
        }
        if !f.error.is_empty() {
            ui.colored_label(palette().danger, &f.error);
        }
        let mut keep = true;
        ui.horizontal(|ui| {
            if ui.button("Отмена").clicked() {
                keep = false;
            }
            if ui
                .add_enabled_ui(!f.name.trim().is_empty(), |ui| {
                    primary(ui, "Сохранить в мои шаблоны")
                })
                .inner
                .clicked()
            {
                match f.save(&self.doc) {
                    Ok(()) => {
                        self.notify(format!(
                            "Шаблон «{}» сохранён на этом компьютере",
                            f.name.trim()
                        ));
                        keep = false;
                    }
                    Err(e) => f.error = format!("{e:#}"),
                }
            }
        });
        keep
    }

    pub(super) fn templates_form(&mut self, ui: &mut Ui, f: &mut Browse) -> bool {
        let size = ui.ctx().screen_rect().size();
        let width = (size.x - 88.).clamp(530., 875.);
        let height = (size.y - 292.).clamp(135., 360.);
        ui.set_width(width);
        ui.horizontal(|ui| {
            ui.heading("Мои шаблоны");
            if let Some(form) = &f.back {
                ui.label(subtle(format!(
                    "Декомпозиция   ·   {}",
                    form.notation.title()
                )));
            } else {
                ui.label(subtle("На этом компьютере"));
            }
        });
        if !matches!(f.action, Action::Browse) {
            if let Some(entry) = f.selected.and_then(|i| f.library.entries().get(i)) {
                match &mut f.action {
                    Action::Delete => {
                        ui.label(format!("Удалить «{}» из личной библиотеки?", entry.name));
                        ui.label(subtle(
                            "Удаление нельзя отменить. Созданные по шаблону модели сохранятся.",
                        ));
                    }
                    Action::Rename(text) => {
                        ui.label("Новое название");
                        ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                    }
                    _ => {}
                }
            }
            if !f.error.is_empty() {
                ui.colored_label(palette().danger, &f.error);
            }
            ui.horizontal(|ui| {
                if ui.button("Отмена").clicked() {
                    f.guard();
                }
                let clicked = match &f.action {
                    Action::Rename(text) => ui
                        .add_enabled_ui(!text.trim().is_empty(), |ui| primary(ui, "Переименовать"))
                        .inner
                        .clicked(),
                    Action::Delete => ui
                        .button(RichText::new("Удалить шаблон").color(palette().danger))
                        .clicked(),
                    _ => false,
                };
                if clicked && let Err(e) = f.manage(&self.doc) {
                    f.error = format!("{e:#}");
                }
            });
            return true;
        }
        if f.library.entries().is_empty() {
            ui.label("Здесь можно хранить рисунки листов для повторного использования. Откройте готовый лист и выберите «Модель → Сохранить лист как шаблон…».");
        } else {
            ui.horizontal_top(|ui|{
                let w=width*0.35;
                ui.allocate_ui_with_layout(vec2(w,height+58.),egui::Layout::top_down(egui::Align::Min),|ui|{
                    ui.set_width(w);
                    if ui.add(egui::TextEdit::singleline(&mut f.query).desired_width(f32::INFINITY).hint_text("Найти шаблон")).changed(){
                        f.filter(&self.doc);
                    }
                    egui::ScrollArea::vertical().id_salt("drawing-library").auto_shrink([false,false]).max_height(height).show(ui,|ui|{
                        for i in f.visible() {
                            let entry=&f.library.entries()[i];
                            let label=format!("{}   ·   {}",entry.notation.title(),entry.name);
                            if ui.add(egui::Button::selectable(f.selected==Some(i),&label).truncate()).on_hover_text(&label).clicked(){
                                f.select(&self.doc,Some(i));
                            }
                        }
                    });
                    if let Some(i)=f.selected {
                        ui.horizontal_wrapped(|ui|{
                            if ui.small_button("Переименовать…").clicked(){
                                f.action=Action::Rename(f.library.entries()[i].name.clone());
                                f.error.clear();
                            }
                            if ui.small_button("Удалить…").clicked(){f.action=Action::Delete; f.error.clear();}
                        });
                    }
                });
                ui.vertical(|ui|match &mut f.preview {
                    None=>{
                        if f.back.is_some() && f.query.is_empty() {ui.label("Для выбранного типа диаграммы пока нет шаблонов. Вернитесь к декомпозиции и выберите другой тип.");}
                        else {ui.label("Нет подходящих шаблонов");}
                    },
                    Some(Err(e))=>{ui.colored_label(palette().danger,format!("Не удалось применить шаблон. {e:#}"));},
                    Some(Ok(preview))=>{
                        let s=&preview.summary;
                        picture(ui,&preview.project,s.root,height,&mut preview.image);
                        ui.label(bold(format!("Блоков {}   ·   стрелок {}   ·   записей {}",s.blocks,s.arrows,s.items),14.));
                        if s.pairs>0 || s.stubs>0 {
                            ui.label(subtle(format!("Связано стрелок {}    Свободных концов {}",s.pairs,s.stubs)));
                        } else if s.reused>0 {
                            ui.label(subtle(format!("Значения существующих записей сохранятся · {}",s.reused)));
                        }
                    }
                });
            });
            if ui
                .checkbox(&mut f.reuse, "Использовать совпадающие записи проекта")
                .changed()
            {
                f.select(&self.doc, f.selected);
            }
        }
        if !f.error.is_empty() {
            ui.colored_label(palette().danger, &f.error);
        }
        ui.separator();
        let mut keep = true;
        ui.horizontal_wrapped(|ui| {
            let decompose = f.back.is_some();
            if ui
                .button(if decompose {
                    "К декомпозиции"
                } else {
                    "Закрыть"
                })
                .clicked()
            {
                self.dialog = f.previous();
                keep = false;
            }
            if !decompose
                && self.doc.page().is_some_and(Page::has_content)
                && ui.button("Сохранить текущий лист…").clicked()
            {
                self.save_sheet_dialog();
                keep = false;
            }
            let title = if decompose {
                "Применить"
            } else {
                "Добавить как модель"
            };
            if ui
                .add_enabled_ui(matches!(f.preview, Some(Ok(_))), |ui| primary(ui, title))
                .inner
                .clicked()
            {
                match f.apply(self) {
                    Ok(()) => keep = false,
                    Err(e) => f.error = format!("{e:#}"),
                }
            }
        });
        keep
    }

    #[cfg(feature = "screenshot")]
    pub(super) fn test_templates(&mut self, mode: &str) {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::open(dir.path()).unwrap();
        let mut f = Save::new(&self.doc, Library::open(dir.path()).unwrap()).unwrap();
        if mode == "save-sheet" {
            f.records = true;
            self.dialog = Some(Dialog::SaveSheet(Box::new(f)));
        } else {
            let p = Project::demo();
            for (id, name) in [
                (p.models[0].root, "Продажи"),
                (
                    p.page(p.models[0].root).unwrap().blocks[0].id,
                    "Выполнение заказа",
                ),
            ] {
                lib.add(&p.sheet_template(id, name, false).unwrap())
                    .unwrap();
            }
            self.dialog = Some(Dialog::Templates(Box::new(Browse::new(
                &self.doc, lib, None,
            ))));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn library_actions_leave_the_document_clean_and_application_is_one_undo_step() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().into()));
        app.request(Request::Demo);
        app.save_sheet_dialog();
        let Some(Dialog::SaveSheet(mut save)) = app.dialog.take() else {
            panic!("Нет окна сохранения шаблона");
        };
        save.name = "Проектный цикл".into();
        save.save(&app.doc).unwrap();
        app.open_templates(None).unwrap();
        let Some(Dialog::Templates(mut form)) = app.dialog.take() else {
            panic!("Нет окна библиотеки");
        };
        assert_eq!(form.selected, Some(0));
        form.action = Action::Rename("Заявки".into());
        form.manage(&app.doc).unwrap();
        assert_eq!(form.library.entries()[0].name, "Заявки");
        form.action = Action::Delete;
        assert!(form.guard());
        assert_eq!(form.library.entries().len(), 1);
        form.query = "Нет такого имени".into();
        form.filter(&app.doc);
        assert!(form.selected.is_none() && form.preview.is_none());
        assert!(form.apply(&mut app).is_err());
        assert!(!app.doc.dirty() && !app.doc.undo());
        form.query.clear();
        form.filter(&app.doc);
        form.apply(&mut app).unwrap();
        assert_eq!(app.project().models.len(), 2);
        assert_eq!(app.doc.model().unwrap().name, "Заявки");
        assert!(form.apply(&mut app).is_err());
        assert!(app.doc.undo());
        assert_eq!(app.project().models.len(), 1);
        assert!(!app.doc.dirty());
        form.action = Action::Delete;
        form.manage(&app.doc).unwrap();
        assert!(form.selected.is_none() && form.preview.is_none());
        assert!(Library::open(dir.path()).unwrap().entries().is_empty());
    }
    #[test]
    fn templates_filter_the_notation_and_return_to_the_same_decomposition_draft() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = Editor::new(Preferences::from_dir(dir.path().into()));
        app.request(Request::Demo);
        let parent = app.doc.page().unwrap().blocks[0].id;
        app.go(parent, None);
        let target = app.doc.page().unwrap().blocks[0].id;
        let mut library = Library::open(dir.path()).unwrap();
        let dfd = tamus::templates::Example::Helpdesk.build().unwrap();
        library
            .add(
                &dfd.sheet_template(dfd.models[0].root, "Заявки", false)
                    .unwrap(),
            )
            .unwrap();
        library
            .add(
                &app.project()
                    .sheet_template(parent, "Исполнение", false)
                    .unwrap(),
            )
            .unwrap();
        app.descend_in(target, Notation::Idef0, true);
        let Some(Dialog::Decompose(mut draft)) = app.dialog.take() else {
            panic!("Нет декомпозиции");
        };
        draft.count = 6;
        app.open_templates(Some(draft)).unwrap();
        let Some(Dialog::Templates(mut form)) = app.dialog.take() else {
            panic!("Нет шаблонов");
        };
        assert_eq!(form.visible(), vec![1]);
        assert_eq!(form.selected, Some(1));
        let Some(Dialog::Decompose(draft)) = form.previous() else {
            panic!("Пропал черновик");
        };
        assert!(draft.keep && draft.block == target && draft.count == 6);
        assert!(!app.doc.dirty());
        let next = Browse::new(&app.doc, library, Some(draft));
        next.apply(&mut app).unwrap();
        assert_eq!(app.doc.page_id(), target);
        assert_eq!(app.doc.page().unwrap().blocks.len(), 3);
        assert!(app.doc.undo());
        assert!(app.project().page(target).is_none_or(|d| !d.has_content()));
    }
}
