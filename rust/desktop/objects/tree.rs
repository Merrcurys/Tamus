//! Leaf objects on the active page. Process hierarchy is rendered by the
//! surrounding editor or review. Both use the same IDs and sorting here.
use super::*;
use panels::tree_row;

#[derive(Default)]
pub(in crate::desktop) struct Leaves {
    key: Option<(Id, u64)>,
    filter: String,
    arrows: Vec<usize>,
    symbols: Vec<(usize, String)>,
    selected: Option<(Id, Option<Selection>)>,
    hide_symbols: bool,
    hide_arrows: bool,
}

fn reveal(ui: &Ui, r: egui::Rect) {
    if !ui.clip_rect().contains_rect(r) {
        ui.scroll_to_rect_animation(r, Some(Align::Center), egui::style::ScrollAnimation::none());
    }
}

// Use the tree's enclosing scroll area. Reserving the off-screen height
// in one allocation preserves the scroll distance for the sections below.
fn rows(ui: &mut Ui, count: usize, focus: Option<usize>, mut draw: impl FnMut(&mut Ui, usize)) {
    if count == 0 {
        return;
    }
    let gap = ui.spacing().item_spacing.y;
    let stride = ROW_HEIGHT + gap;
    let (area, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), stride * count as f32 - gap),
        Sense::hover(),
    );
    if let Some(i) = focus {
        let r = egui::Rect::from_min_size(
            area.min + vec2(0., stride * i as f32),
            vec2(area.width(), ROW_HEIGHT),
        );
        reveal(ui, r);
    }
    if !ui.is_rect_visible(area) {
        return;
    }
    let first = (((ui.clip_rect().top() - area.top()) / stride).floor() as usize).saturating_sub(1);
    let last = (((ui.clip_rect().bottom() - area.top()) / stride).ceil() as usize + 1).min(count);
    let mut visible = area;
    visible.min.y += stride * first as f32;
    let mut body = ui.new_child(egui::UiBuilder::new().max_rect(visible));
    for i in first..last {
        draw(&mut body, i);
    }
}

impl Leaves {
    pub(in crate::desktop) fn follow(&mut self, doc: &Session) -> bool {
        let current = Some((doc.page_id(), doc.selected()));
        let changed = current != self.selected;
        self.selected = current;
        changed
    }

    fn sync(&mut self, p: &Page, revision: u64, filter: &str) {
        let key = Some((p.id, revision));
        if self.key == key && self.filter == filter {
            return;
        }
        self.key = key;
        filter.clone_into(&mut self.filter);
        let matches = |name: &str| filter.is_empty() || name.to_lowercase().contains(filter);
        self.arrows.clear();
        self.arrows
            .extend((0..p.arrows.len()).filter(|&i| matches(&p.arrows[i].name)));
        self.arrows
            .sort_by_key(|&i| order(&p.arrows[i], p.notation));
        self.symbols.clear();
        self.symbols
            .extend(symbols(p).filter(|(i, code)| matches(&p.blocks[*i].name) || matches(code)));
    }

