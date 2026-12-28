//! Report hierarchy. Fold and search state belong to this window.
//! Only the final drop updates the project's sibling order.
use super::*;
use report::{
    Report,
    ReportDrop::{self, After, Before, Into},
};
use std::sync::Arc;
use trees::DropZone;

#[derive(Default)]
pub(super) struct ReportTree {
    revision: Option<u64>,
    entries: Arc<Vec<Report>>,
    folded: BTreeSet<Id>,
    icons: catalog::icons::CatalogIcons,
    pub(super) reveal: Option<Id>,
}
struct Drag {
    revision: u64,
    index: usize,
}

fn has_children(rows: &[Report], i: usize) -> bool {
    rows.get(i + 1).is_some_and(|r| r.depth > rows[i].depth)
}

fn matches_row(r: &Report, filter: &str) -> bool {
    let name = r.name.to_lowercase();
    filter.split_whitespace().all(|word| {
        if let Some(number) = word.strip_prefix('#')
            && let Ok(id) = number.parse::<Id>()
        {
            return r.id == id;
        }
        name.contains(word) || r.kind.to_lowercase().contains(word)
    })
}

impl ReportTree {
    fn sync(&mut self, p: &Project, revision: u64) -> Arc<Vec<Report>> {
        if self.revision != Some(revision) {
            self.revision = Some(revision);
            self.entries = Arc::new(p.db.reports());
            self.icons.refresh(&p.db, revision, p.db.report_group());
            let folders: BTreeSet<_> = self.entries.iter().map(|r| r.parent).collect();
            self.folded.retain(|id| folders.contains(id));
        }
        self.entries.clone()
    }
    fn reveal_selection(&mut self) -> Option<Id> {
        let id = self.reveal.take()?;
        let i = self.entries.iter().position(|r| r.id == id)?;
        let mut depth = self.entries[i].depth;
        for row in self.entries[..i].iter().rev() {
            if depth == 0 {
                break;
            }
            if row.depth < depth {
                self.folded.remove(&row.id);
                depth = row.depth;
            }
        }
        Some(id)
    }
    fn visible(&self, filter: &str) -> Vec<usize> {
        if filter.is_empty() {
            let mut closed = usize::MAX;
            return self
                .entries
                .iter()
                .enumerate()
                .filter_map(|(i, r)| {
                    if r.depth > closed {
                        return None;
                    }
                    closed = if self.folded.contains(&r.id) {
                        r.depth
                    } else {
                        usize::MAX
                    };
                    Some(i)
                })
                .collect();
        }
        // A single reverse pass keeps the path to every hit, even inside
        // collapsed branches. Resetting search restores the old folds.
        let mut rows = Vec::new();
        let mut ancestor = None;
        for (i, r) in self.entries.iter().enumerate().rev() {
            if ancestor == Some(r.depth) || matches_row(r, filter) {
                rows.push(i);
                ancestor = r.depth.checked_sub(1);
            }
        }
        rows.reverse();
        rows
    }
    fn collapse(&mut self) {
        self.folded = self
            .entries
            .iter()
            .filter_map(|r| (r.parent >= 0).then_some(r.parent))
            .collect();
        self.reveal = None;
    }
}

fn placement(rows: &[Report], src: usize, dst: usize, level: f32) -> Option<ReportDrop> {
    let from = rows.get(src)?;
    let target = rows.get(dst)?;
    if src == dst || (src < dst && rows[src + 1..=dst].iter().all(|e| e.depth > from.depth)) {
        return None;
    }
    let next_to = |a: usize, b: usize| {
        a < b
            && rows[a].parent == rows[b].parent
            && rows[a + 1..b].iter().all(|r| r.depth > rows[a].depth)
    };
    if level < 0.25 {
        (!next_to(src, dst)).then_some(Before(target.id))
    } else if level > 0.75 {
        (!next_to(dst, src)).then_some(After(target.id))
    } else {
        let last = from.parent == target.id
            && rows[src + 1..]
                .iter()
                .find(|r| r.depth <= from.depth)
                .is_none_or(|r| r.parent != target.id);
        (!last).then_some(Into(target.id))
    }
}

