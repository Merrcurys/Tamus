use tamus::{
    Project,
    printing::{self, Margins, Options, Orientation, PT_PER_MM, Paper},
    render,
};

fn approx(a: f32, b: f32) {
    assert!((a - b).abs() < 0.02, "{a} != {b}");
}

#[test]
fn margin_and_orientation_apply_to_physical_paper_not_the_model() {
    let p = Project::demo();
    let m = &p.models[0];
    let page = m.pages.get(&m.root).unwrap();
    let before = render::svg(m, m.root).unwrap();
    let options = Options {
        paper: Paper::A4,
        orientation: Orientation::Portrait,
        color: printing::ColorMode::Color,
        margins: Margins {
            left: 28.,
            right: 7.,
            top: 12.,
            bottom: 20.,
        },
    };
    let placement = options.placement(page).unwrap();
    let (w, h) = placement.mm();
    approx(w, 210.);
    approx(h, 297.);
    approx(placement.x, 28. * PT_PER_MM);
    approx(placement.w, (210. - 35.) * PT_PER_MM);
    approx(placement.w / placement.h, 800. / 555.);
    approx(
        placement.y - placement.height / 2. + placement.h / 2.,
        -4. * PT_PER_MM,
    );
    let preview = options.preview(m, m.root).unwrap();
    let image = render::pixmap(&preview, 1.).unwrap();
    assert_eq!((image.width(), image.height()), (595, 842));
    assert!(
        image
            .pixels()
            .iter()
            .any(|c| c.red() < 90 && c.alpha() > 200)
    );
    for pixel in image
        .pixels()
        .chunks_exact(image.width() as usize)
        .flat_map(|row| &row[..75])
    {
        assert_eq!(
            (pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()),
            (255, 255, 255, 255)
        );
    }
    let bytes = options.pdf(m, &[m.root]).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("/Outlines") && text.contains("/Fit") && text.contains("/MediaBox"));
    assert_eq!(render::svg(m, m.root).unwrap(), before);
}

#[test]
fn extended_original_sheet_is_wide_and_fixed_formats_can_shrink_it() {
    let mut p = Project::demo();
    let id = p.models[0].root;
    p.page_mut(id).unwrap().resize_sheet("A3x2");
    let page = p.page(id).unwrap();
    approx(Options::default().placement(page).unwrap().mm().0, 840.);
    for paper in Paper::ALL {
        let options = Options {
            paper,
            ..Default::default()
        };
        let r = options.placement(page).unwrap();
        assert!(r.x >= 11.98 && r.y >= 11.98 && r.x + r.w < r.width && r.y + r.h < r.height);
        approx(r.w / r.h, 1600. / 555.);
    }
    for value in [-1., f32::NAN, f32::INFINITY, 200.] {
        let settings = Options {
            margins: Margins::uniform(value),
            ..Default::default()
        };
        assert!(settings.placement(page).is_err());
    }
}

#[test]
fn printing_subtree_in_model_order_without_blank_sheets() {
    let p = Project::demo();
    let model = &p.models[0];
    let all = printing::select(model, &[], None).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(
        printing::select(model, &["A0".into(), "a-0".into(), "A0".into()], None).unwrap(),
        all
    );
    assert_eq!(printing::select(model, &[], Some("A0")).unwrap(), all[1..]);
    assert_eq!(printing::select(model, &[], Some("A-0")).unwrap(), all);
    assert!(printing::select(model, &["unknown".into()], None).is_err());
    assert!(printing::select(model, &["A0".into()], Some("A0")).is_err());
    assert!(Options::default().pdf(model, &[]).is_err());
    assert!(Options::default().pdf(model, &[-1]).is_err());
}

