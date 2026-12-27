use tamus::{
    Id, Project,
    catalog::ItemMerge,
    chart::{Chart, Kind, Source},
    formula::Target,
};

fn pick(plan: &ItemMerge, prefer: Id) -> Vec<usize> {
    plan.conflicts()
        .map(|field| {
            field
                .options
                .iter()
                .position(|v| v.item == prefer)
                .unwrap_or_else(|| panic!("no option #{prefer} in {:?}", field.title))
        })
        .collect()
}
fn reopen(p: &Project) -> Project {
    Project::from_rsf(&p.rsf().unwrap()).unwrap()
}
fn departments() -> (Project, Id, Id, Id) {
    let mut p = Project::demo();
    let q = p.add_catalog("Роли").unwrap();
    let a = p.add_item(q, -1, "Эксперт").unwrap();
    let b = p.add_item(q, -1, "Эксперт").unwrap();
    (p, q, a, b)
}
#[test]
fn consolidate_descendants_and_distinct_typed_values_without_reinterpreting_integer_ids() {
    let (mut p, q, a, b) = departments();
    let c = p.add_item(q, a, "Приёмка").unwrap();
    let d = p.add_item(q, b, "Проверка").unwrap();
    let nested = p.add_item(q, d, "Архив").unwrap();
    let third = p.add_item(q, b, "Эксперт").unwrap();
    let e = p.add_item(q, third, "Подпись").unwrap();
    let last = p.add_item(q, -1, "Служба").unwrap();
    let office = p.add_column(q, "Офис", "Long", -1).unwrap();
    let flag = p.add_column(q, "Согласовано", "Boolean", -1).unwrap();
    let code = p.add_column(q, "Индекс", "Text", -1).unwrap();
    let description = p.add_column(q, "Описание", "HTMLText", -1).unwrap();
    let file = p.add_column(q, "Фото", "File", -1).unwrap();
    p.db.set_cell(b, office, &b.to_string()).unwrap();
    p.db.set_cell(a, flag, "Нет").unwrap();
    p.db.set_cell(third, code, "019").unwrap();
    p.db.set_cell(b, description, "<b>Карточка</b>").unwrap();
    p.db.attach_file(third, file, "оригинал.dat", vec![34, 0, 85, 255])
        .unwrap();
    p.db.put_file("Интеграция/Документ", vec![2, 99]).unwrap();
    let table = p.add_column(q, "Замещения", "Table", -1).unwrap();
    p.db.attach_column(p.db.table_group(table), office).unwrap();
    let r1 = p.add_table_row(a, table).unwrap();
    let r2 = p.add_table_row(b, table).unwrap();
    let r3 = p.add_table_row(third, table).unwrap();
    p.db.set_cell(r2, office, "58").unwrap();
    let mut p = reopen(&p);
    let plan = p.plan_item_merge(a, &[third, b, third]).unwrap();
    assert_eq!(plan.sources().len(), 2);
    assert_eq!(plan.conflicts().count(), 0);
    assert_eq!(plan.usage.children, 2);
    assert_eq!(plan.usage.rows, 2);
    assert_eq!(plan.usage.files, 1);
    plan.apply(&mut p, &[]).unwrap();
    for p in [&p, &reopen(&p)] {
        assert!(p.db.element(b).is_none() && p.db.element(third).is_none());
        assert_eq!(p.db.children(q, -1), [a, last]);
        assert_eq!(p.db.children(q, a), [c, d, e]);
        assert_eq!(p.db.parent(nested), d);
        assert_eq!(p.db.cell(a, office), b.to_string());
        assert_eq!(p.db.cell(a, code), "019");
        assert_eq!(p.db.cell(a, flag), "Нет");
        assert_eq!(p.db.cell(a, description), "<b>Карточка</b>");
        assert_eq!(p.db.cell(a, file), "оригинал.dat");
        assert_eq!(
            p.db.file(&format!("elements/{a}/{file}/Core/file")),
            Some([34, 0, 85, 255].as_slice())
        );
        assert!(
            p.db.file(&format!("elements/{third}/{file}/Core/file"))
                .is_none()
        );
        assert_eq!(p.db.file("Интеграция/Документ"), Some([2, 99].as_slice()));
        assert_eq!(p.db.table_rows(a, table), [r1, r2, r3]);
        assert_eq!(p.db.cell(r2, office), "58");
    }
}
#[test]
fn all_conflicts_require_fresh_explicit_choices_even_for_identical_attachment_names() {
    let (mut p, q, a, b) = departments();
    let short = p.add_column(q, "Телефон", "Text", -1).unwrap();
    let file = p.add_column(q, "Справка", "File", -1).unwrap();
    let price = p.add_column(q, "Ставка", "Price", -1).unwrap();
    for (id, number, bytes, v) in [(a, "222", vec![0, 12], 12.), (b, "333", vec![8, 14], 14.)] {
        p.db.set_cell(id, short, number).unwrap();
        p.db.attach_file(id, file, "единая.pdf", bytes).unwrap();
        p.db.set_price(id, price, "2025-02-01", v).unwrap();
    }
    p.db.set_price(a, price, "2024-01-01", 9.).unwrap();
    p.db.set_price(b, price, "2026-03-05", 22.).unwrap();
    let plan = p.plan_item_merge(a, &[b]).unwrap();
    assert_eq!(plan.conflicts().count(), 3);
    let before = p.rsf().unwrap();
    assert!(plan.apply(&mut p, &[]).is_err());
    assert!(plan.apply(&mut p, &[0, 0, 99]).is_err());
    assert_eq!(p.rsf().unwrap(), before);
    p.db.set_cell(b, short, "444").unwrap();
    assert!(plan.apply(&mut p, &pick(&plan, b)).is_err());
    let plan = p.plan_item_merge(a, &[b]).unwrap();
    let mut old = p.clone();
    plan.apply(&mut old, &pick(&plan, a)).unwrap();
    assert_eq!(old.db.cell(a, short), "222");
    assert_eq!(old.db.cell(a, price), "22");
    plan.apply(&mut p, &pick(&plan, b)).unwrap();
    let p = reopen(&p);
    assert_eq!(p.db.cell(a, short), "444");
    assert_eq!(
        p.db.file(&format!("elements/{a}/{file}/Core/file")),
        Some([8, 14].as_slice())
    );
    assert_eq!(p.db.cell(a, price), "22");
    let values =
        p.db.rows("prices")
            .iter()
            .filter(|r| r.element() == a && r.attr() == price)
            .map(|r| (r.id("POSITION"), r.get("VALUE")))
            .collect::<Vec<_>>();
    assert_eq!(values, [(0, "9"), (1, "14"), (2, "22")]);
}
#[test]
fn combine_links_on_both_sides_and_preserve_unique_labels_and_live_assignments() {
    let (mut p, q, a, b) = departments();
    let docs = p.add_catalog("Документы").unwrap();
    let name = p.db.columns(docs)[0].attr();
    let first = p.add_item(docs, -1, "Заказ").unwrap();
    let second = p.add_item(docs, -1, "Договор").unwrap();
    let third = p.add_item(docs, -1, "Накладная").unwrap();
    let check = p.add_column(q, "Выдаёт", "ElementList", docs).unwrap();
    let read = p.add_column(docs, "Читает", "ElementList", q).unwrap();
    let receiver = p.add_column(docs, "Получатель", "OtherElement", q).unwrap();
    let out = p.add_column(q, "Бланк", "OtherElement", docs).unwrap();
    let original = p.db.columns(q)[0].attr();
    p.db.set_cell(b, original, "Временный").unwrap();
    p.db.set_cell(first, receiver, "Временный").unwrap();
    p.db.set_cell(b, out, "Договор").unwrap();
    p.db.set_cell(b, original, "Эксперт").unwrap();
    p.db.link_many(
        check,
        &[(a, first), (b, first), (a, third)],
        Some("Получает"),
    )
    .unwrap();
    p.db.link(check, b, second, Some("Копия")).unwrap();
    p.db.link(read, first, b, Some("Редактирует")).unwrap();
    p.db.link(read, first, a, Some("Читает")).unwrap();
    let root = p.models[0].root;
    let block = &mut p.page_mut(root).unwrap().blocks[0];
    block.owner = b;
    block.link = b;
    let stream = p.page(root).unwrap().arrows[0].stream;
    p.set_stream_items(
        stream,
        &[(a, "Уточняет".into()), (b, "1|Проверен".into())],
        true,
    )
    .unwrap();
    let plan = p.plan_item_merge(a, &[b]).unwrap();
    assert_eq!(plan.conflicts().count(), 2);
    plan.apply(&mut p, &pick(&plan, b)).unwrap();
    for p in [&p, &reopen(&p)] {
        let d = p.page(root).unwrap();
        assert_eq!(d.blocks[0].owner, a);
        assert_eq!(d.blocks[0].link, a);
        assert_eq!(
            p.db.stream_items(stream),
            vec![(a, "1|Проверен".to_owned())]
        );
        assert_eq!(d.arrows[0].name, "Эксперт (Проверен)");
        assert_eq!(p.db.cell(first, name), "Заказ");
        assert_eq!(p.db.cell(a, out), "Договор");
        assert_eq!(
            p.db.value("other_elements", first, receiver)
                .unwrap()
                .id("OTHER_ELEMENT"),
            a
        );
        assert_eq!(p.db.connected(check, first), [a]);
        assert_eq!(p.db.connected(check, second), [a]);
        assert_eq!(p.db.connected(check, third), [a]);
        assert_eq!(p.db.connected(read, first), [a]);
        assert!(
            p.db.rows("element_lists")
                .iter()
                .filter(|r| r.attr() == read)
                .all(|r| r.get("CONNECTION_TYPE") == "Редактирует")
        );
    }
}