#[derive(Clone, Copy)]
enum Action {
    Open(Id),
    Create(Id),
    Script(Id),
    Rename(Id),
    Copy(Id),
    Icons(Id),
    Delete(Id),
    Move(Id, ReportDrop),
    Sort,
    Links,
}
fn menu(ui: &mut Ui, row: &Report, action: &mut Option<Action>) {
    let id = row.id;
    ui.set_max_width(265.);
    ui.add(egui::Label::new(subtle(format!("{}  ·  #{id}", row.name))).truncate());
    for (text, cmd) in [
        ("Открыть редактор", Action::Open(id)),
        ("Параметры…", Action::Rename(id)),
        ("Значки…", Action::Icons(id)),
        ("Создать копию…", Action::Copy(id)),
    ] {
        if ui.button(text).clicked() {
            *action = Some(cmd);
            ui.close();
        }
    }
    ui.separator();
    if ui.button("Добавить вложенный отчёт…").clicked() {
        *action = Some(Action::Create(id));
        ui.close();
    }
    if ui.button("Добавить вложенный JSSP…").clicked() {
        *action = Some(Action::Script(id));
        ui.close();
    }
    if row.parent >= 0 && ui.button("На верхний уровень").clicked() {
        *action = Some(Action::Move(id, Into(-1)));
        ui.close();
    }
    ui.separator();
    if ui.button("Удалить…").clicked() {
        *action = Some(Action::Delete(id));
        ui.close();
    }
}

impl Editor {
    pub(super) fn report_list(&mut self) -> Arc<Vec<Report>> {
        self.report
            .tree
            .sync(self.doc.project(), self.doc.revision())
    }
    pub(super) fn report_settings(&mut self, id: Id) {
        let db = &self.project().db;
        self.ask_report(ReportAction::Rename {
            id,
            name: db.label(id).to_owned(),
            parent: db.parent(id),
        });
    }
    pub(super) fn create_report(&mut self, parent: Id) {
        let q = self
            .doc
            .model()
            .map(|m| m.qualifier)
            .or_else(|| self.project().catalogs().first().map(|r| r.qualifier()))
            .unwrap_or(-1);
        self.ask_report(ReportAction::Create {
            name: String::new(),
            q,
            parent,
            template: None,
        });
    }
    pub(super) fn copy_report(&mut self, id: Id) {
        if matches!(self.project().db.report_type(id), "JSSP" | "DOC_BOOK") {
            self.open_jssp(Some(id), true);
        } else if let Some(t) = self.result(self.project().db.report_template(id)) {
            let db = &self.project().db;
            self.ask_report(ReportAction::Create {
                name: format!("{} · копия", db.label(id)),
                q: -1,
                parent: db.parent(id),
                template: Some(t),
            });
        }
    }

    fn report_action(&mut self, cmd: Action) {
        match cmd {
            Action::Rename(id) => self.report_settings(id),
            Action::Copy(id) => self.copy_report(id),
            Action::Delete(id) => self.ask_report(ReportAction::Delete(id)),
            Action::Create(id) => self.create_report(id),
            Action::Script(id) => self.new_nested_jssp(id),
            Action::Icons(id) => self.start_icons(self.project().db.report_group(), id),
            Action::Open(id) => {
                if matches!(self.project().db.report_type(id), "JSSP" | "DOC_BOOK") {
                    if self.report.id != id {
                        self.report.preview(id);
                    }
                    self.open_jssp(Some(id), false);
                } else {
                    self.report.select(id, Tab::Form);
                }
            }
            Action::Links => self.check_report_links(),
            Action::Sort => {
                if !self.project().db.reports_need_sort() {
                    self.notify("Отчёты уже упорядочены по имени");
                } else if self
                    .edit("Сортировка отчётов", Project::sort_reports)
                    .is_some()
                {
                    self.report.tree.reveal = Some(self.report.id);
                    self.notify("Отчёты упорядочены внутри каждой ветки");
                }
            }
            Action::Move(id, to) => {
                if self.result(self.project().db.report_move_changes_order(id, to)) == Some(true)
                    && self
                        .edit("Перемещение отчёта", |p| {
                            p.move_report(id, to)
                        })
                        .is_some()
                {
                    if self.report.id != id {
                        self.report.preview(id);
                    }
                    self.report.tree.reveal = Some(id);
                    self.notify("Отчёт перемещён");
                }
            }
        }
    }

