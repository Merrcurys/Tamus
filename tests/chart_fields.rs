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

fn field_id(p: &Project, q: Id, name: &str) -> Id {
    p.db.columns(q)
        .into_iter()
        .find(|f| f.get("ATTRIBUTE_NAME") == name)
        .unwrap()
        .attr()
}

fn invoice_batch(q: Id) -> tamus::transfer::CatalogBatch {
    tamus::transfer::CatalogBatch {
        selected: [(q, None)].into(),
        charts: true,
        ..Default::default()
    }
}

#[test]
fn separate_import_remaps_table_template_and_record_link_once_without_touching_same_name_chart() {
    let Invoice {
        mut p,
        catalog,
        a,
        b,
        chart,
        link,
        template,
        ..
    } = invoices();
    p.set_user_cell(b, link, &format!("#{chart}")).unwrap();
    let before = p.rsf().unwrap();
    let Invoice {
        p: mut dst,
        chart: old,
        a: first,
        template: orig,
        ..
    } = invoices();
    assert_eq!(old, chart);
    let unchanged = dst.db.export_chart(old, "xml").unwrap();
    let batch = invoice_batch(catalog);
    let summary = dst.import_catalogs(&p, &batch).unwrap();
    assert_eq!(summary.charts.len(), 1);
    assert_eq!(summary.rows, 4);
    assert!(summary.to_string().contains("графиков 1"));
    let q = summary.catalogs[0].destination;
    assert_ne!(q, catalog);
    let dst = Project::from_rsf(&dst.rsf().unwrap()).unwrap();
    assert_eq!(dst.db.charts().len(), 3);
    assert_eq!(dst.db.export_chart(old, "xml").unwrap(), unchanged);
    assert_eq!(dst.db.cell_chart_id(first, orig), Some(old));
    let new_template = field_id(&dst, q, "Состав");
    let new_link = field_id(&dst, q, "Инструкция");
    assert_ne!(new_template, template);
    let id = dst.db.table_chart_id(new_template).unwrap();
    assert_ne!(id, old);
    assert_eq!(dst.db.chart_name(id), "Итого (2)");
    let copied = &summary.charts[0];
    assert_eq!(copied.original, "Итого");
    assert_eq!(copied.name, "Итого (2)");
    assert_eq!((copied.source, copied.destination), (old, id));
    let items = dst.db.item_tree(q);
    let (left, right) = (items[0].0, items[1].0);
    assert_ne!(a, left);
    assert_ne!(b, right);
    assert_eq!(dst.db.cell_chart_id(left, new_link), None);
    assert_eq!(dst.db.cell_chart_id(right, new_link), Some(id));
    let chart_data = dst.db.chart(id).unwrap();
    let source = &chart_data.sources[0];
    assert_eq!(source.filters[0].1, left.to_string());
    let table = field_id(&dst, q, "Товары");
    assert_eq!(source.qualifier, dst.db.table_group(table));
    let dynamic = p.db.cell_chart(b, template).unwrap().1;
    let fixed = p.db.cell_chart(b, link).unwrap().1;
    let table_data = dst.db.cell_chart(right, new_template).unwrap().1;
    let link_data = dst.db.cell_chart(right, new_link).unwrap().1;
    assert_eq!(table_data, dynamic);
    assert_eq!(link_data, fixed);
    assert_eq!(p.rsf().unwrap(), before);
}

