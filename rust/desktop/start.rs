//! First launch, built-in projects and local file history.
use super::*;
use egui::{Align, Align2, Frame, Layout, Rect as BoxRect, ScrollArea, Sense};
use tamus::templates::Example;

const WIDTH: f32 = 1060.;
fn inset(w: f32) -> f32 {
    ((w - WIDTH) / 2.).max(26.)
}

fn example_art(ui: &Ui, r: BoxRect, example: Example, hover: bool) {
    use Example::*;
    let (wash, accent, tint) = match example {
        Order => (
            tone([231, 241, 255], [32, 54, 84]),
            palette().accent,
            tone([174, 208, 255], [62, 103, 163]),
        ),
        Helpdesk => (
            tone([222, 247, 241], [22, 57, 57]),
            palette().ocean,
            tone([139, 222, 202], [34, 109, 96]),
        ),
        Team => (
            tone([241, 235, 255], [50, 42, 78]),
            tone([108, 66, 182], [198, 169, 255]),
            tone([202, 180, 254], [93, 73, 148]),
        ),
        Cost => (
            tone([255, 239, 222], [64, 44, 38]),
            tone([174, 77, 21], [255, 179, 110]),
            tone([255, 188, 128], [133, 79, 45]),
        ),
    };
    let p = ui.painter().with_clip_rect(ui.clip_rect().intersect(r));
    p.rect_filled(r, 9., wash);
    let s = (r.width() / 202.).min(r.height() / 104.).min(1.3);
    let pt = |x, y| r.center() + vec2(x, y) * s;
    let rect = |x, y, w, h| BoxRect::from_center_size(pt(x, y), vec2(w, h) * s);
    let line = Stroke::new(s * 1.6, accent);
    for a in -9..=9 {
        for b in -4..=4 {
            p.circle_filled(
                pt(a as f32 * 14., b as f32 * 14.),
                s * 0.88,
                accent.gamma_multiply(if hover { 0.25 } else { 0.16 }),
            );
        }
    }
    let panel = |x, y, w, h, radius, fill| {
        let b = rect(x, y, w, h);
        p.rect_filled(
            b.translate(vec2(1., 3.) * s),
            radius,
            accent.gamma_multiply(0.13),
        );
        p.rect(b, radius, fill, line, StrokeKind::Middle);
    };
    let path = |list: &[(f32, f32)]| {
        p.line(list.iter().map(|&(x, y)| pt(x, y)).collect(), line);
    };
    let right = |x: f32, y: f32| {
        path(&[(x - 4., y - 3.5), (x, y), (x - 4., y + 3.5)]);
    };
    let text = |x, y, name: &str, color| {
        p.text(
            pt(x, y),
            Align2::CENTER_CENTER,
            name,
            bold_font(s * 10.8),
            color,
        );
    };
    match example {
        Order => {
            for start in [-56., 0.] {
                let y = start * 0.47;
                path(&[
                    (start + 18., y),
                    (start + 28., y),
                    (start + 28., y + 26.32),
                    (start + 37., y + 26.32),
                ]);
                right(start + 37., y + 26.32);
            }
            path(&[(-90., -26.32), (-75., -26.32)]);
            right(-75., -26.32);
            path(&[(74., 26.32), (90., 26.32)]);
            right(90., 26.32);
            for (i, x) in [-56., 0., 56.].into_iter().enumerate() {
                let y = x * 0.47;
                panel(x, y, 36., 24., 3., [palette().paper, accent, tint][i]);
                let pen = Stroke::new(s * 1.75, if i == 1 { palette().paper } else { accent });
                for (yy, dx) in [(-3., 9.), (3., 3.)] {
                    p.line_segment([pt(x - 10., y + yy), pt(x + dx, y + yy)], pen);
                }
            }
        }
        Helpdesk => {
            path(&[(-58., -14.), (-58., -23.), (-20., -23.)]);
            right(-20., -23.);
            path(&[(19., -23.), (67., -23.), (67., 7.)]);
            path(&[(63.5, 3.), (67., 7.), (70.5, 3.)]);
            path(&[(47., 21.), (20., 21.)]);
            path(&[(24., 17.5), (20., 21.), (24., 24.5)]);
            path(&[(-19., 21.), (-58., 21.), (-58., 15.)]);
            path(&[(-61.5, 19.), (-58., 15.), (-54.5, 19.)]);
            path(&[(0., -9.), (0., 7.)]);
            path(&[(-3.5, 3.), (0., 7.), (3.5, 3.)]);
            panel(-58., 0., 32., 28., 1., palette().paper);
            p.circle_filled(pt(-58., -4.), s * 3.7, accent);
            path(&[
                (-65., 7.),
                (-65., 5.),
                (-61., 2.),
                (-55., 2.),
                (-51., 5.),
                (-51., 7.),
            ]);
            panel(0., -23., 38., 26., 7., accent);
            text(0., -23., "1", palette().paper);
            panel(0., 21., 38., 26., 7., tint);
            text(0., 21., "2", accent);
            p.rect_filled(rect(67., 21., 38., 24.), 0., palette().paper);
            path(&[(86., 9.), (48., 9.), (48., 33.), (86., 33.)]);
            path(&[(56., 9.), (56., 33.)]);
            text(71., 21., "D1", accent);
        }
        Team => {
            panel(0., 0., 144., 76., 5., palette().paper);
            p.rect_filled(rect(0., -27., 141., 19.), 4., tint);
            for i in 0..4 {
                let x = -34.5 + i as f32 * 30.;
                p.circle_filled(
                    pt(x, -27.),
                    s * 4.,
                    if i == 0 { palette().paper } else { accent },
                );
                path(&[(x - 15., -17.), (x - 15., 38.)]);
                for j in 0..3 {
                    let y = -8. + j as f32 * 18.5;
                    let mark = [
                        ["A", "R", "C", "I"],
                        ["A", "C", "R", "C"],
                        ["A", "I", "C", "R"],
                    ][j][i];
                    if mark == "R" {
                        p.rect_filled(rect(x, y, 28., 17.), 3., accent);
                    }
                    text(
                        x,
                        y,
                        mark,
                        if mark == "R" { palette().paper } else { accent },
                    );
                }
            }
            for y in [-17., 1.5, 20.] {
                path(&[(-72., y), (72., y)]);
                p.rect_filled(rect(-61., y + 9., 11., 3.), 1., tint);
            }
        }
        Cost => {
            path(&[(-79., 34.), (79., 34.)]);
            let mut plot = vec![];
            for (i, h) in [17., 34., 24., 44., 54.].into_iter().enumerate() {
                let x = -60. + i as f32 * 30.;
                panel(
                    x,
                    33. - h / 2.,
                    17.,
                    h,
                    2.,
                    [palette().paper, tint, palette().paper, tint, accent][i],
                );
                plot.push((x, 19. - h));
            }
            path(&plot);
            for (x, y) in plot {
                p.circle(pt(x, y), 3.3 * s, palette().paper, line);
            }
        }
    }
}