    pub(in crate::desktop) fn report_tree_header(&mut self, ui: &mut Ui) {
        let list = self.report_list();
        if list.is_empty() {
            return;
        }
        let mut action = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            let filtering = !self.tree_filter.trim().is_empty();
            ui.add_enabled_ui(!filtering, |ui| {
                if tool(ui, Glyph::ExpandAll, "Развернуть все отчёты", false).clicked()
                {
                    self.report.tree.folded.clear();
                }
                if tool(ui, Glyph::CollapseAll, "Свернуть все отчёты", false).clicked()
                {
                    self.report.tree.collapse();
                }
            });
            ui.menu_button("Дерево", |ui| {
                if ui
                    .button("По имени")
                    .on_hover_text(
                        "Сортировать все ветки отчётов по имени. Порядок сохранится в проекте.",
                    )
                    .clicked()
                {
                    action = Some(Action::Sort);
                    ui.close();
                }
                if ui.button("Значки…").clicked() {
                    action = Some(Action::Icons(self.report.id));
                    ui.close();
                }
                if ui.button("Ссылки для Ramus…").clicked() {
                    action = Some(Action::Links);
                    ui.close();
                }
                if ui.button("Показать выбранный").clicked() {
                    self.tree_filter.clear();
                    self.report.tree.reveal = Some(self.report.id);
                    ui.close();
                }
            });
        });
        if let Some(cmd) = action {
            self.report_action(cmd);
        }
    }

    pub(in crate::desktop) fn report_sidebar(&mut self, ui: &mut Ui, filter: &str) {
        let rows = self.report_list();
        let scroll = self.report.tree.reveal_selection();
        let filter = filter.trim();
        let filtering = !filter.is_empty();
        let indices = self.report.tree.visible(filter);
        if indices.is_empty() {
            ui.label(subtle(if filtering {
                "Ничего не найдено"
            } else {
                "Список пока пуст"
            }));
            return;
        }
        let rev = self.doc.revision();
        let drag = egui::DragAndDrop::payload::<Drag>(ui.ctx())
            .filter(|d| !filtering && d.revision == rev && d.index < rows.len());
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let pal = palette();
        let mut action = None;
        let gap = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 0.;
        for i in indices {
            let row = &rows[i];
            let id = row.id;
            let (outer, hit) = ui.allocate_exact_size(
                vec2(ui.available_width(), 29. + gap),
                if filtering {
                    egui::Sense::click()
                } else {
                    egui::Sense::click_and_drag()
                },
            );
            if scroll == Some(id) && !ui.clip_rect().contains_rect(outer) {
                ui.scroll_to_rect(outer, Some(egui::Align::Center));
            }
            if !ui.is_rect_visible(outer) {
                continue;
            }
            if !filtering {
                hit.dnd_set_drag_payload(Drag {
                    revision: rev,
                    index: i,
                });
            }
            let active = id == self.report.id;
            let rect = outer.shrink2(vec2(0., gap * 0.5));
            let folder = has_children(&rows, i);
            let closed = !filtering && self.report.tree.folded.contains(&id);
            selectable_name(&hit, &row.name, active);
            let toggle = folder && !filtering && disclosure(&hit, !closed);
            if active || hit.hovered() || hit.dragged() {
                ui.painter().rect_filled(
                    rect,
                    5.,
                    if active || hit.dragged() {
                        pal.select
                    } else {
                        pal.base
                    },
                );
            }
            let mut cursor = rect.left_center() + vec2(10. + row.depth.min(6) as f32 * 13., 0.);
            let arrow = folder && !filtering && pointer.is_some_and(|p| p.x <= cursor.x + 10.);
            if folder && !filtering {
                trees::caret(ui, cursor, closed, arrow && hit.hovered());
            }
            cursor.x += 17.;
            let icon_rect = egui::Rect::from_center_size(cursor, Vec2::splat(16.));
            if let Some(texture) =
                self.report
                    .tree
                    .icons
                    .texture(ui.ctx(), &self.doc.project().db, id, closed)
            {
                ui.painter().image(
                    texture,
                    icon_rect,
                    egui::Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color::WHITE,
                );
            } else {
                glyph(
                    ui.painter(),
                    icon_rect,
                    if active || folder {
                        pal.accent
                    } else {
                        pal.muted
                    },
                    if folder { Glyph::Folder } else { Glyph::Report },
                );
            }
            label_at(
                ui,
                cursor + vec2(13., 0.),
                rect.right() - 5.,
                &row.name,
                13.5,
                active || folder,
                if active { pal.accent } else { pal.ink },
            );
            if let Some(d) = drag.as_ref()
                && hit.contains_pointer()
                && let Some(p) = pointer
            {
                let to = placement(&rows, d.index, i, (p.y - outer.top()) / outer.height());
                trees::hint(
                    ui,
                    rect,
                    to.map(|place| match place {
                        Into(_) => DropZone::Inside,
                        Before(_) => DropZone::Before,
                        After(_) => DropZone::After,
                    }),
                );
                if let Some(to) = to
                    && hit.dnd_release_payload::<Drag>().is_some()
                {
                    action = Some(Action::Move(rows[d.index].id, to));
                }
            }
            if toggle || hit.clicked() {
                if toggle || arrow && hit.clicked_by(egui::PointerButton::Primary) {
                    if closed {
                        self.report.tree.folded.remove(&id);
                    } else {
                        self.report.tree.folded.insert(id);
                    }
                } else if hit.double_clicked() {
                    action = Some(Action::Open(id));
                } else {
                    self.report.preview(id);
                }
            }
            hit.context_menu(|ui| menu(ui, row, &mut action));
            if drag.is_none() {
                let help = if arrow {
                    if closed {
                        "Развернуть".to_owned()
                    } else {
                        "Свернуть".to_owned()
                    }
                } else {
                    format!(
                        "{} · {} · #{}\nДвойной щелчок открывает редактор",
                        row.name, row.kind, id
                    )
                };
                hit.on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(help);
            }
        }
        if let Some(d) = drag {
            let (rect, hit) =
                ui.allocate_exact_size(vec2(ui.available_width(), 32.), egui::Sense::hover());
            ui.painter().rect_filled(rect, 5., pal.select);
            label_at(
                ui,
                rect.left_center() + vec2(10., 0.),
                rect.right() - 4.,
                "На верхний уровень",
                13.,
                true,
                pal.accent,
            );
            if hit.contains_pointer() {
                trees::hint(ui, rect, Some(DropZone::Inside));
                if hit.dnd_release_payload::<Drag>().is_some() {
                    action = Some(Action::Move(rows[d.index].id, Into(-1)));
                }
            }
            trees::scroll(ui, pointer);
        }
        ui.spacing_mut().item_spacing.y = gap;
        if let Some(cmd) = action {
            self.report_action(cmd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app() -> (Editor, [Id; 6]) {
        let mut p = Project::demo();
        let t = Template::default();
        let a = p.add_report(-1, "Январь", &t).unwrap();
        let b = p.add_report(a, "Материалы", &t).unwrap();
        let c = p
            .add_jssp(b, "План по цеху", "<p>Итог</p>", None, false)
            .unwrap();
        let d = p.add_report(a, "Акты", &t).unwrap();
        let e = p.add_report(-1, "Апрель", &t).unwrap();
        let f = p.add_report(e, "План по цеху", &t).unwrap();
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(p, true);
        app.switch(View::Reports);
        app.report_list();
        (app, [a, b, c, d, e, f])
    }
    #[test]
    fn search_keeps_only_paths_to_matches_then_recovers_folds_and_reveals_selected() {
        let (mut app, [a, b, c, _, e, _]) = app();
        let tree = &mut app.report.tree;
        tree.collapse();
        assert_eq!(tree.visible(""), [0, 4]);
        assert_eq!(tree.visible("цеху план"), [0, 1, 2, 4, 5]);
        assert_eq!(tree.visible("jssp"), [0, 1, 2]);
        assert_eq!(tree.visible(&format!("#{c}")), [0, 1, 2]);
        assert_eq!(tree.visible("план xml"), [4, 5]);
        assert!(tree.visible("транспорт").is_empty());
        assert_eq!(tree.visible(""), [0, 4]);
        app.report.preview(c);
        let tree = &mut app.report.tree;
        assert_eq!(tree.reveal_selection(), Some(c));
        assert_eq!(tree.visible(""), [0, 1, 2, 3, 4]);
        assert!(tree.folded.contains(&e));
        assert!(!tree.folded.contains(&a) && !tree.folded.contains(&b));
        assert!(!app.doc.dirty());
    }
    #[test]
    fn every_drop_indicator_matches_the_result_of_moving_that_branch() {
        let (mut app, _) = app();
        let rows = app.report_list();
        for (src, r) in rows.iter().enumerate() {
            for (dst, t) in rows.iter().enumerate() {
                for (y, cmd) in [(0.1, Before(t.id)), (0.5, Into(t.id)), (0.9, After(t.id))] {
                    let allowed = app
                        .project()
                        .db
                        .report_move_changes_order(r.id, cmd)
                        .unwrap_or(false);
                    assert_eq!(
                        placement(&rows, src, dst, y),
                        allowed.then_some(cmd),
                        "{src} to {dst} {y}"
                    );
                }
            }
        }
    }
    #[test]
    fn movement_follows_selection_but_only_real_edits_enter_history() {
        let (mut app, [a, b, c, d, e, _]) = app();
        app.report_action(Action::Move(b, Before(d)));
        assert!(!app.doc.dirty());
        app.report.tree.collapse();
        app.report_action(Action::Move(b, Into(e)));
        assert_eq!(app.report.id, b);
        let rows = app.report_list();
        assert_eq!(rows.last().unwrap().id, c);
        assert_eq!(app.report.tree.reveal_selection(), Some(b));
        assert!(app.report.tree.folded.contains(&a));
        assert!(!app.report.tree.folded.contains(&e));
        assert!(app.doc.undo());
        assert_eq!(app.report_list()[1].id, b);
        app.report_action(Action::Sort);
        assert_eq!(app.report_list()[0].id, e);
        let revision = app.doc.revision();
        app.report_action(Action::Sort);
        assert_eq!(app.doc.revision(), revision);
        assert!(app.doc.undo());
        assert!(!app.doc.dirty());
    }
    #[test]
    fn actions_open_the_correct_editors_and_nested_drafts_without_saving() {
        let (mut app, [a, _, c, _, _, _]) = app();
        app.report_action(Action::Open(a));
        assert_eq!(app.report.id, a);
        assert!(app.report.tab == Tab::Form);
        app.report_action(Action::Open(c));
        assert_eq!(app.report.id, c);
        assert!(matches!(app.dialog.take(), Some(Dialog::Script(_))));
        app.report_action(Action::Create(a));
        let Some(Dialog::Report(draft)) = app.dialog.take() else {
            panic!()
        };
        assert!(matches!(draft.action,ReportAction::Create{parent,..} if parent==a));
        app.report_action(Action::Icons(a));
        assert!(matches!(app.dialog.take(), Some(Dialog::CatalogIcons(_))));
        assert!(!app.doc.dirty());
    }
}