#[test]
fn absolute_and_relative_formulas_are_retargeted_without_replacing_quoted_text() {
    let (mut p, q, a, b) = departments();
    let rate = p.add_column(q, "Ставка", "Double", -1).unwrap();
    let adjusted = p.add_column(q, "Итог", "Double", -1).unwrap();
    let orders = p.add_catalog("Заказы").unwrap();
    let row = p.add_item(orders, -1, "Доставка").unwrap();
    let count = p.add_column(orders, "Количество", "Long", -1).unwrap();
    let value = p.add_column(orders, "Стоимость", "Double", -1).unwrap();
    let note = p.add_column(orders, "Подпись", "Text", -1).unwrap();
    p.db.set_cell(a, rate, "100").unwrap();
    p.db.set_cell(b, rate, "90").unwrap();
    p.db.set_cell(row, count, "3").unwrap();
    let target = |id, attr| Target::Cell {
        element: id,
        attribute: attr,
    };
    p.set_formula(target(b, adjusted), &format!("E{b}A{rate}*2"), true)
        .unwrap();
    p.set_formula(
        Target::Column {
            qualifier: orders,
            attribute: value,
        },
        &format!("A{count}*E{b}A{rate}"),
        true,
    )
    .unwrap();
    p.set_formula(
        target(row, note),
        &format!("'E{b}A{rate} = '+E{b}A{adjusted}"),
        true,
    )
    .unwrap();
    assert_eq!(p.db.cell(row, value), "270");
    let mut p = reopen(&p);
    let plan = p.plan_item_merge(a, &[b]).unwrap();
    assert_eq!(plan.conflicts().count(), 1);
    plan.apply(&mut p, &pick(&plan, a)).unwrap();
    for mut p in [p.clone(), reopen(&p)] {
        assert_eq!(p.db.cell(row, value), "300");
        assert_eq!(p.db.cell(a, adjusted), "200");
        assert_eq!(p.db.cell(row, note), format!("E{b}A{rate} = 200"));
        assert!(
            !p.db
                .rows("formula_dependences")
                .iter()
                .any(|r| r.id("SOURCE_ELEMENT_ID") == b)
        );
        assert!(p.db.formula(target(a, adjusted)).unwrap().automatic);
        p.db.set_cell(a, rate, "104").unwrap();
        assert_eq!(p.db.cell(row, note), format!("E{b}A{rate} = 208"));
        assert_eq!(p.db.cell(row, value), "312");
        assert!(p.delete_item(a).is_err());
    }
}