fn example_card(ui: &mut Ui, example: Example, h: f32) -> bool {
    let w = ui.available_width();
    let (r, response) = ui.allocate_exact_size(vec2(w, h + 75.), Sense::click());
    let hover = response.hovered() || response.has_focus();
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, example.title()));
    let p = ui.painter();
    p.rect_filled(
        r.translate(vec2(0., 2.)),
        12.,
        Color::from_black_alpha(if hover { 14 } else { 5 }),
    );
    p.rect(
        r,
        12.,
        palette().paper,
        Stroke::new(
            if hover { 1.5_f32 } else { 1_f32 },
            if hover {
                palette().accent
            } else {
                palette().line
            },
        ),
        StrokeKind::Inside,
    );
    example_art(
        ui,
        BoxRect::from_min_size(r.min + vec2(6., 6.), vec2(w - 12., h)),
        example,
        hover,
    );
    let note = match example {
        Example::Order => "IDEF0 · Декомпозиция",
        Example::Helpdesk => "DFD · Потоки данных",
        Example::Team => "RACI · Связи в матрице",
        Example::Cost => "Формула и графики",
    };
    let compact = w < 214.;
    let a = r.left_bottom() + vec2(if compact { 11. } else { 15. }, -43.);
    label_at(
        ui,
        a,
        r.right() - 7.,
        example.title(),
        if compact { 14. } else { 16. },
        true,
        if hover {
            palette().accent
        } else {
            palette().ink
        },
    );
    label_at(
        ui,
        a + vec2(0., 22.),
        r.right() - 6.,
        note,
        if compact { 12. } else { 13. },
        false,
        palette().muted,
    );
    if hover {
        let c = r.right_top() + vec2(-21., 21.);
        p.circle_filled(c, 10., palette().paper);
        p.arrow(
            c + vec2(-4., 4.),
            vec2(8., -8.),
            Stroke::new(1.6_f32, palette().accent),
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Открыть редактируемую копию")
        .clicked()
}

fn action(ui: &mut Ui, create: bool) -> bool {
    let (icon, label, key) = if create {
        (Glyph::Plus, "Создать проект", "N")
    } else {
        (Glyph::Folder, "Открыть файл", "O")
    };
    let (r, res) = ui.allocate_exact_size(vec2(222., 43.), Sense::click());
    res.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let hover = res.hovered() || res.has_focus();
    let (bg, fg, stroke) = match (create, hover) {
        (true, true) => (
            tone([18, 65, 161], [158, 200, 255]),
            palette().paper,
            palette().accent,
        ),
        (true, _) => (palette().accent, palette().paper, palette().accent),
        (_, true) => (palette().select, palette().accent, palette().accent),
        _ => (palette().paper, palette().ink, palette().line),
    };
    let p = ui.painter();
    p.rect(r, 8., bg, Stroke::new(1_f32, stroke), StrokeKind::Inside);
    let a = r.left_center();
    glyph(
        p,
        BoxRect::from_center_size(a + vec2(22., 0.), Vec2::splat(21.)),
        fg,
        icon,
    );
    label_at(ui, a + vec2(40., 0.), r.right() - 54., label, 14., true, fg);
    let shortcut = format!(
        "{}{key}",
        if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl+"
        }
    );
    let badge = BoxRect::from_center_size(r.right_center() - vec2(32., 0.), vec2(45., 22.));
    p.rect_filled(
        badge,
        4.,
        if create {
            Color::from_white_alpha(34)
        } else {
            palette().base
        },
    );
    p.text(
        badge.center(),
        Align2::CENTER_CENTER,
        shortcut,
        FontId::proportional(11.5),
        if create {
            palette().paper
        } else {
            palette().muted
        },
    );
    res.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn stamp(time: Option<i64>) -> String {
    let Some(t) = time.and_then(|ts| chrono::DateTime::from_timestamp(ts, 0)) else {
        return String::new();
    };
    let local = t.with_timezone(&chrono::Local);
    let today = chrono::Local::now().date_naive();
    let fmt = match today.signed_duration_since(local.date_naive()).num_days() {
        0 => "Сегодня, %H:%M",
        1 => "Вчера, %H:%M",
        _ => "%d.%m.%Y, %H:%M",
    };
    local.format(fmt).to_string()
}

fn star(p: &egui::Painter, c: Pos2, pinned: bool, hover: bool) {
    let gold = tone([212, 132, 22], [255, 186, 85]);
    let pen = if pinned {
        gold
    } else if hover {
        palette().accent
    } else {
        palette().muted
    };
    let mut points = (0..10)
        .map(|i| {
            let angle = i as f32 * std::f32::consts::PI / 5.;
            c + vec2(angle.sin(), -angle.cos()) * (if i % 2 == 0 { 9.5 } else { 5. })
        })
        .collect::<Vec<_>>();
    if pinned {
        for i in 0..10 {
            p.add(egui::Shape::convex_polygon(
                vec![c, points[i], points[(i + 1) % 10]],
                gold,
                Stroke::new(0.6_f32, gold),
            ));
        }
    }
    points.push(points[0]);
    p.line(points, Stroke::new(1.4_f32, pen));
}

impl Editor {
    pub(super) fn banner(&mut self, ui: &mut Ui) {
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(
            vec2(w, if self.custom_frame { 55. } else { 60. }),
            Sense::hover(),
        );
        let margin = if self.custom_frame { 14. } else { inset(w) };
        let a = r.left_center() + vec2(margin, 0.);
        let p = ui.painter();
        glyph(
            p,
            BoxRect::from_center_size(a + vec2(16., 0.), Vec2::splat(33.)),
            palette().paper,
            Glyph::Logo,
        );
        p.text(
            a + vec2(44., -1.),
            Align2::LEFT_CENTER,
            "Tamus",
            bold_font(23.),
            palette().ink,
        );
        p.line_segment(
            [a + vec2(135., -10.), a + vec2(135., 10.)],
            Stroke::new(1_f32, palette().line),
        );
        p.text(
            a + vec2(151., 0.),
            Align2::LEFT_CENTER,
            if w > 738. {
                "Моделирование процессов"
            } else {
                ""
            },
            FontId::proportional(14.),
            palette().muted,
        );
        let b = r.right_center() - vec2(margin, 0.);
        if self.custom_frame {
            let mut grab = r;
            grab.max.x = b.x - 366.;
            grab.min.y += 4.;
            self.drag_strip(ui, grab);
        }
        self.theme_button(
            ui,
            BoxRect::from_center_size(b - vec2(234., 0.), Vec2::splat(34.)),
        );
        let p = ui.painter().clone();
        for (x, w, label, dialog) in [
            (0., 114., "О программе", Some(Dialog::About)),
            (259., 104., "Настройки", None),
            (
                125.,
                83.,
                "Справка",
                Some(Dialog::Help(guide::Guide::new(View::Home))),
            ),
        ] {
            let rc = BoxRect::from_center_size(b - vec2(x + w / 2., 0.), vec2(w, 34.));
            let hit = ui
                .interact(rc, ui.id().with(label), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
            let fg = if hit.hovered() || hit.has_focus() {
                p.rect_filled(rc, 6., palette().select);
                palette().accent
            } else {
                palette().muted
            };
            p.text(
                rc.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(14.),
                fg,
            );
            if hit.clicked() {
                if let Some(dialog) = dialog {
                    self.dialog = Some(dialog)
                } else {
                    self.open_settings()
                }
            }
        }
    }

    fn drop_area(&mut self, ui: &mut Ui, small: bool) {
        let h = if small { 109. } else { 151. };
        let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
        hit.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Открыть файл")
        });
        let p = ui.painter();
        let hover = hit.hovered() || hit.has_focus();
        let c = if hover {
            palette().accent
        } else {
            tone([180, 198, 219], [72, 92, 118])
        };
        p.rect_filled(
            r,
            10.,
            if hover {
                tone([240, 246, 255], [31, 51, 79])
            } else {
                palette().paper
            },
        );
        let mut path = vec![];
        for (i, origin) in [
            r.left_top() + vec2(10., 10.),
            r.right_top() + vec2(-10., 10.),
            r.right_bottom() - vec2(10., 10.),
            r.left_bottom() + vec2(10., -10.),
        ]
        .into_iter()
        .enumerate()
        {
            for j in 0..=6 {
                let angle = std::f32::consts::PI * (1. + i as f32 / 2. + j as f32 / 12.);
                path.push(origin + Vec2::angled(angle) * 9.);
            }
        }
        path.push(path[0]);
        p.extend(egui::Shape::dashed_line(
            &path,
            Stroke::new(1.25_f32, c),
            6.,
            5.,
        ));
        let origin = r.center() - vec2(194., 0.);
        p.rect_filled(
            BoxRect::from_center_size(origin, Vec2::splat(58.)),
            14.,
            palette().select,
        );
        glyph(
            p,
            BoxRect::from_center_size(origin, Vec2::splat(31.)),
            palette().accent,
            Glyph::Folder,
        );
        let a = origin + vec2(48., -13.);
        p.text(
            a,
            Align2::LEFT_CENTER,
            "Перетащите файл сюда или выберите его",
            bold_font(16.),
            if hover {
                palette().accent
            } else {
                palette().ink
            },
        );
        p.text(
            a + vec2(0., 26.),
            Align2::LEFT_CENTER,
            "RSF, Tamus, IDL или папка с файлом project.ramus",
            FontId::proportional(13.5),
            palette().muted,
        );
        if hit
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            self.file_task(FileTask::Open);
        }
    }

    fn project_row(&mut self, ui: &mut Ui, path: PathBuf) {
        let pinned = self.prefs.pinned.contains(&path);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.), Sense::hover());
        let (left, right) = (r.left_center(), r.right_center());
        let pin_box = BoxRect::from_center_size(right - vec2(31., 0.), Vec2::splat(36.));
        let mut area = r;
        area.max.x = pin_box.left() - 4.;
        let open = ui
            .interact(area, ui.id().with((&path, "open")), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let toggle = if pinned {
            "Открепить"
        } else {
            "Закрепить"
        };
        let pin = ui
            .interact(pin_box, ui.id().with((&path, "pin")), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(toggle);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        open.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name.as_ref())
        });
        pin.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, toggle));
        let p = ui.painter();
        let hover = open.hovered() || open.has_focus();
        p.rect(
            r,
            9.,
            if hover {
                tone([240, 246, 255], [31, 51, 79])
            } else {
                palette().paper
            },
            Stroke::new(
                1_f32,
                if hover {
                    palette().accent
                } else {
                    palette().line
                },
            ),
            StrokeKind::Inside,
        );
        let badge = BoxRect::from_center_size(left + vec2(40., 0.), vec2(54., 34.));
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("RAMUS")
            .to_uppercase();
        p.rect_filled(
            badge,
            6.,
            if pinned {
                tone([224, 246, 240], [22, 59, 55])
            } else {
                palette().select
            },
        );
        label_at(
            ui,
            badge.left_center() + vec2(6., 0.),
            badge.right() - 4.,
            &ext,
            11.5,
            true,
            if pinned {
                palette().ocean
            } else {
                palette().accent
            },
        );
        let a = left + vec2(83., -11.);
        label_at(
            ui,
            a,
            right.x - 225.,
            &name,
            15.,
            true,
            if hover {
                palette().accent
            } else {
                palette().ink
            },
        );
        let dir = path.parent().unwrap_or(Path::new("")).display().to_string();
        label_at(
            ui,
            a + vec2(0., 22.),
            right.x - 225.,
            &dir,
            12.5,
            false,
            palette().muted,
        );
        p.text(
            right - vec2(74., 0.),
            Align2::RIGHT_CENTER,
            stamp(self.prefs.opened.get(&path).copied()),
            FontId::proportional(13.),
            palette().muted,
        );
        if pin.hovered() || pin.has_focus() {
            p.rect_filled(pin_box, 6., palette().select);
        }
        star(p, pin_box.center(), pinned, pin.hovered());
        if pin.clicked() {
            self.prefs.toggle_pin(&path);
        }
        let mut load = open.clicked();
        open.context_menu(|ui| {
            if ui.button("Открыть").clicked() {
                load = true;
                ui.close();
            }
            if ui.button(toggle).clicked() {
                self.prefs.toggle_pin(&path);
                ui.close();
            }
            if ui.button("Скопировать путь").clicked() {
                ui.ctx().copy_text(path.display().to_string());
                ui.close();
            }
            ui.separator();
            if ui
                .button("Убрать из списка")
                .on_hover_text("Файл останется на диске")
                .clicked()
            {
                self.prefs.forget(&path);
                ui.close();
            }
        });
        open.on_hover_text(path.display().to_string());
        if load {
            self.request(Request::Open(path));
        }
    }

    fn start_body(&mut self, ui: &mut Ui, small: bool, height: f32) {
        let gap = if small {
            12.
        } else {
            ((height - 483.) / 8.).clamp(20., 40.)
        };
        ui.spacing_mut().item_spacing = vec2(12., 6.);
        ui.add_space(gap);
        ui.horizontal(|ui| {
            ui.set_height(44.);
            ui.label(bold("Проекты", if small { 27. } else { 32. }));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if action(ui, true) {
                    self.dialog = Some(Dialog::model(true));
                }
                if action(ui, false) {
                    self.file_task(FileTask::Open);
                }
                self.update_button(ui);
                if ui
                    .link(bold("Общий проект", 15.).color(palette().accent))
                    .on_hover_text("Подключиться к серверу Tamus · Ctrl+Shift+J")
                    .clicked()
                {
                    self.open_team();
                }
            });
        });
        for entry in self.prefs.recovery.clone() {
            ui.add_space(8.);
            let time = entry
                .modified
                .map(chrono::DateTime::<chrono::Local>::from)
                .map(|d| d.timestamp());
            Frame::NONE
                .fill(tone([255, 244, 218], [64, 45, 28]))
                .inner_margin(10)
                .corner_radius(8.)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 264.).max(90.);
                        ui.allocate_ui_with_layout(
                            vec2(w, 42.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(w);
                                ui.add(
                                    egui::Label::new(bold(&entry.name, 14.).color(palette().amber))
                                        .truncate(),
                                )
                                .on_hover_text(&entry.name);
                                ui.add(
                                    egui::Label::new(subtle(format!(
                                        "Несохранённые изменения · {} · {}",
                                        stamp(time),
                                        entry.size()
                                    )))
                                    .truncate(),
                                );
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .button("Восстановить копию")
                                .on_hover_text("Открыть отдельно от исходного файла")
                                .clicked()
                            {
                                self.request(Request::Recover(entry.path.clone()));
                            }
                            if ui.button("Удалить…").clicked() {
                                self.dialog = Some(Dialog::DiscardCopy(entry));
                            }
                        });
                    });
                });
        }
        ui.add_space(gap * 0.8);
        ui.horizontal(|ui| {
            ui.label(bold("Начать с примера", 19.));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .link(bold("Схема с ИИ…", 15.).color(palette().accent))
                    .on_hover_text("Построить модель по описанию или открыть черновик агента MCP")
                    .clicked()
                {
                    self.open_assistant();
                }
            });
        });
        ui.add_space(4.);
        let h = if small {
            79.
        } else {
            (height * 0.16).clamp(94., 133.)
        };
        ui.columns(4, |cols| {
            for (ui, ex) in cols.iter_mut().zip(Example::ALL) {
                if example_card(ui, ex, h) {
                    self.request(Request::Example(ex));
                }
            }
        });
        ui.add_space(gap);
        ui.horizontal(|ui| {
            ui.label(bold("Недавние проекты", 19.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.link("Указать путь к файлу…").clicked() {
                    self.path_dialog(FileTask::Open);
                }
            });
        });
        ui.add_space(4.);
        let files = self.prefs.home_files();
        if files.is_empty() {
            self.drop_area(ui, small);
        } else {
            for path in files {
                self.project_row(ui, path);
            }
        }
        ui.add_space(26.);
    }
    pub(super) fn home(&mut self, ctx: &Context) {
        if !self.custom_frame {
            egui::TopBottomPanel::top("welcome")
                .frame(
                    Frame::NONE
                        .fill(palette().paper)
                        .stroke(Stroke::new(1_f32, palette().line)),
                )
                .show(ctx, |ui| {
                    self.banner(ui);
                });
        }
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(palette().base))
            .show(ctx, |ui| {
                let h = ui.available_height();
                let x = inset(ui.available_width());
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            let w = ui.available_width() - 2. * x;
                            ui.spacing_mut().item_spacing.x = 0.;
                            ui.add_space(x);
                            ui.vertical(|ui| {
                                ui.set_width(w);
                                self.start_body(ui, h < 578., h);
                            });
                        });
                    });
            });
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let p = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("drop-file"),
            ));
            let rect = ctx.screen_rect();
            p.rect_filled(
                rect,
                0.,
                tone([234, 244, 255], [31, 53, 80]).gamma_multiply(0.94),
            );
            p.rect_stroke(
                rect.shrink(16.),
                12.,
                Stroke::new(2_f32, palette().accent),
                StrokeKind::Inside,
            );
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Отпустите файл, чтобы открыть проект",
                bold_font(24.),
                palette().accent,
            );
        }
    }
}
