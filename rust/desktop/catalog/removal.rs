//! Removal is intentionally separate from deleting an item. Every selected
//! classifier, including ones hidden by a search, is shown for confirmation.
use super::*;
use egui::{Button, Label, Modifiers, Sense};
use std::collections::BTreeSet;
use tamus::catalog::CatalogCheck;

pub(in crate::desktop) struct Draft {
    revision: u64,
    entries: Vec<CatalogCheck>,
    search: Vec<String>,
    query: String,
    free_only: bool,
    free: usize,
    focus: Id,
    reveal: bool,
    marked: BTreeSet<Id>,
    confirm: bool,
    error: String,
}

impl Draft {
    fn new(doc: &Session, selected: Id) -> Self {
        let entries = doc.project().catalog_removals();
        let search = entries
            .iter()
            .map(|c| {
                format!(
                    "#{} {} {}",
                    c.entry.qualifier,
                    c.entry.name,
                    c.blocked.as_deref().unwrap_or("свободно")
                )
                .to_lowercase()
            })
            .collect();
        Self {
            revision: doc.revision(),
            free: entries.iter().filter(|c| c.blocked.is_none()).count(),
            search,
            entries,
            query: String::new(),
            free_only: false,
            focus: selected,
            reveal: true,
            marked: BTreeSet::new(),
            confirm: false,
            error: String::new(),
        }
    }
    fn visible(&self) -> Vec<usize> {
        let needle = self.query.trim().to_lowercase();
        self.entries
            .iter()
            .enumerate()
            .filter(|&(i, c)| {
                if self.confirm {
                    return self.marked.contains(&c.entry.qualifier);
                }
                (!self.free_only || c.blocked.is_none()) && self.search[i].contains(&needle)
            })
            .map(|(i, _)| i)
            .collect()
    }
    fn toggle(&mut self, i: usize) {
        if self.confirm {
            return;
        }
        let c = &self.entries[i];
        let q = c.entry.qualifier;
        self.focus = q;
        self.error.clear();
        if c.blocked.is_none() && !self.marked.remove(&q) {
            self.marked.insert(q);
        }
    }
    fn mark_visible(&mut self, visible: &[usize]) {
        if !self.confirm {
            self.marked.extend(
                visible
                    .iter()
                    .map(|&i| &self.entries[i])
                    .filter(|r| r.blocked.is_none())
                    .map(|r| r.entry.qualifier),
            );
            self.error.clear();
        }
    }
    pub(in crate::desktop) fn guard(&mut self) -> bool {
        if self.confirm {
            self.confirm = false;
            self.reveal = true;
            self.error.clear();
            return true;
        }
        false
    }
    fn apply(&self, doc: &mut Session) -> Result<()> {
        ensure!(
            self.confirm && !self.marked.is_empty(),
            "Проверьте выбранные классификаторы"
        );
        ensure!(
            self.revision == doc.revision(),
            "Проект изменился. Откройте список заново."
        );
        doc.edit(
            "Удаление пустых классификаторов",
            |p| p.delete_catalogs(&self.marked),
        )
    }
    fn filters(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let response = ui.add_sized(
                [ui.available_width() - 175., 27.],
                TextEdit::singleline(&mut self.query).hint_text("Название, #номер или причина"),
            );
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
                response.request_focus();
            }
            ui.checkbox(&mut self.free_only, "Только свободные");
        });
    }
    fn keys(&mut self, ui: &mut Ui, visible: &[usize]) {
        if visible.is_empty() || self.confirm {
            return;
        }
        let mut current = visible
            .iter()
            .position(|&i| self.entries[i].entry.qualifier == self.focus)
            .unwrap_or_default();
        let delta = ui.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                1
            } else if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                -1
            } else {
                0
            }
        });
        if delta != 0 {
            current = current.saturating_add_signed(delta).min(visible.len() - 1);
            self.reveal = true;
        }
        let index = visible[current];
        self.focus = self.entries[index].entry.qualifier;
        let key = if cfg!(target_os = "macos") {
            Key::L
        } else {
            Key::Space
        };
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, key)) {
            self.toggle(index);
        }
    }

    fn list(&mut self, ui: &mut Ui, visible: &[usize], height: f32) {
        let p = palette();
        let row = 42.;
        let mut scroll = ScrollArea::vertical()
            .id_salt(("remove-catalogs", self.confirm))
            .max_height(height)
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.reveal)
            && let Some(n) = visible
                .iter()
                .position(|&i| self.entries[i].entry.qualifier == self.focus)
        {
            scroll = scroll.vertical_scroll_offset(((row + 2.) * n as f32 - height * 0.35).max(0.));
        }
        if visible.is_empty() {
            ui.label(subtle(if self.free == 0 && self.free_only {
                "Все таблицы заняты. Снимите отметку, чтобы увидеть причины."
            } else {
                "Нет подходящих классификаторов"
            }));
            ui.add_space((height - 29.).max(0.));
            return;
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            scroll.show_rows(ui, row, visible.len(), |ui, range| {
                for n in range {
                    let i = visible[n];
                    let c = &self.entries[i];
                    let e = &c.entry;
                    let marked = self.marked.contains(&e.qualifier);
                    let active = !self.confirm && self.focus == e.qualifier;
                    let sense = if self.confirm {
                        Sense::hover()
                    } else {
                        Sense::click()
                    };
                    let (r, response) =
                        ui.allocate_exact_size(vec2(ui.available_width() - 3., row), sense);
                    let paint = ui.painter();
                    let fill = if active || response.hovered() {
                        p.select
                    } else if marked {
                        p.mint
                    } else if n % 2 == 0 {
                        p.base
                    } else {
                        p.paper
                    };
                    paint.rect_filled(r, 5., fill);
                    let middle = r.left_center();
                    if self.confirm {
                        label_at(
                            ui,
                            middle + vec2(8., 0.),
                            r.left() + 37.,
                            &(n + 1).to_string(),
                            13.,
                            false,
                            p.muted,
                        );
                    } else if c.blocked.is_none() {
                        let center = middle + vec2(19., 0.);
                        let square = egui::Rect::from_center_size(center, vec2(20., 20.));
                        paint.rect_filled(square, 5., if marked { p.accent } else { p.paper });
                        paint.rect_stroke(
                            square,
                            5.,
                            Stroke::new(1.3_f32, if marked { p.accent } else { p.muted }),
                            egui::StrokeKind::Inside,
                        );
                        if marked {
                            paint.add(egui::Shape::line(
                                vec![
                                    center + vec2(-5., 0.),
                                    center + vec2(-1., 4.),
                                    center + vec2(5., -4.),
                                ],
                                Stroke::new(2_f32, p.paper),
                            ));
                        }
                    } else {
                        paint.circle_filled(middle + vec2(19., 0.), 3., p.muted);
                    }
                    let right = r.right() - 7.;
                    let x = 40. + (e.depth.min(5) as f32) * 12.;
                    let split = r.left() + r.width() * 0.49;
                    let name = format!("{}   #{}", e.name, e.qualifier);
                    let state = c.blocked.clone().unwrap_or_else(|| {
                        let noun = match (c.fields % 100, c.fields % 10) {
                            (11..=14, _) => "полей",
                            (_, 1) => "поле",
                            (_, 2..=4) => "поля",
                            _ => "полей",
                        };
                        format!(
                            "{}   ·   {} {noun}",
                            if self.confirm {
                                "Пустой классификатор"
                            } else {
                                "Свободно"
                            },
                            c.fields
                        )
                    });
                    label_at(
                        ui,
                        middle + vec2(x, 0.),
                        split - 8.,
                        &name,
                        14.,
                        active || marked,
                        p.ink,
                    );
                    label_at(
                        ui,
                        pos2(split, middle.y),
                        right,
                        &state,
                        13.,
                        false,
                        if c.blocked.is_none() {
                            p.ocean
                        } else {
                            p.muted
                        },
                    );
                    let click = response.clicked();
                    response.on_hover_text(format!("{name}\n{state}"));
                    if click {
                        self.toggle(i);
                    }
                }
            });
        });
    }
}

