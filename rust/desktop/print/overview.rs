use super::*;

/// A row may contain A4, a wide IDEF0 sheet or two pieces on one portrait page.
/// Rows in one column use the physical aspect ratio, with no gaps for shorter sheets.
struct Arrangement {
    columns: usize,
    width: f32,
    bounds: Vec<f32>,
}
impl Arrangement {
    fn new(mode: Mode, size: Vec2, pages: &[PrintedPage]) -> Self {
        let columns = if mode == Mode::Column {
            1
        } else if size.x >= 650. {
            3
        } else {
            2
        };
        let width = ((size.x - 14.) / columns as f32).max(1.);
        let mut y = 0.;
        let mut bounds = vec![y];
        for row in pages.chunks(columns) {
            let tallest = row
                .iter()
                .map(|p| {
                    let (w, h) = p.mm();
                    (width - 26.) * h / w + 45.
                })
                .fold(96., f32::max);
            y += if mode == Mode::Column {
                tallest
            } else {
                tallest.min(width * 1.1 + 36.).min(size.y).max(90.)
            };
            bounds.push(y);
        }
        Self {
            columns,
            width,
            bounds,
        }
    }
    fn height(&self) -> f32 {
        *self.bounds.last().unwrap()
    }
    fn visible(&self, top: f32, bottom: f32) -> std::ops::Range<usize> {
        let first = self.bounds.partition_point(|&y| y <= top).saturating_sub(1);
        let last = self
            .bounds
            .partition_point(|&y| y < bottom)
            .min(self.bounds.len() - 1);
        first..last
    }
    fn current(&self, top: f32, bottom: f32) -> usize {
        // At either end a short first or last sheet might never reach the
        // centre of the viewport. Keep it reachable with the mouse wheel.
        if top <= 0.5 {
            return 0;
        }
        if bottom + 0.5 >= self.height() {
            return self.bounds.len().saturating_sub(2);
        }
        let mid = (top + bottom) * 0.5;
        self.bounds.partition_point(|&y| y <= mid).saturating_sub(1)
    }
    fn cell(&self, n: usize) -> egui::Rect {
        let row = n / self.columns;
        let y = self.bounds[row];
        egui::Rect::from_min_size(
            pos2((n % self.columns) as f32 * self.width, y),
            vec2(self.width, self.bounds[row + 1] - y),
        )
    }
    fn offset(&self, n: usize, height: f32) -> f32 {
        let r = self.cell(n);
        (r.top() - (height - r.height()).max(0.) * 0.5).clamp(0., (self.height() - height).max(0.))
    }
}
impl Panel {
    pub(super) fn overview(
        &mut self,
        ui: &mut Ui,
        m: &Model,
        pages: &[PrintedPage],
        active: usize,
        size: Vec2,
    ) {
        let grid = self.mode == Mode::Grid;
        let arrangement = Arrangement::new(self.mode, size, pages);
        let mut area = ScrollArea::vertical()
            .id_salt(("print-overview", grid))
            .auto_shrink([false, false])
            .max_height(size.y);
        let reveal = self.reveal;
        if reveal && !ui.is_sizing_pass() {
            self.reveal = false;
            area = area.vertical_scroll_offset(arrangement.offset(active, size.y));
        }
        area.show_viewport(ui, |ui, viewport| {
            ui.set_height(arrangement.height());
            if !grid && !ui.is_sizing_pass() {
                let previous = self.column_offset.replace(viewport.top());
                if !reveal && previous.is_some_and(|top| (top - viewport.top()).abs() > 0.01) {
                    let current = arrangement.current(viewport.top(), viewport.bottom());
                    if current != active {
                        self.select_page(&pages[current]);
                        self.reveal = false;
                        ui.ctx().request_repaint();
                    }
                }
            }
            let origin = ui.max_rect().min.to_vec2();
            let rows = arrangement.visible(viewport.top(), viewport.bottom());
            let first = rows.start * arrangement.columns;
            let end = (rows.end * arrangement.columns).min(pages.len());
            for (i, page) in pages.iter().enumerate().take(end).skip(first) {
                let r = arrangement.cell(i).translate(origin);
                let label = r.center_bottom() - vec2(0., 15.);
                let hit = ui.interact(r, ui.id().with(("paper", i)), egui::Sense::click());
                if hit.hovered() || i == active {
                    ui.painter().rect_stroke(
                        r.shrink(4.),
                        6.,
                        Stroke::new(1.5_f32, palette().accent),
                        StrokeKind::Inside,
                    );
                }
                let mut paper = r.shrink(13.);
                paper.max.y -= 19.;
                self.draw(ui, m, page, paper, grid);
                let title = self.paper_title(page, false);
                ui.painter().with_clip_rect(r.shrink(6.)).text(
                    label,
                    egui::Align2::CENTER_CENTER,
                    format!("{} · {title}", i + 1),
                    bold_font(13.),
                    palette().ink,
                );
                if hit.hovered()
                    && ui.input(|i| {
                        i.pointer
                            .hover_pos()
                            .is_some_and(|p| p.y > r.bottom() - 27.)
                    })
                {
                    hit.clone().on_hover_text(self.paper_title(page, true));
                }
                if hit.clicked() {
                    self.select_page(page);
                    self.mode = Mode::Fit;
                }
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scrolling_the_column_keeps_short_first_and_last_sheets_reachable() {
        let pages = Arrangement {
            columns: 1,
            width: 510.,
            bounds: vec![0., 100., 700., 1300., 1400.],
        };
        assert_eq!(pages.current(0., 420.), 0);
        assert_eq!(pages.current(100., 520.), 1);
        assert_eq!(pages.current(550., 970.), 2);
        assert_eq!(pages.current(980., 1400.), 3);
    }
    #[test]
    fn grid_and_column_preserve_sheet_parts_and_limit_rendering_to_visible_rows() {
        let mut p = Project::demo();
        let root = p.models[0].root;
        p.page_mut(root).unwrap().resize_paper("A4x3");
        let m = &p.models[0];
        let mut panel = Panel::open(m, root);
        panel.pagination = Pagination::Split;
        let size = vec2(720., 366.);
        let pages = panel.previews(m).unwrap();
        panel.select_page(&pages[2]);
        assert_eq!(pages.len(), 4);
        for (mode, cols) in [(Mode::Grid, 3), (Mode::Column, 1)] {
            panel.mode = mode;
            let shown = panel.previews(m).unwrap();
            assert_eq!(shown, pages);
            let current = panel.selected_page(&shown);
            assert_eq!(current, 2);
            let l = Arrangement::new(mode, size, &shown);
            assert_eq!(l.columns, cols);
            let off = l.offset(current, size.y);
            assert!(l.visible(off, off + size.y).contains(&(current / cols)));
            assert_eq!(l.visible(0., l.bounds[1]), 0..1);
            assert_eq!(l.visible(l.bounds[1], l.bounds[1] + 4.), 1..2);
            assert_eq!(l.cell(0).bottom(), l.cell(cols).top());
            assert_eq!(l.cell(3).bottom(), l.height());
            if cols == 1 {
                assert!(off > 0.);
                assert_eq!(l.visible(off, off + size.y), 2..3);
            }
        }
        panel.pagination = Pagination::TwoUp;
        let pair = panel.previews(m).unwrap();
        assert_eq!(pair.len(), 2);
        assert_eq!(panel.selected_page(&pair), 1);
        panel.picker.marked.remove(&root);
        for mode in [Mode::Column, Mode::Grid] {
            panel.mode = mode;
            let single = panel.previews(m).unwrap();
            assert_eq!(single.len(), 1);
            assert!(single[0].parts().iter().all(|p| p.sheet != root));
            assert_eq!(panel.validate(m).unwrap(), 1);
        }
        panel.picker.marked.clear();
        assert!(panel.previews(m).is_err());
    }
    #[test]
    fn one_column_adapts_to_the_actual_width_of_every_sheet() {
        let mut p = Project::demo();
        let root = p.models[0].root;
        p.page_mut(root).unwrap().resize_paper("A4x3");
        let m = &p.models[0];
        let mut panel = Panel::open(m, root);
        panel.mode = Mode::Column;
        let pages = panel.previews(m).unwrap();
        assert_eq!(pages.len(), 2);
        let l = Arrangement::new(panel.mode, vec2(465., 240.), &pages);
        for (n, p) in pages.iter().enumerate() {
            let (w, h) = p.mm();
            let r = l.cell(n);
            assert!(((r.height() - 45.) / (r.width() - 26.) - h / w).abs() < 0.001);
        }
        assert!(l.cell(0).height() < l.cell(1).height());
    }
}
