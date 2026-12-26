//! Resolve one missing parent/child connection without guessing from a caption.
use super::*;
use egui::{Align2, ScrollArea, Sense};
use tamus::Model;

struct Candidate {
    port: Port,
    label: String,
    detail: String,
    points: Vec<Point>,
}

impl Candidate {
    fn build(d: &Page, p: Port) -> Option<Self> {
        let a = d.arrow(p.arrow)?;
        let label = if a.name.trim().is_empty() {
            "Без названия"
        } else {
            a.name.trim()
        };
        let other = a.ends()[1 - p.end];
        let detail = match other {
            End::Block(id, _, _) => d
                .block(id)
                .map(|b| {
                    let arrow = if p.end == 1 { "←" } else { "→" };
                    format!("{arrow} {}", b.name)
                })
                .unwrap_or_default(),
            End::Border(..) => "Граница листа".into(),
            End::Joint(..) => "Ветвление".into(),
            End::Free(_) => "Свободный конец".into(),
        };
        Some(Self {
            port: p,
            label: label.to_owned(),
            detail,
            points: d.route(a),
        })
    }

    fn caption(&self) -> String {
        format!(
            "{}   ·   {}   ·   #{}",
            self.label, self.detail, self.port.arrow
        )
    }
}

/// Geometry is cached while the modal is open. Redrawing a hover or selection
/// never recomputes routes and never mutates the actual model.
struct Diagram {
    page: Id,
    name: String,
    paths: Vec<Vec<Point>>,
}

impl Diagram {
    fn build(m: &Model, page: Id, candidates: &[Candidate]) -> Option<Self> {
        let d = m.pages.get(&page)?;
        let name = m.tree().iter().find(|n| n.id == page).map_or_else(
            || format!("Лист #{page}"),
            |n| format!("{}   ·   {}", n.code, n.name),
        );
        let paths = d
            .arrows
            .iter()
            .filter(|a| !candidates.iter().any(|c| c.port.arrow == a.id))
            .map(|a| d.route(a))
            .collect();
        Some(Self { page, name, paths })
    }