#[test]
fn collapsing_a_reference_to_its_own_formula_is_an_atomic_error() {
    let (mut p, q, a, b) = departments();
    let col = p.add_column(q, "Месяц", "Long", -1).unwrap();
    p.db.set_cell(b, col, "7").unwrap();
    p.set_formula(
        Target::Cell {
            element: a,
            attribute: col,
        },
        &format!("E{b}A{col}+1"),
        true,
    )
    .unwrap();
    let plan = p.plan_item_merge(a, &[b]).unwrap();
    let before = p.rsf().unwrap();
    assert!(plan.apply(&mut p, &pick(&plan, a)).is_err());
    assert_eq!(p.rsf().unwrap(), before);
    plan.apply(&mut p, &pick(&plan, b)).unwrap();
    let p = reopen(&p);
    assert_eq!(p.db.cell(a, col), "7");
    assert!(
        p.db.formula(Target::Cell {
            element: a,
            attribute: col
        })
        .is_none()
    );
}

#[test]
fn chart_selection_and_table_filters_reference_surviving_records() {
    let (mut p, q, a, b) = departments();
    let key = p.db.columns(q)[0].attr();
    let cost = p.add_column(q, "Итого", "Double", -1).unwrap();
    p.db.set_cell(b, cost, "12").unwrap();
    let data = p
        .add_chart(
            "Статистика",
            &Chart::new(Kind::Bar, Source::new(&p.db, q).unwrap(), key, vec![cost]),
        )
        .unwrap();
    let table = p.add_column(q, "Состав", "Table", -1).unwrap();
    let group = p.db.table_group(table);
    p.db.attach_column(group, cost).unwrap();
    let nested = p.add_table_row(b, table).unwrap();
    let chart = p
        .add_chart(
            "Состав затрат",
            &Chart::new(
                Kind::Bar,
                Source::table(&p.db, b, table).unwrap(),
                p.db.columns(group)[0].attr(),
                vec![cost],
            ),
        )
        .unwrap();
    p.plan_item_merge(a, &[b])
        .unwrap()
        .apply(&mut p, &[])
        .unwrap();
    let p = reopen(&p);
    let c = p.db.chart(data).unwrap();
    assert_eq!(c.sources[0].elements, [a]);
    assert_eq!(c.data(&p.db).unwrap().values, [vec![Some(12.)]]);
    let details = &p.db.chart(chart).unwrap().sources[0];
    assert_eq!(details.filters[0].1, a.to_string());
    assert_eq!(details.items(&p.db).unwrap(), [nested]);
}

