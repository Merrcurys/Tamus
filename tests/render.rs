use tamus::{Notation, Point, Project, render};
#[test]
fn one_scene_supplies_all_exports() {
    let mut p = Project::demo();
    let m = &mut p.models[0];
    m.project = "Данные <&> макет".into();
    let root = m.root;
    let child = m.pages[&root].blocks[0].id;
    let svg = render::svg(m, root).unwrap();
    let doc = roxmltree::Document::parse(&svg).unwrap();
    assert_eq!(doc.root_element().attribute("width"), Some("800"));
    assert!(
        doc.descendants()
            .any(|n| n.text().is_some_and(|s| s.contains("Данные <&>")))
    );
    let bytes = render::export(m, child, "png", 1.).unwrap();
    let img = image::load_from_memory(&bytes).unwrap();
    assert_eq!((img.width(), img.height()), (800, 555));
    assert_ne!(img.get_pixel(27, 27), img.get_pixel(140, 173));
    let jpeg = render::export(m, root, "jpeg", 0.5).unwrap();
    assert_eq!(image::load_from_memory(&jpeg).unwrap().width(), 400);
    let pdf = render::pdf(m, &[root, child]).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    assert!(String::from_utf8_lossy(&pdf).contains("/Count 2"));
    assert!(render::export(m, root, "png", 9999.).is_err());
    assert!(render::export(m, root, "webp", 1.).is_err());
}
use image::GenericImageView;
#[test]
fn dfd_and_sheet_formats() {
    let mut p = Project::new("Продажи", Notation::Dfd);
    let id = p.models[0].root;
    for (x, kind, name) in [
        (150., 1001, "Партнёр"),
        (400., 1, "Продать"),
        (650., 1002, "Заказы"),
    ] {
        p.add_block(id, Point::new(x, 200.), name, kind).unwrap();
    }
    let old = p.page(id).unwrap().blocks[0].rect;
    p.page_mut(id).unwrap().resize_sheet("A3x2");
    let s = render::svg(&p.models[0], id).unwrap();
    for label in ["Партнёр", "Продать", "Заказы", "D1"] {
        assert!(s.contains(label), "{label}");
    }
    assert!(s.contains("width=\"3200\""));
    p.page_mut(id).unwrap().resize_sheet("A4");
    assert!(old.max().distance(p.page(id).unwrap().blocks[0].rect.max()) < 0.0001);
}
#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn classifier_labels_in_legacy_render() {
    let p = Project::open(std::path::Path::new(
        "../ramus/dest/doc/ru/Model example.rsf",
    ))
    .unwrap();
    let m = &p.models[0];
    let child = m.pages[&m.root].blocks[0].id;
    let svg = render::svg(m, child).unwrap();
    for text in ["Устав", "Решения совета", "Транспортные", "Нормативно"]
    {
        assert!(svg.contains(text), "Не найдено {text}");
    }
}