    fn paint(
        &self,
        ui: &mut Ui,
        d: &Page,
        entries: &[Candidate],
        selected: Option<usize>,
        height: f32,
    ) -> Option<usize> {
        let width = ui.available_width();
        let (heading, _) = ui.allocate_exact_size(vec2(width, 21.), Sense::hover());
        label_at(
            ui,
            heading.left_center(),
            heading.right(),
            &self.name,
            14.,
            true,
            palette().ink,
        );
        let (outer, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
        let p = ui.painter_at(outer);
        p.rect_filled(outer, 6., palette().base);
        let area = d.area();
        let inner = outer.shrink(12.);
        let scale = (inner.width() / area.w as f32).min(inner.height() / area.h as f32);
        let frame = egui::Rect::from_center_size(
            inner.center(),
            vec2(area.w as f32, area.h as f32) * scale,
        );
        let at = |q: Point| frame.min + vec2(q.x as f32, q.y as f32) * scale;
        let line = |pts: &[Point], color: Color, w: f32| {
            if pts.len() > 1 {
                p.line(pts.iter().map(|&v| at(v)).collect(), Stroke::new(w, color));
            }
        };
        p.rect(
            frame,
            0.,
            palette().paper,
            Stroke::new(1_f32, palette().line),
            StrokeKind::Inside,
        );
        for path in &self.paths {
            line(path, palette().muted.gamma_multiply(0.42), 1.);
        }
        for (i, b) in d.blocks.iter().enumerate() {
            let r = egui::Rect::from_min_max(at(b.rect.min()), at(b.rect.max()));
            p.rect(
                r,
                2.,
                palette().base,
                Stroke::new(1_f32, palette().muted),
                StrokeKind::Inside,
            );
            if r.width() > 21. && r.height() >= 13. {
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    (i + 1).to_string(),
                    bold_font(11.),
                    palette().muted,
                );
            }
        }
        let hovered = response.hover_pos().and_then(|pos| {
            let v = (pos - frame.min) / scale;
            entries
                .iter()
                .enumerate()
                .filter_map(|(i, row)| {
                    let (_, _, dist) =
                        routing::nearest_segment(&row.points, Point::new(v.x as f64, v.y as f64))?;
                    (dist * scale as f64 <= 7.).then_some((i, dist))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|v| v.0)
        });
        let active = hovered.or(selected);
        for (i, row) in entries.iter().enumerate() {
            if Some(i) != active {
                line(&row.points, palette().ocean, 1.8);
            }
        }
        if let Some(row) = active.and_then(|i| entries.get(i)) {
            line(&row.points, palette().accent, 2.8);
            if let Some(pair) = row.points.windows(2).next_back() {
                let end = at(pair[1]);
                let v = (end - at(pair[0])).normalized();
                p.add(egui::Shape::convex_polygon(
                    vec![
                        end,
                        end - v * 8. + v.rot90() * 3.8,
                        end - v * 8. - v.rot90() * 3.8,
                    ],
                    palette().accent,
                    Stroke::NONE,
                ));
            }
            if let Some(q) = if row.port.end == 0 {
                row.points.first()
            } else {
                row.points.last()
            } {
                p.circle(
                    at(*q),
                    4.3,
                    palette().paper,
                    Stroke::new(2_f32, palette().accent),
                );
            }
        }
        if let Some(i) = hovered {
            let clicked = response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(entries[i].caption())
                .clicked();
            if clicked {
                return Some(i);
            }
        }
        None
    }
}

pub(in crate::desktop) struct Form {
    source: Candidate,
    candidates: Vec<Candidate>,
    selected: Option<usize>,
    diagrams: [Diagram; 2],
    reuse: Option<Port>,
}

impl Form {
    fn build(m: &Model, port: Port) -> Option<Self> {
        let idx = Interfaces::new(m);
        if idx.state(port) != Interface::Missing {
            return None;
        }
        let page = idx.neighbour(port)?;
        let source = Candidate::build(m.pages.get(&port.page)?, port)?;
        let other = m.pages.get(&page)?;
        let reuse = idx.same_stream(port);
        let mut candidates = idx
            .candidates(port)
            .into_iter()
            .filter_map(|p| Candidate::build(other, p))
            .collect::<Vec<_>>();
        candidates.sort_by_key(|r| (Some(r.port) != reuse, r.label != source.label, r.port.arrow));
        let selected = (candidates.len() == 1 || reuse.is_some()).then_some(0);
        let diagrams = [
            Diagram::build(m, port.page, std::slice::from_ref(&source))?,
            Diagram::build(m, page, &candidates)?,
        ];
        Some(Self {
            source,
            candidates,
            selected,
            diagrams,
            reuse,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Pair(Port),
    Continue,
    Tunnel,
}

impl Editor {
    pub(in crate::desktop) fn open_pair(&mut self, port: Port) {
        if let Some(f) = self
            .project()
            .model(port.page)
            .and_then(|m| Form::build(m, port))
        {
            self.dialog = Some(Dialog::Levels(Action::Pair(Box::new(f))));
        } else {
            self.notify("У этого конца уже нет пропущенной связи");
        }
    }

    fn connect_across(&mut self, port: Port, choice: Choice) {
        let result = self.edit("Согласование стрелок", |p| {
            let m = p.model(port.page).context("Нет модели")?;
            ensure!(
                Interfaces::new(m).state(port) == Interface::Missing,
                "Связь уже изменилась"
            );
            match choice {
                Choice::Pair(other) => {
                    p.link_ports(port, other)?;
                    Ok(None)
                }
                Choice::Continue => p.continue_arrow(port).map(Some),
                Choice::Tunnel => {
                    let a = p
                        .page_mut(port.page)
                        .and_then(|d| d.arrows.iter_mut().find(|a| a.id == port.arrow))
                        .context("Нет стрелки")?;
                    a.tunnel[port.end] = 3;
                    Ok(None)
                }
            }
        });
        if let Some(dest) = result {
            if let Some(q) = dest {
                self.go(q.page, Some(Selection::Arrow(q.arrow)));
                self.notify("Продолжение создано. Подключите свободный конец");
            } else if choice == Choice::Tunnel {
                self.notify("Установлен локальный туннель");
            } else {
                self.notify("Стрелки связаны. Названия на обоих листах сохранены");
            }
        }
    }

    pub(super) fn pair_dialog(&mut self, ui: &mut Ui, form: &mut Form) -> bool {
        let screen = ui.ctx().screen_rect();
        let compact = screen.height() < 675.;
        ui.set_width((screen.width() - 96.).clamp(490., 780.));
        if compact {
            ui.spacing_mut().item_spacing.y = 4.;
        }
        let Some(m) = self.project().model(form.source.port.page) else {
            return false;
        };
        let [left, right] = &form.diagrams;
        let (Some(a), Some(b)) = (m.pages.get(&left.page), m.pages.get(&right.page)) else {
            return false;
        };
        ui.heading("Сопоставить стрелки");
        let text = format!("{}   ·   #{}", form.source.label, form.source.port.arrow);
        let height = (screen.height() * 0.26).clamp(115., 218.);
        ui.columns(2, |cols| {
            left.paint(
                &mut cols[0],
                a,
                std::slice::from_ref(&form.source),
                Some(0),
                height,
            );
            if let Some(i) = right.paint(&mut cols[1], b, &form.candidates, form.selected, height) {
                form.selected = Some(i);
            }
        });
        ui.horizontal(|ui| {
            ui.label(subtle("Исходная стрелка"));
            ui.add(egui::Label::new(bold(text, 14.).color(palette().accent)).truncate());
        });
        ui.separator();
        if form.candidates.is_empty() {
            ui.label("На соседнем листе нет подходящих свободных стрелок. Можно создать продолжение или обозначить конец как локальный туннель.");
        } else {
            ui.label("Выберите продолжение на правой схеме или в списке. Подписи на обоих листах сохранятся.");
            ScrollArea::vertical()
                .id_salt((
                    "pair ports",
                    form.source.port.page,
                    form.source.port.arrow,
                    form.source.port.end,
                ))
                .auto_shrink([false, true])
                .max_height((screen.height() - height - 292.).clamp(70., 170.))
                .show_rows(ui, 25., form.candidates.len(), |ui, range| {
                    for i in range {
                        let c = &form.candidates[i];
                        let title = c.caption();
                        let selected = form.selected == Some(i);
                        let response = ui
                            .add_sized(
                                vec2(ui.available_width(), 25.),
                                egui::Button::selectable(selected, &title).truncate(),
                            )
                            .on_hover_text(&title);
                        if response.clicked() {
                            form.selected = Some(i);
                        }
                    }
                });
        }
        ui.separator();
        let mut choice = None;
        let mut cancel = false;
        ui.horizontal_wrapped(|ui| {
            if !form.candidates.is_empty() {
                ui.add_enabled_ui(form.selected.is_some(), |ui| {
                    if primary(ui, "Связать").clicked()
                        && let Some(i) = form.selected
                    {
                        choice = Some(Choice::Pair(form.candidates[i].port));
                    }
                });
            }
            if form.reuse.is_none() {
                let response = if form.candidates.is_empty() {
                    primary(ui, "Создать продолжение")
                } else {
                    ui.button("Создать продолжение")
                };
                if response
                    .on_hover_text("Добавить новый отрезок со свободным концом на соседнем листе")
                    .clicked()
                {
                    choice = Some(Choice::Continue);
                }
            }
            if ui
                .button("Локальный туннель")
                .on_hover_text("Оставить стрелку только на этом листе")
                .clicked()
            {
                choice = Some(Choice::Tunnel);
            }
            cancel = ui.button("Отмена").clicked();
        });
        if let Some(c) = choice {
            self.connect_across(form.source.port, c);
            false
        } else {
            !cancel
        }
    }
}

#[cfg(any(test, feature = "screenshot"))]
fn unpaired(p: &mut Project) -> Option<(Port, Port)> {
    let m = p.models.first()?;
    let arrow = m.pages[&m.root]
        .arrows
        .iter()
        .find(|a| matches!(a.b, End::Block(_, Side::Top, _)))?;
    let first = Port::new(m.root, arrow.id, 1);
    let next = p.unlink_ports(first).ok()?;
    for q in [first, next] {
        let d = p.page_mut(q.page)?;
        d.arrows.iter_mut().find(|a| a.id == q.arrow)?.tunnel[q.end] = 0;
    }
    Some((first, next))
}

#[cfg(feature = "screenshot")]
impl Editor {
    pub(in crate::desktop) fn test_pair(&mut self) {
        if let Some(Some((first, _))) =
            self.edit("Проверка соединения", |p| Ok(unpaired(p)))
        {
            self.go(first.page, Some(Selection::Arrow(first.arrow)));
            self.open_pair(first);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tamus::validate::Rule;

    fn start() -> (Project, Port, Port) {
        let mut p = Project::demo();
        let (source, other) = unpaired(&mut p).unwrap();
        (p, source, other)
    }

    #[test]
    fn separate_names_are_preserved_on_both_sheets_and_reopen() {
        for reverse in [false, true] {
            let (mut p, a, b) = start();
            let id = p.allocate();
            let arrow = p
                .page_mut(b.page)
                .unwrap()
                .arrows
                .iter_mut()
                .find(|r| r.id == b.arrow)
                .unwrap();
            arrow.stream = id;
            arrow.name = "Требования".into();
            let (src, dst) = if reverse { (b, a) } else { (a, b) };
            let form = Form::build(&p.models[0], src).unwrap();
            assert_eq!(form.selected, Some(0));
            assert_eq!(form.candidates[0].port, dst);
            assert!(form.reuse.is_none());
            let mut app = Editor::new(Preferences::default());
            app.doc = Session::new(p.clone(), true);
            app.open_pair(src);
            assert!(matches!(app.dialog, Some(Dialog::Levels(Action::Pair(_)))));
            assert!(!app.doc.dirty());
            app.dialog = None;
            app.connect_across(src, Choice::Pair(dst));
            assert!(app.doc.dirty());
            let stored = Project::from_rsf(&app.project().rsf().unwrap()).unwrap();
            let idx = Interfaces::new(&stored.models[0]);
            assert_eq!(idx.state(a), Interface::Linked(b));
            assert_eq!(idx.state(b), Interface::Linked(a));
            assert_eq!(
                stored.page(a.page).unwrap().arrow(a.arrow).unwrap().name,
                "Регламент"
            );
            assert_eq!(
                stored.page(b.page).unwrap().arrow(b.arrow).unwrap().name,
                "Требования"
            );
            assert!(
                !stored.models[0]
                    .issues()
                    .iter()
                    .any(|i| i.rule == Rule::MissingContinuation)
            );
            assert!(app.doc.undo() && !app.doc.dirty());
            assert_eq!(p.models, app.project().models);
            assert!(app.doc.redo());
            let before = app.doc.revision();
            app.connect_across(src, Choice::Tunnel);
            assert_eq!(app.doc.revision(), before);
        }
    }

    #[test]
    fn equal_names_are_not_a_match_and_two_matching_streams_are_ambiguous() {
        let (mut p, a, b) = start();
        let mut duplicate = p.page(b.page).unwrap().arrow(b.arrow).unwrap().clone();
        duplicate.id = p.allocate();
        duplicate.a = End::Border(Side::Top, 0.65);
        duplicate.reroute();
        let other_id = duplicate.id;
        p.page_mut(b.page).unwrap().arrows.push(duplicate);
        for same in [true, false] {
            if !same {
                let one = p.allocate();
                let two = p.allocate();
                for arrow in &mut p.page_mut(b.page).unwrap().arrows {
                    if arrow.id == b.arrow {
                        arrow.stream = one;
                    }
                    if arrow.id == other_id {
                        arrow.stream = two;
                    }
                }
            }
            let form = Form::build(&p.models[0], a).unwrap();
            assert_eq!(form.candidates.len(), 2);
            assert_eq!(form.candidates[0].label, form.candidates[1].label);
            assert!(form.reuse.is_none() && form.selected.is_none());
        }
        let q = Port::new(b.page, other_id, b.end);
        p.link_ports(a, q).unwrap();
        let idx = Interfaces::new(&p.models[0]);
        assert_eq!(idx.state(q), Interface::Linked(a));
        assert_eq!(idx.state(b), Interface::Missing);
    }

    #[test]
    fn no_candidate_offers_a_new_segment_or_a_tunnel() {
        let (mut p, a, b) = start();
        p.page_mut(b.page)
            .unwrap()
            .arrows
            .retain(|r| r.id != b.arrow);
        let form = Form::build(&p.models[0], a).unwrap();
        assert!(form.candidates.is_empty());
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(p, true);
        app.connect_across(a, Choice::Tunnel);
        assert_eq!(
            Interfaces::new(app.doc.model().unwrap()).state(a),
            Interface::Hidden
        );
        assert!(app.doc.undo());
        app.connect_across(a, Choice::Continue);
        assert_eq!(app.doc.page_id(), b.page);
        let linked = Interfaces::new(app.doc.model().unwrap())
            .state(a)
            .paired()
            .unwrap();
        assert_eq!(app.doc.selected(), Some(Selection::Arrow(linked.arrow)));
        assert!(app.doc.undo() && !app.doc.dirty());
    }
}