#[test]
fn chart_exchange_selects_only_referenced_plots_and_never_extends_a_partial_selection() {
    use tamus::transfer::MatchMode;
    let Invoice {
        mut p,
        catalog,
        a,
        b,
        link,
        second,
        ..
    } = invoices();
    p.set_user_cell(b, link, &format!("#{second}")).unwrap();
    let mut batch = invoice_batch(catalog);
    let mut dst = invoices().p;
    let before = dst.rsf().unwrap();
    for mode in [MatchMode::Keep, MatchMode::Update] {
        batch.mode = mode;
        assert!(dst.import_catalogs(&p, &batch).is_err());
        assert_eq!(dst.rsf().unwrap(), before);
    }
    batch.mode = MatchMode::Separate;
    batch.tables = false;
    assert!(dst.import_catalogs(&p, &batch).is_err());
    assert_eq!(dst.rsf().unwrap(), before);
    batch.tables = true;
    batch.selected.insert(catalog, Some([b].into()));
    let err = dst.import_catalogs(&p, &batch).unwrap_err();
    assert!(format!("{err:#}").contains("Первый"), "{err:#}");
    assert_eq!(dst.rsf().unwrap(), before);
    batch.selected.insert(catalog, Some([a].into()));
    let (part, summary) = p.copy_catalogs(&batch).unwrap();
    assert_eq!(summary.charts.len(), 1);
    assert_eq!(summary.stats.items, 1);
    assert_eq!(summary.rows, 2);
    assert_eq!(part.db.charts().len(), 1);
    assert!(part.db.chart_id("Доли").is_err());
    assert!(part.models.is_empty());
    assert!(part.db.rows("chart_links").is_empty());
    let q = summary.catalogs[0].destination;
    let id = part.db.item_tree(q)[0].0;
    let template = field_id(&part, q, "Состав");
    let (_, data) = part.db.cell_chart(id, template).unwrap();
    assert_eq!(data.categories, ["Масло", "Хлеб"]);
    for r in part.db.rows("texts") {
        assert!(!["Второй", "Чай", "Кофе"].contains(&r.get("VALUE")));
    }
    batch.selected.insert(catalog, None);
    let (all, summary) = p.copy_catalogs(&batch).unwrap();
    assert_eq!(summary.charts.len(), 2);
    assert_eq!(all.db.charts().len(), 2);
    let pie = all.db.chart_id("Доли").unwrap();
    assert_eq!(all.db.chart(pie).unwrap().kind, Kind::Pie);
}

#[test]
fn chart_sources_in_another_catalog_require_an_explicit_selection_and_remap_filters() {
    let mut p = Project::empty();
    let jobs = p.add_catalog("Проекты").unwrap();
    let item = p.add_item(jobs, -1, "Анализ").unwrap();
    let link = p.add_column(jobs, "Оценка", "Link", -1).unwrap();
    let q = p.add_catalog("Участки").unwrap();
    let caption = p.add_column(q, "Пункт", "Text", -1).unwrap();
    let amount = p.add_column(q, "Остаток", "Long", -1).unwrap();
    let a = p.add_item(q, -1, "А").unwrap();
    let b = p.add_item(q, -1, "Б").unwrap();
    for (id, name, cost) in [(a, "Омск", "14"), (b, "Тула", "17")] {
        p.set_user_cell(id, caption, name).unwrap();
        p.set_user_cell(id, amount, cost).unwrap();
    }
    let mut s = Source::new(&p.db, q).unwrap();
    s.elements = vec![b];
    let mut c = Chart::new(Kind::Horizontal, s, caption, vec![amount]);
    c.x_label = "Части".to_owned();
    c.y_label = "Часы".to_owned();
    let id = p.add_chart("Прогноз", &c).unwrap();
    p.set_user_cell(item, link, &format!("#{id}")).unwrap();
    let mut batch = invoice_batch(jobs);
    let mut dst = invoices().p;
    let before = dst.rsf().unwrap();
    assert!(dst.import_catalogs(&p, &batch).is_err());
    batch.selected.insert(q, Some([a].into()));
    assert!(dst.import_catalogs(&p, &batch).is_err());
    assert_eq!(dst.rsf().unwrap(), before);
    batch.selected.insert(q, Some([b].into()));
    let mut separate = dst.clone();
    separate.import_catalogs(&p, &batch).unwrap();
    let copy_id = separate.db.chart_id("Прогноз").unwrap();
    let copied = separate.db.chart(copy_id).unwrap();
    assert_ne!(copied.sources[0].elements[0], b);
    let source = c.data(&p.db).unwrap();
    assert_eq!(copied.data(&separate.db).unwrap(), source);
    assert_eq!(copied.x_label, c.x_label);
    assert_eq!(copied.y_label, c.y_label);
    c.sources[0].all = true;
    c.sources[0].elements.clear();
    c.sources[0].filters = vec![(caption, "Омск".to_owned())];
    p.update_chart(id, "Прогноз", &c).unwrap();
    assert!(dst.import_catalogs(&p, &batch).is_err());
    assert_eq!(dst.rsf().unwrap(), before);
    batch.selected.insert(q, None);
    dst.import_catalogs(&p, &batch).unwrap();
    let copy_id = dst.db.chart_id("Прогноз").unwrap();
    let copied = dst.db.chart(copy_id).unwrap();
    let filters = [(copied.key, "Омск".to_owned())];
    assert_eq!(copied.sources[0].filters, filters);
    assert_ne!(copied.key, caption);
    let data = copied.data(&dst.db).unwrap();
    assert_eq!(data.categories, ["Омск"]);
    assert_eq!(data.values, [vec![Some(14.0)]]);
}

