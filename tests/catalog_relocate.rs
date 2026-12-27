use tamus::{
    Id, Project,
    catalog::{
        FieldAction,
        MovePolicy::{self, Preserve, Shared},
    },
    chart::{Chart, Kind, Source},
    formula::Target,
};
fn setup() -> (Project, Id, Id, Id, Id) {
    let mut p = Project::demo();
    let src = p.add_catalog("Регионы").unwrap();
    let dst = p.add_catalog("Представительства").unwrap();
    let root = p.add_item(src, -1, "Урал").unwrap();
    let branch = p.add_item(src, root, "Пермь").unwrap();
    (p, src, dst, root, branch)
}
fn cell(element: Id, attribute: Id) -> Target {
    Target::Cell { element, attribute }
}
fn reopen(p: &Project) -> Project {
    Project::from_rsf(&p.rsf().unwrap()).unwrap()
}
fn move_item(p: &mut Project, a: Id, to: Id, policy: MovePolicy) {
    p.plan_item_move(&[a], to, -1, policy)
        .unwrap()
        .apply(p, false)
        .unwrap();
}

#[test]
fn move_overlapping_branches_in_source_order_and_keep_references() {
    let (mut p, src, dst, root, a) = setup();
    let child = p.add_item(src, a, "Порт").unwrap();
    let cousin = p.add_item(src, root, "Челябинск").unwrap();
    let extra = p.add_item(src, -1, "Кавказ").unwrap();
    let end = p.add_item(src, -1, "Волга").unwrap();
    let parent = p.add_item(dst, -1, "Россия").unwrap();
    let kept = p.add_item(dst, parent, "Север").unwrap();
    let owner = p.models[0].root;
    let block = &mut p.page_mut(owner).unwrap().blocks[0];
    block.owner = a;
    block.link = child;
    let stream = p.page(owner).unwrap().arrows[0].stream;
    p.set_stream_items(stream, &[(a, "Уточняет".into())], true)
        .unwrap();
    let before = p.rsf().unwrap();
    let plan = p
        .plan_item_move(&[extra, child, a, extra], dst, parent, Preserve)
        .unwrap();
    assert_eq!(plan.roots(), [a, extra]);
    assert_eq!(plan.items().len(), 3);
    assert_eq!((plan.blocks, plan.streams), (2, 1));
    assert_eq!(before, p.rsf().unwrap());
    plan.apply(&mut p, false).unwrap();
    assert!(plan.apply(&mut p, false).is_err());
    let p = reopen(&p);
    assert_eq!(p.db.children(src, -1), [root, end]);
    assert_eq!(p.db.children(src, root), [cousin]);
    assert_eq!(p.db.children(dst, parent), [kept, a, extra]);
    assert_eq!(p.db.children(dst, a), [child]);
    assert_eq!(
        p.db.item_tree(dst),
        [(parent, 0), (kept, 1), (a, 1), (child, 2), (extra, 1)]
    );
    assert_eq!(p.db.label(child), "Порт");
    let b = &p.page(owner).unwrap().blocks[0];
    assert_eq!((b.owner, b.link), (a, child));
    assert_eq!(p.db.stream_items(stream), [(a, "Уточняет".into())]);
}
#[test]
fn share_new_columns_remap_compatible_titles_and_keep_files_prices_and_type_identity() {
    let (mut p, src, dst, _, id) = setup();
    let zip = p.add_column(src, "Индекс", "Text", -1).unwrap();
    let oldfile = p.add_column(src, "Документ", "File", -1).unwrap();
    let newfile = p.add_column(dst, "Документ", "File", -1).unwrap();
    let oldnote = p.add_column(src, "Описание", "HTMLText", -1).unwrap();
    let newnote = p.add_column(dst, "Описание", "HTMLText", -1).unwrap();
    let rate = p.add_column(src, "Стоимость", "Price", -1).unwrap();
    let target = p.add_column(dst, "Стоимость", "Price", -1).unwrap();
    let common = p.add_column(src, "Активен", "Boolean", -1).unwrap();
    p.db.attach_column(dst, common).unwrap();
    let previous = p.add_item(dst, -1, "Север").unwrap();
    p.db.set_cell(previous, common, "Нет").unwrap();
    p.db.set_cell(id, zip, "00108").unwrap();
    p.db.set_cell(id, common, "Да").unwrap();
    p.db.set_cell(id, oldnote, "<p>Клиент</p>").unwrap();
    p.db.attach_file(id, oldfile, "Отчёт.txt", vec![0, 12, 23, 255])
        .unwrap();
    p.db.set_price(id, rate, "2021-10-25", 25.).unwrap();
    p.db.set_price(id, rate, "2022-10-25", 11.).unwrap();
    let plan = p.plan_item_move(&[id], dst, -1, Preserve).unwrap();
    let action = |a| plan.fields().iter().find(|f| f.id == a).unwrap().action;
    assert_eq!(action(zip), FieldAction::Attach);
    assert_eq!(action(oldfile), FieldAction::Map(newfile));
    assert_eq!(action(rate), FieldAction::Map(target));
    assert_eq!(action(common), FieldAction::Shared);
    assert_eq!(plan.discarded(), 0);
    plan.apply(&mut p, false).unwrap();
    let p = reopen(&p);
    assert_eq!(p.db.cell(id, zip), "00108");
    assert_eq!(p.db.cell(id, common), "Да");
    assert_eq!(p.db.cell(previous, common), "Нет");
    assert_eq!(p.db.cell(id, newfile), "Отчёт.txt");
    assert_eq!(
        p.db.file(&format!("elements/{id}/{newfile}/Core/file")),
        Some([0, 12, 23, 255].as_slice())
    );
    assert_eq!(p.db.cell(id, newnote), "<p>Клиент</p>");
    assert_eq!(p.db.cell(id, target), "11");
    assert_eq!(
        p.db.rows("prices")
            .iter()
            .filter(|r| r.element() == id && r.attr() == target)
            .count(),
        2
    );
    for a in [oldnote, oldfile, rate] {
        assert!(p.db.cell(id, a).is_empty());
    }
    assert!(p.db.columns(dst).iter().any(|a| a.attr() == zip));
}
#[test]
fn shared_columns_require_an_explicit_fresh_confirmation_before_discarding_any_cell() {
    let (mut p, src, dst, _, id) = setup();
    let addr = p.add_column(src, "Сайт", "Text", -1).unwrap();
    let file = p.add_column(src, "Здание", "File", -1).unwrap();
    let shared = p.add_column(src, "Код", "Text", -1).unwrap();
    p.db.attach_column(dst, shared).unwrap();
    p.db.set_cell(id, addr, "Оригинал").unwrap();
    p.db.attach_file(id, file, "Вид.png", vec![12, 35]).unwrap();
    p.db.set_cell(id, shared, "0007").unwrap();
    let plan = p.plan_item_move(&[id], dst, -1, Shared).unwrap();
    assert_eq!(plan.discarded(), 2);
    let initial = p.rsf().unwrap();
    assert!(plan.apply(&mut p, false).is_err());
    assert_eq!(initial, p.rsf().unwrap());
    p.db.attach_file(id, file, "Вид.png", vec![92, 18]).unwrap();
    assert!(plan.apply(&mut p, true).is_err());
    let new = p.plan_item_move(&[id], dst, -1, Shared).unwrap();
    p.db.set_cell(id, addr, "Новое значение").unwrap();
    assert!(new.apply(&mut p, true).is_err());
    p.plan_item_move(&[id], dst, -1, Shared)
        .unwrap()
        .apply(&mut p, true)
        .unwrap();
    let p = reopen(&p);
    assert_eq!(p.db.cell(id, shared), "0007");
    assert_eq!(p.db.cell(id, addr), "");
    assert!(
        p.db.file(&format!("elements/{id}/{file}/Core/file"))
            .is_none()
    );
    assert_eq!(p.db.label(id), "Пермь");
}
#[test]
fn field_remapping_preserves_absolute_formulas_and_quotes_while_an_external_dependency_blocks_discard()
 {
    let (mut p, src, dst, sibling, id) = setup();
    let rate = p.add_column(src, "Цена", "Double", -1).unwrap();
    let amount = p.add_column(src, "Итого", "Double", -1).unwrap();
    let dst_rate = p.add_column(dst, "Цена", "Double", -1).unwrap();
    let dst_amount = p.add_column(dst, "Итого", "Double", -1).unwrap();
    let details = p.add_column(src, "Значение", "Text", -1).unwrap();
    p.db.set_cell(id, rate, "20").unwrap();
    p.set_formula(cell(id, amount), &format!("E{id}A{rate}*2"), true)
        .unwrap();
    p.set_formula(
        cell(sibling, details),
        &format!("'E{id}A{rate} = '+E{id}A{amount}"),
        true,
    )
    .unwrap();
    assert!(p.plan_item_move(&[id], dst, -1, Shared).is_err());
    move_item(&mut p, id, dst, Preserve);
    let mut p = reopen(&p);
    assert_eq!(p.db.cell(id, dst_amount), "40");
    assert!(p.db.formula(cell(id, amount)).is_none());
    p.db.set_cell(id, dst_rate, "21").unwrap();
    assert_eq!(p.db.cell(id, dst_amount), "42");
    assert_eq!(p.db.cell(sibling, details), format!("E{id}A{rate} = 42"));
}
#[test]
fn initialize_destination_formulas_but_do_not_overwrite_moved_values() {
    let (mut p, src, dst, _, id) = setup();
    let amount = p.add_column(src, "Количество", "Double", -1).unwrap();
    p.db.attach_column(dst, amount).unwrap();
    let cost = p.add_column(dst, "Итого", "Double", -1).unwrap();
    p.set_formula(
        Target::Column {
            qualifier: dst,
            attribute: cost,
        },
        &format!("A{amount}*3"),
        true,
    )
    .unwrap();
    p.db.set_cell(id, amount, "5").unwrap();
    let mut conflict = p.clone();
    let other = conflict.add_column(src, "Итого", "Double", -1).unwrap();
    conflict.db.set_cell(id, other, "22").unwrap();
    assert!(conflict.plan_item_move(&[id], dst, -1, Preserve).is_err());
    move_item(&mut p, id, dst, Preserve);
    assert_eq!(p.db.cell(id, cost), "15");
    assert_eq!(reopen(&p).db.cell(id, cost), "15");
}
#[test]
fn incompatible_types_links_cross_group_refs_charts_and_table_contents_cannot_be_lost() {
    let (mut p, src, dst, root, a) = setup();
    let q = p.add_catalog("Соседи").unwrap();
    let first = p.add_item(q, -1, "Тула").unwrap();
    let amount = p.add_column(src, "Код", "Text", -1).unwrap();
    p.db.set_cell(a, amount, "074").unwrap();
    let mut test = p.clone();
    test.add_column(dst, "Код", "Long", -1).unwrap();
    assert!(test.plan_item_move(&[a], dst, -1, Preserve).is_err());
    let mut test = p.clone();
    let mat = test
        .add_column(src, "Сотрудничает", "ElementList", q)
        .unwrap();
    test.db.link(mat, a, first, Some("Заявка")).unwrap();
    assert!(test.plan_item_move(&[root], dst, -1, Shared).is_err());
    let mut test = p.clone();
    let link = test.add_column(q, "Столица", "OtherElement", src).unwrap();
    test.db.set_cell(first, link, "Пермь").unwrap();
    assert!(test.plan_item_move(&[a], dst, -1, Preserve).is_err());
    let mut test = p.clone();
    let table = test.add_column(src, "Состав", "Table", -1).unwrap();
    test.add_table_row(a, table).unwrap();
    assert!(test.plan_item_move(&[a], dst, -1, Shared).is_err());
    let mut test = p.clone();
    let val = test.add_column(src, "Вес", "Double", -1).unwrap();
    test.db.set_cell(a, val, "25").unwrap();
    let key = test.db.columns(src)[0].attr();
    test.add_chart(
        "Статистика",
        &Chart::new(
            Kind::Bar,
            Source::new(&test.db, src).unwrap(),
            key,
            vec![val],
        ),
    )
    .unwrap();
    assert!(test.plan_item_move(&[a], dst, -1, Preserve).is_err());
    for (ids, to, parent) in [
        (vec![], dst, -1),
        (vec![a, first], dst, -1),
        (vec![a], src, -1),
        (vec![a], dst, first),
        (vec![a], p.models[0].qualifier, -1),
    ] {
        assert!(p.plan_item_move(&ids, to, parent, Preserve).is_err());
    }
}

