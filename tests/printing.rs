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
