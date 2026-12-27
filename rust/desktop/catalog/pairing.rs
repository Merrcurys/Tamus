//! Two classifiers side by side, with the fixed endpoint on either side.
//! Keep visual (row, column) order even when editing from a column.
//! commit_matrix maps the final edit back to the physical order.
use super::*;
use egui::{Align, Layout};
use tamus::Database;

pub(super) struct View<'a> {
    pub db: &'a Database,
    pub projection: &'a table::Projection,
    pub names: [&'a str; 2],
    pub tag: &'a str,
}
impl View<'_> {
    fn items(&self, side: usize) -> &[(Id, usize)] {
        if side == 0 {
            &self.projection.rows
        } else {
            &self.projection.columns
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Anchor {
    side: usize,
    id: Id,
}
impl Anchor {
    fn pair(self, other: Id) -> (Id, Id) {
        if self.side == 0 {
            (self.id, other)
        } else {
            (other, self.id)
        }
    }
    fn value<'a>(self, view: &'a View<'_>, other: Id) -> Option<&'a str> {
        let (x, y) = self.pair(other);
        view.projection.value(x, y)
    }
}

pub(super) struct Change {
    pub pairs: Vec<(Id, Id)>,
    pub kind: Option<String>,
}

#[derive(Default)]
pub(super) struct Panel {
    attribute: Option<Id>,
    revision: Option<u64>,
    focus: Option<Anchor>,
    panes: [Pane; 2],
}
#[derive(Default)]
struct Pane {
    query: String,
    linked: bool,
    pending: bool,
    shown: Vec<(Id, usize)>,
    connected: usize,
    previous: Option<(u64, Option<Anchor>, String, bool)>,
}
fn normalize(s: &str) -> String {
    s.to_lowercase().replace('ё', "е")
}

impl Pane {
    fn refresh(&mut self, view: &View<'_>, side: usize, anchor: Option<Anchor>) {
        let key = (
            view.projection.revision,
            anchor,
            self.query.clone(),
            self.linked,
        );
        if self.previous.as_ref() == Some(&key) {
            return;
        }
        self.previous = Some(key);
        self.pending = false;
        self.shown.clear();
        self.connected = 0;
        let term = normalize(&self.query);
        let tokens: Vec<_> = term.split_whitespace().collect();
        for &(id, depth) in view.items(side) {
            let link = anchor.and_then(|a| a.value(view, id));
            if anchor.is_some() && self.linked && link.is_none() {
                continue;
            }
            if !tokens.is_empty() {
                let name = normalize(view.db.label(id));
                let tag = normalize(link.unwrap_or_default());
                if !tokens
                    .iter()
                    .all(|word| name.contains(word) || tag.contains(word))
                {
                    continue;
                }
            }
            self.shown.push((id, depth));
            self.connected += usize::from(link.is_some());
        }
    }

    fn batch(&self, view: &View<'_>, anchor: Anchor, connect: bool) -> Change {
        // Adding a filtered set must never erase the annotation on an
        // existing link. Removal is limited to the currently matched rows.
        let pairs = self
            .shown
            .iter()
            .filter(|(id, _)| anchor.value(view, *id).is_none() == connect)
            .map(|(id, _)| anchor.pair(*id))
            .collect();
        Change {
            pairs,
            kind: connect.then(|| view.tag.to_owned()),
        }
    }

    fn actions(&mut self, ui: &mut Ui, view: &View<'_>, anchor: Anchor) -> Option<Change> {
        let new = self.shown.len() - self.connected;
        let mut change = None;
        ui.horizontal_wrapped(|ui| {
            if self.pending {
                ui.label(format!("Убрать связи ({})?", self.connected));
                if ui.button("Отмена").clicked() {
                    self.pending = false;
                }
                if ui.button("Убрать").clicked() {
                    change = Some(self.batch(view, anchor, false));
                    self.pending = false;
                }
            } else {
                if ui
                    .add_enabled(new > 0, egui::Button::new(format!("Связать {new}")))
                    .on_hover_text(
                        "Добавить недостающие связи по текущему фильтру. Прежние метки сохранятся.",
                    )
                    .clicked()
                {
                    change = Some(self.batch(view, anchor, true));
                }
                if ui
                    .add_enabled(
                        self.connected > 0,
                        egui::Button::new(format!("Убрать {}…", self.connected)),
                    )
                    .on_hover_text("Снять связи в отфильтрованном списке")
                    .clicked()
                {
                    self.pending = true;
                }
            }
        });
        change
    }
}

impl Panel {
    pub(super) fn flip(&mut self, attribute: Id) {
        if self.attribute == Some(attribute) {
            self.panes.swap(0, 1);
            if let Some(anchor) = self.focus.as_mut() {
                anchor.side = 1 - anchor.side;
            }
            for pane in &mut self.panes {
                pane.previous = None;
                pane.pending = false;
            }
        }
    }
    fn prepare(&mut self, view: &View<'_>) {
        let key = view.projection.attribute;
        if self.attribute != Some(key) {
            *self = Self {
                attribute: Some(key),
                ..Self::default()
            };
        }
        if self.revision != Some(view.projection.revision) {
            self.revision = Some(view.projection.revision);
            if let Some(a) = self.focus
                && !view.items(a.side).iter().any(|&(id, _)| id == a.id)
            {
                self.focus = None;
            }
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, view: &View<'_>) -> Option<Edit> {
        self.prepare(view);
        let mut action = None;
        ui.columns(2, |cols| {
            for (side, ui) in cols.iter_mut().enumerate() {
                let logical = view.projection.axes.orient((0, 1));
                let id = (
                    "matrix-side",
                    if side == 0 { logical.0 } else { logical.1 },
                    view.projection.attribute,
                );
                if let Some(event) = ui
                    .push_id(id, |ui| self.panes[side].show(ui, view, side, self.focus))
                    .inner
                {
                    action = Some(event);
                }
            }
        });
        match action? {
            Action::Focus(next) => {
                self.focus = next;
                for pane in &mut self.panes {
                    pane.pending = false;
                    pane.linked = false;
                    pane.previous = None;
                }
                None
            }
            Action::Edit(change) => Some(Edit::Apply(change)),
            Action::EditTag(pair, text) => Some(Edit::Rename(pair, text)),
        }
    }

    pub(super) fn cancel_removal(&mut self) {
        for pane in &mut self.panes {
            pane.pending = false;
        }
    }
}

pub(super) enum Edit {
    Apply(Change),
    Rename((Id, Id), String),
}
enum Action {
    Focus(Option<Anchor>),
    Edit(Change),
    EditTag((Id, Id), String),
}

impl Pane {
    fn show(
        &mut self,
        ui: &mut Ui,
        view: &View<'_>,
        side: usize,
        focus: Option<Anchor>,
    ) -> Option<Action> {
        let anchor = focus.filter(|v| v.side != side);
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(bold(view.names[side], 15.)).truncate())
                .on_hover_text(view.names[side]);
        });
        ui.horizontal(|ui| {
            let w = ui.available_width();
            let hint = if anchor.is_some() {
                "Поиск по названию или метке"
            } else {
                "Поиск по названию"
            };
            ui.add(
                TextEdit::singleline(&mut self.query)
                    .hint_text(hint)
                    .desired_width((w - 45.).max(60.)),
            );
            if ui
                .add_enabled(!self.query.is_empty(), egui::Button::new("×"))
                .on_hover_text("Очистить фильтр")
                .clicked()
            {
                self.query.clear();
            }
        });
        let mut action = None;
        if anchor.is_some() {
            ui.checkbox(&mut self.linked, "Только связанные");
        } else if let Some(item) = focus {
            ui.horizontal(|ui| {
                if ui
                    .button("Сбросить")
                    .on_hover_text("Снять выделение")
                    .clicked()
                {
                    action = Some(Action::Focus(None));
                }
                let title = view.db.label(item.id);
                ui.add(egui::Label::new(bold(title, 13.).color(palette().ocean)).truncate())
                    .on_hover_text(title);
            });
        }
        let restart = self
            .previous
            .as_ref()
            .is_none_or(|(_, old, query, linked)| {
                *old != anchor || *query != self.query || *linked != self.linked
            });
        self.refresh(view, side, anchor);
        if let Some(a) = anchor {
            if let Some(change) = self.actions(ui, view, a) {
                action = Some(Action::Edit(change));
            }
        } else {
            ui.label(subtle(format!(
                "Показано {} из {}",
                self.shown.len(),
                view.items(side).len()
            )));
        }
        ui.separator();
        if self.shown.is_empty() {
            ui.label(subtle(if view.items(side).is_empty() {
                "В классификаторе пока нет элементов"
            } else {
                "Совпадений нет"
            }));
            return action;
        }
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        ui.spacing_mut().item_spacing.y = 2.;
        let mut scroll = ScrollArea::vertical()
            .id_salt("records")
            .auto_shrink([false, false]);
        if restart {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show_rows(ui, 30., self.shown.len(), |ui, visible| {
            for &(id, depth) in &self.shown[visible] {
                let item = Anchor { side, id };
                if let Some(event) = ui
                    .push_id(id, |ui| {
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 30.),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.add_space(depth.min(6) as f32 * 12.);
                                item.show(ui, view, focus)
                            },
                        )
                        .inner
                    })
                    .inner
                {
                    action = Some(event);
                    self.pending = false;
                }
            }
        });
        action
    }
}