impl Editor {
    pub(in crate::desktop) fn open_catalog_removal(&mut self, q: Id) {
        self.dialog = Some(Dialog::RemoveCatalogs(Box::new(Draft::new(&self.doc, q))));
    }

    fn remove_catalogs(&mut self, d: &Draft) -> Result<()> {
        d.apply(&mut self.doc)?;
        if d.marked.contains(&self.catalog.q) {
            let next = d
                .entries
                .iter()
                .position(|c| c.entry.qualifier == self.catalog.q)
                .and_then(|i| {
                    d.entries[i..]
                        .iter()
                        .chain(d.entries[..i].iter().rev())
                        .find(|c| !d.marked.contains(&c.entry.qualifier))
                })
                .map_or(-1, |c| c.entry.qualifier);
            self.select_data_source(next);
        }
        self.sync_catalog();
        self.catalog_entries();
        self.notify(format!(
            "Удалено классификаторов — {}. Поля сохранены.",
            d.marked.len()
        ));
        Ok(())
    }

    pub(in crate::desktop) fn catalog_removal_dialog(
        &mut self,
        ui: &mut Ui,
        d: &mut Draft,
    ) -> bool {
        let size = ui.ctx().screen_rect().size();
        let w = (size.x - 110.).clamp(410., 810.);
        ui.set_width(w);
        ui.spacing_mut().item_spacing = vec2(7., 7.);
        let p = palette();
        if d.confirm {
            ui.heading("Удалить выбранные классификаторы?");
            ui.label("Поля останутся в наборе атрибутов. Изменение можно отменить.");
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.heading("Свободные классификаторы");
                ui.label(subtle(format!("{} из {}", d.free, d.entries.len())));
            });
            d.filters(ui);
        }
        let visible = d.visible();
        d.keys(ui, &visible);
        let mut keep = true;
        if !d.confirm {
            ui.horizontal_wrapped(|ui| {
                let available = visible.iter().any(|&i| {
                    d.entries[i].blocked.is_none()
                        && !d.marked.contains(&d.entries[i].entry.qualifier)
                });
                if ui
                    .add_enabled(available, Button::new("Отметить свободные"))
                    .on_hover_text("Отметить только свободные классификаторы в результатах поиска")
                    .clicked()
                {
                    d.mark_visible(&visible);
                }
                if ui
                    .add_enabled(!d.marked.is_empty(), Button::new("Снять все"))
                    .clicked()
                {
                    d.marked.clear();
                }
                let hidden = d.marked.len()
                    - visible
                        .iter()
                        .filter(|&&i| d.marked.contains(&d.entries[i].entry.qualifier))
                        .count();
                if hidden > 0 {
                    ui.label(subtle(format!("Скрыто отметок — {hidden}")));
                }
            });
        }
        ui.separator();
        let height = (size.y - if d.confirm { 217. } else { 260. }).clamp(72., 445.);
        // A short confirmation does not need a full-height empty pane.
        let rows = if d.confirm {
            visible.len()
        } else {
            d.entries.len()
        };
        d.list(ui, &visible, height.min(44. * rows.max(3) as f32));
        ui.separator();
        if !d.error.is_empty() {
            ui.add(Label::new(RichText::new(&d.error).color(p.danger)).truncate())
                .on_hover_text(&d.error);
        } else if d.confirm {
            ui.label(subtle(
                "Проверьте имена и номера. Этот список включает все отметки.",
            ));
        } else {
            ui.label(subtle(if cfg!(target_os = "macos") {
                "↑ ↓   Выбрать     ⌘+L   Отметить     ⌘+Enter   Проверить"
            } else {
                "↑ ↓   Выбрать     Ctrl+Пробел   Отметить     Ctrl+Enter   Проверить"
            }));
        }
        ui.horizontal(|ui| {
            if d.confirm {
                if ui.button("Назад").clicked() {
                    d.guard();
                }
                if ui.button("Закрыть").clicked() {
                    keep = false;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let button = Button::new(
                        bold(format!("Удалить ({})", d.marked.len()), 14.).color(p.paper),
                    )
                    .min_size(vec2(0., 30.))
                    .fill(p.danger);
                    if ui.add(button).clicked() {
                        match self.remove_catalogs(d) {
                            Ok(()) => keep = false,
                            Err(err) => d.error = format!("{err:#}"),
                        }
                    }
                });
            } else {
                let review = format!("Проверить выбор ({})", d.marked.len());
                if !d.marked.is_empty() {
                    if primary(ui, &review).clicked()
                        || ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter))
                    {
                        d.confirm = true;
                        d.reveal = false;
                        d.error.clear();
                    }
                } else {
                    ui.add_enabled(false, Button::new(review));
                }
                if ui
                    .add_enabled(!visible.is_empty(), Button::new("Открыть таблицу"))
                    .clicked()
                {
                    self.tree_filter.clear();
                    self.select_data_source(d.focus);
                    keep = false;
                }
                if ui.button("Закрыть").clicked() {
                    keep = false;
                }
            }
        });
        keep
    }

    #[cfg(feature = "screenshot")]
    pub(in crate::desktop) fn test_catalog_removal(&mut self, confirm: bool) {
        self.switch(View::Catalog);
        self.sync_catalog();
        self.open_catalog_removal(self.catalog.q);
        if let Some(Dialog::RemoveCatalogs(d)) = &mut self.dialog {
            let indices = d.visible();
            d.mark_visible(&indices);
            d.confirm = confirm;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (Editor, Box<Draft>, [Id; 4]) {
        let mut p = Project::demo();
        let ids =
            ["В работе", "Черновик 1", "Черновик 2", "Отложено"].map(|s| p.add_catalog(s).unwrap());
        p.add_item(ids[0], -1, "Приказ").unwrap();
        let mut e = Editor::new(Preferences::default());
        e.doc = Session::new(p, true);
        e.switch(View::Catalog);
        e.select_data_source(ids[1]);
        e.open_catalog_removal(ids[1]);
        let Some(Dialog::RemoveCatalogs(d)) = e.dialog.take() else {
            panic!()
        };
        (e, d, ids)
    }

    #[test]
    fn search_marks_only_visible_free_tables_and_confirmation_shows_every_choice() {
        let (mut e, mut d, [used, a, b, c]) = setup();
        assert_eq!(d.free, 3);
        d.toggle(0);
        assert!(d.marked.is_empty());
        assert_eq!(d.focus, used);
        d.query = "ЧЕРНОВИК".into();
        d.mark_visible(&d.visible());
        assert_eq!(d.marked, [a, b].into());
        d.query = format!("#{c}");
        assert_eq!(d.visible(), [3]);
        assert!(d.apply(&mut e.doc).is_err());
        d.confirm = true;
        assert_eq!(d.visible(), [1, 2]);
        d.toggle(1);
        assert_eq!(d.marked, [a, b].into());
        assert!(d.guard());
        assert_eq!(d.visible(), [3]);
        assert!(!d.guard());
        d.query.clear();
        d.free_only = true;
        assert_eq!(d.visible(), [1, 2, 3]);
        d.mark_visible(&d.visible());
        assert_eq!(d.marked, [a, b, c].into());
    }
    #[test]
    fn one_action_retires_selection_reveals_next_and_undo_restores_the_original() {
        let (mut e, mut d, [used, a, b, c]) = setup();
        let original = e.project().rsf().unwrap();
        d.marked = [a, b].into();
        d.confirm = true;
        e.remove_catalogs(&d).unwrap();
        assert_eq!(e.catalog.q, c);
        assert_eq!(
            e.catalog_entries()
                .iter()
                .map(|r| r.qualifier)
                .collect::<Vec<_>>(),
            [used, c]
        );
        let after = e.project().rsf().unwrap();
        assert!(e.doc.undo());
        assert_eq!(e.project().rsf().unwrap(), original);
        assert!(e.doc.redo());
        assert_eq!(e.project().rsf().unwrap(), after);
    }
    #[test]
    fn stale_review_does_not_remove_even_an_unchanged_table() {
        let (mut e, mut d, [_, a, ..]) = setup();
        d.marked.insert(a);
        d.confirm = true;
        e.doc
            .edit("Переименование", |p| {
                p.rename_catalog(a, "Утверждено")
            })
            .unwrap();
        let before = e.project().rsf().unwrap();
        assert!(e.remove_catalogs(&d).is_err());
        assert_eq!(e.project().rsf().unwrap(), before);
    }
}
