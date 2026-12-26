//! Local save history and comparisons. A restore replaces the editing
//! session in one undoable step. Only a separate Save writes to the project.
use super::*;
use egui::{Align, Align2, Frame, Layout, ScrollArea, Sense, TextureHandle};
use tamus::{
    compare::{Change, Diff, State},
    search::Target,
    versions::{MAX_VERSIONS, Version, Versions},
};

#[derive(Clone, Copy)]
pub(super) enum Action {
    Restore,
    Clear,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Disk,
    Local(usize),
    External,
}
#[derive(Default)]
pub(super) struct Browser {
    pub hidden: bool,
    versions: Vec<Version>,
    active: Option<Comparison>,
}
struct Comparison {
    project: Project,
    source: Source,
    title: String,
    revision: u64,
    diff: Diff,
    selected: usize,
    state: Option<State>,
    filter: String,
    compact_detail: bool,
    visual: bool,
    close: bool,
    preview: Option<Preview>,
}

fn stamp(v: &Version) -> String {
    chrono::DateTime::from_timestamp_millis(v.millis)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%d.%m.%Y  ·  %H:%M:%S")
                .to_string()
        })
        .unwrap_or_default()
}
fn color(s: State) -> Color {
    match s {
        State::Removed => palette().danger,
        State::Added => palette().ocean,
        State::Edited => palette().accent,
    }
}
fn tint(s: State) -> Color {
    match s {
        State::Removed => tone([255, 235, 237], [68, 34, 49]),
        State::Added => tone([223, 247, 239], [20, 59, 54]),
        State::Edited => palette().select,
    }
}
fn snippet(value: &str) -> String {
    let mut chars = value.chars().map(|c| if c.is_control() { ' ' } else { c });
    let mut s = chars.by_ref().take(140).collect::<String>();
    if chars.next().is_some() {
        s.push('…');
    }
    s
}
fn scope(t: Option<Target>) -> Option<(Id, Option<Selection>)> {
    match t? {
        Target::Sheet { page } => Some((page, None)),
        Target::Block { page, block } => Some((page, Some(Selection::Block(block)))),
        Target::Arrow { page, arrow } => Some((page, Some(Selection::Arrow(arrow)))),
        Target::Note { page, note } => Some((page, Some(Selection::Note(note)))),
        _ => None,
    }
}
impl Editor {
    pub(super) fn version_store(&self) -> Option<Versions> {
        Some(Versions::new(
            self.prefs.dir.as_deref()?,
            self.working.as_ref()?.path(),
        ))
    }
    fn version_list(&mut self) {
        self.versions.versions = if let Some(store) = self.version_store() {
            self.result(store.entries()).unwrap_or_default()
        } else {
            vec![]
        };
    }
    pub(super) fn open_versions(&mut self) {
        self.switch(View::Versions);
        self.versions = Browser::default();
        self.version_list();
        if self.working.is_some() {
            if self.doc.dirty() || self.versions.versions.is_empty() {
                self.choose_version(Source::Disk);
            } else {
                self.choose_version(Source::Local(0));
            }
        }
    }
    fn compare_with(&mut self, project: Project, source: Source, title: String) -> bool {
        let Some(diff) = self.result(project.compare(self.project())) else {
            return false;
        };
        self.versions.active = Some(Comparison {
            project,
            source,
            title,
            revision: self.doc.revision(),
            diff,
            selected: 0,
            state: None,
            filter: String::new(),
            compact_detail: false,
            visual: false,
            close: true,
            preview: None,
        });
        true
    }
    pub(super) fn compare_file(&mut self, path: PathBuf) -> bool {
        let Some(p) = self.result(Project::open(&path)) else {
            return false;
        };
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        self.switch(View::Versions);
        self.version_list();
        self.compare_with(p, Source::External, name)
    }
    fn choose_version(&mut self, source: Source) {
        let (p, label) = match source {
            Source::Local(i) => {
                let Some(v) = self.versions.versions.get(i) else {
                    return;
                };
                (v.open(), stamp(v))
            }
            Source::Disk => {
                let Some(copy) = self.working.as_ref() else {
                    return;
                };
                (Project::open(copy.path()), "Файл на диске".to_string())
            }
            Source::External => return,
        };
        if let Some(project) = self.result(p) {
            self.compare_with(project, source, label);
        }
    }
    fn restore_version(&mut self) {
        let Some(active) = self.versions.active.as_ref() else {
            return;
        };
        let old = active.project.clone();
        if self.replace_document(old, "Восстановить версию") {
            self.notify("Версия восстановлена · Ctrl+Z для отмены · Ctrl+S для сохранения");
        }
    }
    pub(super) fn compare_remote(&mut self, project: Project, title: String) -> bool {
        self.switch(View::Versions);
        self.version_list();
        self.compare_with(project, Source::External, title)
    }
    pub(super) fn replace_document(&mut self, old: Project, label: &'static str) -> bool {
        if self
            .edit(label, |p| {
                *p = old;
                Ok(())
            })
            .is_none()
        {
            return false;
        }
        self.doc.select(None);
        self.tabs = Default::default();
        self.canvas = Default::default();
        self.flow = None;
        self.finder = Default::default();
        self.map = Default::default();
        self.report = Default::default();
        self.charts = Default::default();
        self.catalog = Default::default();
        self.folded.clear();
        self.sync_catalog();
        self.switch(if self.doc.page().is_some() {
            View::Diagram
        } else {
            View::Catalog
        });
        true
    }
    pub(super) fn version_dialog(&mut self, ui: &mut Ui, action: Action) -> bool {
        let (title, details, button) = match action {
            Action::Restore => (
                "Восстановить эту версию?",
                "Она заменит всё содержимое открытого проекта в редакторе. Отменить можно через Ctrl+Z. Файл на диске изменится только после сохранения.",
                "Восстановить",
            ),
            Action::Clear => (
                "Очистить историю этого проекта?",
                "Предыдущие копии на этом компьютере будут удалены без возможности отмены. Текущий проект и его файл на диске сохранятся.",
                "Удалить копии",
            ),
        };
        ui.heading(title);
        if matches!(action, Action::Restore)
            && let Some(c) = self.versions.active.as_ref()
        {
            ui.label(bold(&c.title, 14.));
        }
        ui.label(details);
        let mut keep = true;
        ui.horizontal(|ui| {
            if primary(ui, button).clicked() {
                match action {
                    Action::Restore => self.restore_version(),
                    Action::Clear => {
                        if let Some(store) = self.version_store()
                            && self.result(store.clear()).is_some()
                        {
                            self.open_versions();
                            self.notify("История этого проекта очищена");
                        }
                    }
                }
                keep = false;
            }
            if ui.button("Отмена").clicked() {
                keep = false;
            }
        });
        keep
    }
    pub(super) fn version_tree(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(bold("Версии", 18.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("Обновить").clicked() {
                    self.open_versions();
                }
            });
        });
        ui.add_space(5.);
        let active = self.versions.active.as_ref().map(|c| c.source);
        if self.working.is_some()
            && version_row(
                ui,
                "На диске",
                "Последнее сохранение",
                active == Some(Source::Disk),
                true,
            )
        {
            self.choose_version(Source::Disk);
        }
        if active == Some(Source::External)
            && let Some(view) = self.versions.active.as_ref()
        {
            version_row(ui, &view.title, "Выбранный файл", true, false);
        }
        ui.add_space(8.);
        let count = self.versions.versions.len();
        ui.label(subtle(format!("Локальные копии  ·  {count}")));
        let mut selected = None;
        let h = (ui.available_height() - 94.).max(60.);
        ui.allocate_ui(vec2(ui.available_width(),h),|ui|{
            ScrollArea::vertical().id_salt("save-history").max_height(h).auto_shrink([false,false]).show(ui,|ui|{
                if count==0 {
                    ui.label(subtle("При следующей записи поверх проекта здесь появится его предыдущая версия."));
                }
                for (i,v) in self.versions.versions.iter().enumerate(){
                    let size=format!("RSF   ·   {:.1} КБ", v.size as f64/1024.);
                    let source=Source::Local(i);
                    if version_row(ui,&stamp(v),&size,active==Some(source),true){selected=Some(source);}
                }
            });
        });
        if let Some(pick) = selected {
            self.choose_version(pick);
        }
        ui.separator();
        let enabled = self.prefs.dir.is_some();
        let result = ui.add_enabled(
            enabled,
            egui::Checkbox::new(&mut self.prefs.keep_versions, "Хранить историю"),
        );
        if result.on_hover_text("До 20 сохранений и 192 МиБ на проект. Снятие отметки останавливает создание новых копий.").changed() {self.prefs.persist();}
        if count > 0 && ui.link("Очистить историю…").clicked() {
            self.dialog = Some(Dialog::Version(Action::Clear));
        }
        if !enabled {
            ui.label(subtle("Локальная папка недоступна"));
        }
    }
    pub(super) fn version_panel(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.heading("История версий");
            ui.add_space(6.);
            if ui.button("Сравнить с файлом…").clicked() {
                self.file_task(FileTask::Compare);
            }
            if self.versions.active.as_ref().is_some_and(|c| {
                c.source != Source::Disk || !c.diff.changes.is_empty() || self.doc.dirty()
            }) && primary(ui, "Восстановить…").clicked()
            {
                self.dialog = Some(Dialog::Version(Action::Restore));
            }
        });
        ui.add_space(6.);
        let Some(view) = self.versions.active.as_mut() else {
            ui.add_space(16.);
            ui.label(bold("Сравните два сохранения проекта", 20.));
            ui.label("Выберите предыдущий файл RSF или project.ramus. Tamus сопоставит объекты по их номерам.");
            ui.label(subtle(format!("На этом компьютере сохраняется до {MAX_VERSIONS} предыдущих версий каждого проекта.")));
            return;
        };
        if view.revision != self.doc.revision() {
            match view.project.compare(self.doc.project()) {
                Ok(changes) => {
                    view.revision = self.doc.revision();
                    view.diff = changes;
                    view.preview = None;
                }
                Err(e) => {
                    ui.colored_label(palette().danger, e.to_string());
                    return;
                }
            }
        }
        ui.add(
            egui::Label::new(subtle(format!("{}    →    Текущий проект", view.title))).truncate(),
        );
        if view.diff.changes.is_empty() {
            ui.add_space(20.);
            ui.label(bold("Изменений в модели не найдено", 18.));
            ui.label(subtle("Сравнение учитывает объекты модели, таблицы и вложения. Настройки интерфейса и свойства сторонних модулей могут отличаться."));
            return;
        }
        ui.add_space(6.);
        if let Some(target) = view.body(ui, self.doc.project()) {
            self.open_target(target, false);
        }
    }
    #[cfg(feature = "screenshot")]
    pub(super) fn test_versions(&mut self, visual: bool) {
        let old = self.project().clone();
        let Some(page) = old.models.first().map(|m| {
            m.pages
                .get(&m.root)
                .and_then(|d| d.blocks.first())
                .map_or(m.root, |b| b.id)
        }) else {
            return;
        };
        self.edit("Изменить этапы", |p| {
            let d = p.page_mut(page).context("Нет листа")?;
            if let Some(b) = d.blocks.first_mut() {
                b.name = "Зарегистрировать заказ".into();
                b.fill = 0xd5edff;
            }
            if let Some(a) = d.arrows.first_mut() {
                a.width = 2.;
                a.color = 0x0856bf;
            }
            d.notes.push(Note {
                text: "В течение одного дня".into(),
                rect: Rect::new(220., 14., 180., 30.),
                color: 0x155aa6,
                font: Default::default(),
            });
            Ok(())
        });
        self.switch(View::Versions);
        self.version_list();
        self.compare_with(old, Source::Disk, "Файл на диске".into());
        if let Some(active) = self.versions.active.as_mut() {
            active.visual = visual;
        }
    }
}

