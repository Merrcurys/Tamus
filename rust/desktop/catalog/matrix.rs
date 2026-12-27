//! Keyboard and pointer share one cursor. Its identity is a pair of record
//! IDs, so undo, sorting and a refresh cannot redirect an edit to a neighbor.
use super::*;
use pairing::{Change, Edit};
use table::Projection;

mod manage;
mod paste;
pub(in crate::desktop) use paste::Draft as Paste;
mod labels;
pub(in crate::desktop) use labels::Draft as Labels;
pub(super) use labels::picker;
pub(in crate::desktop) use manage::Draft as Manager;

const HEAD: f32 = 205.;
const WIDTH: f32 = 110.;
const STEP: f32 = 30.;

#[derive(Default)]
pub(super) struct Cursor {
    attribute: Option<Id>,
    pub(super) pair: Option<(Id, Id)>,
    offset: Vec2,
    visible: usize,
    reveal: bool,
}

fn visible_offset(old: f32, n: usize, step: f32, view: f32) -> f32 {
    let start = n as f32 * step;
    let end = (start + step - view.max(step)).max(0.);
    old.clamp(end.min(start), start)
}
fn toggle(pair: (Id, Id), tag: &str, has: bool) -> Edit {
    Edit::Apply(Change {
        pairs: vec![pair],
        kind: (!has).then(|| tag.to_owned()),
    })
}

impl Cursor {
    pub(super) fn sync(&mut self, p: &Projection) -> Option<(usize, usize)> {
        if self.attribute != Some(p.attribute) {
            *self = Self {
                attribute: Some(p.attribute),
                ..Default::default()
            };
        }
        if p.rows.is_empty() || p.columns.is_empty() {
            self.pair = None;
            return None;
        }
        let (x, y) = self.pair.unwrap_or((-1, -1));
        let i = p.rows.iter().position(|v| v.0 == x).unwrap_or_default();
        let j = p.columns.iter().position(|v| v.0 == y).unwrap_or_default();
        self.pair = Some((p.rows[i].0, p.columns[j].0));
        Some((i, j))
    }
    fn key(&mut self, p: &Projection, tag: &str, key: Key, command: bool) -> Option<Edit> {
        let (mut i, mut j) = self.sync(p)?;
        let (x, y) = self.pair?;
        let old = p.value(x, y);
        let step = self.visible.max(1);
        let (bottom, right) = (p.rows.len() - 1, p.columns.len() - 1);
        if command && !matches!(key, Key::Home | Key::End) {
            return None;
        }
        match key {
            Key::ArrowUp => i = i.saturating_sub(1),
            Key::ArrowDown => i = (i + 1).min(bottom),
            Key::ArrowLeft => j = j.saturating_sub(1),
            Key::ArrowRight => j = (j + 1).min(right),
            Key::Home => {
                j = 0;
                if command {
                    i = 0;
                }
            }
            Key::End => {
                j = right;
                if command {
                    i = bottom;
                }
            }
            Key::PageUp => i = i.saturating_sub(step),
            Key::PageDown => i = i.saturating_add(step).min(bottom),
            Key::Space => return Some(toggle((x, y), tag, old.is_some())),
            Key::Delete if old.is_some() => return Some(toggle((x, y), tag, true)),
            Key::Enter | Key::F2 => {
                return Some(Edit::Rename((x, y), old.unwrap_or(tag).to_owned()));
            }
            _ => return None,
        }
        self.pair = Some((p.rows[i].0, p.columns[j].0));
        self.reveal = true;
        None
    }

