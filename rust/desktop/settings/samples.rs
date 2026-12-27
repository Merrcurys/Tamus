//! Render samples from an isolated model using the same SVG scene and
//! bundled fonts as the editor. No project data is read during preview.
use super::*;
use defaults::NAMES;
use properties::color;

fn sample(o: &Options, dark: bool, index: usize) -> Result<String> {
    let dfd = matches!(index, 1 | 2);
    let mut p = Project::new("Образец", if dfd { Notation::Dfd } else { Notation::Dfds });
    let id = p.models[0].root;
    let (kind, title) = match index {
        1 => (1001, "Покупатель"),
        2 => (1002, "Реестр заказов"),
        3 => (1003, "Руководитель"),
        _ => (3, "Принять заказ"),
    };
    let block = p.add_block_sized(
        id,
        Point::new(420., 200.),
        title,
        kind,
        Some(Rect::new(346., 146., 148., 108.)),
    )?;
    let arrow = p.connect(
        id,
        End::Border(Side::Left, 200. / 444.),
        End::Block(block, Side::Left, 0.5),
        "Заявка",
    )?;
    o.arrow().set_arrow(&mut p, id, arrow);
    let page = p.page_mut(id).context("Нет листа для образца")?;
    let b = &mut page.blocks[0];
    o.block(kind).set_block(b);
    if b.process() {
        b.long_name = "Проверить наличие на складе".into();
    }
    page.arrows[0].label = Some(Rect::new(220., 165., 108., 32.));
    page.notes.push(Note {
        rect: Rect::new(226., 219., 113., 46.),
        text: "До 17:00".into(),
        font: o.note().font.clone(),
        color: o.note().ink,
    });
    let m = &p.models[0];
    Ok(render::display_sheet(m, &m.pages[&id], o.style(dark))?.0)
}

fn palette_selector(ui: &mut Ui, dark: &mut bool) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Палитра");
        ui.selectable_value(dark, false, "Светлая");
        ui.selectable_value(dark, true, "Тёмная");
    });
}

