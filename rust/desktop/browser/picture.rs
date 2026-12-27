//! Project images only. The geometry is the link layer written for the
//! original offline export. Coordinates are in the sheet's own view box.
use super::*;
use anyhow::bail;
use egui::TextureHandle;

struct Region {
    href: String,
    name: String,
    label: Option<Rect>,
    route: Vec<Point>,
}
pub(super) struct Picture {
    svg: String,
    size: Point,
    regions: Vec<Region>,
}
impl Picture {
    pub fn from_export(svg: String) -> Result<Self> {
        let xml = roxmltree::Document::parse(&svg)?;
        let root = xml.root_element();
        let size = Point::new(
            root.attribute("width").context("Ширина")?.parse()?,
            root.attribute("height").context("Высота")?.parse()?,
        );
        ensure!(
            size.valid() && size.x > 0. && size.y > 0.,
            "Некорректный размер рисунка"
        );
        let mut regions = Vec::new();
        if let Some(layer) = root
            .descendants()
            .find(|n| n.attribute("class") == Some("targets"))
        {
            for a in layer.children().filter(|n| n.has_tag_name("a")) {
                let Some(href) = a.attribute("href").and_then(|v| v.strip_prefix('#')) else {
                    continue;
                };
                let mut region = Region {
                    href: href.to_owned(),
                    name: a.attribute("aria-label").unwrap_or("Перейти").to_owned(),
                    route: Vec::new(),
                    label: None,
                };
                for n in a.children().filter(|n| n.is_element()) {
                    if n.has_tag_name("rect") {
                        let f = |attr: &str| -> Result<f64> {
                            Ok(n.attribute(attr).context("Прямоугольник")?.parse()?)
                        };
                        region.label = Some(Rect::new(f("x")?, f("y")?, f("width")?, f("height")?));
                    } else if n.has_tag_name("polyline") {
                        for pair in n.attribute("points").unwrap_or_default().split_whitespace() {
                            let Some((x, y)) = pair.split_once(',') else {
                                bail!("Некорректная вершина стрелки")
                            };
                            region.route.push(Point::new(x.parse()?, y.parse()?));
                        }
                    }
                }
                regions.push(region);
            }
        }
        Ok(Self { svg, size, regions })
    }

    pub fn weight(&self) -> usize {
        self.svg.len()
            + self
                .regions
                .iter()
                .map(|r| r.name.len() + r.href.len() + r.route.len() * 16 + 128)
                .sum::<usize>()
    }

