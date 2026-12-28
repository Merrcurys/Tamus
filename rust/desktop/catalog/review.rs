//! Optional local filters and an impact summary for a single deletion.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use tamus::catalog::{CatalogUsage, ItemUsage};

type Items = Arc<Vec<(Id, usize)>>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Unlinked,
    Duplicates,
}
impl Filter {
    fn title(self) -> &'static str {
        match self {
            Self::All => "Все записи",
            Self::Unlinked => "Без связей",
            Self::Duplicates => "Повторы названий",
        }
    }
}
#[derive(Default)]
pub(super) struct Review {
    mode: Filter,
    cache: Option<(u64, Id, Filter)>,
    matches: BTreeSet<Id>,
    unread: usize,
    visible: Option<(Items, Items)>,
}
impl Review {
    pub(super) fn enabled(&self) -> bool {
        self.mode != Filter::All
    }
    pub(super) fn accepts(&self, id: Id) -> bool {
        !self.enabled() || self.matches.contains(&id)
    }
    pub(super) fn update(&mut self, project: &Project, revision: u64, q: Id) {
        let key = (revision, q, self.mode);
        if !self.enabled() || self.cache == Some(key) {
            return;
        }
        self.cache = Some(key);
        self.matches.clear();
        self.visible = None;
        self.unread = 0;
        match self.mode {
            Filter::All => (),
            Filter::Unlinked => {
                let usage = CatalogUsage::new(project);
                self.unread = usage.unread;
                self.matches.extend(
                    project
                        .db
                        .items(q)
                        .into_iter()
                        .map(|r| r.element())
                        .filter(|id| usage.get(*id).unlinked()),
                );
            }
            Filter::Duplicates => {
                let mut first = BTreeMap::new();
                for r in project.db.items(q) {
                    let name = r
                        .get("ELEMENT_NAME")
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .to_lowercase();
                    if !name.is_empty()
                        && let Some(previous) = first.insert(name, r.element())
                    {
                        self.matches.extend([previous, r.element()]);
                    }
                }
            }
        }
    }
    pub(super) fn visible(&mut self, all: Items) -> Items {
        if let Some((source, shown)) = &self.visible
            && Arc::ptr_eq(source, &all)
        {
            return shown.clone();
        }
        let rows: Items = Arc::new(
            all.iter()
                .filter(|(id, _)| self.matches.contains(id))
                .copied()
                .collect(),
        );
        self.visible = Some((all, rows.clone()));
        rows
    }
}
impl CatalogUi {
    pub(super) fn review_menu(&mut self, ui: &mut Ui) -> bool {
        let mut pick = false;
        let mode = self.review.mode;
        let label = if self.review.enabled() {
            mode.title()
        } else {
            "Проверка"
        };
        ui.menu_button(label, |ui| {
            ui.label(subtle("Какие строки показать"));
            for f in [Filter::All, Filter::Duplicates, Filter::Unlinked] {
                if ui.selectable_label(f == mode, f.title()).clicked() {
                    self.review.mode = f;
                    self.reveal_item = true;
                    ui.close();
                }
            }
            ui.separator();
            if ui
                .button("Выделить без связей…")
                .on_hover_text("Выбрать несвязанные строки среди видимых записей")
                .clicked()
            {
                pick = true;
                ui.close();
            }
        })
        .response
        .on_hover_text("Найти одинаковые названия и записи без явных связей");
        pick
    }
    pub(super) fn review_header(&mut self, ui: &mut Ui) {
        if !self.review.enabled() {
            return;
        }
        let text = match self.review.mode {
            Filter::Duplicates => "Названия совпадают без учёта регистра и лишних пробелов.",
            Filter::Unlinked => {
                "Нет явных связей, вложенных строк и файлов. Проверьте содержимое перед удалением."
            }
            Filter::All => return,
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(subtle(text));
            if self.review.unread > 0 {
                let info = format!("Не проверено формул и графиков · {}", self.review.unread);
                ui.label(RichText::new(info).color(palette().danger));
            }
            if ui.link("Показать все").clicked() {
                self.review = Review::default();
                self.filter.clear();
                self.reveal_item = true;
            }
        });
    }
}
pub(in crate::desktop) struct Removal {
    pub(super) id: Id,
    pub(super) table: Option<(Id, Id)>,
    counts: ItemUsage,
    unread: usize,
    blocked: Option<String>,
}
impl Editor {
    pub(super) fn request_removal(&mut self, id: Id, table: Option<(Id, Id)>) {
        let p = self.project();
        let usage = CatalogUsage::new(p);
        let check = match table {
            None => p.check_item_removal(id),
            Some((parent, attr)) => p.check_table_row_removal(parent, attr, id),
        };
        let removal = Removal {
            id,
            table,
            counts: usage.get(id),
            unread: usage.unread,
            blocked: check.err().map(|e| e.to_string()),
        };
        self.dialog = Some(Dialog::Data(Form::Remove(Box::new(removal))));
    }
    pub(super) fn removal_form(&self, ui: &mut Ui, action: &Removal) -> bool {
        let db = &self.project().db;
        let title = if action.table.is_some() {
            "Удалить строку?"
        } else {
            "Удалить элемент?"
        };
        ui.heading(title);
        let name = db.label(action.id);
        ui.label(bold(
            format!(
                "{}  ·  #{}",
                if name.is_empty() {
                    "Строка таблицы"
                } else {
                    name
                },
                action.id
            ),
            15.,
        ));
        if !action.counts.unlinked() {
            ui.separator();
            ui.label(subtle("Что связано с записью"));
            egui::Grid::new("deletion-counts")
                .num_columns(2)
                .spacing(vec2(32., 6.))
                .show(ui, |ui| {
                    for (title, count) in action.counts.counts().into_iter().filter(|c| c.1 > 0) {
                        ui.label(title);
                        ui.label(bold(count.to_string(), 14.));
                        ui.end_row();
                    }
                });
        }
        if action.unread > 0 {
            ui.label(
                RichText::new(format!(
                    "Не проверено формул и графиков · {}",
                    action.unread
                ))
                .color(palette().danger),
            );
        }
        if let Some(error) = &action.blocked {
            ui.label(RichText::new(error).color(palette().danger));
            return false;
        }
        ui.label("Запись, её данные и связи будут удалены. Блоки и стрелки останутся на диаграммах. Действие можно отменить.");
        true
    }
}

