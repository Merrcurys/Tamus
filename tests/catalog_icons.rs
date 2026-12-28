use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use std::io::Cursor;
use tamus::{
    Id, Project,
    catalog::{
        MovePolicy,
        icons::{Kind::*, MAX_BYTES, thumbnail},
    },
};

fn png(width: u32, height: u32, color: u8) -> Vec<u8> {
    let img = RgbaImage::from_pixel(width, height, Rgba([color, 100, 175, 216]));
    let mut buf = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(img)
        .write_to(&mut buf, ImageFormat::Png)
        .unwrap();
    buf.into_inner()
}

fn setup() -> (Project, Id, Id, Id, Id) {
    let mut p = Project::demo();
    let q = p.add_catalog("Регионы").unwrap();
    let dst = p.add_catalog("Представительства").unwrap();
    let a = p.add_item(q, -1, "Урал").unwrap();
    let b = p.add_item(q, a, "Пермь").unwrap();
    (p, q, dst, a, b)
}
fn reopen(p: &Project) -> Project {
    Project::from_rsf(&p.rsf().unwrap()).unwrap()
}

#[test]
fn keep_aspect_transparency_and_share_normalized_icon_without_name_collisions() {
    let (mut p, ..) = setup();
    let original = png(48, 24, 112);
    let id = p.add_icon("Участок", &original).unwrap();
    assert_eq!(p.add_icon("Участок № 2", &original).unwrap(), id);
    let other = p.add_icon("Участок", &png(8, 10, 113)).unwrap();
    assert_ne!(other, id);
    let p = reopen(&p);
    let names =
        p.db.icon_entries()
            .map(|r| r.get("NAME"))
            .collect::<Vec<_>>();
    assert_eq!(names, ["Участок", "Участок (2)"]);
    let img = p.db.icon_image(id).unwrap();
    assert_eq!(img.dimensions(), (16, 16));
    assert_eq!(img.get_pixel(6, 3)[3], 0);
    assert_eq!(img.get_pixel(6, 4)[3], 216);
    assert_eq!(img.get_pixel(6, 12)[3], 0);
    let pixel = p.db.icon_image(other).unwrap();
    assert_eq!(pixel.get_pixel(3, 3)[3], 0);
    assert_eq!(pixel.get_pixel(4, 3)[0], 113);
}

#[test]
fn classifier_defaults_share_images_without_crossing_qualifiers_or_states() {
    let (mut p, q, dst, a, b) = setup();
    let open = p.add_icon("Работа", &png(16, 16, 10)).unwrap();
    let closed = p.add_icon("Итог", &png(16, 16, 20)).unwrap();
    let before = reopen(&p);
    p.set_item_icons(q, &[a, b, a], Some(open)).unwrap();
    p.set_default_icon(q, Open, Some(open)).unwrap();
    p.set_default_icon(q, Closed, Some(closed)).unwrap();
    p.set_default_icon(q, Leaf, Some(closed)).unwrap();
    p.set_default_icon(dst, Leaf, Some(closed)).unwrap();
    p.set_default_icon(q, Leaf, Some(open)).unwrap();
    p.set_item_icons(q, &[b], None).unwrap();
    let mut p = reopen(&p);
    let defaults = p.db.icon_defaults(q);
    assert_eq!(
        (defaults.open, defaults.closed, defaults.leaf),
        (Some(open), Some(closed), Some(open))
    );
    assert_eq!(p.db.icon_defaults(dst).leaf, Some(closed));
    assert_eq!(p.db.item_icon(a), Some(open));
    assert_eq!(p.db.item_icon(b), None);
    assert_eq!(p.db.parent(b), a);
    let changes = before.compare(&p).unwrap();
    assert_eq!((changes.added, changes.edited, changes.removed), (0, 3, 0));
    assert!(
        changes
            .changes
            .iter()
            .any(|c| c.fields.iter().any(|f| f.name == "Значок раскрытой ветки"))
    );
    p.set_default_icon(dst, Leaf, None).unwrap();
    p.set_default_icon(q, Closed, None).unwrap();
    assert_eq!(p.db.icon_defaults(dst), Default::default());
    assert_eq!(p.db.icon_defaults(q).closed, None);
    assert_eq!(p.db.icon_defaults(q).leaf, Some(open));
    assert_eq!(p.db.icon_entries().count(), 2);
}