fn version_row(ui: &mut Ui, title: &str, detail: &str, active: bool, interactive: bool) -> bool {
    let (r, hit) = ui.allocate_exact_size(
        vec2(ui.available_width(), 55.),
        if interactive {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if active || hit.hovered() {
        ui.painter().rect_filled(
            r,
            7.,
            if active {
                palette().select
            } else {
                palette().base
            },
        );
    }
    let center = r.left_center() + vec2(13., 0.);
    ui.painter().circle(
        center,
        4.2,
        if active {
            palette().accent
        } else {
            palette().paper
        },
        Stroke::new(
            1.6_f32,
            if active {
                palette().accent
            } else {
                palette().muted
            },
        ),
    );
    let start = center + vec2(12., 0.);
    label_at(
        ui,
        start - vec2(0., 10.),
        r.right() - 6.,
        title,
        13.,
        true,
        if active {
            palette().accent
        } else {
            palette().ink
        },
    );
    label_at(
        ui,
        start + vec2(0., 10.),
        r.right() - 6.,
        detail,
        12.,
        false,
        palette().muted,
    );
    hit.on_hover_text(title).clicked()
}

impl Comparison {
    fn body(&mut self, ui: &mut Ui, current: &Project) -> Option<Target> {
        let mut reset = false;
        ui.horizontal_wrapped(|ui| {
            let all = self.diff.changes.len();
            for (s, label, n) in [
                (None, "Все", all),
                (Some(State::Edited), "Изменено", self.diff.edited),
                (Some(State::Added), "Добавлено", self.diff.added),
                (Some(State::Removed), "Удалено", self.diff.removed),
            ] {
                if n > 0 || s == self.state {
                    reset |= ui
                        .selectable_value(&mut self.state, s, format!("{label}  {n}"))
                        .changed();
                }
            }
            ui.add_space(5.);
            reset |= ui
                .add_sized(
                    vec2(ui.available_width().clamp(128., 238.), 28.),
                    egui::TextEdit::singleline(&mut self.filter)
                        .hint_text("Найти изменение")
                        .margin(egui::Margin::symmetric(8, 5)),
                )
                .changed();
        });
        let q = self.filter.trim().to_lowercase();
        let indices = self
            .diff
            .changes
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                self.state.is_none_or(|s| s == c.state)
                    && (q.is_empty()
                        || [&c.title, &c.id, &c.context]
                            .iter()
                            .any(|s| s.to_lowercase().contains(&q))
                        || c.kind.title().to_lowercase().contains(&q)
                        || c.fields.iter().any(|f| {
                            f.name.to_lowercase().contains(&q)
                                || f.before
                                    .iter()
                                    .chain(&f.after)
                                    .any(|s| s.to_lowercase().contains(&q))
                        }))
            })
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        if reset {
            self.compact_detail = false;
            self.visual = false;
        }
        let Some(&first) = indices.first() else {
            ui.add_space(12.);
            ui.label("По этому запросу нет изменений.");
            return None;
        };
        if !indices.contains(&self.selected) {
            self.selected = first;
        }
        ui.add_space(7.);
        if self.visual {
            return self.pictures(ui, current, &indices);
        }
        let w = ui.available_width();
        if w < 760. {
            if self.compact_detail {
                if ui.button("← К изменениям").clicked() {
                    self.compact_detail = false;
                }
                return self.detail(ui);
            }
            self.list(ui, &indices, reset);
            return None;
        }
        let sidebar = vec2((w * 0.36).clamp(266., 430.), ui.available_height());
        let mut go = None;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(sidebar, Layout::top_down(Align::Min), |ui| {
                ui.set_width(sidebar.x);
                self.list(ui, &indices, reset);
            });
            ui.separator();
            ui.vertical(|ui| {
                go = self.detail(ui);
            });
        });
        go
    }
    fn list(&mut self, ui: &mut Ui, indices: &[usize], reset: bool) {
        let mut area = ScrollArea::vertical()
            .id_salt("changes")
            .auto_shrink([false, false]);
        if reset {
            area = area.vertical_scroll_offset(0.);
        }
        ui.spacing_mut().item_spacing.y = 6.;
        area.show_rows(ui, 76., indices.len(), |ui, range| {
            for &i in &indices[range] {
                let c = &self.diff.changes[i];
                let (r, hit) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 76.), Sense::click());
                let selected = self.selected == i;
                let active = selected || hit.hovered();
                let p = ui.painter();
                p.rect(
                    r,
                    9.,
                    palette().paper,
                    Stroke::new(
                        if active { 1.7_f32 } else { 1. },
                        if active {
                            palette().accent
                        } else {
                            palette().line
                        },
                    ),
                    StrokeKind::Inside,
                );
                let x = r.left() + 13.;
                let right = r.right() - 11.;
                let top = r.top();
                let status = egui::Rect::from_min_size(pos2(x, top + 9.), vec2(88., 18.));
                p.rect_filled(status, 4., tint(c.state));
                p.text(
                    status.center(),
                    Align2::CENTER_CENTER,
                    c.state.title(),
                    bold_font(11.5),
                    color(c.state),
                );
                label_at(
                    ui,
                    pos2(x + 97., top + 18.),
                    right,
                    &format!("{} · #{}", c.kind.title(), c.id),
                    12.,
                    false,
                    palette().muted,
                );
                label_at(
                    ui,
                    pos2(x, top + 40.),
                    right,
                    &snippet(&c.title),
                    14.,
                    true,
                    if active {
                        palette().accent
                    } else {
                        palette().ink
                    },
                );
                label_at(
                    ui,
                    pos2(x, top + 60.),
                    right,
                    &snippet(&c.context),
                    12.5,
                    false,
                    palette().muted,
                );
                if hit
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(snippet(&c.title))
                    .clicked()
                {
                    self.selected = i;
                    self.compact_detail = true;
                }
            }
        });
    }
    fn detail(&mut self, ui: &mut Ui) -> Option<Target> {
        let c = &self.diff.changes[self.selected];
        let mut dest = None;
        ui.add(egui::Label::new(bold(snippet(&c.title), 18.)).truncate())
            .on_hover_text(&c.title);
        ui.horizontal_wrapped(|ui| {
            ui.label(subtle(format!("{} · #{}", c.kind.title(), c.id)));
            if scope(c.before.or(c.after)).is_some() && ui.button("До и после").clicked() {
                self.visual = true;
            }
            if let Some(t) = c.after
                && ui.link("В редактор").clicked()
            {
                dest = Some(t);
            }
        });
        ui.add_space(6.);
        ScrollArea::vertical()
            .id_salt(("fields", self.selected))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for f in &c.fields {
                    Frame::NONE
                        .fill(palette().paper)
                        .corner_radius(8.)
                        .inner_margin(12)
                        .stroke(Stroke::new(1.0_f32, palette().line))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(bold(&f.name, 13.).color(palette().muted));
                            ui.add_space(3.);
                            ui.columns(2, |cols| {
                                for (i, col) in cols.iter_mut().enumerate() {
                                    let (value, state, caption) = if i == 0 {
                                        (&f.before, State::Removed, "Было")
                                    } else {
                                        (&f.after, State::Added, "Стало")
                                    };
                                    col.label(bold(caption, 12.).color(color(state)));
                                    let value =
                                        value.as_deref().filter(|s| !s.is_empty()).unwrap_or("—");
                                    let clipped = value.chars().take(640).collect::<String>();
                                    col.add(
                                        egui::Label::new(RichText::new(&clipped).size(14.))
                                            .wrap()
                                            .selectable(true),
                                    );
                                    if clipped != value
                                        && col.small_button("Скопировать целиком").clicked()
                                    {
                                        col.ctx().copy_text(value.to_owned());
                                    }
                                }
                            });
                        });
                    ui.add_space(3.);
                }
            });
        dest
    }
    fn pictures(&mut self, ui: &mut Ui, current: &Project, indices: &[usize]) -> Option<Target> {
        let options = indices
            .iter()
            .copied()
            .filter(|&i| {
                let c = &self.diff.changes[i];
                scope(c.after.or(c.before)).is_some()
            })
            .collect::<Vec<_>>();
        let Some(pos) = options.iter().position(|&i| i == self.selected) else {
            self.visual = false;
            return None;
        };
        let mut dest = None;
        ui.horizontal_wrapped(|ui| {
            if ui.button("← К изменениям").clicked() {
                self.visual = false;
            }
            if ui.add_enabled(pos > 0, egui::Button::new("←")).clicked() {
                self.selected = options[pos - 1];
            }
            ui.label(subtle(format!("{} из {}", pos + 1, options.len())));
            if ui
                .add_enabled(pos + 1 < options.len(), egui::Button::new("→"))
                .clicked()
            {
                self.selected = options[pos + 1];
            }
            if let Some(t) = self.diff.changes[self.selected].after
                && ui.link("В редактор").clicked()
            {
                dest = Some(t);
            }
        });
        let c = &self.diff.changes[self.selected];
        if self
            .preview
            .as_ref()
            .is_none_or(|p| p.selected != self.selected || p.style != sheet_style())
        {
            self.preview = Some(Preview::load(
                ui.ctx(),
                self.selected,
                c,
                &self.project,
                current,
            ));
        }
        let preview = self.preview.as_ref().unwrap();
        // Keep both sheets aligned when an object moves or exists on only one side.
        let focus = preview
            .images
            .iter()
            .filter_map(|p| p.as_ref().ok()?.as_ref()?.bounds)
            .reduce(egui::Rect::union);
        ui.horizontal(|ui| {
            ui.add_enabled(
                focus.is_some(),
                egui::Checkbox::new(&mut self.close, "Крупнее"),
            );
            ui.add(
                egui::Label::new(bold(
                    format!("{}  ·  {}", c.kind.title(), snippet(&c.title)),
                    15.,
                ))
                .truncate(),
            );
        });
        let h = (ui.available_height() - 44.).clamp(78., 560.);
        ui.columns(2, |cols| {
            for (i, (ui, pic)) in cols.iter_mut().zip(&preview.images).enumerate() {
                let (main, title) = if i == 0 {
                    (palette().danger, "Предыдущая версия")
                } else {
                    (palette().ocean, "Текущий проект")
                };
                ui.label(bold(title, 13.).color(main));
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
                match pic {
                    Ok(Some(pic)) => pic.draw(ui, r, main, focus.filter(|_| self.close)),
                    Ok(None) => {
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            "В этой версии листа нет",
                            FontId::proportional(14.),
                            palette().muted,
                        );
                    }
                    Err(e) => {
                        ui.colored_label(palette().danger, e);
                    }
                }
            }
        });
        dest
    }
}