    fn at(&self, p: Point, distance: f64) -> Option<&Region> {
        let p = Point::new(p.x, p.y - model::TOP);
        self.regions
            .iter()
            .rev()
            .find(|region| region.label.is_some_and(|r| r.contains(p)))
            .or_else(|| {
                self.regions
                    .iter()
                    .filter_map(|r| Some((r, routing::nearest_segment(&r.route, p)?.2)))
                    .filter(|(_, d)| *d < distance)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(r, _)| r)
            })
    }

    pub fn show(&self, ui: &mut Ui, state: &mut ImageView, available: f32) -> Option<String> {
        let pix = state.cache.get_or_insert_with(|| {
            let limit = ui.ctx().input(|i| i.max_texture_side.min(2560)) as u32;
            let surface = render::pixmap_bounded(&self.svg, 2., limit)?;
            let image = egui::ColorImage::from_rgba_premultiplied(
                [surface.width() as usize, surface.height() as usize],
                surface.data(),
            );
            Ok(ui
                .ctx()
                .load_texture("Рисунок проекта", image, egui::TextureOptions::LINEAR))
        });
        let image = match pix {
            Ok(v) => v,
            Err(e) => {
                ui.colored_label(palette().danger, format!("Рисунок недоступен. {e:#}"));
                return None;
            }
        };
        ui.horizontal_wrapped(|ui| {
            for (key, label) in [
                (0, "Весь лист"),
                (1, "По ширине"),
                (2, "150 %"),
                (3, "Реальный размер"),
            ] {
                ui.selectable_value(&mut state.zoom, key, label);
            }
            if !self.regions.is_empty() {
                ui.label(subtle("Выберите блок или стрелку"));
            }
        });
        let bound = ui.available_width() - 12.;
        let src = vec2(self.size.x as f32, self.size.y as f32);
        let x = bound / src.x;
        let scale = match state.zoom {
            0 => x.min((available * 0.68).max(167.) / src.y),
            1 => x,
            2 => x * 1.5,
            _ => 1.,
        };
        let mut action = None;
        egui::ScrollArea::horizontal()
            .id_salt("reader-figure")
            .show(ui, |ui| {
                let size = src * scale;
                let (r, _) =
                    ui.allocate_exact_size(vec2(size.x.max(bound), size.y), egui::Sense::hover());
                let frame = egui::Rect::from_center_size(r.center(), size);
                ui.painter().image(
                    image.id(),
                    frame,
                    egui::Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color::WHITE,
                );
                let hit = ui.interact(frame, ui.id().with("figure-target"), egui::Sense::click());
                if let Some(at) = hit.hover_pos() {
                    let p = (at - frame.min) / scale;
                    if let Some(region) =
                        self.at(Point::new(p.x as f64, p.y as f64), 5. / scale as f64)
                    {
                        let clicked = hit
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(&region.name)
                            .clicked();
                        let pen = Stroke::new(1.7_f32, Color::from_rgb(27, 104, 235));
                        let position = |p: Point| {
                            frame.min + vec2(p.x as f32, (p.y + model::TOP) as f32) * scale
                        };
                        if let Some(bounds) = region.label {
                            let rect = egui::Rect::from_min_max(
                                position(bounds.min()),
                                position(bounds.max()),
                            );
                            ui.painter().rect(
                                rect,
                                2.,
                                Color::from_rgba_unmultiplied(35, 90, 241, 26),
                                pen,
                                StrokeKind::Middle,
                            );
                        }
                        if !region.route.is_empty() {
                            ui.painter()
                                .line(region.route.iter().copied().map(position).collect(), pen);
                        }
                        if clicked {
                            action = Some(format!("#{}", region.href));
                        }
                    }
                }
            });
        action
    }
}
#[derive(Default)]
pub(super) struct ImageView {
    cache: Option<Result<TextureHandle>>,
    zoom: u8,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_clicks_target_the_same_block_and_flow_as_the_html_overlay() {
        let p = Project::demo();
        let model = &p.models[0];
        let d = &model.pages[&model.root];
        let book = p.articles().unwrap();
        let page = book.get(&format!("page-{}", model.root)).unwrap();
        let doc = super::super::article::Document::html(page, true).unwrap();
        let picture = doc.picture.unwrap();
        let probe = |pt: Point| {
            picture
                .at(Point::new(pt.x, pt.y + model::TOP), 1.)
                .unwrap()
                .href
                .clone()
        };
        let block = &d.blocks[0];
        assert_eq!(probe(block.rect.center()), format!("item-{}", block.id));
        for (a, g) in d.arrows.iter().zip(d.arrow_geometry()) {
            assert_eq!(probe(g.label.center()), format!("flow-{}", a.stream));
            // The HTML hit area for a block is drawn last. Its boundary
            // belongs to the block, not to the start or end of the arrow.
            for pt in [g.points[0], *g.points.last().unwrap()] {
                let key = if block.rect.contains(pt) {
                    format!("item-{}", block.id)
                } else {
                    format!("flow-{}", a.stream)
                };
                assert_eq!(probe(pt), key);
            }
            let segment = g
                .points
                .windows(2)
                .max_by(|a, b| a[0].distance(a[1]).total_cmp(&b[0].distance(b[1])))
                .unwrap();
            let [u, v] = [segment[0], segment[1]];
            let midway = Point::new((u.x + v.x) * 0.5, (u.y + v.y) * 0.5);
            assert_eq!(probe(midway), format!("flow-{}", a.stream));
        }
    }
}
