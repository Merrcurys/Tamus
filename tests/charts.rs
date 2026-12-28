use tamus::{
    Id, Project,
    chart::{self, Chart, Kind, Source},
    tabular::Grid,
};

fn sample() -> (Project, Chart, Id, Id) {
    let mut p = Project::empty();
    let q = p.add_catalog("Продажи").unwrap();
    let key = p.db.qualifier(q).unwrap().id("ATTRIBUTE_FOR_NAME");
    let value = p.add_column(q, "Итого", "Double", -1).unwrap();
    let units = p.add_column(q, "Штуки", "Long", -1).unwrap();
    for (name, cost, count) in [("Деталь & рама", "3.25", "2"), ("Доставка", "4.75", "1")]
    {
        let id = p.add_item(q, -1, name).unwrap();
        p.db.set_cell(id, value, cost).unwrap();
        p.db.set_cell(id, units, count).unwrap();
    }
    let mut c = Chart::new(
        Kind::Bar,
        Source::new(&p.db, q).unwrap(),
        key,
        vec![value, units],
    );
    c.x_label = "Товары <2026>".into();
    c.y_label = "Сумма, «р.»".into();
    (p, c, value, units)
}

#[test]
fn java_preferences_and_validation() {
    let xml = r#"<chart-source chart-type="Bar"><qualifier qualifier-id="14" elements-load-type="selected"><elements><source element-id="8"/><source element-id="9"/></elements><attributes><source attribute-id="56"/><source attribute-id="58"/><source attribute-id="60"/></attributes><filters/></qualifier><preferences><property key="bar-attribute-value-1" value="58"/><property key="bar-category-axis-label" value="Расходы &amp; услуги"/><property key="bar-attribute-key" value="56"/><property key="bar-attribute-value-0" value="60"/><property key="bar-orientation" value="bar-orientation-horizontal"/><property key="bar-value-axis-label" value="Рубли"/><property key="extension" value="Особое поле"/></preferences></chart-source>"#;
    let c = Chart::parse(xml.as_bytes()).unwrap();
    assert_eq!(c.kind, Kind::Horizontal);
    assert_eq!(c.values, [60, 58]);
    assert_eq!(c.sources[0].elements, [8, 9]);
    assert_eq!(c.x_label, "Расходы & услуги");
    let bytes = c.xml().unwrap();
    assert_eq!(Chart::parse(&bytes).unwrap(), c);
    assert!(!String::from_utf8_lossy(&bytes).contains('\n'));
    for bad in [
        xml.replace("value=\"60\"", "value=\"58\""),
        xml.replace("Bar", "Unknown"),
        xml.replace("qualifier-id=\"14\"", "qualifier-id=\"-1\""),
        format!("<!DOCTYPE a [<!ENTITY x 'test'>]>{xml}"),
    ] {
        assert!(Chart::parse(bad.as_bytes()).is_err());
    }
}

#[test]
fn chart_set_and_files_roundtrip() {
    let (mut p, mut c, value, _) = sample();
    let id = p.add_chart("По дням", &c).unwrap();
    assert_eq!(p.db.chart(id).unwrap(), c);
    let list = c.data(&p.db).unwrap();
    assert_eq!(list.categories, ["Деталь & рама", "Доставка"]);
    assert_eq!(
        list.values,
        [vec![Some(3.25), Some(2.)], vec![Some(4.75), Some(1.)]]
    );
    let svg = p.db.chart_svg(id).unwrap();
    assert!(svg.contains("Товары &lt;2026&gt;"));
    c.kind = Kind::Pie;
    c.values = vec![value];
    let pie = p.add_chart("По долям", &c).unwrap();
    let mut bounds = chart::layout(&[pie, id]);
    bounds[0].rect.x = -22.25;
    let set = p.add_chart_set("Отчёт", &bounds).unwrap();
    let mut copy = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    // H2 in the Java reader rejects SQL NULL for link names. Empty is valid.
    assert!(
        copy.db
            .rows("elements")
            .iter()
            .all(|r| r.contains("ELEMENT_NAME"))
    );
    assert_eq!(copy.db.chart_id("По долям").unwrap(), pie);
    assert_eq!(copy.db.placements(set).unwrap(), bounds);
    assert_eq!(copy.db.charts().len(), 3);
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("Наборы.ramus");
    copy.write_directory(&dir).unwrap();
    let saved = Project::open(&dir).unwrap();
    assert_eq!(
        saved.db.chart_svg(set).unwrap(),
        copy.db.chart_svg(set).unwrap()
    );
    assert_eq!(saved.db.chart(id).unwrap(), copy.db.chart(id).unwrap());
    assert_eq!(saved.db.placements(set).unwrap(), bounds);
    let xml = copy.db.export_chart(pie, "xml").unwrap();
    assert_eq!(Chart::parse(&xml).unwrap().values, [value]);
    for (ext, signature) in [
        ("pdf", &b"%PDF"[..]),
        ("png", b"\x89PNG"),
        ("jpg", b"\xff\xd8"),
        ("xlsx", b"PK"),
    ] {
        assert!(
            copy.db
                .export_chart(set, ext)
                .unwrap()
                .starts_with(signature)
        );
    }
    let book = temp.path().join("Итоги.xlsx");
    std::fs::write(&book, copy.db.export_chart(set, "xlsx").unwrap()).unwrap();
    assert_eq!(
        Grid::open(&book, 1).unwrap().rows[0],
        ["Деталь & рама", "3.25", "2"]
    );
    assert!(copy.db.export_chart(set, "csv").is_err());
    assert!(
        String::from_utf8(copy.db.export_chart(id, "tsv").unwrap())
            .unwrap()
            .contains("\t3.25\t2")
    );
    let duplicate = [bounds[0], bounds[0]];
    assert!(
        copy.update_chart_set(set, "Некорректный", &duplicate)
            .is_err()
    );
    assert_eq!(copy.db.chart_name(set), "Отчёт");
    bounds[0].rect.h = 480.;
    copy.update_chart_set(set, "Сводка", &bounds).unwrap();
    assert_eq!(copy.db.placements(set).unwrap(), bounds);
    copy.delete_chart(pie).unwrap();
    assert_eq!(copy.db.placements(set).unwrap(), [bounds[1]]);
    assert!(copy.db.chart(pie).is_err());
    assert!(copy.db.chart_svg(set).is_ok());
    copy.delete_chart(set).unwrap();
    assert_eq!(copy.db.charts().len(), 1);
    assert_eq!(copy.db.chart(id).unwrap().data(&copy.db).unwrap(), list);
}

