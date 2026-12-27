//! Shared sheet selection for print, PDF and image export. The highlighted
//! sheet is the preview, independent of check marks in the output list.
use super::*;
use egui::ScrollArea;
use std::collections::BTreeSet;
use tamus::{Model, model::TreeNode, printing};

pub(super) enum Pick {
    Current,
    Sheet,
}
#[derive(Default)]
pub(super) struct Picker {
    pub sheets: Vec<TreeNode>,
    pub marked: BTreeSet<Id>,
    pub active: usize,
    current: usize,
    pub scroll: bool,
}
impl Picker {
    pub(super) fn new(m: &Model, id: Id) -> Self {
        let sheets = printing::sheets(m);
        let current = sheets.iter().position(|n| n.id == id).unwrap_or_default();
        Self {
            current,
            active: current,
            scroll: true,
            marked: sheets.iter().map(|n| n.id).collect(),
            sheets,
        }
    }
    pub(super) fn show(&mut self, ui: &mut Ui, height: f32) -> Option<Pick> {
        let mut pick = None;
        let start = ui.cursor().min.y;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            if ui.button("Все").clicked() {
                self.marked = self.sheets.iter().map(|n| n.id).collect();
            }
            if ui
                .button("Снять")
                .on_hover_text("Снять все отметки")
                .clicked()
            {
                self.marked.clear();
            }
            if ui
                .button("Текущий")
                .on_hover_text("Выбрать только открытый в редакторе лист")
                .clicked()
            {
                self.active = self.current;
                pick = Some(Pick::Current);
                self.marked = BTreeSet::from([self.sheets[self.active].id]);
                self.scroll = true;
            }
            if ui
                .button("Ветка")
                .on_hover_text("Выбрать этот лист и всю его декомпозицию")
                .clicked()
            {
                self.marked = printing::branch(&self.sheets, self.sheets[self.active].id);
            }
        });
        let h = (height - (ui.cursor().min.y - start)).max(90.);
        ui.spacing_mut().item_spacing.y = 2.;
        let mut area = ScrollArea::vertical()
            .id_salt(ui.id().with("sheet-list"))
            .auto_shrink([false, false])
            .max_height(h);
        if std::mem::take(&mut self.scroll) {
            area = area.vertical_scroll_offset((self.active as f32 * 31. + 15. - h / 2.).max(0.));
        }
        area.show_rows(ui, 29., self.sheets.len(), |ui, range| {
            for i in range {
                let n = &self.sheets[i];
                let label = format!("{}   {}", n.code, n.name);
                ui.horizontal(|ui| {
                    ui.set_height(29.);
                    ui.spacing_mut().item_spacing.x = 4.;
                    let mut mark = self.marked.contains(&n.id);
                    if ui
                        .checkbox(&mut mark, "")
                        .on_hover_text("Включить лист в выборку")
                        .changed()
                    {
                        if mark {
                            self.marked.insert(n.id);
                        } else {
                            self.marked.remove(&n.id);
                        }
                    }
                    ui.add_space(n.depth.min(5) as f32 * 7.);
                    let txt = RichText::new(&label).color(if mark {
                        palette().ink
                    } else {
                        palette().muted
                    });
                    let button = egui::Button::selectable(self.active == i, txt).truncate();
                    let hit = ui
                        .add_sized(vec2((ui.available_width() - 8.).max(50.), 27.), button)
                        .on_hover_text(&label);
                    if hit.clicked() {
                        self.active = i;
                        pick = Some(Pick::Sheet);
                    }
                });
            }
        });
        pick
    }
}
pub(super) fn picture(
    ui: &mut Ui,
    p: &Project,
    id: Id,
    height: f32,
    style: render::SheetStyle,
    cache: &mut Option<Result<egui::TextureHandle>>,
) {
    preview(ui, height, cache, || {
        let m = p.model(id).context("Нет модели")?;
        Ok(render::display_sheet(m, &m.pages[&id], style)?.0)
    });
}
pub(super) fn preview(
    ui: &mut Ui,
    height: f32,
    cache: &mut Option<Result<egui::TextureHandle>>,
    make: impl FnOnce() -> Result<String>,
) {
    let image = cache.get_or_insert_with(|| {
        let scene = make()?;
        let limit = ui.ctx().input(|i| i.max_texture_side.min(1400)) as u32;
        let pix = render::pixmap_bounded(&scene, 1.8, limit)?;
        let image = egui::ColorImage::from_rgba_premultiplied(
            [pix.width() as usize, pix.height() as usize],
            pix.data(),
        );
        Ok(ui
            .ctx()
            .load_texture("Предпросмотр листа", image, egui::TextureOptions::LINEAR))
    });
    show_texture(ui, height, image);
}
pub(super) fn show_texture(ui: &mut Ui, height: f32, image: &Result<egui::TextureHandle>) {
    let image = match image {
        Ok(image) => image,
        Err(e) => {
            ui.colored_label(palette().danger, format!("Просмотр недоступен. {e:#}"));
            return;
        }
    };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
    ui.painter().rect_filled(r, 6., palette().board);
    let factor = r.shrink(8.).size() / image.size_vec2();
    let dest = egui::Rect::from_center_size(r.center(), image.size_vec2() * factor.x.min(factor.y));
    ui.painter().image(
        image.id(),
        dest,
        egui::Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        Color::WHITE,
    );
}