#[test]
fn three_print_palettes_preserve_geometry_and_original_colours() {
    use printing::ColorMode;
    let mut p = Project::demo();
    let root = p.models[0].root;
    let d = p.page_mut(root).unwrap();
    d.blocks[0].fill = 0x11a833;
    d.blocks[0].ink = 0x350d99;
    d.arrows[0].color = 0xab3304;
    d.arrows[1].transparent = false;
    let before = p.rsf().unwrap();
    let m = &p.models[0];
    let regular = render::svg(m, root).unwrap();
    let default = Options::default();
    assert_eq!(default.color, ColorMode::Color);
    let mut pdfs = Vec::new();
    for color in ColorMode::ALL {
        let options = Options { color, ..default };
        let preview = options.preview(m, root).unwrap();
        assert_eq!(preview.contains("#ffffeb"), color == ColorMode::Original);
        for paint in ["#11a833", "#350d99", "#ab3304"] {
            assert_eq!(
                preview.contains(paint),
                color != ColorMode::Monochrome,
                "{color:?} {paint}"
            );
        }
        let placement = options.placement(&m.pages[&root]).unwrap();
        assert_eq!(placement, default.placement(&m.pages[&root]).unwrap());
        if color == ColorMode::Monochrome {
            let pixmap = render::pixmap(&preview, 1.).unwrap();
            assert!(
                pixmap
                    .pixels()
                    .iter()
                    .all(|p| p.red() == p.green() && p.red() == p.blue())
            );
            assert!(pixmap.pixels().iter().any(|p| p.red() < 15));
        }
        let pdf = options.pdf(m, &[root]).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(!pdfs.contains(&pdf));
        pdfs.push(pdf);
    }
    assert_eq!(p.rsf().unwrap(), before);
    assert_eq!(render::svg(m, root).unwrap(), regular);
}

#[test]
fn split_wide_sheets_keep_the_same_scale_and_reuse_a_vector_form() {
    use tamus::printing::Pagination;
    let mut p = Project::demo();
    let id = p.models[0].root;
    p.page_mut(id).unwrap().resize_paper("A3x10");
    let m = &p.models[0];
    let opts = Options {
        margins: Margins::uniform(10.),
        ..Default::default()
    };
    let whole = opts.output(m, &[id], Pagination::Whole).unwrap();
    assert_eq!(whole.len(), 1);
    approx(whole[0].mm().0, 4200.);
    let split = opts.output(m, &[id], Pagination::Split).unwrap();
    assert_eq!(split.len(), 10);
    for (i, page) in split.iter().enumerate() {
        let (w, h) = page.mm();
        approx(w, 420.);
        approx(h, 297.);
        assert_eq!(page.parts().len(), 1);
        let part = page.parts()[0];
        assert_eq!(part.index, i as u32);
        assert_eq!(part.count, 10);
        assert_eq!(part.placement, split[0].parts()[0].placement);
        assert_eq!(part.label("A0"), format!("A0 · {}/10", i + 1));
    }
    let bytes = opts.pdf_with_layout(m, &[id], Pagination::Split).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert_eq!(text.matches("/MediaBox").count(), 10);
    assert_eq!(text.matches("/Diagram Do").count(), 10);
    let form_refs: std::collections::BTreeSet<_> = text
        .lines()
        .filter_map(|s| s.split_once("/Diagram "))
        .filter_map(|(_, s)| s.split_once(" 0 R").map(|(r, _)| r))
        .collect();
    assert_eq!(form_refs.len(), 1, "{form_refs:?}");
    assert!(text.contains("/Outlines"));
}

#[test]
fn two_up_preserves_order_keeps_mixed_sizes_separate_and_rejects_bad_margins() {
    use tamus::printing::Pagination::*;
    let mut p = Project::demo();
    let root = p.models[0].root;
    let child = p.page(root).unwrap().blocks[0].id;
    p.page_mut(root).unwrap().resize_paper("A3x3");
    let m = &p.models[0];
    let ids = [root, child];
    let opts = Options {
        margins: Margins {
            top: 11.,
            bottom: 20.,
            left: 17.,
            right: 6.,
        },
        ..Default::default()
    };
    let pages = opts.output(m, &ids, TwoUp).unwrap();
    assert_eq!(
        pages.iter().map(|p| p.parts().len()).collect::<Vec<_>>(),
        [2, 1, 1]
    );
    approx(pages[0].mm().0, 297.);
    approx(pages[0].mm().1, 420.);
    approx(pages[2].mm().0, 210.);
    let a4 = Options {
        paper: Paper::A4,
        ..opts
    };
    let pages = a4.output(m, &ids, TwoUp).unwrap();
    assert_eq!(pages.len(), 2);
    assert_eq!(
        pages
            .iter()
            .flat_map(|p| p.parts())
            .map(|p| (p.sheet, p.index))
            .collect::<Vec<_>>(),
        [(root, 0), (root, 1), (root, 2), (child, 0)]
    );
    let a = pages[0].parts()[0].placement;
    let b = pages[0].parts()[1].placement;
    assert!(a.y >= 11. * PT_PER_MM && b.y + b.h < (297. - 19.99) * PT_PER_MM);
    assert!(a.y + a.h + 2.99 * PT_PER_MM <= b.y);
    approx(a.w, b.w);
    approx(a.h, b.h);
    for invalid in [
        Margins::uniform(151.),
        Margins {
            bottom: -2.,
            ..opts.margins
        },
        Margins {
            top: f32::NAN,
            ..opts.margins
        },
    ] {
        assert!(
            Options {
                margins: invalid,
                ..a4
            }
            .output(m, &ids, TwoUp)
            .is_err()
        );
    }
    for layout in [Whole, Split, TwoUp] {
        assert!(opts.output(m, &[], layout).is_err());
        assert!(opts.output(m, &[-1], layout).is_err());
    }
    let bytes = a4.pdf_with_layout(m, &ids, TwoUp).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&bytes).matches("/Next Do").count(),
        2
    );
}

