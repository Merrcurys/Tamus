use tamus::{Id, Notation, Project, tabular::Grid, transfer::Options, web::WebOptions};

struct Sample {
    p: Project,
    sales: Id,
    team: Id,
    order: Id,
    employee: Id,
    title: Id,
    position: Id,
    manager: Id,
}
fn sample() -> Sample {
    let mut p = Project::demo();
    let sales = p.add_catalog("Отгрузки").unwrap();
    let team = p.add_catalog("Команда").unwrap();
    let title = p.db.qualifier(team).unwrap().id("ATTRIBUTE_FOR_NAME");
    let manager = p
        .add_column(sales, "Диспетчер", "OtherElement", team)
        .unwrap();
    let position = p.add_column(team, "Должность", "Text", -1).unwrap();
    let order = p.add_item(sales, -1, "Заказ № 1").unwrap();
    let employee = p.add_item(team, -1, "Мария").unwrap();
    let next = p.add_item(team, -1, "Наталья").unwrap();
    for who in [employee, next] {
        p.db.set_cell(who, position, "Старший диспетчер").unwrap();
    }
    p.db.set_cell(order, manager, &format!("#{employee}"))
        .unwrap();
    Sample {
        p,
        sales,
        team,
        order,
        employee,
        title,
        manager,
        position,
    }
}
#[test]
fn the_presented_field_is_not_the_identity_of_a_relation() {
    let Sample {
        mut p,
        sales,
        team,
        order,
        employee,
        title,
        manager,
        position,
    } = sample();
    assert_eq!(p.db.reference_setting(manager), Some((team, title)));
    let orig = p.clone();
    p.db.set_reference_caption(manager, position).unwrap();
    let diff = orig.compare(&p).unwrap();
    assert_eq!(diff.changes.len(), 1);
    assert_eq!(diff.changes[0].fields.len(), 1);
    assert_eq!(diff.changes[0].fields[0].name, "Отображаемое поле");
    assert_eq!(p.db.cell(order, manager), "Мария");
    assert_eq!(p.db.display_cell(order, manager), "Старший диспетчер");
    p.db.set_cell(employee, position, "Координатор <B> & 2")
        .unwrap();
    let report = p
        .add_report(-1, "Принятые заказы", &p.standard_report(sales).unwrap())
        .unwrap();
    let q = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let before = q.rsf().unwrap();
    assert_eq!(q.db.reference_setting(manager), Some((team, position)));
    assert_eq!(q.db.reference_id(order, manager), Some(employee));
    assert_eq!(q.db.display_cell(order, manager), "Координатор <B> & 2");
    let grid = Grid::catalog(&q.db, sales).unwrap();
    assert_eq!(grid.rows[0][1], "Координатор <B> & 2");
    let web = q.web(WebOptions::default()).unwrap();
    assert!(web.contains(&format!(
        "href=\"#item-{employee}\">Координатор &lt;B&gt; &amp; 2</a>"
    )));
    assert!(
        q.generate_report(report, &[])
            .unwrap()
            .html()
            .contains("Координатор &lt;B&gt; &amp; 2")
    );
    assert_eq!(q.rsf().unwrap(), before);
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("Справочники.ramus");
    q.write_directory(&file).unwrap();
    let mut q = Project::open(&file).unwrap();
    let team = q
        .catalogs()
        .into_iter()
        .find(|r| r.get("QUALIFIER_NAME") == "Команда")
        .unwrap()
        .qualifier();
    let sales = q
        .catalogs()
        .into_iter()
        .find(|r| r.get("QUALIFIER_NAME") == "Отгрузки")
        .unwrap()
        .qualifier();
    let order = q.db.items(sales)[0].element();
    let manager = q.db.columns(sales)[1].attr();
    assert_eq!(q.db.display_cell(order, manager), "Координатор <B> & 2");
    q.db.set_reference_caption(
        manager,
        q.db.qualifier(team).unwrap().id("ATTRIBUTE_FOR_NAME"),
    )
    .unwrap();
    assert_eq!(q.db.display_cell(order, manager), "Мария");
}
#[test]
fn changing_a_caption_rejects_another_classifier_and_does_not_change_the_target() {
    let Sample {
        mut p,
        sales,
        order,
        employee,
        manager,
        position,
        team,
        ..
    } = sample();
    let other = p.add_column(sales, "Номер", "Text", -1).unwrap();
    let before = p.rsf().unwrap();
    assert!(p.db.set_reference_caption(manager, other).is_err());
    assert!(p.db.set_reference_caption(manager, 999999).is_err());
    assert!(p.db.set_reference_caption(position, position).is_err());
    assert_eq!(p.rsf().unwrap(), before);
    p.add_item(team, -1, &format!("#{employee}")).unwrap();
    p.db.set_cell(order, manager, &format!("#{employee}"))
        .unwrap();
    assert_eq!(p.db.reference_id(order, manager), Some(employee));
    p.db.set_cell(employee, position, "").unwrap();
    p.db.set_reference_caption(manager, position).unwrap();
    assert_eq!(p.db.display_cell(order, manager), "");
    assert_eq!(p.db.reference_id(order, manager), Some(employee));
}
#[test]
fn indirect_presentations_are_bounded_and_do_not_mutate_cyclic_data() {
    let Sample {
        mut p,
        sales,
        order,
        employee,
        manager,
        position,
        team,
        ..
    } = sample();
    let back = p
        .add_column(team, "Основной заказ", "OtherElement", sales)
        .unwrap();
    p.db.set_cell(employee, back, &format!("#{order}")).unwrap();
    p.db.set_reference_caption(back, manager).unwrap();
    p.db.set_reference_caption(manager, position).unwrap();
    assert_eq!(p.db.display_cell(employee, back), "Старший диспетчер");
    p.db.set_reference_caption(manager, back).unwrap();
    let before = p.rsf().unwrap();
    assert_eq!(p.db.display_cell(employee, back), "Заказ № 1");
    assert_eq!(p.db.display_cell(order, manager), "Мария");
    assert_eq!(p.rsf().unwrap(), before);
}
#[test]
fn import_remaps_display_fields_declared_after_the_link_and_rejects_reuse_conflicts() {
    let Sample {
        mut p,
        manager,
        position,
        ..
    } = sample();
    p.db.set_reference_caption(manager, position).unwrap();
    let mut dst = Project::new("Склад", Notation::Idef0);
    let q = dst.add_catalog("Предыдущие данные").unwrap();
    dst.add_column(q, "Резерв", "Text", -1).unwrap();
    let root = p.models[0].root;
    let options = Options {
        reuse: true,
        all_catalogs: true,
        ..Default::default()
    };
    dst.import_model(&p, root, None, options).unwrap();
    let sales = dst
        .catalogs()
        .into_iter()
        .find(|r| r.get("QUALIFIER_NAME") == "Отгрузки")
        .unwrap()
        .qualifier();
    let attr = dst.db.columns(sales)[1].attr();
    let order = dst.db.items(sales)[0].element();
    let (to, show) = dst.db.reference_setting(attr).unwrap();
    assert_ne!(show, position);
    assert_eq!(
        dst.db.attribute(show).unwrap().get("ATTRIBUTE_NAME"),
        "Должность"
    );
    assert_eq!(dst.db.display_cell(order, attr), "Старший диспетчер");
    dst.db
        .set_reference_caption(attr, dst.db.qualifier(to).unwrap().id("ATTRIBUTE_FOR_NAME"))
        .unwrap();
    let prev = dst.rsf().unwrap();
    assert!(dst.import_model(&p, root, None, options).is_err());
    assert_eq!(dst.rsf().unwrap(), prev);
}
