use tamus::{
    Id, Project,
    chart::{Chart, Kind, Source},
    merge::{Choices, Outcome, Pick, reconcile},
};

struct Invoice {
    p: Project,
    catalog: Id,
    a: Id,
    b: Id,
    chart: Id,
    second: Id,
    link: Id,
    template: Id,
    price: Id,
}

fn invoices() -> Invoice {
    let mut p = Project::empty();
    let catalog = p.add_catalog("Заказы").unwrap();
    let t = p.add_column(catalog, "Товары", "Table", -1).unwrap();
    let q = p.db.table_group(t);
    let name = p.add_column(q, "Товар", "Text", -1).unwrap();
    let price = p.add_column(q, "Сумма", "Double", -1).unwrap();
    let a = p.add_item(catalog, -1, "Первый").unwrap();
    let b = p.add_item(catalog, -1, "Второй").unwrap();
    for (owner, title, cost) in [
        (a, "Масло", "22"),
        (b, "Кофе", "71"),
        (a, "Хлеб", "12"),
        (b, "Чай", "20"),
    ] {
        let record = p.add_table_row(owner, t).unwrap();
        p.db.set_cell(record, name, title).unwrap();
        p.db.set_cell(record, price, cost).unwrap();
    }
    let source = Source::table(&p.db, a, t).unwrap();
    let first = Chart::new(Kind::Bar, source.clone(), name, vec![price]);
    let chart = p.add_chart("Итого", &first).unwrap();
    let second = p
        .add_chart("Доли", &Chart::new(Kind::Pie, source, name, vec![price]))
        .unwrap();
    let link = p.add_column(catalog, "Инструкция", "Link", -1).unwrap();
    let template = p
        .add_column(catalog, "Состав", "TableChart", chart)
        .unwrap();
    Invoice {
        p,
        catalog,
        a,
        b,
        chart,
        second,
        link,
        template,
        price,
    }
}

#[test]
fn one_template_renders_each_invoice_and_links_keep_their_own_source() {
    let Invoice {
        mut p,
        a,
        b,
        chart,
        second,
        link,
        template,
        price,
        ..
    } = invoices();
    p.set_user_cell(b, link, &format!("#{chart}")).unwrap();
    assert_eq!(p.db.cell(b, link), "Итого");
    assert_eq!(p.db.cell(a, link), "");
    assert_eq!(p.db.cell(a, template), "Итого");
    assert!(p.db.cell_chart(a, link).is_err());
    let saved = p.rsf().unwrap();
    let mut p = Project::from_rsf(&saved).unwrap();
    let xml = p.db.export_chart(chart, "xml").unwrap();
    assert_eq!(
        p.db.cell_chart(b, link).unwrap().1.categories,
        ["Масло", "Хлеб"]
    );
    assert_eq!(
        p.db.cell_chart(a, template).unwrap().1.categories,
        ["Масло", "Хлеб"]
    );
    let (_, data) = p.db.cell_chart(b, template).unwrap();
    assert_eq!(data.categories, ["Кофе", "Чай"]);
    assert_eq!(data.values, [vec![Some(71.0)], vec![Some(20.0)]]);
    let svg = p.db.cell_chart_svg(b, template).unwrap();
    assert!(svg.contains("Кофе") && !svg.contains("Хлеб"));
    assert_eq!(p.db.export_chart(chart, "xml").unwrap(), xml);
    assert_eq!(p.rsf().unwrap(), saved);
    let line = p.db.record_chart(b, chart).unwrap().sources[0]
        .items(&p.db)
        .unwrap()[0];
    p.db.set_cell(line, price, "92").unwrap();
    p.db.set_table_chart(template, second).unwrap();
    let reread = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(reread.db.table_chart_id(template), Some(second));
    assert_eq!(reread.db.cell_chart_id(b, link), Some(chart));
    let (active, data) = reread.db.cell_chart(b, template).unwrap();
    assert_eq!(active.kind, Kind::Pie);
    assert_eq!(data.values[0], [Some(92.0)]);
    assert_eq!(reread.db.cell(a, template), "Доли");
    assert_eq!(reread.db.rows("table_charts").len(), 1);
    assert!(!reread.db.rows("table_charts")[0].contains("ELEMENT_ID"));
}