    pub(in crate::desktop) fn show(
        &mut self,
        ui: &mut Ui,
        doc: &Session,
        filter: &str,
        follow: bool,
    ) -> Option<Selection> {
        let page = doc.page()?;
        self.sync(page, doc.revision(), filter);
        let mut pick = None;
        let c = palette();
        if !self.symbols.is_empty() {
            if tree_row(
                ui,
                1,
                "Объекты листа",
                Glyph::FolderClosed,
                c.amber,
                Some(!self.hide_symbols),
                false,
            )
            .clicked()
            {
                self.hide_symbols = !self.hide_symbols;
            }
            if !self.hide_symbols || !filter.is_empty() {
                let focus = if follow && let Some(Selection::Block(id)) = doc.selected() {
                    self.symbols
                        .iter()
                        .position(|(i, _)| page.blocks[*i].id == id)
                } else {
                    None
                };
                rows(ui, self.symbols.len(), focus, |ui, index| {
                    let (i, code) = &self.symbols[index];
                    let b = &page.blocks[*i];
                    let target = Selection::Block(b.id);
                    let kind = model::TYPES
                        .iter()
                        .find(|t| t.0 == b.kind)
                        .map_or("Блок", |t| t.1);
                    let name = if b.name.trim().is_empty() {
                        kind
                    } else {
                        &b.name
                    };
                    let glyph = block_glyph(b);
                    let hit = ui
                        .push_id((page.id, "symbol", b.id), |ui| {
                            tree_row(
                                ui,
                                2,
                                &format!("{code}  {name}"),
                                glyph,
                                c.success,
                                None,
                                doc.selection().contains(&target),
                            )
                        })
                        .inner;
                    if hit
                        .on_hover_text(format!("{kind} · {name} · #{}", b.id))
                        .clicked()
                    {
                        pick = Some(target);
                    }
                });
            }
        }
        if tree_row(
            ui,
            1,
            "Стрелки",
            Glyph::FolderClosed,
            c.amber,
            Some(!self.hide_arrows),
            false,
        )
        .clicked()
        {
            self.hide_arrows = !self.hide_arrows;
        }
        if !self.hide_arrows || !filter.is_empty() {
            let focus = if follow && let Some(Selection::Arrow(id)) = doc.selected() {
                self.arrows.iter().position(|&i| page.arrows[i].id == id)
            } else {
                None
            };
            rows(ui, self.arrows.len(), focus, |ui, index| {
                let a = &page.arrows[self.arrows[index]];
                let target = Selection::Arrow(a.id);
                let name = if a.name.trim().is_empty() {
                    "Без названия"
                } else {
                    &a.name
                };
                let hit = ui
                    .push_id((page.id, "arrow", a.id), |ui| {
                        tree_row(
                            ui,
                            2,
                            name,
                            Glyph::Forward,
                            c.accent,
                            None,
                            doc.selection().contains(&target),
                        )
                    })
                    .inner;
                if hit.on_hover_text(format!("{name} · #{}", a.id)).clicked() {
                    pick = Some(target);
                }
            });
            if self.arrows.is_empty() {
                ui.label(subtle(if page.arrows.is_empty() {
                    "       На листе нет стрелок"
                } else {
                    "       Нет совпадений"
                }));
            }
        }
        pick
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::test_window::{Window, text_positions};

    #[test]
    fn non_process_shapes_select_by_id_in_tree_table_and_properties() {
        for (notation, kind, name) in [
            (Notation::Dfd, 1001, "Получатель"),
            (Notation::Dfd, 1002, "Реестр отправок"),
            (Notation::Dfds, 1003, "Исполнитель"),
        ] {
            let mut app = Editor::new(Preferences::default());
            let mut project = Project::new("Исполнение", notation);
            let page = project.models[0].root;
            let block = project
                .add_block(page, Point::new(400., 160.), name, kind)
                .unwrap();
            app.doc = Session::new(project, true);
            app.switch(View::Diagram);
            let mut window = Window::new(&mut app, vec2(1280., 800.));
            let original = app.project().rsf().unwrap();
            let code = if kind == 1002 {
                "D1".to_string()
            } else {
                format!("#{block}")
            };
            let at = window
                .text_bounds(&format!("{code}  {name}"))
                .expect("Объект не найден в дереве");
            assert!(at.right() <= 260.);
            window.click_at(&mut app, at.center());
            assert_eq!(app.doc.selected(), Some(Selection::Block(block)));
            assert_eq!(app.board.objects.selected, app.doc.selected());
            assert!(app.board.objects.blocks);
            assert!(
                window
                    .text_in(name, app.board.objects.bounds.unwrap())
                    .is_some()
            );
            if kind == 1002 {
                assert!(
                    window
                        .text_in("D1", app.board.objects.bounds.unwrap())
                        .is_some()
                );
                assert_eq!(app.board.objects.rows[0].icon, Glyph::Rows);
            } else {
                assert_eq!(app.board.objects.rows[0].icon, Glyph::Block);
            }
            assert_eq!(app.project().rsf().unwrap(), original);
            assert!(!app.doc.dirty() && app.doc.can_undo().is_none());
        }
    }

    #[test]
    fn large_lists_only_format_visible_rows_and_reveal_a_selection_outside_the_viewport() {
        let mut project = Project::new("Регистрация", Notation::Dfd);
        let page = project.models[0].root;
        let count = 5000;
        for i in 0..count {
            let id = project.allocate();
            let name = if i == count - 1 {
                "Конечная запись".into()
            } else {
                format!("Поток {i} с очень длинным названием и номером {i}")
            };
            let a = tamus::Arrow::new(
                id,
                -1,
                End::Free(Point::new(23., 45.)),
                End::Free(Point::new(588., 45.)),
                name,
            );
            project.page_mut(page).unwrap().arrows.push(a);
        }
        let mut doc = Session::new(project, true);
        let last = Selection::Arrow(doc.page().unwrap().arrows.last().unwrap().id);
        let mut board = Board::default();
        let ctx = Context::default();
        theme::install(&ctx);
        ctx.style_mut(|v| v.animation_time = 0.);
        let frame = |doc: &Session, board: &mut Board| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(530., 462.))),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::TopBottomPanel::bottom("table")
                    .exact_height(179.)
                    .show(ctx, |ui| {
                        assert!(board.read_only_list(ui, doc).is_none());
                    });
                egui::CentralPanel::default().show(ctx, |ui| {
                    let follow = board.leaves.follow(doc);
                    ScrollArea::vertical().show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        assert!(board.leaves.show(ui, doc, "", follow).is_none());
                    });
                });
            });
            let mut labels = Vec::new();
            for shape in output.shapes {
                text_positions(&shape.shape, shape.clip_rect, &mut labels);
            }
            labels
        };
        let labels = frame(&doc, &mut board);
        assert!(labels.len() < 100);
        assert!(!labels.iter().any(|(t, _)| t == "Конечная запись"));
        doc.select(Some(last));
        for _ in 0..3 {
            frame(&doc, &mut board);
        }
        let labels = frame(&doc, &mut board);
        assert_eq!(
            labels
                .iter()
                .filter(|(t, _)| t == "Конечная запись")
                .count(),
            2,
            "{labels:?}"
        );
        assert_eq!(board.objects.rows.len(), count);
        assert!(
            board
                .objects
                .rows
                .iter()
                .filter(|r| r.route.is_some())
                .count()
                < 32
        );
        assert!(!doc.dirty());
    }
}