#[test]
fn keep_an_empty_field_referenced_by_a_formula_and_recalculate_it_after_the_move() {
    let (mut p, src, dst, parent, id) = setup();
    let x = p.add_column(src, "Позиция", "Double", -1).unwrap();
    let y = p.add_column(src, "Продолжение", "Double", -1).unwrap();
    p.set_formula(cell(parent, y), &format!("E{id}A{x}+4"), true)
        .unwrap();
    assert_eq!(p.db.cell(id, x), "");
    move_item(&mut p, id, dst, Preserve);
    let mut p = reopen(&p);
    p.db.set_cell(id, x, "12").unwrap();
    assert_eq!(p.db.cell(parent, y), "16");
}

#[test]
fn moving_several_roots_from_different_parents_repairs_both_chains_in_order() {
    let (mut p, src, dst, a, one) = setup();
    let two = p.add_item(src, a, "Продолжение").unwrap();
    let three = p.add_item(src, a, "Третий").unwrap();
    let four = p.add_item(src, a, "Четвёртый").unwrap();
    let b = p.add_item(src, -1, "Поволжье").unwrap();
    let other = p.add_item(src, b, "Порт").unwrap();
    let last = p.add_item(src, b, "Филиал").unwrap();
    let plan = p
        .plan_item_move(&[other, three, one], dst, -1, Preserve)
        .unwrap();
    plan.apply(&mut p, false).unwrap();
    let p = reopen(&p);
    assert_eq!(p.db.children(src, a), [two, four]);
    assert_eq!(p.db.children(src, b), [last]);
    assert_eq!(p.db.children(dst, -1), [one, three, other]);
}