#[test]
fn chart_types_reject_sets_dangling_targets_and_ambiguous_names_without_mutation() {
    let Invoice {
        mut p,
        catalog,
        a,
        b,
        chart,
        second,
        link,
        template,
        ..
    } = invoices();
    let set = p
        .add_chart_set("Панель", &tamus::chart::layout(&[chart, second]))
        .unwrap();
    let duplicate = p.add_chart("Итого", &p.db.chart(chart).unwrap()).unwrap();
    let pristine = p.rsf().unwrap();
    for bad in ["Панель", "Итого", "#987654321"] {
        assert!(p.set_user_cell(a, link, bad).is_err());
    }
    assert!(p.set_user_cell(b, template, "").is_err());
    assert!(p.db.set_table_chart(template, set).is_err());
    assert!(p.db.set_table_chart(link, chart).is_err());
    assert!(p.add_column(catalog, "Ошибка", "TableChart", set).is_err());
    assert!(p.delete_chart(chart).is_err());
    assert_eq!(p.rsf().unwrap(), pristine);
    p.set_user_cell(b, link, "Доли").unwrap();
    assert!(p.delete_chart(second).is_err());
    p.set_user_cell(b, link, "").unwrap();
    assert_eq!(p.db.cell_chart_id(b, link), None);
    p.delete_chart(second).unwrap();
    p.db.set_table_chart(template, duplicate).unwrap();
    p.delete_chart(chart).unwrap();
    assert_eq!(p.db.table_chart_id(template), Some(duplicate));
}

#[test]
fn concurrent_targets_in_one_record_are_one_choice_and_other_records_are_independent() {
    let Invoice {
        p,
        a,
        b,
        chart,
        second,
        link,
        ..
    } = invoices();
    let mut left = p.clone();
    let mut right = p.clone();
    left.set_user_cell(a, link, "Итого").unwrap();
    right.set_user_cell(a, link, "Доли").unwrap();
    right.set_user_cell(b, link, "Итого").unwrap();
    let Outcome::Review(conflicts) = reconcile(&p, &left, &right, &Choices::new()).unwrap() else {
        panic!("нужно выбрать один график")
    };
    assert_eq!(conflicts.len(), 1);
    for (choice, id) in [(Pick::Local, chart), (Pick::Remote, second)] {
        let Outcome::Ready(combined) = reconcile(
            &p,
            &left,
            &right,
            &Choices::from([(conflicts[0].key.clone(), choice)]),
        )
        .unwrap() else {
            panic!("конфликт не снят")
        };
        let saved = Project::from_rsf(&combined.rsf().unwrap()).unwrap();
        assert_eq!(saved.db.rows("chart_links").len(), 2);
        assert_eq!(saved.db.cell_chart_id(a, link), Some(id));
        assert_eq!(saved.db.cell_chart_id(b, link), Some(chart));
    }
}

#[test]
fn invalid_table_filter_never_shows_a_different_records_rows() {
    let Invoice {
        mut p,
        catalog,
        chart,
        b,
        template,
        ..
    } = invoices();
    let other = p.add_catalog("Другой состав").unwrap();
    p.db.attach_column(other, template).unwrap();
    let owner = p.add_item(other, -1, "Не счёт").unwrap();
    assert!(p.db.cell_chart(owner, template).is_err());
    let empty = p.add_item(catalog, -1, "Без позиций").unwrap();
    assert!(p.db.cell_chart(empty, template).is_err());
    let mut c = p.db.chart(chart).unwrap();
    c.sources[0].filters.clear();
    p.update_chart(chart, "Без фильтра", &c).unwrap();
    assert!(p.db.cell_chart(b, template).is_err());
}