#[test]
fn split_preview_clips_each_drawing_to_its_own_printable_rectangle() {
    use tamus::{Notation, Point, printing::Pagination};
    let mut p = Project::new("Цветные части", Notation::Idef0);
    let id = p.models[0].root;
    p.page_mut(id).unwrap().resize_paper("A4x3");
    for i in 0..3 {
        p.add_block(id, Point::new(400. + 800. * i as f64, 220.), "Процесс", 3)
            .unwrap();
        p.page_mut(id).unwrap().blocks[i].fill = [0xee1111, 0x11ee11, 0x1111ee][i];
    }
    let m = &p.models[0];
    let options = Options {
        margins: Margins::uniform(11.),
        paper: Paper::A4,
        ..Default::default()
    };
    for layout in [Pagination::Split, Pagination::TwoUp] {
        let pages = options.output(m, &[id], layout).unwrap();
        for page in pages {
            let pic = render::pixmap(&page.preview(m).unwrap(), 1.).unwrap();
            let mut ink = [0; 3];
            for (j, pixel) in pic.data().as_chunks::<4>().0.iter().enumerate() {
                let x = (j % pic.width() as usize) as f32 + 0.5;
                let y = (j / pic.width() as usize) as f32 + 0.5;
                if x < 29.
                    || x > pic.width() as f32 - 29.
                    || y < 29.
                    || y > pic.height() as f32 - 29.
                {
                    assert_eq!(*pixel, [255; 4]);
                }
                for k in 0..3 {
                    if pixel[k] > 200 && pixel[(k + 1) % 3] < 50 && pixel[(k + 2) % 3] < 50 {
                        let p = page.parts().iter().find(|p| p.index == k as u32).unwrap();
                        let g = p.placement;
                        assert!(x > g.x && x < g.x + g.w && y > g.y && y < g.y + g.h);
                        ink[k] += 1;
                    }
                }
            }
            for p in page.parts() {
                assert!(ink[p.index as usize] > 500, "{ink:?}");
            }
        }
    }
}

#[test]
fn keep_automatic_captions_clear_of_panel_seams_but_respect_manual_positions() {
    use tamus::{End, Notation, Point, Rect, Side};
    let mut p = Project::new("Разметка", Notation::Idef0);
    let id = p.models[0].root;
    p.page_mut(id).unwrap().resize_paper("A4x3");
    let mut left = p
        .add_block(id, Point::new(400., 190.), "Первый", 3)
        .unwrap();
    for x in [1200., 2000.] {
        let right = p
            .add_block(id, Point::new(x, 190.), "Следующий", 3)
            .unwrap();
        p.connect(
            id,
            End::Block(left, Side::Right, 0.5),
            End::Block(right, Side::Left, 0.5),
            "Проверенные данные",
        )
        .unwrap();
        left = right;
    }
    let clear = |r: Rect, x: f64| r.max().x <= x - 2. || r.min().x >= x + 2.;
    let page = p.page_mut(id).unwrap();
    for (g, x) in page.arrow_geometry().iter().zip([800., 1600.]) {
        assert!(clear(g.label, x), "name {:?} crosses seam {x}", g.label);
    }
    let manual = Rect::new(740., 148., 120., 40.);
    page.arrows[0].fix_label(manual, None);
    assert_eq!(page.arrow_geometry()[0].label, manual);
    page.reflow_captions();
    let reopened = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    for (g, x) in reopened
        .page(id)
        .unwrap()
        .arrow_geometry()
        .iter()
        .zip([800., 1600.])
    {
        assert!(clear(g.label, x));
    }
}
