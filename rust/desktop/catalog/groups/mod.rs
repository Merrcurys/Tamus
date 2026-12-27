//! Persistent classifier groups and per-window disclosure state. A drop in
//! the middle nests a branch. A drop near an edge only changes its position.
use super::*;
use CatalogDrop::*;
use std::collections::BTreeSet;
use std::sync::Arc;
use tamus::catalog::{CatalogDrop, CatalogEntry};
mod dialog;
mod sidebar;
#[cfg(test)]
mod tests;
pub(in crate::desktop) use dialog::Draft;

#[derive(Default)]
pub(super) struct Groups {
    revision: Option<u64>,
    entries: Arc<Vec<CatalogEntry>>,
    folded: BTreeSet<Id>,
    selected: Option<Id>,
    textures: icons::Textures,
}
impl Groups {
    pub(super) fn unfold(&mut self, q: Id) {
        self.folded.remove(&q);
    }
    pub(super) fn reveal(&mut self, q: Id) {
        let Some(mut i) = self.entries.iter().position(|e| e.qualifier == q) else {
            return;
        };
        while self.entries[i].parent >= 0 {
            let parent = self.entries[i].parent;
            self.folded.remove(&parent);
            let Some(at) = self.entries[..i]
                .iter()
                .rposition(|e| e.qualifier == parent)
            else {
                break;
            };
            i = at;
        }
    }
    fn sync(&mut self, p: &Project, revision: u64, selected: Id) -> Arc<Vec<CatalogEntry>> {
        let changed = self.revision != Some(revision);
        if changed {
            self.entries = Arc::new(p.catalog_tree());
            self.revision = Some(revision);
            self.textures = Default::default();
            self.folded.retain(|q| {
                self.entries
                    .iter()
                    .any(|e| e.qualifier == *q && e.children > 0)
            });
        }
        if changed || self.selected != Some(selected) {
            self.reveal(selected);
            self.selected = Some(selected);
        }
        self.entries.clone()
    }
    fn visible(&self, filter: &str) -> Vec<usize> {
        if !filter.is_empty() {
            // Include the path so similarly named matches are unambiguous.
            let mut shown = Vec::new();
            let mut path = Vec::new();
            for (i, e) in self.entries.iter().enumerate() {
                path.truncate(e.depth);
                path.push(i);
                if e.name.to_lowercase().contains(filter) {
                    let last = shown.last().copied();
                    shown.extend(path.iter().copied().filter(|n| last.is_none_or(|m| *n > m)));
                }
            }
            return shown;
        }
        let mut hidden = usize::MAX;
        let mut shown = Vec::new();
        for (i, e) in self.entries.iter().enumerate() {
            if e.depth <= hidden {
                hidden = if self.folded.contains(&e.qualifier) {
                    e.depth
                } else {
                    usize::MAX
                };
                shown.push(i);
            }
        }
        shown
    }
    fn toggle(&mut self, id: Id) {
        if !self.folded.remove(&id) {
            self.folded.insert(id);
        }
    }
}

