//! Classifier icons live in the project. Textures and incomplete assignments
//! belong to the editor and are discarded on revision changes.
use super::*;
use egui::{TextureHandle, TextureId};
use std::collections::{BTreeMap, BTreeSet};
use tamus::{
    Database,
    catalog::icons::{Defaults, Kind, MAX_BYTES, thumbnail},
};
mod presets;
use presets::PRESETS;

#[derive(Default)]
pub(super) struct Textures(BTreeMap<Id, Option<TextureHandle>>);
fn upload(ctx: &Context, image: image::RgbaImage) -> TextureHandle {
    let source = egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    );
    ctx.load_texture("Значок", source, egui::TextureOptions::LINEAR)
}
impl Textures {
    pub(super) fn get(&mut self, ctx: &Context, db: &Database, id: Id) -> Option<TextureId> {
        self.0
            .entry(id)
            .or_insert_with(|| db.icon_image(id).ok().map(|pixels| upload(ctx, pixels)))
            .as_ref()
            .map(TextureHandle::id)
    }
}

#[derive(Default)]
pub(in crate::desktop) struct CatalogIcons {
    key: Option<(u64, Id)>,
    defaults: Defaults,
    parents: BTreeSet<Id>,
    textures: Textures,
}
impl CatalogIcons {
    pub(in crate::desktop) fn refresh(&mut self, db: &Database, revision: u64, q: Id) {
        if self.key == Some((revision, q)) {
            return;
        }
        self.key = Some((revision, q));
        self.textures = Textures::default();
        self.defaults = Defaults::default();
        self.parents.clear();
        if db.rows("icons").is_empty() {
            return;
        }
        self.defaults = db.icon_defaults(q);
        if self.defaults != Defaults::default() {
            let a = db.attr("HierarchicalAttribute");
            self.parents.extend(
                db.rows("hierarchicals")
                    .iter()
                    .filter(|r| r.live() && r.attr() == a)
                    .map(|r| r.id("PARENT_ELEMENT_ID"))
                    .filter(|&id| id >= 0),
            );
        }
    }