#[test]
fn invalid_picture_id_or_mixed_selection_does_not_change_any_row() {
    let (mut p, q, dst, a, b) = setup();
    let other = p.add_item(dst, -1, "Отдел").unwrap();
    let icon = p.add_icon("Офис", &png(24, 16, 10)).unwrap();
    let before = p.rsf().unwrap();
    for bad in [
        vec![1, 2],
        vec![0; MAX_BYTES + 1],
        png(1025, 4, 0),
        b"<svg>image</svg>".to_vec(),
    ] {
        assert!(p.add_icon("Лишний", &bad).is_err());
    }
    assert!(thumbnail(b"").is_err());
    assert!(p.add_icon("x/y", &png(8, 8, 1)).is_err());
    assert!(p.set_item_icons(q, &[a, other], Some(icon)).is_err());
    assert!(p.set_item_icons(q, &[], Some(icon)).is_err());
    assert!(p.set_item_icons(q, &[a], Some(b)).is_err());
    assert!(p.set_default_icon(q, Leaf, Some(a)).is_err());
    assert!(p.set_default_icon(-1, Leaf, Some(icon)).is_err());
    assert_eq!(p.rsf().unwrap(), before);
}

#[test]
fn item_icons_follow_their_rows_after_reorder_merge_and_classifier_move() {
    let (mut p, q, dst, a, b) = setup();
    let icon = p.add_icon("Папка", &png(16, 16, 110)).unwrap();
    let copy = p.add_item(q, -1, "Пермь").unwrap();
    p.set_item_icons(q, &[a, copy], Some(icon)).unwrap();
    p.db.move_item(a, -1, 1).unwrap();
    assert_eq!(p.db.item_icon(a), Some(icon));
    p.plan_item_merge(b, &[copy])
        .unwrap()
        .apply(&mut p, &[])
        .unwrap();
    assert_eq!(p.db.item_icon(b), Some(icon));
    p.plan_item_move(&[a], dst, -1, MovePolicy::Preserve)
        .unwrap()
        .apply(&mut p, false)
        .unwrap();
    let p = reopen(&p);
    assert_eq!(p.db.item_icon(a), Some(icon));
    assert_eq!(p.db.item_icon(b), Some(icon));
    assert_eq!(p.db.parent(b), a);
    assert_eq!(p.db.item_tree(dst), [(a, 0), (b, 1)]);
}