/// Navigation stores only the controls, never cached match sets or values.
#[derive(Clone, Debug)]
pub(in crate::desktop) struct TableFilter {
    text: String,
    review: Filter,
}
impl CatalogUi {
    pub(in crate::desktop) fn table_filter(&self) -> TableFilter {
        TableFilter {
            text: self.filter.clone(),
            review: self.review.mode,
        }
    }
    pub(in crate::desktop) fn restore_filter(&mut self, filter: TableFilter) {
        self.filter = filter.text;
        self.review = Review {
            mode: filter.review,
            ..Default::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tamus::editing::Session;

    #[test]
    fn inspect_without_touching_a_hidden_selection_and_follow_revision_and_undo() {
        let mut p = Project::demo();
        let q = p.add_catalog("Роли").unwrap();
        let root = p.add_item(q, -1, "Управление").unwrap();
        let a = p.add_item(q, root, "Плановый отдел").unwrap();
        let b = p.add_item(q, -1, "  ПЛАНОВЫЙ   отдел ").unwrap();
        let department = p.add_item(q, -1, "Служба").unwrap();
        let page = p.models[0].root;
        p.page_mut(page).unwrap().blocks[0].owner = department;
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(p, true);
        app.switch(View::Catalog);
        app.select_data_source(q);
        app.catalog.item = department;
        let rows = |app: &mut Editor| {
            let p = app.doc.project();
            let rev = app.doc.revision();
            app.catalog.review.update(p, rev, q);
            app.catalog.filtered(&p.db, rev, q, &p.db.columns(q))
        };
        app.catalog.review.mode = Filter::Duplicates;
        let first = rows(&mut app);
        assert_eq!(&*first, &[(a, 1), (b, 0)]);
        assert!(Arc::ptr_eq(&first, &rows(&mut app)));
        assert_eq!(app.catalog.active_item(&app.project().db), -1);
        app.catalog.filter = "план".into();
        assert_eq!(rows(&mut app).len(), 2);
        app.catalog.filter.clear();
        app.catalog.review.mode = Filter::Unlinked;
        assert_eq!(*rows(&mut app), [(a, 1), (b, 0)]);
        app.request_removal(root, None);
        assert!(
            matches!(app.dialog.take(),Some(Dialog::Data(Form::Remove(action))) if action.blocked.is_some() && action.counts.children==1)
        );
        assert!(!app.doc.dirty() && app.doc.can_undo().is_none());
        app.request_removal(a, None);
        let Some(Dialog::Data(form @ Form::Remove(_))) = app.dialog.take() else {
            panic!("no deletion dialog")
        };
        app.apply_data(&form);
        assert_eq!(*rows(&mut app), [(root, 0), (b, 0)]);
        app.catalog.review.mode = Filter::Duplicates;
        assert!(rows(&mut app).is_empty());
        app.doc.undo();
        assert_eq!(*rows(&mut app), [(a, 1), (b, 0)]);
        app.catalog.review.mode = Filter::All;
        assert_eq!(app.catalog.active_item(&app.project().db), department);
        assert_eq!(rows(&mut app).len(), 4);
    }
}
