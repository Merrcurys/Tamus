//! Quick controls from the sector context menu. Keep the point from
//! the right click while the pointer moves through the menu.
use super::*;

enum Command {
    Hide(bool),
    Transparent(bool),
    Leader(bool),
    Place,
}

impl Editor {
    pub(in crate::desktop) fn automatic_path(&mut self, id: Id) {
        let Some(mut page) = self.doc.page().cloned() else {
            return;
        };
        let Some(a) = page.arrows.iter_mut().find(|a| a.id == id) else {
            return;
        };
        a.reroute();
        page.separate_arrow(id);
        if self.doc.page() != Some(&page) {
            self.edit_page("Автомаршрут", |p| *p = page);
        }
    }

    fn caption_command(&mut self, id: Id, command: Command, geometry: &ArrowGeometry) {
        let Some(original) = self.doc.page().and_then(|d| d.arrow(id)) else {
            return;
        };
        if original.name.trim().is_empty() {
            return;
        }
        let mut next = original.clone();
        let name = match command {
            Command::Hide(value) => {
                next.hidden = value;
                if value {
                    "Скрыть подпись"
                } else {
                    "Показать подпись"
                }
            }
            _ if original.hidden => return,
            Command::Transparent(value) => {
                next.transparent = value;
                "Фон подписи"
            }
            Command::Place => {
                next.reset_caption();
                "Автопозиция подписи"
            }
            Command::Leader(value) => {
                let point = self
                    .canvas
                    .menu_point
                    .unwrap_or_else(|| geometry.label.center());
                // A click on text projects onto the nearest part of the
                // line. An explicit choice also pins an automatic caption.
                next.fix_label(geometry.label, None);
                next.leader = value;
                next.leader_at = if value {
                    geometry.leader_position(point)
                } else {
                    0.
                };
                if value {
                    "Поставить выноску"
                } else {
                    "Убрать выноску"
                }
            }
        };
        if &next != original {
            self.edit_page(name, |p| {
                if let Some(a) = p.arrows.iter_mut().find(|a| a.id == id) {
                    *a = next;
                }
            });
        }
    }

    pub(super) fn arrow_actions(&mut self, ui: &mut Ui, id: Id) {
        let Some(page) = self.doc.page() else { return };
        let Some(a) = page.arrow(id) else { return };
        ui.separator();
        let mut command = None;
        if !a.name.trim().is_empty() {
            let computed;
            let paths = if let Some(paths) = self.canvas.geometry(&self.doc) {
                paths
            } else {
                computed = page.arrow_geometry();
                &computed
            };
            let Some(g) = paths.iter().find(|g| g.id == id) else {
                return;
            };
            let mut shown = !a.hidden;
            if ui.checkbox(&mut shown, "Показывать подпись").changed() {
                command = Some(Command::Hide(!shown));
            }
            if !a.hidden {
                let mut leader = g.leader.is_some();
                if ui
                    .checkbox(&mut leader, "Выноска (тильда)")
                    .on_hover_text("Соединить подпись с местом щелчка на линии")
                    .changed()
                {
                    command = Some(Command::Leader(leader));
                }
                let mut transparent = a.transparent;
                if ui.checkbox(&mut transparent, "Прозрачный фон").changed() {
                    command = Some(Command::Transparent(transparent));
                }
                if (a.label.is_some() || a.leader) && ui.button("Автопозиция подписи").clicked()
                {
                    command = Some(Command::Place);
                }
            }
            if let Some(cmd) = command {
                let g = g.clone();
                self.caption_command(id, cmd, &g);
                ui.close();
                return;
            }
        }
        self.arrow_appearance(ui, id);
        if ui
            .button("Автомаршрут")
            .on_hover_text("Перестроить эту стрелку с учётом соседних линий")
            .clicked()
        {
            self.automatic_path(id);
            ui.close();
        }
        ui.separator();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> (Editor, ArrowGeometry) {
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let geometry = app.doc.page().unwrap().arrow_geometry().remove(0);
        (app, geometry)
    }
    #[test]
    fn label_menu_remembers_exact_origin_and_separates_visibility_from_leader() {
        let (mut app, g) = example();
        let id = g.id;
        let old = app.doc.page().unwrap().clone();
        let q = g.points[0] + (g.points[1] - g.points[0]) * 0.31;
        app.canvas.menu_point = Some(q);
        app.canvas.cursor = Some(Point::new(690., 290.));
        app.caption_command(id, Command::Leader(true), &g);
        let a = app.doc.page().unwrap().arrow(id).unwrap();
        assert_eq!(a.label, Some(g.label));
        assert!(a.leader && (a.leader_at - g.leader_position(q)).abs() < 0.0001);
        let on = a.clone();
        app.caption_command(id, Command::Hide(true), &g);
        let rev = app.doc.revision();
        app.caption_command(id, Command::Leader(false), &g);
        assert_eq!(app.doc.revision(), rev);
        assert!(app.doc.page().unwrap().arrow(id).unwrap().hidden);
        app.caption_command(id, Command::Hide(false), &g);
        assert_eq!(app.doc.page().unwrap().arrow(id), Some(&on));
        app.caption_command(id, Command::Transparent(!on.transparent), &g);
        let file = app.project().rsf().unwrap();
        let p = Project::from_rsf(&file).unwrap();
        let reopened = p.page(old.id).unwrap().arrow(id).unwrap();
        assert!(reopened.leader);
        assert_ne!(reopened.transparent, on.transparent);
        assert!((reopened.leader_at - on.leader_at).abs() < 0.001);
        assert_eq!(reopened.label, on.label);
        for _ in 0..4 {
            assert!(app.doc.undo());
        }
        assert_eq!(app.doc.page(), Some(&old));
    }

    #[test]
    fn removing_an_automatic_callout_pins_its_position_and_reset_releases_it() {
        let (mut app, mut g) = example();
        let id = g.id;
        g.label = Rect::new(125., 100., 72., 36.);
        g.leader = Some(0.7);
        app.caption_command(id, Command::Leader(false), &g);
        let a = app.doc.page().unwrap().arrow(id).unwrap();
        assert_eq!(a.label, Some(g.label));
        assert!(!a.leader);
        app.caption_command(id, Command::Place, &g);
        let a = app.doc.page().unwrap().arrow(id).unwrap();
        assert!(a.label.is_none() && !a.leader);
    }
}