#[test]
fn nested_row_copy_keeps_chart_id_and_linked_data_is_not_counted_as_unlinked() {
    use tamus::catalog::{CatalogUsage, MovePolicy, TableOperation};
    let Invoice {
        mut p,
        catalog,
        a,
        b,
        chart,
        link,
        ..
    } = invoices();
    let empty = p.add_item(catalog, -1, "Условия заказа").unwrap();
    assert!(CatalogUsage::new(&p).get(empty).unlinked());
    p.set_user_cell(empty, link, "Итого").unwrap();
    assert!(!CatalogUsage::new(&p).get(empty).unlinked());
    assert!(p.delete_unlinked(catalog, &[empty]).is_err());
    let other = p.add_catalog("Магазин").unwrap();
    let mapped = p.add_column(other, "Инструкция", "Link", -1).unwrap();
    let plan = p
        .plan_item_move(&[empty], other, -1, MovePolicy::Preserve)
        .unwrap();
    plan.apply(&mut p, false).unwrap();
    assert_eq!(p.db.cell_chart_id(empty, mapped), Some(chart));
    let table =
        p.db.columns(catalog)
            .into_iter()
            .find(|r| p.db.kind(r.attr()) == "Table")
            .unwrap()
            .attr();
    let nested = p.db.table_group(table);
    let col = p.add_column(nested, "Сравнить", "Link", -1).unwrap();
    let original = p.db.table_rows(a, table)[0];
    p.set_user_cell(original, col, "Итого").unwrap();
    let copy = p
        .transfer_table_rows(a, table, &[original], b, TableOperation::Copy)
        .unwrap()[0];
    let db = Project::from_rsf(&p.rsf().unwrap()).unwrap().db;
    assert_ne!(copy, original);
    assert_eq!(db.cell_chart_id(original, col), Some(chart));
    assert_eq!(db.cell_chart_id(copy, col), Some(chart));
}

#[test]
fn concurrent_template_updates_show_the_attribute_and_both_charts() {
    let Invoice {
        mut p,
        chart,
        second,
        template,
        ..
    } = invoices();
    let third = p.add_chart("Копия", &p.db.chart(chart).unwrap()).unwrap();
    let mut left = p.clone();
    let mut right = p.clone();
    left.db.set_table_chart(template, second).unwrap();
    right.db.set_table_chart(template, third).unwrap();
    let Outcome::Review(c) = reconcile(&p, &left, &right, &Choices::new()).unwrap() else {
        panic!("нужно сравнение")
    };
    assert_eq!(c.len(), 1);
    assert!(c[0].title.contains("Состав"), "{c:?}");
    assert!(
        c[0].local.contains("Доли") && c[0].remote.contains("Копия"),
        "{c:?}"
    );
    assert!(c[0].local.contains(&format!("#{second}")));
    let Outcome::Ready(combined) = reconcile(
        &p,
        &left,
        &right,
        &Choices::from([(c[0].key.clone(), Pick::Remote)]),
    )
    .unwrap() else {
        panic!("нужна выбранная версия")
    };
    assert_eq!(combined.db.table_chart_id(template), Some(third));
}

#[test]
fn matching_names_in_another_project_never_drop_chart_references() {
    use tamus::transfer::{CatalogBatch, MatchMode};
    let Invoice {
        mut p,
        catalog,
        link,
        chart,
        ..
    } = invoices();
    let extra = p.add_item(catalog, -1, "Третий").unwrap();
    p.set_user_cell(extra, link, &format!("#{chart}")).unwrap();
    let mut dst = invoices().p;
    let previous = dst.rsf().unwrap();
    for mode in [MatchMode::Keep, MatchMode::Update, MatchMode::Separate] {
        let options = CatalogBatch {
            selected: [(catalog, None)].into(),
            mode,
            ..CatalogBatch::default()
        };
        let error = dst.import_catalogs(&p, &options).unwrap_err();
        let explanation = format!("{error:#}");
        assert!(
            explanation.contains("Инструкция") && explanation.contains("график"),
            "{explanation}"
        );
        assert_eq!(dst.rsf().unwrap(), previous);
    }
}