struct Preview {
    style: render::SheetStyle,
    selected: usize,
    images: [Result<Option<Picture>, String>; 2],
}
struct Picture {
    texture: TextureHandle,
    /// Relative to the full paper including frame and title block.
    bounds: Option<egui::Rect>,
    route: Vec<Pos2>,
}
impl Preview {
    fn load(
        ctx: &Context,
        selected: usize,
        c: &Change,
        previous: &Project,
        current: &Project,
    ) -> Self {
        let images =
            [(previous, c.before, c.after), (current, c.after, c.before)].map(|(p, own, other)| {
                let Some((page, selection)) =
                    scope(own).or_else(|| scope(other).map(|(page, _)| (page, None)))
                else {
                    return Ok(None);
                };
                if p.page(page).is_none() {
                    return Ok(None);
                }
                Picture::load(ctx, p, page, selection)
                    .map(Some)
                    .map_err(|e| e.to_string())
            });
        Self {
            selected,
            images,
            style: sheet_style(),
        }
    }
}
impl Picture {
    fn load(ctx: &Context, p: &Project, page: Id, selection: Option<Selection>) -> Result<Self> {
        let m = p.model(page).context("Нет листа")?;
        let d = &m.pages[&page];
        let (scene, geometry) = render::display_sheet(m, d, sheet_style())?;
        let limit = ctx.input(|i| i.max_texture_side.min(2200)) as u32;
        let pix = render::pixmap_bounded(&scene, 2.6, limit)?;
        let image = egui::ColorImage::from_rgba_premultiplied(
            [pix.width() as usize, pix.height() as usize],
            pix.data(),
        );
        let texture = ctx.load_texture("Сравнение версий", image, egui::TextureOptions::LINEAR);
        let area = d.area();
        let xy = |p: Point| {
            pos2(
                (p.x / area.w) as f32,
                ((p.y + model::TOP) / (area.h + model::TOP + model::BOTTOM)) as f32,
            )
        };
        let bounds = selection
            .and_then(|s| s.bounds_in(d, Some(&geometry)))
            .map(|r| egui::Rect::from_min_max(xy(r.min()), xy(r.max())));
        let mut route = vec![];
        if let Some(Selection::Arrow(id)) = selection
            && let Some(line) = geometry.iter().find(|line| line.id == id)
        {
            route = line.points.iter().copied().map(xy).collect();
        }
        Ok(Self {
            texture,
            bounds,
            route,
        })
    }
    fn draw(&self, ui: &Ui, r: egui::Rect, main: Color, focus: Option<egui::Rect>) {
        let p = ui.painter_at(r);
        p.rect(
            r,
            7.,
            palette().paper,
            Stroke::new(1.0_f32, palette().line),
            StrokeKind::Inside,
        );
        let mut uv = egui::Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        if let Some(b) = focus {
            let size = (b.size() * 1.3 + vec2(0.12, 0.15)).clamp(Vec2::splat(0.3), Vec2::splat(1.));
            uv = egui::Rect::from_min_size(
                (b.center() - size * 0.5).clamp(Pos2::ZERO, uv.max - size),
                size,
            );
        }
        let fit = r.shrink(8.).size() / (self.texture.size_vec2() * uv.size());
        let size = self.texture.size_vec2() * uv.size() * fit.x.min(fit.y);
        let view = egui::Rect::from_center_size(r.center(), size);
        p.image(self.texture.id(), view, uv, Color::WHITE);
        let value = |q: Pos2| view.min + (q - uv.min) * size / uv.size();
        if let Some(bounds) = self.bounds {
            let rect = egui::Rect::from_min_max(value(bounds.min), value(bounds.max)).expand(4.);
            p.rect(
                rect,
                5.,
                main.gamma_multiply(0.10),
                Stroke::new(2.0_f32, main),
                StrokeKind::Outside,
            );
        }
        if self.route.len() > 1 {
            let points = self.route.iter().copied().map(value).collect();
            p.with_clip_rect(view).add(egui::Shape::line(
                points,
                Stroke::new(3.0_f32, main.gamma_multiply(0.8)),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tamus::working::WorkingCopy;

    fn draw(ctx: &Context, app: &mut Editor, size: Vec2) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, size)),
            focused: true,
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| app.frame(ctx));
        assert!(!output.shapes.is_empty());
    }
    #[test]
    fn saving_twice_creates_a_local_revision_restore_is_undoable() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Заказ.rsf");
        WorkingCopy::save_as_rsf(&file, &Project::demo()).unwrap();
        let mut app = Editor::new(Preferences {
            dir: Some(dir.path().into()),
            ..Default::default()
        });
        let ctx = Context::default();
        theme::install(&ctx);
        app.request(Request::Open(file.clone()));
        let page = app.doc.page_id();
        app.edit_page("Перенести", |d| {
            d.blocks[0].name = "Согласовать".into();
            d.blocks[0].rect.x += 40.;
        });
        assert!(app.save(false));
        app.open_versions();
        assert_eq!(app.versions.versions.len(), 1);
        assert!(matches!(
            app.versions.active.as_ref().unwrap().source,
            Source::Local(0)
        ));
        assert!(
            !app.versions
                .active
                .as_ref()
                .unwrap()
                .diff
                .changes
                .is_empty()
        );
        draw(&ctx, &mut app, vec2(1440., 900.));
        app.versions.active.as_mut().unwrap().visual = true;
        draw(&ctx, &mut app, vec2(820., 560.));
        assert!(app.versions.active.as_ref().unwrap().preview.is_some());
        app.restore_version();
        assert_ne!(
            app.project().page(page).unwrap().blocks[0].name,
            "Согласовать"
        );
        assert!(app.doc.dirty());
        assert_eq!(
            Project::open(&file).unwrap().page(page).unwrap().blocks[0].name,
            "Согласовать"
        );
        app.history(false);
        assert!(!app.doc.dirty());
        assert_eq!(
            app.project().page(page).unwrap().blocks[0].name,
            "Согласовать"
        );
        app.history(true);
        assert!(app.save(false));
        assert_eq!(app.version_store().unwrap().entries().unwrap().len(), 2);
        app.prefs.keep_versions = false;
        app.edit_page("Статус", |d| d.status = 2);
        assert!(app.save(false));
        assert_eq!(app.version_store().unwrap().entries().unwrap().len(), 2);
        app.request(Request::Home);
        assert!(app.versions.active.is_none());
    }
    #[test]
    fn comparison_never_changes_the_destination_or_writes_to_other_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Исходный.rsf");
        let external = dir.path().join("Второй.rsf");
        WorkingCopy::save_as_rsf(&file, &Project::demo()).unwrap();
        WorkingCopy::save_as_rsf(&external, &Project::new("Склад", Notation::Dfd)).unwrap();
        let bytes = std::fs::read(&external).unwrap();
        let mut app = Editor::new(Preferences {
            dir: Some(dir.path().into()),
            ..Default::default()
        });
        app.request(Request::Open(file.clone()));
        assert!(app.compare_file(external.clone()));
        assert_eq!(app.view, View::Versions);
        assert_eq!(app.file.as_ref(), Some(&file));
        assert!(!app.doc.dirty());
        app.restore_version();
        assert!(app.doc.dirty() && app.save(false));
        assert_eq!(Project::open(&file).unwrap().models[0].name, "Склад");
        assert_eq!(std::fs::read(&external).unwrap(), bytes);
        let entries = app.version_store().unwrap().entries().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].open().unwrap().models[0].name, "Выполнить заказ");
    }
}