    pub(in crate::desktop) fn texture(
        &mut self,
        ctx: &Context,
        db: &Database,
        item: Id,
        closed: bool,
    ) -> Option<TextureId> {
        if db.rows("icons").is_empty() {
            return None;
        }
        let kind = if !self.parents.contains(&item) {
            Kind::Leaf
        } else if closed {
            Kind::Closed
        } else {
            Kind::Open
        };
        db.item_icon(item)
            .and_then(|id| self.textures.get(ctx, db, id))
            .or_else(|| {
                self.defaults
                    .get(kind)
                    .and_then(|id| self.textures.get(ctx, db, id))
            })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Choice {
    Reset,
    Existing(Id),
    Preset(usize),
    Imported,
}
impl Choice {
    fn for_current(id: Option<Id>) -> Self {
        id.map_or(Self::Reset, Self::Existing)
    }
}

struct RowOption {
    id: Id,
    name: String,
    lower: String,
    depth: usize,
}
impl RowOption {
    fn matches(&self, q: &str) -> bool {
        combine::exact_id(q).map_or_else(|| self.lower.contains(q), |id| self.id == id)
    }
}
struct Import {
    name: String,
    bytes: Vec<u8>,
}
impl Import {
    fn read(path: &Path) -> Result<Self> {
        use std::{fs::File, io::Read};
        let file = File::open(path)?;
        ensure!(file.metadata()?.is_file(), "Выберите файл PNG или JPEG");
        let mut bytes = Vec::new();
        file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
        thumbnail(&bytes)?;
        let name = path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("Мой значок")
            .chars()
            .filter(|c| !c.is_control() && *c != '\\')
            .take(128)
            .collect::<String>();
        Ok(Self { name, bytes })
    }
}
pub(in crate::desktop) struct Draft {
    reports: bool,
    revision: u64,
    q: Id,
    title: String,
    defaults: Defaults,
    overrides: BTreeMap<Id, Id>,
    kind: Option<Kind>,
    items: Vec<RowOption>,
    selected: BTreeSet<Id>,
    query: String,
    filter: String,
    existing: Vec<(String, Id)>,
    imported: Option<Import>,
    selection: Option<Choice>,
    textures: Textures,
    error: String,
}

impl Draft {
    fn new(db: &Database, revision: u64, q: Id, item: Id) -> Self {
        let reports = q >= 0 && q == db.report_group();
        let title = if reports {
            "Отчёты"
        } else {
            db.qualifier(q).map_or("", |r| r.get("QUALIFIER_NAME"))
        }
        .to_owned();
        let items: Vec<_> = db
            .item_tree(q)
            .into_iter()
            .map(|(id, depth)| {
                let name = format!("{}  ·  #{id}", db.label(id));
                RowOption {
                    id,
                    lower: name.to_lowercase(),
                    name,
                    depth,
                }
            })
            .collect();
        let selected = if items.iter().any(|r| r.id == item) {
            BTreeSet::from([item])
        } else {
            BTreeSet::new()
        };
        let kind = selected.is_empty().then_some(Kind::Leaf);
        let mut existing = db
            .icon_entries()
            .map(|row| (row.get("NAME").to_owned(), row.element()))
            .collect::<Vec<_>>();
        existing.sort_by_cached_key(|(name, _)| name.to_lowercase());
        Self {
            revision,
            q,
            reports,
            title,
            defaults: db.icon_defaults(q),
            overrides: db
                .rows("hierarchicals")
                .iter()
                .filter(|r| {
                    r.live() && r.id("ICON_ID") >= 0 && r.attr() == db.attr("HierarchicalAttribute")
                })
                .map(|r| (r.element(), r.id("ICON_ID")))
                .collect(),
            kind,
            items,
            selected,
            query: String::new(),
            filter: String::new(),
            existing,
            imported: None,
            selection: None,
            textures: Textures::default(),
            error: String::new(),
        }
    }

    fn current(&self) -> Option<Choice> {
        if let Some(kind) = self.kind {
            return Some(Choice::for_current(self.defaults.get(kind)));
        }
        let mut selected = self
            .selected
            .iter()
            .map(|id| self.overrides.get(id).copied());
        let id = selected.next()?;
        selected.all(|i| i == id).then(|| Choice::for_current(id))
    }
    fn can_apply(&self) -> bool {
        self.selection.is_some()
            && (self.kind.is_some() || !self.selected.is_empty())
            && self.current() != self.selection
    }
    fn apply(&self, p: &mut Project) -> Result<()> {
        ensure!(self.can_apply(), "Выберите значок и строки");
        let icon = match self.selection.context("Не выбран значок")? {
            Choice::Reset => None,
            Choice::Existing(id) => Some(id),
            Choice::Preset(i) => Some(p.add_icon(PRESETS[i].0, &presets::png(i)?)?),
            Choice::Imported => {
                let file = self.imported.as_ref().context("Выберите изображение")?;
                Some(p.add_icon(&file.name, &file.bytes)?)
            }
        };
        if let Some(kind) = self.kind {
            p.set_default_icon(self.q, kind, icon)
        } else {
            p.set_item_icons(
                self.q,
                &self.selected.iter().copied().collect::<Vec<_>>(),
                icon,
            )
        }
    }
}

impl Draft {
    fn heading(&self) -> &'static str {
        if self.reports {
            "Значки отчётов"
        } else {
            "Значки классификатора"
        }
    }
    fn targets(&mut self, ui: &mut Ui, height: f32) {
        ui.label(subtle("Где показывать"));
        ComboBox::from_id_salt("icon-target")
            .width(ui.available_width())
            .selected_text(target_name(self.kind, self.reports))
            .choices(ui, crate::desktop::theme::Glyph::Rows, |ui| {
                for kind in [None, Some(Kind::Leaf), Some(Kind::Closed), Some(Kind::Open)] {
                    if ui
                        .selectable_value(&mut self.kind, kind, target_name(kind, self.reports))
                        .changed()
                    {
                        self.error.clear();
                        self.selection = None;
                    }
                }
            });
        if self.kind.is_some() {
            ui.add_space(8.);
            ui.label(if self.reports {
                "Для всего дерева отчётов"
            } else {
                "Для всего классификатора"
            });
            ui.label(subtle(
                "Собственные значки сохранятся. Остальные строки получат выбранный значок.",
            ));
            ui.add_space(6.);
            ui.label(subtle(format!(
                "Чтобы изменить отдельные строки, выберите «{}».",
                target_name(None, self.reports)
            )));
            return;
        }
        let changed = ui
            .add(
                TextEdit::singleline(&mut self.query)
                    .hint_text(if self.reports {
                        "Найти отчёт или #номер"
                    } else {
                        "Найти запись или #номер"
                    })
                    .desired_width(f32::INFINITY),
            )
            .changed();
        let needle = self.query.trim().to_lowercase();
        let visible = self
            .items
            .iter()
            .filter(|r| r.matches(&needle))
            .collect::<Vec<_>>();
        ui.horizontal_wrapped(|ui| {
            if ui.button("Все найденные").clicked() {
                self.selected.extend(visible.iter().map(|r| r.id));
            }
            if ui.button("Снять все").clicked() {
                self.selected.clear()
            }
        });
        ui.label(subtle(format!(
            "Выбрано {} из {}",
            self.selected.len(),
            self.items.len()
        )));
        let mut scroll = ScrollArea::vertical()
            .id_salt("icon-rows")
            .auto_shrink([false, false])
            .max_height((height - 102.).max(60.));
        if changed {
            scroll = scroll.vertical_scroll_offset(0.)
        }
        if visible.is_empty() {
            ui.label(subtle("Нет совпадений"));
        }
        scroll.show_rows(ui, 25., visible.len(), |ui, range| {
            for n in range {
                let r = visible[n];
                ui.horizontal(|ui| {
                    ui.add_space(r.depth.min(5) as f32 * 11.);
                    let mut checked = self.selected.contains(&r.id);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    ui.spacing_mut().interact_size.y = 25.;
                    if ui
                        .checkbox(&mut checked, &r.name)
                        .on_hover_text(&r.name)
                        .changed()
                    {
                        if checked {
                            self.selected.insert(r.id);
                        } else {
                            self.selected.remove(&r.id);
                        }
                    }
                });
            }
        });
    }

    fn import(&mut self, path: &Path) {
        match Import::read(path) {
            Ok(image) => {
                self.textures.0.remove(&-1);
                self.imported = Some(image);
                self.selection = Some(Choice::Imported);
                self.filter.clear();
                self.error.clear();
            }
            Err(e) => self.error = format!("{e:#}"),
        }
    }

    fn options(&self) -> Vec<(String, Choice)> {
        let needle = self.filter.trim().to_lowercase();
        let mut list = Vec::new();
        if let Some(im) = &self.imported {
            list.push((im.name.clone(), Choice::Imported))
        }
        list.extend(
            self.existing
                .iter()
                .map(|(name, id)| (name.clone(), Choice::Existing(*id))),
        );
        list.extend(
            PRESETS
                .iter()
                .enumerate()
                .map(|(i, (name, ..))| (name.to_string(), Choice::Preset(i))),
        );
        if !needle.is_empty() {
            list.retain(|(label, _)| label.to_lowercase().contains(&needle))
        }
        list
    }
    fn texture(&mut self, ctx: &Context, db: &Database, choice: Choice) -> Option<TextureId> {
        let key = match choice {
            Choice::Reset => return None,
            Choice::Existing(id) => return self.textures.get(ctx, db, id),
            Choice::Preset(i) => -(i as Id) - 2,
            Choice::Imported => -1,
        };
        self.textures
            .0
            .entry(key)
            .or_insert_with(|| {
                let picture = match choice {
                    Choice::Preset(i) => thumbnail(&presets::png(i).ok()?).ok()?,
                    Choice::Imported => thumbnail(&self.imported.as_ref()?.bytes).ok()?,
                    _ => return None,
                };
                Some(upload(ctx, picture))
            })
            .as_ref()
            .map(TextureHandle::id)
    }
    fn picker(&mut self, ui: &mut Ui, db: &Database, height: f32) {
        let selected = self.selection.or_else(|| self.current());
        ui.label(subtle("Значок"));
        let mut top = false;
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(selected == Some(Choice::Reset), "По умолчанию")
                .on_hover_text("Снять собственный значок")
                .clicked()
            {
                self.selection = Some(Choice::Reset);
                self.error.clear();
            }
            if ui
                .button("Загрузить…")
                .on_hover_text("PNG или JPEG до 2 МБ, не больше 1024 × 1024")
                .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Значок", &["png", "jpg", "jpeg"])
                    .pick_file()
            {
                self.import(&path);
                top = true;
            }
        });
        top |= ui
            .add(
                TextEdit::singleline(&mut self.filter)
                    .hint_text("Найти значок")
                    .desired_width(f32::INFINITY),
            )
            .changed();
        let icons = self.options();
        let mut scroll = ScrollArea::vertical()
            .id_salt("icon-grid")
            .auto_shrink([false, false])
            .max_height((height - 38.).max(76.));
        if top {
            scroll = scroll.vertical_scroll_offset(0.)
        }
        if icons.is_empty() {
            ui.label(subtle("Нет совпадений"));
        }
        let cols = if ui.available_width() >= 265. { 2 } else { 1 };
        let mut lines = Vec::new();
        for group in icons.chunk_by(|a, b| category(a.1) == category(b.1)) {
            lines.push(Err(category(group[0].1)));
            lines.extend(group.chunks(cols).map(Ok));
        }
        scroll.show_rows(ui, 30., lines.len(), |ui, range| {
            for i in range {
                let row = match lines[i] {
                    Err(title) => {
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 30.),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.label(subtle(title));
                                let space = ui.available_rect_before_wrap();
                                ui.painter().line_segment(
                                    [space.left_center(), space.right_center()],
                                    Stroke::new(1_f32, palette().line),
                                );
                            },
                        );
                        continue;
                    }
                    Ok(row) => row,
                };
                ui.horizontal(|ui| {
                    let gap = ui.spacing().item_spacing.x;
                    let width =
                        (ui.available_width() - 12. - (cols - 1) as f32 * gap) / cols as f32;
                    for (name, choice) in row {
                        let pic = self.texture(ui.ctx(), db, *choice);
                        let button = if let Some(id) = pic {
                            egui::Button::image_and_text((id, vec2(16., 16.)), name)
                        } else {
                            egui::Button::new("Недоступен")
                        };
                        let tip = match choice {
                            Choice::Existing(id) => format!("{name} · из проекта · #{id}"),
                            Choice::Imported => format!("{name} · из файла"),
                            _ => format!("{name} · встроенный"),
                        };
                        let response = ui
                            .add_enabled_ui(pic.is_some(), |ui| {
                                ui.add_sized(
                                    vec2(width, 30.),
                                    button.selected(selected == Some(*choice)).truncate(),
                                )
                            })
                            .inner;
                        if response.on_hover_text(tip).clicked() {
                            self.selection = Some(*choice);
                            self.error.clear();
                        }
                    }
                });
            }
        });
    }
}
fn category(choice: Choice) -> &'static str {
    match choice {
        Choice::Existing(_) => "В проекте",
        Choice::Preset(_) => "Встроенные",
        Choice::Imported => "Из файла",
        Choice::Reset => "По умолчанию",
    }
}
fn target_name(kind: Option<Kind>, reports: bool) -> &'static str {
    match kind {
        None if reports => "Отмеченные отчёты",
        Some(Kind::Leaf) if reports => "Отчёты без потомков",
        None => "Отмеченные записи",
        Some(Kind::Leaf) => "Записи без потомков",
        Some(Kind::Closed) => "Свёрнутые ветки",
        Some(Kind::Open) => "Раскрытые ветки",
    }
}