#[test]
fn reject_cross_classifier_merges_descendant_survivors_and_unknown_files_without_side_effects() {
    let (mut p, q, a, b) = departments();
    let child = p.add_item(q, b, "Потомок").unwrap();
    let other = p.add_catalog("Ещё").unwrap();
    let outside = p.add_item(other, -1, "Эксперт").unwrap();
    let block = p.models[0].root;
    p.db.put_file(
        &format!("elements/{b}/980/OtherModule/data"),
        vec![1, 22, 57],
    )
    .unwrap();
    let before = p.rsf().unwrap();
    for (target, entries) in [
        (a, vec![]),
        (a, vec![a]),
        (child, vec![b]),
        (a, vec![outside]),
        (block, vec![a]),
        (a, vec![b]),
    ] {
        assert!(p.plan_item_merge(target, &entries).is_err());
    }
    assert_eq!(p.rsf().unwrap(), before);
}

#[test]
fn keep_the_survivor_first_and_show_precise_values_even_if_the_table_rounded_them() {
    let (mut p, q, first, second) = departments();
    let cost = p.add_column(q, "Стоимость", "Double", -1).unwrap();
    let keep = p.add_item(q, -1, "Эксперт").unwrap();
    p.db.set_cell(first, cost, "1780.0000000000002").unwrap();
    p.db.set_cell(second, cost, "1780.0000000000002").unwrap();
    p.db.set_cell(keep, cost, "1780").unwrap();
    let plan = p.plan_item_merge(keep, &[second, first, second]).unwrap();
    let vals = &plan.conflicts().next().unwrap().options;
    assert_eq!(vals.len(), 2);
    assert_eq!(vals[0].item, keep);
    assert_eq!(vals[1].item, first);
    assert_eq!(vals[0].text, p.db.cell(keep, cost));
    assert_eq!(vals[1].text, "1780.0000000000002");
    plan.apply(&mut p, &[1]).unwrap();
    assert_eq!(reopen(&p).db.cell(keep, cost), "1780.0000000000002");
}

#[test]
fn many_candidates_collapse_equal_values_without_losing_their_original_order() {
    let mut p = Project::empty();
    let grid = tamus::tabular::Grid {
        headers: vec!["Название".into(), "Индекс".into()],
        rows: (0..1000)
            .map(|i| vec!["Филиал".into(), format!("{:06}", i % 257)])
            .collect(),
        ..Default::default()
    };
    let q = p.import_grid(&grid, "Регионы").unwrap();
    let index = p.db.columns(q)[1].attr();
    let ids =
        p.db.item_tree(q)
            .into_iter()
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
    let plan = p.plan_item_merge(ids[0], &ids[1..]).unwrap();
    let options = &plan.conflicts().next().unwrap().options;
    assert_eq!(options.len(), 257);
    for (n, item) in options.iter().enumerate() {
        assert_eq!(item.item, ids[n]);
        assert_eq!(item.text, format!("{n:06}"));
    }
    plan.apply(&mut p, &[256]).unwrap();
    let p = reopen(&p);
    assert_eq!(p.db.item_tree(q).len(), 1);
    assert_eq!(p.db.cell(ids[0], index), "000256");
}