impl Form {
    pub(super) fn appearance(&mut self, ui: &mut Ui) {
        let old = (self.dark, self.brush, self.draft.options.clone());
        let o = &mut self.draft.options;
        let objects = self.tab == Tab::Objects;
        if objects {
            ui.horizontal_wrapped(|ui| {
                for (i, name) in NAMES.into_iter().enumerate() {
                    ui.selectable_value(&mut self.brush, i, name);
                }
            });
        }
        let left = if objects { 238. } else { 299. };
        let right = ui.available_width() - left - ui.spacing().item_spacing.x;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(left);
                if objects {
                    let b = &mut o.brushes[self.brush];
                    properties::font(ui, &mut b.font, &mut b.ink);

                    if self.brush < 4 {
                        color(ui, "Заливка", &mut b.fill);
                    }
                    ui.label(subtle(
                        "Для просмотра и печати используются встроенные шрифты Liberation.",
                    ));
                } else {
                    section(ui, "Лист");
                    color(ui, "Цвет бумаги", &mut o.paper[usize::from(self.dark)]);
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Уменьшить описание DFDS на");
                        ui.add(
                            egui::DragValue::new(&mut o.secondary)
                                .range(1..=20)
                                .suffix(" пт"),
                        );
                    });
                    section(ui, "Отрисовка");
                    ui.checkbox(&mut o.smooth, "Сглаживать при масштабировании");
                    ui.checkbox(&mut o.cache, "Кэшировать фон при перетаскивании")
                        .on_hover_text(
                            "Ускоряет движение блоков и связанных стрелок на больших листах",
                        );
                }
            });
            ui.vertical(|ui| {
                ui.set_width(right);
                palette_selector(ui, &mut self.dark);
                let choice = if objects { self.brush } else { 0 };
                if old.0 != self.dark || old.1 != self.brush || old.2 != *o {
                    self.sample = None;
                }
                let texture = self.sample.get_or_insert_with(|| {
                    let svg = sample(o, self.dark, choice)?;
                    let image = render::pixmap_window(
                        &svg,
                        3.,
                        render::PixelWindow {
                            left: 618,
                            top: 591,
                            width: 924,
                            height: 420,
                        },
                    )?;
                    let pixels = egui::ColorImage::from_rgba_premultiplied(
                        [image.width() as usize, image.height() as usize],
                        image.data(),
                    );
                    Ok(ui.ctx().load_texture(
                        "Образец оформления",
                        pixels,
                        if o.smooth {
                            egui::TextureOptions::LINEAR
                        } else {
                            egui::TextureOptions::NEAREST
                        },
                    ))
                });
                sheets::show_texture(ui, (right * 0.46).clamp(142., 213.), texture);
            });
        });
        ui.label(subtle(if objects {"Новый стиль действует только при создании объектов. Существующие блоки, вставленные копии и шаблоны сохранят свои стили."}else{"Цвет бумаги и размер дополнительного текста меняются только в редакторе. Печать и экспорт останутся прежними."}));
    }

    pub(super) fn tables(&mut self, ui: &mut Ui) {
        palette_selector(ui, &mut self.dark);
        let t = &mut self.draft.options.tables[usize::from(self.dark)];
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut t.on, "Свои цвета таблиц и матриц");
            ui.add_enabled_ui(t.on, |ui| ui.checkbox(&mut t.stripes, "Чередовать строки"));
        });
        ui.separator();
        let width = (ui.available_width() - 8.) * 0.48;
        ui.horizontal_top(|ui| {
            ui.add_enabled_ui(t.on, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(width);
                    egui::Grid::new("table-colors")
                        .min_col_width(width * 0.42)
                        .spacing([6., 8.])
                        .show(ui, |ui| {
                            color(ui, "Текст", &mut t.ink);
                            color(ui, "Заголовок", &mut t.heading);
                            ui.end_row();
                            color(ui, "Строка", &mut t.row[0]);
                            color(ui, "Связь", &mut t.link);
                            ui.end_row();
                            ui.add_enabled_ui(t.stripes, |ui| {
                                color(ui, "Через одну", &mut t.row[1])
                            });
                            color(ui, "Отметка", &mut t.marker);
                            ui.end_row();
                        });
                })
            });
            ui.vertical(|ui| {
                ui.set_width(width);
                let mut sample = *t;
                if !sample.on {
                    sample = Tables::standard(self.dark);
                }
                sample.on = true;
                let rows = [
                    ("Этап", "Роль"),
                    ("Принять заказ", "Менеджер"),
                    ("Проверить", "Эксперт"),
                    ("Собрать", "Склад"),
                    ("Передать", "Курьер"),
                ];
                for (i, (left, right)) in rows.into_iter().enumerate() {
                    let (back, ink) = if i == 0 {
                        sample.connected(true)
                    } else if i == 3 {
                        sample.connected(false)
                    } else {
                        sample.row(i)
                    }
                    .unwrap();
                    let (rect, _) = ui.allocate_exact_size(vec2(width, 27.), egui::Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(rect, 4., back);
                    p.text(
                        rect.left_center() + vec2(8., 0.),
                        egui::Align2::LEFT_CENTER,
                        left,
                        FontId::proportional(14.),
                        ink,
                    );
                    p.text(
                        rect.center() + vec2(10., 0.),
                        egui::Align2::LEFT_CENTER,
                        right,
                        FontId::proportional(14.),
                        ink,
                    );
                    if i == 3 {
                        glyph(
                            p,
                            egui::Rect::from_center_size(
                                rect.right_center() - vec2(16., 0.),
                                Vec2::splat(18.),
                            ),
                            sample.marker(),
                            Glyph::Check,
                        );
                    }
                }
            });
        });
        ui.label(subtle("При низкой контрастности Tamus выберет белый или чёрный текст. Цвета в документах останутся прежними."));
    }
}