#[test]
fn dynamic_table_parent_and_order() {
    let mut p = Project::empty();
    let q = p.add_catalog("Счета").unwrap();
    let table = p.add_column(q, "Товары", "Table", -1).unwrap();
    let sub = p.db.table_group(table);
    let label = p.add_column(sub, "Позиция", "Text", -1).unwrap();
    let price = p.add_column(sub, "Стоимость", "Double", -1).unwrap();
    let a = p.add_item(q, -1, "1").unwrap();
    let b = p.add_item(q, -1, "2").unwrap();
    let c = Chart::new(
        Kind::Pie,
        Source::table(&p.db, a, table).unwrap(),
        label,
        vec![price],
    );
    let id = p.add_chart("Счёт 1", &c).unwrap();
    assert!(p.db.chart_svg(id).is_err());
    for (parent, name, value) in [
        (a, "Услуга", "5"),
        (b, "Пропустить", "83"),
        (a, "Работа", "15"),
    ] {
        let row = p.add_table_row(parent, table).unwrap();
        p.db.set_cell(row, label, name).unwrap();
        p.db.set_cell(row, price, value).unwrap();
    }
    let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    let read = p.db.chart(id).unwrap();
    assert_eq!(read, c);
    let data = read.data(&p.db).unwrap();
    assert_eq!(data.categories, ["Услуга", "Работа"]);
    let svg = p.db.chart_svg(id).unwrap();
    assert!(svg.contains("Всего") && svg.contains("25,0 %") && !svg.contains("Пропустить"));
}

#[test]
fn values_are_live_missing_categories_and_negative_axes() {
    let (mut p, mut c, value, units) = sample();
    let q = c.sources[0].qualifier;
    let first = c.sources[0].elements[0];
    let id = p.add_chart("Сводка", &c).unwrap();
    let next = p.add_item(q, -1, "Третья строка").unwrap();
    p.db.set_cell(next, value, "9").unwrap();
    assert_eq!(
        p.db.chart(id)
            .unwrap()
            .data(&p.db)
            .unwrap()
            .categories
            .len(),
        2
    );
    p.db.set_cell(first, value, "-5.0").unwrap();
    p.db.set_cell(first, units, "").unwrap();
    assert_eq!(c.data(&p.db).unwrap().values[0], [Some(-5.), None]);
    for kind in [Kind::Bar, Kind::Horizontal] {
        c.kind = kind;
        p.update_chart(id, "Сводка", &c).unwrap();
        let svg = p.db.chart_svg(id).unwrap();
        assert!(svg.contains("-5") && !svg.contains("NaN"));
    }
    c.kind = Kind::Pie;
    c.values.truncate(1);
    p.update_chart(id, "Сводка", &c).unwrap();
    assert!(p.db.chart_svg(id).is_err());
    p.db.set_cell(first, value, "0").unwrap();
    assert!(p.db.chart_svg(id).is_ok());
    let last = c.sources[0].elements[1];
    p.db.set_cell(last, value, "0").unwrap();
    assert!(p.db.chart_svg(id).is_err());
}