#[test]
fn directory_and_rsf_preserve_binary_icon_and_default() {
    let (mut p, q, _, a, _) = setup();
    let icon = p.add_icon("Подразделение", &png(16, 16, 255)).unwrap();
    p.set_item_icons(q, &[a], Some(icon)).unwrap();
    p.set_default_icon(q, Leaf, Some(icon)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Значки.ramus");
    p.write_directory(&path).unwrap();
    let restored = reopen(&Project::open_directory(&path).unwrap());
    assert_eq!(
        p.db.icon_image(icon).unwrap(),
        restored.db.icon_image(icon).unwrap()
    );
    assert_eq!(restored.db.item_icon(a), Some(icon));
    assert_eq!(restored.db.icon_defaults(q).leaf, Some(icon));
    assert!(p.compare(&restored).unwrap().changes.is_empty());
}

use tamus::merge::{Choices, Outcome, Pick, prepare};

#[test]
fn team_default_choice_is_one_per_classifier_even_when_the_values_live_on_different_icons() {
    let (mut base, q, _, _, _) = setup();
    let x = base.add_icon("Первый", &png(16, 16, 24)).unwrap();
    let y = base.add_icon("Второй", &png(16, 16, 32)).unwrap();
    let original = base.add_icon("Старый", &png(16, 16, 40)).unwrap();
    base.set_default_icon(q, Open, Some(original)).unwrap();
    let base = reopen(&base);
    let mut me = base.clone();
    let mut other = base.clone();
    me.set_default_icon(q, Open, Some(x)).unwrap();
    other.set_default_icon(q, Open, Some(y)).unwrap();
    let Outcome::Review(conflicts) = prepare(&base, &me, &other, &Choices::new())
        .unwrap()
        .outcome
    else {
        panic!("Both defaults were silently assigned")
    };
    assert_eq!(conflicts.len(), 1);
    let c = &conflicts[0];
    assert!(c.title.contains("Регионы"));
    assert!(c.local.contains("Первый"));
    assert!(c.remote.contains("Второй"));
    for (pick, value) in [(Pick::Local, x), (Pick::Remote, y)] {
        let answers = Choices::from([(c.key.clone(), pick)]);
        let Outcome::Ready(p) = prepare(&base, &me, &other, &answers).unwrap().outcome else {
            panic!("Choice did not resolve conflict")
        };
        let p = reopen(&p);
        assert_eq!(p.db.icon_defaults(q).open, Some(value));
        let a = p.db.attr("IconsQualifierOpenFolders");
        assert_eq!(
            p.db.rows("texts")
                .iter()
                .filter(|r| r.attr() == a
                    && r.get("VALUE")
                        .split_whitespace()
                        .any(|s| s == q.to_string()))
                .count(),
            1
        );
    }
}

#[test]
fn team_combines_independent_assignments_to_one_icon_and_separates_new_ids() {
    let (mut base, q, dst, a, b) = setup();
    let leaf = base.add_icon("Человек", &png(16, 16, 24)).unwrap();
    let base = reopen(&base);
    let mut me = base.clone();
    let mut other = base.clone();
    me.set_default_icon(q, Leaf, Some(leaf)).unwrap();
    other.set_default_icon(dst, Leaf, Some(leaf)).unwrap();
    let mine = me.add_icon("Цех", &png(16, 16, 103)).unwrap();
    let theirs = other.add_icon("Порт", &png(16, 16, 212)).unwrap();
    assert_eq!(mine, theirs);
    me.set_item_icons(q, &[a], Some(mine)).unwrap();
    other.set_item_icons(q, &[b], Some(theirs)).unwrap();
    me.set_default_icon(q, Closed, Some(mine)).unwrap();
    other.set_default_icon(q, Open, Some(theirs)).unwrap();
    let plan = prepare(&base, &me, &other, &Choices::new()).unwrap();
    let new_id = plan.reassigned[&mine];
    let Outcome::Ready(p) = plan.outcome else {
        panic!("These assignments are independent")
    };
    let p = reopen(&p);
    assert_eq!(p.db.icon_defaults(q).leaf, Some(leaf));
    assert_eq!(p.db.icon_defaults(dst).leaf, Some(leaf));
    assert_eq!(p.db.icon_defaults(q).closed, Some(new_id));
    assert_eq!(p.db.icon_defaults(q).open, Some(theirs));
    assert_eq!(p.db.item_icon(a), Some(new_id));
    assert_eq!(p.db.item_icon(b), Some(theirs));
    assert_eq!(p.db.icon_image(theirs).unwrap().get_pixel(0, 0)[0], 212);
    assert_eq!(p.db.icon_image(new_id).unwrap().get_pixel(0, 0)[0], 103);
}

#[test]
fn report_defaults_and_overrides_follow_reordered_templates() {
    use tamus::{
        compare::Kind,
        report::{ReportDrop, Template},
    };
    let mut p = Project::demo();
    let a = p.add_report(-1, "Раздел", &Template::default()).unwrap();
    let b = p
        .add_jssp(-1, "Заявки", "<p>Итог</p>", None, false)
        .unwrap();
    let q = p.db.report_group();
    let icon = p.add_icon("Отчёты", &png(16, 16, 115)).unwrap();
    let other = p.add_icon("Сводки", &png(16, 16, 135)).unwrap();
    let original = p.clone();
    p.set_item_icons(q, &[b], Some(icon)).unwrap();
    p.set_default_icon(q, Open, Some(other)).unwrap();
    assert!(
        p.set_item_icons(q, &[p.models[0].root], Some(icon))
            .is_err()
    );
    assert!(
        p.set_default_icon(p.models[0].qualifier, Open, Some(icon))
            .is_err()
    );
    let diff = original.compare(&p).unwrap();
    assert_eq!(diff.changes.len(), 2);
    assert!(diff.changes.iter().all(|c| c.kind == Kind::Report));
    assert!(
        diff.changes
            .iter()
            .any(|c| c.fields.iter().any(|f| f.name == "Значок"))
    );
    assert!(p.move_report(b, ReportDrop::Into(a)).unwrap());
    let mut restored = reopen(&p);
    assert_eq!(restored.db.icon_defaults(q).open, Some(other));
    assert_eq!(restored.db.item_icon(b), Some(icon));
    assert!(p.compare(&restored).unwrap().changes.is_empty());
    restored.set_item_icons(q, &[b], None).unwrap();
    restored.set_default_icon(q, Open, None).unwrap();
    assert_eq!(restored.db.item_icon(b), None);
    assert_eq!(restored.db.icon_defaults(q).open, None);
}
