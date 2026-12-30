use super::*;
use egui::{Button, Label};
use tamus::catalog::KINDS;

struct Preview {
    key: Hierarchy,
    data: Result<Grouped, String>,
}
pub(in crate::desktop) struct Draft {
    q: Id,
    revision: u64,
    name: String,
    original: Hierarchies,
    views: Hierarchies,
    disk: Result<Hierarchies, String>,
    write: bool,
    rows: Vec<(Id, usize)>,
    columns: Vec<(Id, String, String)>,
    search: String,
    preview: Option<Preview>,
    error: String,
    discard: bool,
    remove: bool,
}

fn small(text: &str) -> String {
    let s = text.trim();
    if s.len() > 390 {
        format!("{}…", &s[..s.floor_char_boundary(390)])
    } else {
        s.to_owned()
    }
}
impl Draft {
    fn new(db: &Database, q: Id, revision: u64, settings: &Settings) -> Self {
        let columns = db
            .columns(q)
            .iter()
            .map(|a| {
                let kind = db.kind(a.attr());
                let kind = KINDS.iter().find(|it| it.0 == kind).map_or(kind, |it| it.1);
                (a.attr(), small(a.get("ATTRIBUTE_NAME")), kind.to_owned())
            })
            .collect();
        Self {
            q,
            revision,
            name: db
                .qualifier(q)
                .map_or("", |r| r.get("QUALIFIER_NAME"))
                .to_string(),
            original: settings.current.clone(),
            views: settings.current.clone(),
            disk: settings.disk.clone(),
            write: false,
            rows: db.item_tree(q),
            columns,
            search: String::new(),
            preview: None,
            error: String::new(),
            discard: false,
            remove: false,
        }
    }
    fn add_view(&mut self) {
        self.views.active = Some(self.views.views.len());
        self.views.views.push(Hierarchy::default());
        self.remove = false;
    }
    fn drop_view(&mut self) {
        if let Some(i) = self.views.active.take() {
            self.views.views.remove(i);
        }
        self.remove = false;
    }
    fn insert(&mut self, a: Id) {
        if self.views.active.is_none() {
            self.add_view();
        }
        let fields = &mut self.views.views[self.views.active.unwrap()].fields;
        if !fields.contains(&a) {
            fields.push(a);
        }
    }
    fn dirty(&self) -> bool {
        self.original != self.views
            || self.write && self.disk.as_ref().is_ok_and(|h| *h != self.views)
    }
    pub(in crate::desktop) fn guard(&mut self) -> bool {
        self.discard = self.dirty();
        self.discard
    }
    fn compute(&mut self, db: &Database) {
        let Some(h) = self.views.current() else {
            self.preview = None;
            return;
        };
        if self.preview.as_ref().is_some_and(|p| &p.key == h) {
            return;
        }
        self.preview = Some(Preview {
            key: h.clone(),
            data: db
                .group_items(self.q, h, &self.rows)
                .map_err(|e| format!("{e:#}")),
        });
    }
    fn validate(&self, db: &Database) -> Result<()> {
        self.views.validate(db, self.q)?;
        if let Some(err) = self.preview.as_ref().and_then(|p| p.data.as_ref().err()) {
            anyhow::bail!("{err}");
        }
        if self.write
            && let Err(err) = &self.disk
        {
            anyhow::bail!("{err}");
        }
        Ok(())
    }
    fn apply(&mut self, doc: &mut Session, panel: &mut Panel) -> Result<()> {
        ensure!(
            doc.revision() == self.revision,
            "Проект изменился. Откройте настройки заново."
        );
        self.compute(&doc.project().db);
        self.validate(&doc.project().db)?;
        if self.write && self.disk.as_ref().is_ok_and(|h| *h != self.views) {
            doc.edit("Виды классификатора", |p| {
                p.db.set_table_hierarchies(self.q, &self.views)
            })?;
        }
        let setting = panel.settings(&doc.project().db, doc.revision(), self.q);
        setting.current = self.views.clone();
        panel.cache = None;
        Ok(())
    }
    fn view_choice(&mut self, ui: &mut Ui, db: &Database) {
        let base = "Базовая иерархия";
        let title = |h: &Hierarchy| {
            if h.fields.is_empty() {
                "Новый вид".to_owned()
            } else {
                h.title(db)
            }
        };
        ui.horizontal(|ui| {
            let before = self.views.active;
            let name = self.views.current().map_or_else(|| base.into(), title);
            ComboBox::from_id_salt("classifier-views")
                .width((ui.available_width() - 275.).max(95.))
                .truncate()
                .selected_text(name)
                .choices(ui, crate::desktop::theme::Glyph::Rows, |ui| {
                    ui.selectable_value(&mut self.views.active, None, base);
                    for (i, h) in self.views.views.iter().enumerate() {
                        ui.selectable_value(&mut self.views.active, Some(i), title(h));
                    }
                });
            if before != self.views.active {
                self.remove = false;
                if let Some(i) = before
                    && self.views.views[i].fields.is_empty()
                {
                    self.views.views.remove(i);
                    self.views.active = self.views.active.map(|n| if i < n { n - 1 } else { n });
                }
            }
            if ui
                .add_enabled(
                    self.views.current().is_none_or(|h| !h.fields.is_empty()),
                    Button::new("+ Новый вид"),
                )
                .clicked()
            {
                self.add_view();
            }
            if ui
                .add_enabled(self.views.active.is_some(), Button::new("Убрать вид"))
                .clicked()
            {
                self.remove = true;
            }
        });
        if self.remove {
            ui.horizontal(|ui| {
                ui.label("Убрать этот вид из списка?");
                if ui.button("Убрать").clicked() {
                    self.drop_view();
                }
                if ui.button("Оставить").clicked() {
                    self.remove = false;
                }
            });
        }
    }
    fn fields(&mut self, ui: &mut Ui, height: f32) {
        let mut add = None;
        ui.label(bold("Поля классификатора", 14.));
        ui.add(
            TextEdit::singleline(&mut self.search)
                .hint_text("Найти по названию или типу")
                .desired_width(f32::INFINITY),
        );
        let needle = self.search.trim().to_lowercase();
        let used = self.views.current();
        ScrollArea::vertical()
            .id_salt("level-source")
            .auto_shrink([false, false])
            .max_height(height)
            .show(ui, |ui| {
                for (id, name, kind) in &self.columns {
                    if !needle.is_empty()
                        && !name.to_lowercase().contains(&needle)
                        && !kind.to_lowercase().contains(&needle)
                    {
                        continue;
                    }
                    let selected = used.and_then(|h| h.fields.iter().position(|a| a == id));
                    let checked = selected.is_some();
                    let prefix =
                        selected.map_or_else(|| "+".to_string(), |n| format!("{:02}", n + 1));
                    let title = format!("{prefix}   {name}   ·   {kind}");
                    if ui
                        .add_enabled(
                            !checked,
                            Button::new(title)
                                .truncate()
                                .min_size(vec2(ui.available_width() - 2., 26.)),
                        )
                        .on_hover_text(format!("{name}  ·  #{id}"))
                        .clicked()
                    {
                        add = Some(*id);
                    }
                }
            });
        if let Some(id) = add {
            self.insert(id);
        }
    }
    fn levels(&mut self, ui: &mut Ui, db: &Database, height: f32) {
        ui.label(bold("Порядок уровней", 14.));
        let Some(i) = self.views.active else {
            ui.label(subtle(
                "Сейчас показано исходное дерево. Добавьте поле слева, чтобы создать новый вид.",
            ));
            return;
        };
        let h = &mut self.views.views[i];
        ui.checkbox(&mut h.show_base, "Показывать дочерние записи")
            .on_hover_text("Повторять исходные ветки под записями группы.");
        let mut drop = None;
        let mut swap = None;
        let len = h.fields.len();
        ScrollArea::vertical().id_salt("level-order").auto_shrink([false,false]).max_height(height).show(ui,|ui|{
            if len==0{ui.label(subtle("Выберите поля слева. Первое задаёт верхний уровень, следующие делят его на подгруппы."));}
            for (number,&id) in h.fields.iter().enumerate(){
                ui.horizontal(|ui|{
                    let name=db.attribute(id).map_or_else(||format!("#{id}"),|r|small(r.get("ATTRIBUTE_NAME")));
                    ui.label(bold(format!("{:02}",number+1),13.).color(palette().accent));
                    ui.allocate_ui_with_layout(vec2((ui.available_width()-106.).max(55.),26.),egui::Layout::left_to_right(egui::Align::Center),|ui|{ui.add(Label::new(&name).truncate()).on_hover_text(&name);});
                    if ui.add_enabled(number>0,Button::new("↑")).on_hover_text("Поднять уровень").clicked(){swap=Some((number,number-1));}
                    if ui.add_enabled(number+1<len,Button::new("↓")).on_hover_text("Опустить уровень").clicked(){swap=Some((number,number+1));}
                    if ui.button("×").on_hover_text("Убрать поле из группировки").clicked(){drop=Some(number);}
                });
            }
        });
        if let Some(n) = drop {
            h.fields.remove(n);
        }
        if let Some((a, b)) = swap {
            h.fields.swap(a, b);
        }
    }
    fn show_preview(&mut self, ui: &mut Ui, db: &Database, height: f32) {
        self.compute(db);
        let Some(Ok(g)) = self.preview.as_ref().map(|p| &p.data) else {
            ui.horizontal(|ui| {
                ui.label(bold("Базовая иерархия", 14.));
                ui.label(subtle(format!("Записей {}", self.rows.len())));
            });
            ui.spacing_mut().item_spacing.y = 0.;
            ScrollArea::vertical()
                .id_salt("base-preview")
                .max_height(height)
                .auto_shrink([false, false])
                .show_rows(ui, 23., self.rows.len(), |ui, range| {
                    for i in range {
                        let (id, depth) = self.rows[i];
                        let (r, _) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 23.),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(
                            r,
                            0.,
                            if depth == 0 {
                                palette().base
                            } else {
                                palette().paper
                            },
                        );
                        label_at(
                            ui,
                            r.left_center() + vec2(10. + depth.min(17) as f32 * 14., 0.),
                            r.right() - 6.,
                            &small(db.label(id)),
                            13.,
                            depth == 0,
                            palette().ink,
                        );
                    }
                });
            return;
        };
        let count = g.rows.len() - g.groups;
        ui.horizontal(|ui| {
            ui.label(bold("Просмотр", 14.));
            ui.label(subtle(format!(
                "Групп {}    ·    Записей {}    ·    Вхождений {}",
                g.groups, g.records, count
            )));
        });
        let p = palette();
        ui.spacing_mut().item_spacing.y = 0.;
        ScrollArea::vertical()
            .id_salt(("preview-groups", self.views.active))
            .max_height(height)
            .auto_shrink([false, false])
            .show_rows(ui, 23., g.rows.len(), |ui, range| {
                for i in range {
                    let (r, _) = ui
                        .allocate_exact_size(vec2(ui.available_width(), 23.), egui::Sense::hover());
                    let (text, depth, heading) = match &g.rows[i] {
                        GroupRow::Header {
                            label,
                            field,
                            count,
                            depth,
                            reference,
                            ..
                        } => {
                            let field = db
                                .attribute(*field)
                                .map_or("Поле", |f| f.get("ATTRIBUTE_NAME"));
                            let label = if label.is_empty() {
                                "Без значения"
                            } else {
                                label
                            };
                            let target =
                                reference.map_or_else(String::new, |id| format!("  ·  #{id}"));
                            (
                                format!(
                                    "{}   ·   {}{target}   ({count})",
                                    small(field),
                                    small(label)
                                ),
                                *depth,
                                true,
                            )
                        }
                        GroupRow::Record { depth, element } => {
                            (small(db.label(*element)), *depth, false)
                        }
                    };
                    let (bg, fg) = if heading {
                        if depth % 2 == 0 {
                            (p.select, p.accent)
                        } else {
                            (p.mint, p.ocean)
                        }
                    } else {
                        (p.base, p.ink)
                    };
                    ui.painter().rect_filled(r, 0., bg);
                    label_at(
                        ui,
                        r.left_center() + vec2(10. + depth.min(17) as f32 * 14., 0.),
                        r.right() - 6.,
                        &text,
                        13.,
                        heading,
                        fg,
                    );
                }
            });
    }
}
impl Editor {
    pub(in crate::desktop::catalog) fn open_grouping(&mut self, q: Id) {
        let db = &self.doc.project().db;
        let rev = self.doc.revision();
        let settings = self.catalog.grouping.settings(db, rev, q);
        self.dialog = Some(Dialog::Grouping(Box::new(Draft::new(db, q, rev, settings))));
    }
    pub(in crate::desktop) fn grouping_dialog(&mut self, ui: &mut Ui, d: &mut Draft) -> bool {
        let size = ui.ctx().screen_rect().size();
        let mut keep = true;
        ui.set_width((size.x - 88.).clamp(530., 795.));
        ui.spacing_mut().item_spacing = vec2(7., 7.);
        ui.horizontal(|ui| {
            ui.heading("Иерархия по полям");
            ui.add(Label::new(subtle(small(&d.name))).truncate());
        });
        if d.discard {
            ui.label("Закрыть без сохранения настроек вида?");
            ui.horizontal(|ui| {
                if primary(ui, "Продолжить правку").clicked() {
                    d.discard = false;
                }
                if ui.button("Закрыть без сохранения").clicked() {
                    keep = false;
                }
            });
            return keep;
        }
        let key = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
        let db = &self.doc.project().db;
        d.view_choice(ui, db);
        let h = (size.y - 348. - if d.remove { 42. } else { 0. }).clamp(120., 438.);
        ui.separator();
        ui.columns(2, |cols| {
            d.fields(&mut cols[0], h * 0.52);
            d.levels(&mut cols[1], db, h * 0.52);
        });
        ui.separator();
        ui.scope(|ui| d.show_preview(ui, db, h * 0.48));
        if let Err(e) = &d.disk {
            ui.add(
                Label::new(
                    RichText::new(format!("Только в этом окне  ·  {e}")).color(palette().danger),
                )
                .truncate(),
            )
            .on_hover_text(e);
        }
        ui.add_enabled(d.disk.is_ok(),egui::Checkbox::new(&mut d.write,"Запомнить виды и выбор в проекте"))
            .on_hover_text("Без отметки виды доступны только пока проект открыт. В файле сохраняются отдельно от записей.");
        let validation = d.validate(db);
        let ok = validation.is_ok() && !d.remove;
        if let Err(e) = validation {
            ui.add(Label::new(RichText::new(e.to_string()).color(palette().danger)).truncate());
        } else if !d.error.is_empty() {
            ui.add(Label::new(RichText::new(&d.error).color(palette().danger)).truncate())
                .on_hover_text(&d.error);
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled_ui(ok, |ui| primary(ui, "Применить"))
                .inner
                .clicked()
                || key && ok
            {
                match d.apply(&mut self.doc, &mut self.catalog.grouping) {
                    Ok(()) => {
                        self.catalog.reveal_item = true;
                        keep = false;
                    }
                    Err(e) => d.error = format!("{e:#}"),
                }
            }
            if ui.button("Отмена").clicked() {
                keep = d.guard();
            }
            if ui
                .add_enabled(
                    d.disk.as_ref().is_ok_and(|h| *h != d.views),
                    Button::new("Как в файле"),
                )
                .clicked()
                && let Ok(v) = &d.disk
            {
                d.views = v.clone();
                d.remove = false;
                d.error.clear();
            }
        });
        keep
    }
}

#[cfg(feature = "screenshot")]
impl Editor {
    pub(in crate::desktop) fn test_grouping(&mut self, view: &str) {
        self.switch(View::Catalog);
        let q = self
            .project()
            .catalogs()
            .into_iter()
            .find(|r| !self.project().db.items(r.qualifier()).is_empty())
            .unwrap()
            .qualifier();
        self.select_data_source(q);
        if view == "grouping-settings" {
            self.open_grouping(q);
        }
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