#[test]
fn cli_chart_exchange_requires_explicit_consent_and_no_overwrite() {
    let Invoice {
        mut p,
        b,
        link,
        second,
        ..
    } = invoices();
    p.set_user_cell(b, link, &format!("#{second}")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Источник.rsf");
    let payload = p.rsf().unwrap();
    std::fs::write(&file, &payload).unwrap();
    let invoke = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_tamus"))
            .current_dir(dir.path())
            .arg("catalogs")
            .args(args)
            .output()
            .unwrap()
    };
    let mut args = vec!["export", "Источник.rsf", "--all"];
    args.extend(["--output", "Обмен.rsf"]);
    assert!(!invoke(&args).status.success());
    assert!(!dir.path().join("Обмен.rsf").exists());
    args.push("--with-charts");
    let check = invoke(&["export", "Источник.rsf", "--all", "--with-charts"]);
    let reason = String::from_utf8_lossy(&check.stderr);
    assert!(check.status.success(), "{reason}");
    let info = String::from_utf8_lossy(&check.stdout);
    assert!(info.contains("графиков 2"));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    assert!(invoke(&args).status.success());
    let part = dir.path().join("Обмен.rsf");
    let saved = std::fs::read(&part).unwrap();
    assert!(!invoke(&args).status.success());
    assert_eq!(std::fs::read(&part).unwrap(), saved);
    let merge = invoke(&[
        "import",
        "Источник.rsf",
        "Обмен.rsf",
        "--all",
        "--with-charts",
        "--output",
        "Копия.rsf",
    ]);
    let reason = String::from_utf8_lossy(&merge.stderr);
    assert!(merge.status.success(), "{reason}");
    let info = String::from_utf8_lossy(&merge.stdout);
    assert!(info.contains("Итого (2)"));
    assert!(info.contains("Доли (2)"));
    let out = Project::open(&dir.path().join("Копия.rsf")).unwrap();
    assert_eq!(out.db.charts().len(), 4);
    let q = out
        .catalogs()
        .into_iter()
        .find(|r| r.get("QUALIFIER_NAME") == "Заказы (2)")
        .unwrap()
        .qualifier();
    let row = out.db.item_tree(q)[1].0;
    let attr = field_id(&out, q, "Инструкция");
    let (c, data) = out.db.cell_chart(row, attr).unwrap();
    assert_eq!(c.kind, Kind::Pie);
    assert_eq!(data.categories, ["Масло", "Хлеб"]);
    assert_eq!(std::fs::read(&file).unwrap(), payload);
    assert_eq!(std::fs::read(&part).unwrap(), saved);
}