impl Editor {
    pub(in crate::desktop) fn start_icons(&mut self, q: Id, item: Id) {
        let draft = Draft::new(&self.project().db, self.doc.revision(), q, item);
        self.dialog = Some(Dialog::CatalogIcons(Box::new(draft)));
    }
    fn finish_icons(&mut self, f: &mut Draft) -> bool {
        if self.doc.revision() != f.revision {
            f.error = "Проект изменился. Откройте окно заново.".into();
            return false;
        }
        match self.doc.edit(f.heading(), |p| f.apply(p)) {
            Ok(()) => {
                if !f.reports && f.kind.is_none() && !f.selected.contains(&self.catalog.item) {
                    self.catalog.item = f.selected.first().copied().unwrap_or(-1);
                    self.catalog.reveal_item = true;
                }
                self.notify("Значки обновлены");
                true
            }
            Err(e) => {
                f.error = format!("{e:#}");
                false
            }
        }
    }
    pub(in crate::desktop) fn icons_dialog(&mut self, ui: &mut Ui, f: &mut Draft) -> bool {
        let size = ui.ctx().screen_rect().size();
        let height = (size.y - 245. - if f.error.is_empty() { 0. } else { 60. }).clamp(170., 354.);
        ui.set_width((size.x - 88.).clamp(468., 700.));
        ui.heading(f.heading());
        ui.add(egui::Label::new(subtle(&f.title)).truncate());
        ui.separator();
        ui.columns(2, |cols| {
            f.targets(&mut cols[0], height);
            f.picker(&mut cols[1], &self.doc.project().db, height);
        });
        if !f.error.is_empty() {
            ScrollArea::vertical()
                .id_salt("icon-error")
                .max_height(52.)
                .show(ui, |ui| {
                    ui.colored_label(palette().danger, &f.error);
                });
        }
        ui.separator();
        let mut keep = true;
        ui.horizontal(|ui| {
            if ui
                .add_enabled_ui(f.can_apply(), |ui| primary(ui, "Применить"))
                .inner
                .clicked()
            {
                keep = !self.finish_icons(f)
            }
            if ui.button("Отмена").clicked() {
                keep = false
            }
        });
        keep
    }
    #[cfg(feature = "screenshot")]
    pub(in crate::desktop) fn test_icons(&mut self, step: &str) {
        self.switch(View::Catalog);
        let q = self.catalog.q;
        let item = self.project().db.item_tree(q).get(1).map_or(-1, |r| r.0);
        self.catalog.item = item;
        self.start_icons(q, if step == "icons" { item } else { -1 });
    }
}

#[cfg(test)]
mod tests;
