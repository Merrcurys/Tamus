use tamus::{
    End, Id, Notation, Point, Project, Rect, Side,
    appearance::Appearance,
    catalog::{StreamMember, StreamSource},
    editing::Session,
    hierarchy::BlockStyle,
};

fn row(id: Id) -> StreamMember {
    StreamMember {
        source: StreamSource::Record(id),
        status: "На смене".into(),
    }
}

#[test]
fn shared_role_records_style_across_models_and_validate_size_before_editing() {
    let mut p = Project::new("Продажи", Notation::Dfds);
    let first = p.models[0].root;
    let second = p.add_model("Бухгалтерия", Notation::Dfds).unwrap();
    let q = p.add_catalog("Роли").unwrap();
    let who = p.add_item(q, -1, "Эксперт").unwrap();
    let other = p.add_item(q, -1, "Эксперт").unwrap();
    let third = p.add_item(q, -1, "Логист").unwrap();
    let source = p
        .add_block(first, Point::new(280., 135.), "Исходная", 1003)
        .unwrap();
    let a = p
        .add_block(first, Point::new(235., 270.), "Общая", 1003)
        .unwrap();
    let b = p
        .add_block(second, Point::new(260., 200.), "Бухгалтер", 1003)
        .unwrap();
    let unrelated = p
        .add_block(second, Point::new(500., 200.), "Бухгалтер", 1003)
        .unwrap();
    let unlinked = p
        .add_block(second, Point::new(580., 360.), "Свободная", 1003)
        .unwrap();
    let pid = p
        .add_block(first, Point::new(580., 270.), "Контроль", 1)
        .unwrap();
    let arrow = p
        .connect(
            first,
            End::Block(a, Side::Right, 0.5),
            End::Block(pid, Side::Left, 0.5),
            "Разрешение",
        )
        .unwrap();
    p.set_role_process(first, a, Some(pid)).unwrap();
    p.apply_role_members(first, source, &[row(who)], true)
        .unwrap();
    p.apply_role_members(first, a, &[row(who)], true).unwrap();
    p.apply_role_members(second, b, &[row(third), row(who)], true)
        .unwrap();
    p.apply_role_members(second, unrelated, &[row(other), row(third)], true)
        .unwrap();
    let s = &mut p.page_mut(first).unwrap().blocks[0];
    s.fill = 0xff6600;
    s.ink = 0x667799;
    s.font.size = 16;
    s.rect.w = 180.;
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let start = p.page(first).unwrap().block(a).unwrap().clone();
    let different = p.page(second).unwrap().block(unrelated).unwrap().clone();
    let cmd = Appearance::Role {
        id: source,
        fields: BlockStyle::FOREGROUND,
        size: true,
    };
    let mut invalid = p.clone();
    invalid.page_mut(first).unwrap().blocks[0].rect.w = 275.;
    let before = invalid.rsf().unwrap();
    assert!(invalid.copy_appearance(first, cmd).is_err());
    assert_eq!(before, invalid.rsf().unwrap());
    assert!(
        invalid
            .copy_appearance(
                second,
                Appearance::Role {
                    id: unlinked,
                    fields: BlockStyle::ALL,
                    size: false
                }
            )
            .is_err()
    );
    let preview = p.preview_appearance(first, cmd).unwrap();
    assert_eq!(
        (preview.matches, preview.count(), preview.sheets.len()),
        (2, 2, 2)
    );
    let mut doc = Session::new(p, true);
    let apply = |doc: &mut Session| {
        doc.edit_counted("Оформление", |p| {
            Ok(p.copy_appearance(first, cmd)?.count())
        })
        .unwrap()
    };
    assert_eq!(apply(&mut doc), 2);
    assert_eq!(apply(&mut doc), 0);
    let saved = Project::from_rsf(&doc.project().rsf().unwrap()).unwrap();
    let d = saved.page(first).unwrap();
    let entry = d.block(a).unwrap();
    assert_eq!(
        (entry.rect.x, entry.rect.y, entry.rect.w),
        (start.rect.x, start.rect.y, 180.)
    );
    assert_eq!(
        (entry.owner, entry.link, entry.fill, entry.ink),
        (pid, start.link, start.fill, 0x667799)
    );
    assert_eq!(entry.font, start.font);
    assert_eq!(saved.page(second).unwrap().block(b).unwrap().ink, 0x667799);
    assert_eq!(
        saved.page(second).unwrap().block(unrelated).unwrap(),
        &different
    );
    assert_eq!(
        d.route(d.arrow(arrow).unwrap()).first(),
        Some(&d.pos(End::Block(a, Side::Right, 0.5)))
    );
    assert!(doc.undo());
    assert!(!doc.dirty());
    assert_eq!(doc.page().unwrap().block(a).unwrap(), &start);
}

#[test]
fn copy_arrow_appearance_preserves_alternative_text_positions_and_stream_rows() {
    let mut p = Project::new("Счета", Notation::Dfd);
    let root = p.models[0].root;
    let q = p.add_catalog("Документы").unwrap();
    let x = p.add_item(q, -1, "Документ").unwrap();
    let y = p.add_item(q, -1, "Документ").unwrap();
    let mut arrows = vec![];
    for (i, key) in [x, x, y, -1].into_iter().enumerate() {
        let v = 124. + i as f64 * 70.;
        let id = p
            .connect(
                root,
                End::Free(Point::new(130., v)),
                End::Free(Point::new(600., v)),
                "Счёт",
            )
            .unwrap();
        let stream = p.page(root).unwrap().arrow(id).unwrap().stream;
        if key >= 0 {
            p.set_stream_items(stream, &[(key, format!("{i}3|Готово"))], false)
                .unwrap();
        }
        arrows.push(id);
    }
    let edges = &mut p.page_mut(root).unwrap().arrows;
    edges[0].color = 0xbc2233;
    edges[0].width = 2.;
    edges[0].font.style = 3;
    edges[0].dash = "5 3".into();
    edges[1].name = "Локальная".into();
    edges[1].alternative = true;
    edges[1].hidden = true;
    edges[1].leader = true;
    edges[1].leader_at = 0.25;
    edges[1].transparent = false;
    edges[1].label = Some(Rect::new(226., 165., 118., 24.));
    let mut p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let prior = p.page(root).unwrap().arrows.clone();
    let composition = p.db.stream_items(prior[1].stream);
    assert!(
        p.copy_appearance(root, Appearance::Arrow(arrows[3]))
            .is_err()
    );
    let evt = Appearance::Arrow(arrows[0]);
    let changes = p.copy_appearance(root, evt).unwrap();
    assert_eq!((changes.count(), changes.matches), (1, 1));
    assert_eq!(p.copy_appearance(root, evt).unwrap().count(), 0);
    let mut expected = prior[1].clone();
    expected.color = prior[0].color;
    expected.width = prior[0].width;
    expected.dash.clone_from(&prior[0].dash);
    expected.font.clone_from(&prior[0].font);
    expected.stroke.clone_from(&prior[0].stroke);
    let edges = &p.page(root).unwrap().arrows;
    assert_eq!(&edges[1], &expected);
    assert_eq!(edges[2..], prior[2..]);
    let saved = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let after = saved.page(root).unwrap().arrow(arrows[1]).unwrap();
    assert_eq!(
        (after.width, after.color, &after.font),
        (prior[0].width, prior[0].color, &prior[0].font)
    );
    assert_eq!(after.name, "Локальная");
    assert_eq!(after.label, expected.label);
    assert_eq!(saved.db.stream_items(after.stream), composition);
}