impl Anchor {
    fn show(self, ui: &mut Ui, view: &View<'_>, focus: Option<Anchor>) -> Option<Action> {
        let label = view.db.label(self.id);
        let name = if label.is_empty() {
            format!("№ {}", self.id)
        } else {
            label.to_owned()
        };
        let Some(a) = focus.filter(|a| a.side != self.side) else {
            let selected = focus == Some(self);
            return ui
                .radio(selected, &name)
                .on_hover_text(&name)
                .clicked()
                .then_some(Action::Focus((!selected).then_some(self)));
        };
        if ui
            .small_button(if self.side == 0 { "→" } else { "←" })
            .on_hover_text("Показать все связи этого элемента")
            .clicked()
        {
            return Some(Action::Focus(Some(self)));
        }
        let value = a.value(view, self.id);
        let mut checked = value.is_some();
        let caption = match value {
            Some(s) if !s.trim().is_empty() => format!("{name}  ·  {s}"),
            _ => name,
        };
        let response = ui.checkbox(&mut checked, &caption).on_hover_text(&caption);
        let change = |kind| {
            Action::Edit(Change {
                pairs: vec![a.pair(self.id)],
                kind,
            })
        };
        if response.changed() {
            return Some(change(checked.then(|| view.tag.to_owned())));
        }
        let mut action = None;
        if let Some(current) = value {
            response.context_menu(|ui| {
                ui.label(subtle("Метка связи"));
                if !view.tag.is_empty()
                    && view.tag != current
                    && ui.button(format!("Задать «{}»", view.tag)).clicked()
                {
                    action = Some(change(Some(view.tag.to_owned())));
                    ui.close();
                }
                if !current.is_empty() && ui.button("Очистить метку").clicked() {
                    action = Some(change(Some(String::new())));
                    ui.close();
                }
                if ui.button("Изменить метку…").clicked() {
                    action = Some(Action::EditTag(a.pair(self.id), current.to_owned()));
                    ui.close();
                }
            });
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tamus::Notation;

    #[test]
    fn swapped_panes_follow_focus_and_filters_and_cancel_pending_removal() {
        let mut panel = Panel {
            attribute: Some(55),
            focus: Some(Anchor { side: 1, id: 12 }),
            ..Default::default()
        };
        panel.panes[0].query = "Накладная".into();
        panel.panes[0].pending = true;
        panel.panes[1].query = "Работник".into();
        panel.flip(55);
        assert_eq!(panel.focus, Some(Anchor { side: 0, id: 12 }));
        assert_eq!(panel.panes[0].query, "Работник");
        assert_eq!(panel.panes[1].query, "Накладная");
        assert!(!panel.panes[1].pending);
        panel.flip(55);
        assert_eq!(panel.focus, Some(Anchor { side: 1, id: 12 }));
        assert_eq!(panel.panes[0].query, "Накладная");
    }
    #[test]
    fn both_directions_use_exact_ids_and_undo_filtered_batches_without_retagging() {
        let mut p = Project::new("Связи", Notation::Idef0);
        let rows = p.add_catalog("Роли").unwrap();
        let columns = p.add_catalog("Формы").unwrap();
        let a = p.add_item(rows, -1, "Специалист").unwrap();
        let b = p.add_item(rows, -1, "Начальник").unwrap();
        let c = p.add_item(rows, b, "Специалист").unwrap();
        let bill = p.add_item(columns, -1, "Счёт").unwrap();
        let invoice = p.add_item(columns, bill, "Счёт-фактура").unwrap();
        let draft = p.add_item(columns, -1, "Договор").unwrap();
        let matrix = p
            .add_column(rows, "Участие", "ElementList", columns)
            .unwrap();
        p.db.link(matrix, a, bill, Some("Подписывает")).unwrap();
        p.db.link(matrix, a, draft, Some("Утверждает")).unwrap();
        p.db.link(matrix, b, invoice, Some("Утверждает")).unwrap();
        let mut s = Session::new(p, true);
        let mut panel = Panel::default();
        let mut cache = None;
        let mut prepare_edit =
            |s: &Session, side: usize, id, query: &str, only: bool, add: bool| {
                let db = &s.project().db;
                let projection = table::Projection::get(
                    &mut cache,
                    db,
                    s.revision(),
                    matrix,
                    (rows, columns),
                    MatrixAxes::Original,
                );
                let view = View {
                    db,
                    projection,
                    names: ["Роли", "Формы"],
                    tag: "Проверяет",
                };
                panel.prepare(&view);
                let anchor = Anchor { side, id };
                let pane = &mut panel.panes[1 - side];
                pane.linked = only;
                pane.query = query.into();
                pane.refresh(&view, 1 - side, Some(anchor));
                pane.batch(&view, anchor, add)
            };
        let apply = |s: &mut Session, c: Change| {
            s.edit("Правка", |p| {
                p.db.link_many(matrix, &c.pairs, c.kind.as_deref())
            })
            .unwrap()
        };
        let change = prepare_edit(&s, 0, a, "счЕт", false, true);
        assert_eq!(change.pairs, [(a, invoice)]);
        apply(&mut s, change);
        assert!(prepare_edit(&s, 0, a, "счЕт", false, true).pairs.is_empty());
        assert_eq!(
            prepare_edit(&s, 0, a, "счет подпи", true, false).pairs,
            [(a, bill)]
        );
        let change = prepare_edit(&s, 1, invoice, "специ", false, true);
        assert_eq!(change.pairs, [(c, invoice)]);
        apply(&mut s, change);
        let before = s.project().rsf().unwrap();
        let change = prepare_edit(&s, 1, invoice, "пров", true, false);
        assert_eq!(change.pairs, [(a, invoice), (c, invoice)]);
        apply(&mut s, change);
        assert_eq!(s.project().db.connected(matrix, invoice), [b]);
        assert!(s.undo());
        assert_eq!(s.project().rsf().unwrap(), before);
        assert!(s.redo());
        assert_eq!(
            prepare_edit(&s, 1, invoice, "", true, false).pairs,
            [(b, invoice)]
        );
        assert_eq!(
            prepare_edit(&s, 0, a, "", true, false).pairs,
            [(a, bill), (a, draft)]
        );
    }

    #[test]
    fn confirmation_expires_on_a_new_filter_selection_or_project_revision() {
        let mut p = Project::demo();
        let group = p.add_catalog("Записи").unwrap();
        let one = p.add_item(group, -1, "Один").unwrap();
        let two = p.add_item(group, -1, "Два").unwrap();
        let matrix = p.add_column(group, "Связь", "ElementList", group).unwrap();
        p.db.link(matrix, one, two, Some("Читает")).unwrap();
        let mut cache = None;
        let mut panel = Panel::default();
        for rev in [1, 2] {
            let projection = table::Projection::get(
                &mut cache,
                &p.db,
                rev,
                matrix,
                (group, group),
                MatrixAxes::Original,
            );
            let view = View {
                db: &p.db,
                projection,
                names: ["Записи"; 2],
                tag: "",
            };
            panel.prepare(&view);
            let pane = &mut panel.panes[1];
            let first = Some(Anchor { side: 0, id: one });
            pane.refresh(&view, 1, first);
            assert!(!pane.pending);
            pane.pending = true;
            pane.refresh(&view, 1, first);
            assert!(pane.pending);
            pane.query.push('а');
            pane.refresh(&view, 1, first);
            assert!(!pane.pending);
            pane.pending = true;
            pane.refresh(&view, 1, Some(Anchor { side: 0, id: two }));
            assert!(!pane.pending);
            pane.refresh(&view, 1, first);
            pane.pending = true;
        }
    }
}
