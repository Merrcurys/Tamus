use super::*;

struct Branch {
    at: usize,
    revision: u64,
}

pub(super) fn destination(
    entries: &[CatalogEntry],
    src: usize,
    dst: usize,
    level: f32,
) -> Option<CatalogDrop> {
    if src >= entries.len() || (src..branch_end(entries, src)).contains(&dst) {
        return None;
    }
    let target = entries.get(dst)?;
    let q = target.qualifier;
    if level < 0.25 {
        return (branch_end(entries, src) != dst || entries[src].parent != target.parent)
            .then_some(Before(q));
    }
    if level > 0.75 {
        return (branch_end(entries, dst) != src || entries[src].parent != target.parent)
            .then_some(After(q));
    }
    (target.records == 0).then_some(Inside(q))
}

fn hint(ui: &Ui, r: egui::Rect, place: Option<CatalogDrop>) {
    let p = ui.painter();
    match place {
        Some(Inside(_)) | Some(Root) => {
            p.rect_stroke(
                r,
                5.,
                Stroke::new(1.7_f32, palette().accent),
                StrokeKind::Inside,
            );
        }
        Some(Before(_)) | Some(After(_)) => {
            let y = if matches!(place, Some(Before(_))) {
                r.top()
            } else {
                r.bottom()
            };
            let start = pos2(r.left() + 6., y);
            p.line_segment(
                [start, pos2(r.right(), y)],
                Stroke::new(2_f32, palette().accent),
            );
            p.circle_filled(start, 3.3, palette().accent);
        }
        None => {
            ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
            return;
        }
    }
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
}

impl Editor {
    pub(in crate::desktop) fn catalog_sidebar(&mut self, ui: &mut Ui, filter: &str) {
        let entries = self.catalog_entries();
        let indices = self.catalog.groups.visible(filter);
        let selected = self.catalog.q;
        let rev = self.doc.revision();
        let mut action = None;
        let mut choose = None;
        let mut fold = None;
        let pal = palette();
        let filtering = !filter.is_empty();
        let drag = egui::DragAndDrop::payload::<Branch>(ui.ctx())
            .filter(|d| d.revision == rev && d.at < entries.len() && !filtering);
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let visible = ui.clip_rect();
        let gap = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 0.;
        let mut count = 0;
        for i in indices {
            count += 1;
            let e = &entries[i];
            let q = e.qualifier;
            let active = q == selected;
            let (outer, hit) = ui.allocate_exact_size(
                vec2(ui.available_width(), 29. + gap),
                if filtering {
                    egui::Sense::click()
                } else {
                    egui::Sense::click_and_drag()
                },
            );
            if !ui.is_rect_visible(outer) {
                continue;
            }
            let rect = outer.shrink2(vec2(0., gap / 2.));
            if !filtering {
                hit.dnd_set_drag_payload(Branch {
                    at: i,
                    revision: rev,
                });
            }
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
            let folder = e.children > 0;
            let closed = self.catalog.groups.folded.contains(&q) && !filtering;
            let tint = if active { pal.accent } else { pal.ink };
            let mut cursor = rect.left_center() + vec2(10. + e.depth.min(7) as f32 * 13., 0.);
            let inside_arrow =
                folder && !filtering && pointer.is_some_and(|p| p.x <= cursor.x + 10.);
            if folder {
                let link = if closed {
                    [vec2(-2., -4.), vec2(2., 0.), vec2(-2., 4.)]
                } else {
                    [vec2(-4., -2.), vec2(0., 2.), vec2(4., -2.)]
                };
                let pen = Stroke::new(
                    1.65_f32,
                    if inside_arrow && hit.hovered() {
                        pal.accent
                    } else {
                        pal.muted
                    },
                );
                ui.painter()
                    .line_segment([cursor + link[0], cursor + link[1]], pen);
                ui.painter()
                    .line_segment([cursor + link[1], cursor + link[2]], pen);
                cursor.x += 18.;
            }

            let db = &self.doc.project().db;
            let icon = e
                .node
                .and_then(|node| db.item_icon(node))
                .and_then(|id| self.catalog.groups.textures.get(ui.ctx(), db, id));
            if let Some(texture) = icon {
                ui.painter().image(
                    texture,
                    egui::Rect::from_center_size(cursor, Vec2::splat(16.)),
                    egui::Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color::WHITE,
                );
                cursor.x += 3.;
            } else if folder {
                glyph(
                    ui.painter(),
                    egui::Rect::from_center_size(cursor, Vec2::splat(18.)),
                    pal.accent,
                    Glyph::Folder,
                );
                cursor.x += 3.;
            } else {
                ui.painter().circle_filled(
                    cursor,
                    2.5,
                    if active { pal.accent } else { pal.muted },
                );
            }
            label_at(
                ui,
                cursor + vec2(10., 0.),
                rect.right() - 6.,
                &e.name,
                13.5,
                active || folder,
                tint,
            );
            if let Some(drag) = drag.as_ref()
                && hit.contains_pointer()
                && let Some(p) = pointer
            {
                let place = destination(&entries, drag.at, i, (p.y - outer.top()) / outer.height());
                hint(ui, rect, place);
                if let Some(place) = place
                    && hit.dnd_release_payload::<Branch>().is_some()
                {
                    action = Some(Command::Move(entries[drag.at].qualifier, place));
                }
            }
            if hit.clicked() {
                if inside_arrow {
                    fold = Some(i)
                } else {
                    choose = Some(q)
                }
            }
            hit.context_menu(|ui| {
                ui.add(egui::Label::new(subtle(&e.name)).truncate());
                if ui.button("Переименовать…").clicked() {
                    action = Some(Command::Rename(q));
                    ui.close();
                }
                actions(ui, &entries, i, &mut action);
            });
            if drag.is_none() {
                let tip = if inside_arrow {
                    if closed {
                        "Развернуть группу".into()
                    } else {
                        "Свернуть группу".into()
                    }
                } else {
                    format!("{} · {}", e.name, label(e))
                };
                hit.on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(tip);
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
                hint(ui, rect, Some(Root));
                if hit.dnd_release_payload::<Branch>().is_some() {
                    action = Some(Command::Move(entries[d.at].qualifier, Root));
                }
            }
            if let Some(p) = pointer
                && visible.contains(p)
            {
                let dy = if p.y < visible.top() + 24. {
                    7.
                } else if p.y > visible.bottom() - 24. {
                    -7.
                } else {
                    0.
                };
                if dy != 0. {
                    ui.scroll_with_delta(vec2(0., dy));
                    ui.ctx().request_repaint();
                }
            }
        }
        ui.spacing_mut().item_spacing.y = gap;
        for m in &self.project().models {
            let name = format!("Блоки · {}", m.name);
            if filtering && !name.to_lowercase().contains(filter) {
                continue;
            }
            count += 1;
            if nav_item(ui, Glyph::Block, &name, selected == m.qualifier)
                .on_hover_text(&name)
                .clicked()
            {
                choose = Some(m.qualifier);
            }
        }
        if count == 0 {
            ui.label(subtle(if filtering {
                "Ничего не найдено"
            } else {
                "Список пока пуст"
            }));
        }
        if let Some(i) = fold {
            let q = entries[i].qualifier;
            self.catalog.groups.toggle(q);
            if self.catalog.groups.folded.contains(&q)
                && entries[i + 1..branch_end(&entries, i)]
                    .iter()
                    .any(|e| e.qualifier == selected)
            {
                choose = Some(q);
            }
        }
        if let Some(q) = choose {
            self.select_data_source(q);
        }
        if let Some(cmd) = action {
            self.folder_action(cmd)
        }
    }
}