fn branch_end(entries: &[CatalogEntry], index: usize) -> usize {
    let start = &entries[index];
    index
        + 1
        + entries[index + 1..]
            .iter()
            .take_while(|r| r.depth > start.depth)
            .count()
}
fn label(e: &CatalogEntry) -> String {
    if e.children > 0 {
        format!("Вложено · {}", e.children)
    } else {
        format!("Записей · {}", e.records)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    NewGroup(Id),
    Child(Id),
    Parent(Id),
    Move(Id, CatalogDrop),
    Sort,
    Fold(bool),
    Rename(Id),
    Free(Id),
    Transform(Id),
}

impl Editor {
    pub(super) fn catalog_entries(&mut self) -> Arc<Vec<CatalogEntry>> {
        self.catalog
            .groups
            .sync(self.doc.project(), self.doc.revision(), self.catalog.q)
    }
    fn folder_action(&mut self, action: Command) {
        match action {
            Command::Free(q) => self.open_catalog_removal(q),
            Command::Transform(q) => self.open_catalog_transform(q),
            Command::Rename(q) => {
                let Some(row) = self.project().db.qualifier(q) else {
                    return;
                };
                self.dialog = Some(Dialog::Data(Form::Catalog {
                    q: Some(q),
                    name: row.get("QUALIFIER_NAME").to_owned(),
                }));
            }
            Command::Sort => {
                if self
                    .edit("Сортировка классификаторов", Project::sort_catalogs)
                    .is_some()
                {
                    self.notify("Классификаторы отсортированы на каждом уровне");
                }
            }
            Command::Fold(fold) => {
                self.tree_filter.clear();
                let entries = self.catalog_entries();
                self.catalog.groups.folded.clear();
                if fold {
                    self.catalog.groups.folded.extend(
                        entries
                            .iter()
                            .filter(|r| r.children > 0)
                            .map(|r| r.qualifier),
                    );
                    if let Some(top) = entries
                        .iter()
                        .take_while(|e| e.qualifier != self.catalog.q)
                        .filter(|e| e.depth == 0)
                        .last()
                        && entries
                            .iter()
                            .any(|e| e.qualifier == self.catalog.q && e.depth > 0)
                    {
                        self.select_data_source(top.qualifier);
                    }
                }
            }
            Command::Move(q, place) => {
                if self
                    .edit("Перемещение классификатора", |p| {
                        p.move_catalog(q, place)
                    })
                    .is_some()
                {
                    self.tree_filter.clear();
                    if self.catalog.q != q {
                        self.select_data_source(q);
                    }
                    self.catalog_entries();
                    self.notify("Положение классификатора изменено");
                }
            }
            Command::NewGroup(q) | Command::Child(q) | Command::Parent(q) => {
                let entries = self.catalog_entries();
                if let Some(f) = Draft::new(self.doc.revision(), entries, q, action) {
                    self.dialog = Some(Dialog::CatalogGroup(Box::new(f)));
                }
            }
        }
    }

    pub(super) fn group_menu(&mut self, ui: &mut Ui) {
        let entries = self.catalog_entries();
        if entries.is_empty() {
            return;
        }
        let mut action = None;
        ui.menu_button("Группы", |ui| {
            if entries.iter().any(|e| e.qualifier == self.catalog.q)
                && ui.button("Поля списка классификаторов…").clicked()
            {
                self.open_catalog_options(true);
                ui.close();
            }
            if let Some(at) = entries.iter().position(|e| e.qualifier == self.catalog.q) {
                actions(ui, &entries, at, &mut action);
                ui.separator();
            }
            for (text, cmd) in [
                ("Свернуть все группы", Command::Fold(true)),
                ("Развернуть все группы", Command::Fold(false)),
                ("По алфавиту на каждом уровне", Command::Sort),
            ] {
                if ui.button(text).clicked() {
                    action = Some(cmd);
                    ui.close();
                }
            }
        });
        if let Some(action) = action {
            self.folder_action(action)
        }
    }

    pub(super) fn group_page(&mut self, ui: &mut Ui, q: Id) -> bool {
        let entries = self.catalog_entries();
        let Some(group) = entries.iter().find(|r| r.qualifier == q && r.children > 0) else {
            return false;
        };
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(bold(&group.name, 17.));
            if group.records == 0 {
                if ui.button("+  В группу").clicked() {
                    self.folder_action(Command::Child(q));
                }
                if ui.button("Собрать в одну таблицу…").clicked() {
                    self.folder_action(Command::Transform(q));
                }
            }
        });
        ui.label(subtle("Выберите вложенный классификатор. Для изменения порядка перетащите его в дереве слева."));
        let mut chosen = None;
        let h = if group.records == 0 {
            ui.available_height()
        } else {
            128.
        };
        ScrollArea::vertical()
            .id_salt(("catalog-group", q))
            .max_height(h)
            .show(ui, |ui| {
                for e in entries.iter().filter(|r| r.parent == q) {
                    let (r, hit) = ui
                        .allocate_exact_size(vec2(ui.available_width(), 40.), egui::Sense::click());
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let pal = palette();
                    ui.painter().rect_filled(
                        r,
                        5.,
                        if hit.hovered() { pal.select } else { pal.paper },
                    );
                    glyph(
                        ui.painter(),
                        egui::Rect::from_center_size(
                            r.left_center() + vec2(20., 0.),
                            Vec2::splat(21.),
                        ),
                        pal.accent,
                        if e.children > 0 {
                            Glyph::Folder
                        } else {
                            Glyph::Rows
                        },
                    );
                    label_at(
                        ui,
                        r.left_center() + vec2(40., 0.),
                        r.right() - 144.,
                        &e.name,
                        14.,
                        false,
                        pal.ink,
                    );
                    label_at(
                        ui,
                        r.right_center() - vec2(138., 0.),
                        r.right() - 8.,
                        &label(e),
                        13.,
                        false,
                        pal.muted,
                    );
                    if hit
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(&e.name)
                        .clicked()
                    {
                        chosen = Some(e.qualifier);
                    }
                }
            });
        if let Some(next) = chosen {
            self.select_data_source(next);
            return true;
        }
        group.records == 0
    }
}
fn actions(ui: &mut Ui, entries: &[CatalogEntry], at: usize, action: &mut Option<Command>) {
    let row = &entries[at];
    let q = row.qualifier;
    let mut entry = |cmd: Command, label: &str| {
        if ui.button(label).clicked() {
            *action = Some(cmd);
            ui.close();
        }
    };
    entry(Command::NewGroup(q), "Поместить в новую группу…");
    if row.records == 0 {
        entry(Command::Child(q), "Добавить вложенный классификатор…");
    }
    entry(Command::Parent(q), "Переместить в группу…");
    if row.parent >= 0 {
        entry(Command::Move(q, After(row.parent)), "На уровень выше");
    }
    if let Some(prev) = entries[..at].iter().rfind(|r| r.parent == row.parent) {
        entry(Command::Move(q, Before(prev.qualifier)), "Выше в списке");
    }
    if let Some(next) = entries[at + 1..].iter().find(|r| r.parent == row.parent) {
        entry(Command::Move(q, After(next.qualifier)), "Ниже в списке");
    }
    entry(Command::Free(q), "Свободные классификаторы…");
    if row.children > 0 {
        entry(Command::Transform(q), "Собрать в одну таблицу…");
    } else if row.records > 0 {
        entry(Command::Transform(q), "Разделить на классификаторы…");
    }
}