    pub(super) fn show(&mut self, ui: &mut Ui, view: &pairing::View<'_>) -> Option<Edit> {
        let p = view.projection;
        let db = view.db;
        let Some((i, j)) = self.sync(p) else {
            ui.label(subtle(
                "Добавьте записи в оба классификатора, чтобы связать их.",
            ));
            return None;
        };
        let (x, y) = self.pair?;
        let mark = match p.value(x, y) {
            None => "Нет связи",
            Some("") => "Есть связь",
            Some(s) => s,
        };
        ui.add(
            egui::Label::new(subtle(format!(
                "{}  →  {}   ·   {}",
                db.label(x),
                db.label(y),
                mark
            )))
            .truncate(),
        )
        .on_hover_text(format!("#{x}  →  #{y}  ·  {mark}"));
        let head = HEAD.min((ui.available_width() - WIDTH - 18.).max(95.));
        let mut widths = vec![WIDTH; p.columns.len() + 1];
        widths[0] = head;
        let mut scroll = ScrollArea::both().id_salt(("projection-body", p.attribute));
        let avail = ui.available_size();
        let height = avail.y - STEP - 14.;
        self.visible = ((height / STEP).floor().max(1.) as usize)
            .saturating_sub(1)
            .max(1);
        if self.reveal {
            self.reveal = false;
            scroll = scroll.scroll_offset(vec2(
                visible_offset(self.offset.x, j, WIDTH, avail.x - head - 14.),
                visible_offset(self.offset.y, i, STEP, height),
            ));
        }
        let mut chosen = None;
        let mut result = None;
        let spacing = ui.spacing().item_spacing;
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        self.offset =
            table::grid_offset(ui, scroll, &widths, 1, p.rows.len(), |ui, row, col, w| {
                if row == 0 && col == 0 {
                    cell(ui, view.names[0], w, 0, false, true);
                } else if row == 0 {
                    let id = p.columns[col - 1].0;
                    let r = cell(ui, db.label(id), w, 0, id == y, true);
                    if r.clicked() {
                        chosen = Some((x, id));
                    }
                    r.on_hover_text(format!("{} (#{id})", db.label(id)));
                } else if col == 0 {
                    let (id, depth) = p.rows[row - 1];
                    let r = cell(ui, db.label(id), w, depth, id == x, true);
                    if r.clicked() {
                        chosen = Some((id, y));
                    }
                    r.on_hover_text(format!("{} (#{id})", db.label(id)));
                } else {
                    let pair = (p.rows[row - 1].0, p.columns[col - 1].0);
                    let old = p.value(pair.0, pair.1);
                    let label = match old {
                        None => "",
                        Some("") => "",
                        Some(text) => text,
                    };
                    let active = pair == (x, y);
                    let r = cell(ui, label, w, 0, active || old.is_some(), false);
                    if old == Some("") {
                        let center = r.rect.center();
                        ui.painter().circle_stroke(
                            center,
                            7.5,
                            Stroke::new(1.0_f32, palette().accent),
                        );
                        glyph(
                            ui.painter(),
                            egui::Rect::from_center_size(center, Vec2::splat(13.)),
                            palette().accent,
                            Glyph::Check,
                        );
                    }
                    if active {
                        ui.painter().rect_stroke(
                            r.rect.shrink(1.),
                            2.,
                            Stroke::new(1.7_f32, palette().accent),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if r.clicked() || r.secondary_clicked() {
                        chosen = Some(pair);
                        result = Some(if r.secondary_clicked() {
                            Edit::Rename(pair, old.unwrap_or(view.tag).to_owned())
                        } else {
                            toggle(pair, view.tag, old.is_some())
                        });
                    }
                    r.on_hover_text(format!(
                        "{}  →  {}\n{}",
                        db.label(pair.0),
                        db.label(pair.1),
                        match old {
                            None => "Добавить связь",
                            Some("") => "Без метки",
                            Some(s) => s,
                        }
                    ));
                }
            });
        ui.spacing_mut().item_spacing = spacing;
        if let Some(pair) = chosen {
            self.pair = Some(pair);
        }
        result
    }
}
impl Editor {
    pub(super) fn commit_matrix(&mut self, a: Id, edit: Edit) {
        match edit {
            Edit::Apply(change) => {
                self.edit("Матричные связи", |p| {
                    p.db.link_many(a, &change.pairs, change.kind.as_deref())
                });
            }
            Edit::Rename(pair, text) => {
                self.dialog = Some(Dialog::Data(Form::Link {
                    attr: a,
                    pair,
                    text,
                }))
            }
        }
    }

    pub(in crate::desktop) fn matrix_keys(&mut self, ctx: &Context) {
        if self.catalog.mode != ProjectionMode::Grid {
            return;
        }
        let a = self.catalog.projection;
        let db = &self.doc.project().db;
        let Some(r) = db
            .rows("element_list_properties")
            .iter()
            .find(|r| r.live() && r.attr() == a)
        else {
            return;
        };
        let p = table::Projection::get(
            &mut self.catalog.matrix,
            db,
            self.doc.revision(),
            a,
            r.id("QUALIFIER1"),
            r.id("QUALIFIER2"),
        );
        self.catalog.grid.sync(p);
        if let Some(text) = ctx.input_mut(|input| {
            let index = input
                .events
                .iter()
                .position(|event| matches!(event, egui::Event::Paste(_)))?;
            if let egui::Event::Paste(s) = input.events.remove(index) {
                Some(s)
            } else {
                None
            }
        }) {
            self.receive_matrix_paste(a, &text);
            return;
        }
        let copy = ctx.input(|i| {
            let shift = i
                .events
                .iter()
                .find_map(|e| match e {
                    egui::Event::Key {
                        key: Key::C,
                        modifiers,
                        ..
                    } => Some(modifiers.shift),
                    _ => None,
                })
                .unwrap_or(i.modifiers.shift);
            i.events
                .iter()
                .any(|e| match e {
                    egui::Event::Key {
                        key: Key::C,
                        modifiers,
                        pressed: true,
                        repeat: false,
                        ..
                    } => modifiers.command && !modifiers.alt,
                    egui::Event::Copy => true,
                    _ => false,
                })
                .then_some(shift)
        });
        if let Some(all) = copy {
            self.copy_matrix(ctx, all);
            return;
        }
        let actions = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::Key {
                        key,
                        modifiers,
                        pressed: true,
                        repeat,
                        ..
                    } if !modifiers.alt
                        && !modifiers.shift
                        && (!repeat
                            || !matches!(key, Key::Space | Key::Enter | Key::F2 | Key::Delete)) =>
                    {
                        Some((*key, modifiers.command))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        });
        for (key, cmd) in actions {
            if let Some(edit) = self.catalog.grid.key(p, &self.catalog.connection, key, cmd) {
                if key == Key::Enter {
                    // The form is drawn later in this very frame. Do not let
                    // the opening Enter submit the editor immediately.
                    ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
                }
                self.commit_matrix(a, edit);
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opening_enter_does_not_confirm_or_create_a_link() {
        let mut p = Project::demo();
        let a = p.add_catalog("Роли").unwrap();
        let b = p.add_catalog("Документы").unwrap();
        p.add_item(a, -1, "Эксперт").unwrap();
        p.add_item(b, -1, "Счёт").unwrap();
        let id = p.add_column(a, "Вход", "ElementList", b).unwrap();
        let ctx = Context::default();
        theme::install(&ctx);
        let mut ed = Editor::new(Preferences::default());
        ed.doc = Session::new(p, true);
        ed.switch(View::Matrix);
        ed.select_data_source(id);
        let event = egui::Event::Key {
            key: Key::Enter,
            physical_key: Some(Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = ctx.run(
            egui::RawInput {
                events: vec![event],
                ..Default::default()
            },
            |ctx| {
                if ed.dialog.is_none() {
                    ed.keys(ctx);
                }
                ed.show_dialog(ctx);
            },
        );
        assert!(matches!(ed.dialog,Some(Dialog::Data(Form::Link{attr,..})) if attr==id));
        assert_eq!(ed.doc.project().db.matrix_info()[0].links, 0);
    }
    fn sample() -> Projection {
        Projection {
            attribute: 57,
            revision: 0,
            rows: vec![(20, 0), (30, 1), (40, 0)],
            columns: vec![(33, 0), (39, 0)],
            links: vec![((20, 33), "Заказ".into()), ((40, 39), String::new())],
        }
    }
    #[test]
    fn cursor_tracks_a_record_pair_after_refresh_reorder_and_undo() {
        let mut g = Cursor::default();
        let mut p = sample();
        assert_eq!(g.sync(&p), Some((0, 0)));
        g.key(&p, "", Key::ArrowRight, false);
        g.key(&p, "", Key::ArrowDown, false);
        assert_eq!(g.pair, Some((30, 39)));
        p.rows.swap(0, 1);
        p.columns.reverse();
        p.revision = 1;
        assert_eq!(g.sync(&p), Some((0, 0)));
        assert_eq!(g.pair, Some((30, 39)));
        p.rows.swap(0, 1);
        p.columns.reverse();
        p.revision = 2;
        assert_eq!(g.sync(&p), Some((1, 1)));
        assert_eq!(g.pair, Some((30, 39)));
        p.attribute = 58;
        assert_eq!(g.sync(&p), Some((0, 0)));
        p.rows.clear();
        assert!(g.key(&p, "", Key::Space, false).is_none());
        assert_eq!(g.pair, None);
    }
    #[test]
    fn paging_and_edges_stop_at_the_last_cell_and_scroll_just_enough() {
        let mut c = Cursor {
            visible: 2,
            ..Default::default()
        };
        let p = sample();
        c.sync(&p);
        c.visible = 2;
        c.key(&p, "", Key::PageDown, false);
        assert_eq!(c.pair, Some((40, 33)));
        c.key(&p, "", Key::End, false);
        assert_eq!(c.pair, Some((40, 39)));
        c.key(&p, "", Key::Home, true);
        assert_eq!(c.pair, Some((20, 33)));
        c.key(&p, "", Key::End, true);
        assert_eq!(c.pair, Some((40, 39)));
        c.key(&p, "", Key::PageUp, false);
        assert_eq!(c.pair, Some((20, 39)));
        assert_eq!(visible_offset(0., 2, 30., 60.), 30.);
        assert_eq!(visible_offset(55., 2, 30., 60.), 55.);
        assert_eq!(visible_offset(85., 2, 30., 60.), 60.);
        assert_eq!(visible_offset(85., 1, 30., 0.), 30.);
    }
    #[test]
    fn toggle_delete_and_edit_preserve_the_cell_identity_and_old_label() {
        let mut g = Cursor::default();
        let p = sample();
        let Some(Edit::Rename(pair, text)) = g.key(&p, "Не менять", Key::F2, false) else {
            panic!()
        };
        assert_eq!((pair, text.as_str()), ((20, 33), "Заказ"));
        let Some(Edit::Apply(ch)) = g.key(&p, "", Key::Space, false) else {
            panic!()
        };
        assert!(ch.kind.is_none());
        assert_eq!(ch.pairs, [(20, 33)]);
        g.key(&p, "", Key::ArrowDown, false);
        assert!(g.key(&p, "", Key::Delete, false).is_none());
        let Some(Edit::Apply(ch)) = g.key(&p, "A", Key::Space, false) else {
            panic!()
        };
        assert_eq!(ch.kind.as_deref(), Some("A"));
        assert_eq!(ch.pairs, [(30, 33)]);
        g.key(&p, "", Key::End, true);
        let Some(Edit::Rename((40, 39), s)) = g.key(&p, "A", Key::Enter, false) else {
            panic!()
        };
        assert_eq!(s, "");
    }
}
