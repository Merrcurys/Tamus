//! Exchange selected classifiers independently of the diagram hierarchy.
//! The commit consumes the checked snapshot; it never reopens the input.
use super::*;
use egui::{Label, ScrollArea, TextEdit};
use std::collections::BTreeSet;
use std::sync::mpsc::{self, TryRecvError};
use tamus::transfer::{CatalogBatch, CatalogResult, MatchMode};

#[derive(Clone)]
struct Entry {
    id: Id,
    name: String,
    key: String,
    count: usize,
}
impl Entry {
    fn new(id: Id, depth: usize, name: &str, count: usize) -> Self {
        let text = format!("{name}  ·  #{id}");
        Self {
            id,
            name: format!("{}{}", "  ".repeat(depth.min(12)), text),
            key: text.to_lowercase(),
            count,
        }
    }
}
enum Payload {
    Incoming(Project),
    Outgoing(Vec<u8>),
}
struct Preview {
    stats: CatalogResult,
    data: Payload,
}
fn calculate(src: Project, target: Option<Project>, batch: CatalogBatch) -> Result<Preview> {
    if let Some(mut out) = target {
        let stats = out.import_catalogs(&src, &batch)?;
        Ok(Preview {
            stats,
            data: Payload::Incoming(out),
        })
    } else {
        let (p, stats) = src.copy_catalogs(&batch)?;
        Ok(Preview {
            stats,
            data: Payload::Outgoing(p.rsf()?),
        })
    }
}
pub(super) struct Form {
    path: Option<PathBuf>,
    revision: u64,
    src: Project,
    catalogs: Vec<Entry>,
    rows: Vec<Entry>,
    current: Id,
    filter: String,
    query: String,
    batch: CatalogBatch,
    job: Option<mpsc::Receiver<Result<Preview>>>,
    prepared: Option<Preview>,
    error: String,
}
impl Form {
    fn new(doc: &Session, path: Option<PathBuf>, focus: Id) -> Result<Self> {
        let src = match path.as_deref() {
            Some(f) => Project::open(f)?,
            None => doc.project().clone(),
        };
        let catalogs = src
            .catalog_tree()
            .into_iter()
            .filter(|e| e.children == 0 || e.records > 0)
            .map(|e| Entry::new(e.qualifier, e.depth, &e.name, e.records))
            .collect::<Vec<_>>();
        let current = catalogs
            .iter()
            .find(|q| q.id == focus && path.is_none())
            .or_else(|| catalogs.first())
            .context("Нет пользовательских классификаторов")?
            .id;
        let mut f = Self {
            src,
            path,
            revision: doc.revision(),
            catalogs,
            rows: Vec::new(),
            current,
            filter: String::new(),
            query: String::new(),
            batch: CatalogBatch::default(),
            job: None,
            prepared: None,
            error: String::new(),
        };
        f.focus(current);
        if f.path.is_none() && focus == current {
            f.batch.selected.insert(current, None);
        }
        Ok(f)
    }
    fn focus(&mut self, q: Id) {
        self.current = q;
        self.query.clear();
        let db = &self.src.db;
        self.rows = db
            .item_tree(q)
            .into_iter()
            .map(|(id, depth)| Entry::new(id, depth, db.label(id), 0))
            .collect();
    }
    fn checked(&self, id: Id) -> bool {
        self.batch
            .selected
            .get(&self.current)
            .is_some_and(|group| group.as_ref().is_none_or(|rows| rows.contains(&id)))
    }
    fn mark(&mut self, id: Id, on: bool) {
        let key = self.current;
        let selection = self
            .batch
            .selected
            .entry(key)
            .or_insert_with(|| Some(BTreeSet::new()));
        let rows = selection.get_or_insert_with(|| self.rows.iter().map(|r| r.id).collect());
        if on {
            rows.insert(id);
        } else {
            rows.remove(&id);
        }
        if rows.is_empty() {
            self.batch.selected.remove(&key);
        } else if rows.len() == self.rows.len() {
            self.batch.selected.insert(key, None);
        }
    }
    fn start(&mut self, doc: &Session, ctx: &Context) -> Result<()> {
        self.check_revision(doc)?;
        ensure!(
            self.job.is_none() && self.prepared.is_none(),
            "Проверка уже запущена"
        );
        let target = self.path.as_ref().map(|_| doc.project().clone());
        let src = self.src.clone();
        let batch = self.batch.clone();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("tamus-classifiers".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                let _ = tx.send(calculate(src, target, batch));
                ctx.request_repaint();
            })?;
        self.error.clear();
        self.job = Some(rx);
        Ok(())
    }
    fn poll(&mut self) {
        let Some(rx) = &self.job else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("Проверка прервана")),
            Err(TryRecvError::Empty) => return,
        };
        self.job = None;
        match result {
            Ok(p) => self.prepared = Some(p),
            Err(err) => self.error = format!("{err:#}"),
        }
    }
    fn check_revision(&self, doc: &Session) -> Result<()> {
        ensure!(
            self.revision == doc.revision(),
            "Проект изменился. Откройте обмен заново."
        );
        Ok(())
    }
    fn groups(&mut self, ui: &mut Ui, height: f32) {
        ui.horizontal(|ui| {
            ui.label(bold(
                format!("Выбрано  ·  {}", self.batch.selected.len()),
                14.,
            ));
            if ui
                .button("Все")
                .on_hover_text("Все классификаторы целиком")
                .clicked()
            {
                self.batch.selected = self.catalogs.iter().map(|q| (q.id, None)).collect();
            }
            if ui
                .button("Снять")
                .on_hover_text("Очистить весь выбор")
                .clicked()
            {
                self.batch.selected.clear();
            }
        });
        ui.add(
            TextEdit::singleline(&mut self.filter)
                .hint_text("Найти классификатор")
                .desired_width(f32::INFINITY),
        );
        let query = self.filter.trim().to_lowercase();
        let visible = self
            .catalogs
            .iter()
            .filter(|q| q.key.contains(&query))
            .collect::<Vec<_>>();
        let mut next = None;
        ScrollArea::vertical()
            .id_salt("exchange-catalogs")
            .auto_shrink([false, false])
            .max_height(height)
            .show_rows(ui, 25., visible.len(), |ui, range| {
                for n in range {
                    let c = visible[n];
                    ui.horizontal(|ui| {
                        let selected = self.batch.selected.get(&c.id);
                        let mut all = matches!(selected, Some(None));
                        let partial = selected.is_some_and(|v| v.is_some());
                        if ui
                            .add(egui::Checkbox::without_text(&mut all).indeterminate(partial))
                            .on_hover_text("Все записи классификатора")
                            .changed()
                        {
                            if all {
                                self.batch.selected.insert(c.id, None);
                            } else {
                                self.batch.selected.remove(&c.id);
                            }
                            next = Some(c.id);
                        }
                        let summary = match self.batch.selected.get(&c.id) {
                            Some(Some(items)) => format!("{} из {}", items.len(), c.count),
                            _ => c.count.to_string(),
                        };
                        let title = format!("{}   ({summary})", c.name);
                        if ui
                            .add(egui::Button::selectable(self.current == c.id, &title).truncate())
                            .on_hover_text(&title)
                            .clicked()
                        {
                            next = Some(c.id);
                        }
                    });
                }
            });
        if let Some(q) = next
            && self.current != q
        {
            self.focus(q);
        }
    }
    // The filter changes the rows on screen, not the scope of "Все".
    fn mark_all(&mut self, on: bool) {
        if on {
            self.batch.selected.insert(self.current, None);
        } else {
            self.batch.selected.remove(&self.current);
        }
    }
    fn records(&mut self, ui: &mut Ui, height: f32) {
        let q = self.current;
        let found = self
            .batch
            .selected
            .get(&q)
            .map_or(0, |sel| sel.as_ref().map_or(self.rows.len(), BTreeSet::len));
        ui.horizontal(|ui| {
            ui.label(bold(
                format!("Записи  ·  {found} из {}", self.rows.len()),
                14.,
            ));
            if ui
                .button("Все")
                .on_hover_text("Все записи этого классификатора, включая скрытые фильтром")
                .clicked()
            {
                self.mark_all(true);
            }
            if ui
                .button("Снять")
                .on_hover_text("Снять все отметки только в этом классификаторе")
                .clicked()
            {
                self.mark_all(false);
            }
        });
        ui.add(
            TextEdit::singleline(&mut self.query)
                .hint_text("Имя или номер записи")
                .desired_width(f32::INFINITY),
        );
        if self.rows.is_empty() {
            ui.label(subtle(
                "Нет записей. Чтобы взять структуру полей, отметьте классификатор слева.",
            ));
            return;
        }
        let query = self.query.trim().to_lowercase();
        let visible = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.key.contains(&query))
            .map(|(n, _)| n)
            .collect::<Vec<_>>();
        ScrollArea::vertical()
            .id_salt(("exchange-records", q))
            .max_height(height)
            .auto_shrink([false, false])
            .show_rows(ui, 25., visible.len(), |ui, range| {
                for i in range {
                    let r = &self.rows[visible[i]];
                    let id = r.id;
                    let mut selected = self.checked(id);
                    let mut changed = false;
                    ui.horizontal(|ui| {
                        changed = ui.checkbox(&mut selected, "").changed();
                        if ui
                            .add(egui::Button::selectable(selected, &r.name).truncate())
                            .on_hover_text(&r.name)
                            .clicked()
                        {
                            selected = !selected;
                            changed = true;
                        }
                    });
                    if changed {
                        self.mark(id, selected);
                    }
                }
            });
    }
    fn choices(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.batch.tables, "Вложенные таблицы");
            ui.checkbox(&mut self.batch.files, "Файлы и иллюстрации HTML");
            let separate = self.batch.mode == MatchMode::Separate;
            let charts = egui::Checkbox::new(&mut self.batch.charts, "Графики полей");
            ui.add_enabled(separate, charts)
                .on_hover_text("Выберите также записи и таблицы с данными графиков.")
                .on_disabled_hover_text("Для переноса графиков выберите «Создать отдельно».");
        });
        if self.path.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.label(subtle("Совпадения"));
                ui.selectable_value(
                    &mut self.batch.mode,
                    MatchMode::Separate,
                    "Создать отдельно",
                );
                ui.selectable_value(&mut self.batch.mode, MatchMode::Keep, "Не менять");
                ui.selectable_value(&mut self.batch.mode, MatchMode::Update, "Обновить значения");
            });
            if self.batch.mode != MatchMode::Separate {
                self.batch.charts = false;
            }
            ui.label(subtle(match self.batch.mode{
                MatchMode::Separate=>"Для одинаковых названий будут созданы отдельные классификаторы.",
                MatchMode::Keep=>"Совпадения по имени классификатора и полному пути записи сохранят свои значения.",
                MatchMode::Update=>"Заполненные значения обновятся только у выбранных записей по полному пути. Уже заполненные таблицы сохранятся.",
            }));
        } else {
            ui.label(subtle("В отдельный RSF войдут также предки, связанные записи и формулы. Состав можно проверить перед сохранением."));
        }
    }
    fn summary(&mut self, ui: &mut Ui, height: f32) -> bool {
        let p = self.prepared.as_ref().unwrap();
        ui.label(bold("Состав переноса", 15.));
        ui.label(p.stats.to_string());
        ui.separator();
        let catalogs = p.stats.catalogs.len();
        let count = catalogs + p.stats.charts.len();
        ScrollArea::vertical()
            .id_salt("exchange-details")
            .max_height(height)
            .auto_shrink([false, true])
            .show_rows(ui, 48., count, |ui, range| {
                for i in range {
                    if i >= catalogs {
                        let c = &p.stats.charts[i - catalogs];
                        let title = format!("График #{} · {}", c.destination, c.name);
                        let old = format!("Источник #{} · {}", c.source, c.original);
                        let label = Label::new(bold(&title, 14.)).truncate();
                        ui.add(label).on_hover_text(&title);
                        let label = Label::new(subtle(&old)).truncate();
                        ui.add(label).on_hover_text(&old);
                        continue;
                    }
                    let c = &p.stats.catalogs[i];
                    let kind = if c.requested {
                        ""
                    } else {
                        "  ·  по связям"
                    };
                    let text = format!("{}   #{} → #{}{kind}", c.name, c.source, c.destination);
                    ui.add(Label::new(bold(&text, 14.)).truncate())
                        .on_hover_text(&text);
                    let s = format!(
                        "Выбрано {}   ·   Связано {}   ·   Совпадений {}   ·   К обновлению {}",
                        c.explicit, c.linked, c.matched, c.updated
                    );
                    ui.add(Label::new(subtle(&s)).truncate()).on_hover_text(&s);
                }
            });
        if p.stats.stats.external > 0 {
            ui.colored_label(
                palette().amber,
                "Часть ссылок ведёт за пределы выборки и не будет перенесена.",
            );
        }
        if self.batch.files {
            ui.colored_label(
                palette().amber,
                "Включены файлы из выбранных и связанных записей.",
            );
        }
        ui.separator();
        let mut accept = false;
        ui.horizontal(|ui| {
            let title = if self.path.is_some() {
                "Добавить в проект"
            } else {
                "Сохранить RSF…"
            };
            accept = primary(ui, title).clicked();
            if ui.button("Назад").clicked() {
                self.prepared = None;
            }
        });
        accept
    }
}
impl Editor {
    pub(super) fn begin_exchange(&mut self, path: Option<PathBuf>) -> bool {
        let focus = if self.view == View::Catalog {
            self.catalog.q
        } else {
            -1
        };
        if let Some(form) = self.result(Form::new(&self.doc, path, focus)) {
            self.dialog = Some(Dialog::Exchange(Box::new(form)));
            return true;
        }
        false
    }
    fn commit_exchange(&mut self, form: &mut Form) -> Result<()> {
        form.check_revision(&self.doc)?;
        let p = form
            .prepared
            .take()
            .context("Сначала проверьте состав переноса")?;
        match p.data {
            Payload::Incoming(project) => {
                let q = p
                    .stats
                    .catalogs
                    .iter()
                    .find(|v| v.requested)
                    .context("Нет выбранного классификатора")?
                    .destination;
                self.doc.edit("Импорт классификаторов", move |dst| {
                    *dst = project;
                    Ok(())
                })?;
                self.switch(View::Catalog);
                self.catalog.nested = None;
                self.select_data_source(q);
                self.notify(format!(
                    "Перенесено классификаторов · {}",
                    p.stats.catalogs.len()
                ));
            }
            Payload::Outgoing(data) => {
                let mut file = files::Export::classifier_file(data, self.file.as_deref());
                match file.pick(false) {
                    files::Saved::Done(path) => {
                        self.notify(format!("Сохранено · {}", path.display()))
                    }
                    files::Saved::Pending => self.dialog = Some(Dialog::ExportPath(Box::new(file))),
                    files::Saved::Cancelled => {
                        form.prepared = Some(Preview {
                            data: Payload::Outgoing(file.into_bytes()),
                            stats: p.stats,
                        });
                    }
                }
            }
        }
        Ok(())
    }
    pub(super) fn exchange_dialog(&mut self, ui: &mut Ui, f: &mut Form) -> bool {
        let screen = ui.ctx().screen_rect().size();
        ui.set_width((screen.x - 90.).clamp(532., 884.));
        ui.heading(if f.path.is_some() {
            "Импорт классификаторов"
        } else {
            "Классификаторы в отдельный RSF"
        });
        if let Some(path) = &f.path {
            let path = path.display().to_string();
            ui.add(Label::new(subtle(&path)).truncate())
                .on_hover_text(&path);
        }
        f.poll();
        if let Err(e) = f.check_revision(&self.doc) {
            ui.colored_label(palette().danger, e.to_string());
            return !ui.button("Закрыть").clicked();
        }
        if f.job.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Проверка связей, вложений и формул…");
            });
            ui.ctx().request_repaint_after(Duration::from_millis(300));
            return !ui.button("Отмена").clicked();
        }
        let mut keep = true;
        if f.prepared.is_some() {
            if f.summary(ui, (screen.y - 345.).clamp(89., 416.)) {
                match self.commit_exchange(f) {
                    Ok(()) => return f.prepared.is_some(),
                    Err(e) => f.error = format!("{e:#}"),
                }
            }
        } else {
            let h = (screen.y - if f.path.is_some() { 406. } else { 342. }).clamp(93., 332.);
            ui.columns(2, |parts| {
                f.groups(&mut parts[0], h);
                f.records(&mut parts[1], h);
            });
            ui.separator();
            f.choices(ui);
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled_ui(!f.batch.selected.is_empty(), |ui| {
                        primary(ui, "Проверить состав")
                    })
                    .inner
                    .clicked()
                    && let Err(e) = f.start(&self.doc, ui.ctx())
                {
                    f.error = format!("{e:#}");
                }
                if ui.button("Отмена").clicked() {
                    keep = false;
                }
            });
        }
        if !f.error.is_empty() {
            ui.add(Label::new(RichText::new(&f.error).color(palette().danger)).truncate())
                .on_hover_text(&f.error);
        }
        keep
    }
    #[cfg(feature = "screenshot")]
    pub(super) fn test_exchange(&mut self, view: &str) {
        self.switch(View::Catalog);
        let path = if view == "catalog-incoming" {
            self.file.clone()
        } else {
            None
        };
        if !self.begin_exchange(path) {
            return;
        }
        if let Some(Dialog::Exchange(f)) = self.dialog.as_mut() {
            f.batch.selected.insert(f.current, None);
            if view == "catalog-preview" {
                match calculate(f.src.clone(), None, f.batch.clone()) {
                    Ok(p) => f.prepared = Some(p),
                    Err(err) => f.error = format!("{err:#}"),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn source() -> (Project, Id, Id, Id) {
        let mut p = Project::demo();
        let q = p.add_catalog("Роли").unwrap();
        let a = p.add_item(q, -1, "Согласующий").unwrap();
        let b = p.add_item(q, -1, "Заказчик").unwrap();
        (p, q, a, b)
    }
    #[test]
    fn exchange_window_imports_chart_on_request_and_restores_the_original_in_one_step() {
        use tamus::chart::{Chart, Kind, Source};
        let (mut p, q, a, b) = source();
        let name = p.db.qualifier(q).unwrap().id("ATTRIBUTE_FOR_NAME");
        let amount = p.add_column(q, "Задач", "Long", -1).unwrap();
        p.set_user_cell(a, amount, "12").unwrap();
        p.set_user_cell(b, amount, "3").unwrap();
        let s = Source::new(&p.db, q).unwrap();
        let c = Chart::new(Kind::Bar, s, name, vec![amount]);
        let id = p.add_chart("Загрузка", &c).unwrap();
        let link = p.add_column(q, "План", "Link", -1).unwrap();
        p.set_user_cell(a, link, &format!("#{id}")).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("Данные.rsf");
        std::fs::write(&path, p.rsf().unwrap()).unwrap();
        let mut editor = Editor::new(Preferences::default());
        editor.doc = Session::new(Project::demo(), true);
        editor.switch(View::Catalog);
        let before = editor.project().rsf().unwrap();
        assert!(editor.begin_exchange(Some(path)));
        let Some(Dialog::Exchange(f)) = editor.dialog.as_mut() else {
            panic!()
        };
        f.batch.selected = [(q, None)].into();
        let size = vec2(840., 590.);
        let mut window = crate::desktop::test_window::Window::new(&mut editor, size);
        window.click(&mut editor, "Графики полей");
        let Some(Dialog::Exchange(f)) = editor.dialog.as_ref() else {
            panic!()
        };
        assert!(f.batch.charts);
        window.click(&mut editor, "Не менять");
        let Some(Dialog::Exchange(f)) = editor.dialog.as_ref() else {
            panic!()
        };
        assert!(!f.batch.charts);
        window.click(&mut editor, "Создать отдельно");
        window.click(&mut editor, "Графики полей");
        window.click(&mut editor, "Проверить состав");
        let Some(Dialog::Exchange(f)) = editor.dialog.as_mut() else {
            panic!()
        };
        if let Some(rx) = f.job.take() {
            f.prepared = Some(rx.recv_timeout(Duration::from_secs(30)).unwrap().unwrap());
        }
        assert!(f.prepared.is_some(), "{}", f.error);
        window.redraw(&mut editor);
        assert!(window.shows("графиков 1"));
        assert!(window.shows("График #"));
        assert!(window.shows("Источник #"));
        assert_eq!(editor.project().rsf().unwrap(), before);
        window.click(&mut editor, "Добавить в проект");
        let db = &editor.project().db;
        let copy = db.chart(db.chart_id("Загрузка").unwrap()).unwrap();
        assert_eq!(copy.data(db).unwrap(), c.data(&p.db).unwrap());
        assert!(editor.doc.undo());
        assert_eq!(editor.project().rsf().unwrap(), before);
        assert!(editor.doc.redo());
        assert!(editor.project().db.chart_id("Загрузка").is_ok());
    }

    #[test]
    fn individual_records_can_be_added_removed_and_exported_without_touching_the_document() {
        let (p, q, a, b) = source();
        let before = p.rsf().unwrap();
        let doc = Session::new(p, true);
        let mut f = Form::new(&doc, None, q).unwrap();
        assert!(f.checked(a) && f.checked(b));
        f.mark(a, false);
        assert!(f.checked(b) && !f.checked(a));
        f.mark(b, false);
        assert!(f.batch.selected.is_empty());
        f.mark(a, true);
        assert_eq!(f.batch.selected[&q], Some(BTreeSet::from([a])));
        f.query = "несуществующее".into();
        let p = calculate(f.src.clone(), None, f.batch.clone()).unwrap();
        assert_eq!(p.stats.stats.items, 1);
        let Payload::Outgoing(bytes) = p.data else {
            panic!()
        };
        let result = Project::from_rsf(&bytes).unwrap();
        assert!(result.models.is_empty());
        assert_eq!(
            result.db.items(p.stats.catalogs[0].destination)[0].get("ELEMENT_NAME"),
            "Согласующий"
        );
        f.mark(b, true);
        assert!(f.batch.selected[&q].is_none());
        assert_eq!(doc.project().rsf().unwrap(), before);
        assert!(!doc.dirty() && doc.can_undo().is_none());
    }
    #[test]
    fn bulk_checks_include_filtered_out_records_and_preserve_other_lists() {
        let (mut p, q, a, b) = source();
        let other = p.add_catalog("Этапы").unwrap();
        let c = p.add_item(other, -1, "Получение").unwrap();
        let doc = Session::new(p, true);
        let mut f = Form::new(&doc, None, q).unwrap();
        f.mark(b, false);
        f.focus(other);
        f.mark_all(true);
        assert!(f.checked(c));
        assert_eq!(f.batch.selected[&q], Some(BTreeSet::from([a])));
        f.focus(q);
        f.query = "Согласующий".into();
        f.mark_all(true);
        assert!(f.checked(a) && f.checked(b));
        assert!(f.batch.selected[&q].is_none());
        f.mark_all(false);
        assert!(!f.checked(a) && !f.checked(b));
        assert!(!f.batch.selected.contains_key(&q));
        f.focus(other);
        assert!(f.checked(c));
        assert_eq!(
            calculate(f.src, None, f.batch).unwrap().stats.stats.items,
            1
        );
        assert!(doc.can_undo().is_none() && !doc.dirty());
    }
    #[test]
    fn import_applies_the_checked_copy_even_if_source_file_changes_and_is_undone_in_one_step() {
        let (p, q, _, _) = source();
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("Данные.rsf");
        std::fs::write(&path, p.rsf().unwrap()).unwrap();
        let mut editor = Editor::new(Preferences::default());
        editor.doc = Session::new(Project::demo(), true);
        let before = editor.project().rsf().unwrap();
        assert!(editor.begin_exchange(Some(path.clone())));
        let Some(Dialog::Exchange(mut f)) = editor.dialog.take() else {
            panic!()
        };
        f.batch.selected.insert(q, None);
        f.start(&editor.doc, &Context::default()).unwrap();
        let job = f.job.take().unwrap();
        f.prepared = Some(job.recv_timeout(Duration::from_secs(30)).unwrap().unwrap());
        std::fs::write(&path, b"replaced").unwrap();
        editor.commit_exchange(&mut f).unwrap();
        assert!(editor.view == View::Catalog);
        assert_eq!(editor.project().db.items(editor.catalog.q).len(), 2);
        assert_eq!(editor.project().models.len(), 1);
        assert!(editor.doc.undo());
        assert_eq!(editor.project().rsf().unwrap(), before);
        assert!(editor.doc.redo());
        let dirty = editor.project().rsf().unwrap();
        assert!(
            editor
                .commit_exchange(&mut f)
                .unwrap_err()
                .to_string()
                .contains("Проект изменился")
        );
        assert_eq!(editor.project().rsf().unwrap(), dirty);
    }
}
