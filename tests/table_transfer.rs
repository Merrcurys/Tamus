use tamus::{
    Id, Project,
    catalog::TableOperation::{Copy, Move},
    editing::Session,
    formula::Target,
};
struct Case {
    p: Project,
    q: Id,
    t: Id,
    source: Id,
    dest: Id,
    lines: [Id; 2],
    count: Id,
    price: Id,
    total: Id,
    receipt: Id,
    description: Id,
    owner: Id,
}

fn sample() -> Case {
    let mut p = Project::demo();
    let q = p.add_catalog("Отгрузки").unwrap();
    let source = p.add_item(q, -1, "Договор").unwrap();
    let dest = p.add_item(q, -1, "Дополнение").unwrap();
    let price = p.add_column(q, "Тариф", "Long", -1).unwrap();
    let count = p.add_column(q, "Часы", "Long", -1).unwrap();
    let total = p.add_column(q, "Сумма", "Long", -1).unwrap();
    let receipt = p.add_column(q, "Акт", "File", -1).unwrap();
    let description = p.add_column(q, "Пояснение", "HTMLText", -1).unwrap();
    let owner = p.add_column(q, "Автор", "OtherElement", q).unwrap();
    let t = p
        .add_table(q, "Работы", &[count, total, receipt, description, owner])
        .unwrap();
    p.db.set_cell(source, price, "5").unwrap();
    p.db.set_cell(dest, price, "9").unwrap();
    let lines = ["11", "20"].map(|v| {
        let id = p.add_table_row(source, t).unwrap();
        p.db.set_cell(id, count, v).unwrap();
        id
    });
    let x = lines[0];
    p.db.set_cell(x, owner, "Договор").unwrap();
    p.db.set_cell(x, description, "<p>Проверить <b>объём</b></p>")
        .unwrap();
    p.db.attach_file(x, receipt, "акт.pdf", vec![0, 255, 42])
        .unwrap();
    p.set_formula(
        Target::Table {
            qualifier: q,
            table: t,
            attribute: total,
        },
        "[Работы.Часы] * [Тариф]",
        true,
    )
    .unwrap();
    Case {
        p,
        q,
        t,
        source,
        dest,
        lines,
        count,
        price,
        total,
        receipt,
        description,
        owner,
    }
}

#[test]
fn copying_selected_table_rows_preserves_attachments_and_uses_the_new_rate() {
    let Case {
        p,
        t,
        source,
        dest,
        lines: [x, y],
        count,
        total,
        receipt,
        description,
        owner,
        ..
    } = sample();
    let before = p.rsf().unwrap();
    let mut doc = Session::new(p, true);
    let cloned = doc
        .edit("Скопировать", |p| {
            p.transfer_table_rows(source, t, &[y, x], dest, Copy)
        })
        .unwrap();
    assert_eq!(doc.project().db.table_rows(source, t), [x, y]);
    assert_eq!(doc.project().db.table_rows(dest, t), cloned);
    assert_eq!(cloned.len(), 2);
    assert!(cloned.iter().all(|id| *id != x && *id != y));
    let copy = &doc.project().db;
    let a = cloned[0];
    assert_eq!(copy.cell(a, count), "11");
    assert_eq!(copy.cell(x, total), "55");
    assert_eq!(copy.cell(a, total), "99");
    assert_eq!(copy.cell(cloned[1], total), "180");
    assert_eq!(copy.cell(a, description), copy.cell(x, description));
    assert!(copy.cell(a, description).contains("объём"));
    assert_eq!(copy.cell(a, owner), "Договор");
    assert_eq!(copy.attachment(a, receipt), Some(&[0, 255, 42][..]));
    let rsf = doc.project().rsf().unwrap();
    let mut saved = Project::from_rsf(&rsf).unwrap();
    saved
        .db
        .attach_file(a, receipt, "новый.pdf", vec![2])
        .unwrap();
    assert_eq!(saved.db.attachment(x, receipt), Some(&[0, 255, 42][..]));
    assert_eq!(saved.db.attachment(a, receipt), Some(&[2][..]));
    assert!(doc.undo());
    assert_eq!(doc.project().rsf().unwrap(), before);
    assert!(doc.redo());
    assert_eq!(doc.project().rsf().unwrap(), rsf);
}

#[test]
fn moving_table_rows_keeps_their_ids_and_recomputes_dependent_cells_in_one_step() {
    let Case {
        p,
        t,
        source,
        dest,
        lines: [x, y],
        price,
        total,
        receipt,
        ..
    } = sample();
    let mut doc = Session::new(p, true);
    let before = doc.project().rsf().unwrap();
    let moved = doc
        .edit("Перенести", |p| {
            p.transfer_table_rows(source, t, &[x], dest, Move)
        })
        .unwrap();
    assert_eq!(moved, [x]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Акты.ramus");
    doc.project().write_directory(&path).unwrap();
    let mut copy = Project::open(&path).unwrap();
    assert_eq!(copy.db.table_rows(source, t), [y]);
    assert_eq!(copy.db.table_rows(dest, t), [x]);
    assert_eq!(copy.db.attachment(x, receipt), Some(&[0, 255, 42][..]));
    assert_eq!(copy.db.cell(x, total), "99");
    assert_eq!(copy.db.cell(y, total), "100");
    copy.db.set_cell(dest, price, "3").unwrap();
    assert_eq!(copy.db.cell(x, total), "33");
    assert_eq!(copy.db.cell(y, total), "100");
    assert!(doc.undo());
    assert_eq!(doc.project().rsf().unwrap(), before);
}

#[test]
fn copying_a_cell_rule_remaps_only_the_selected_rows_and_preserves_external_references() {
    let Case {
        mut p,
        t,
        source,
        dest,
        lines: [x, y],
        count,
        ..
    } = sample();
    let ref_cell = |element| Target::Cell {
        element,
        attribute: count,
    };
    let expr = format!("E{x}A{count} + 1");
    p.set_formula(ref_cell(y), &expr, true).unwrap();
    assert_eq!(p.db.cell(y, count), "12");
    let pair = p
        .transfer_table_rows(source, t, &[x, y], dest, Copy)
        .unwrap();
    let mut p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    p.db.set_cell(pair[0], count, "30").unwrap();
    assert_eq!(p.db.cell(pair[1], count), "31");
    assert_eq!(p.db.cell(y, count), "12");
    assert!(p.db.formula(ref_cell(pair[1])).unwrap().automatic);
    let other = p.transfer_table_rows(source, t, &[y], dest, Copy).unwrap();
    p.db.set_cell(x, count, "7").unwrap();
    assert_eq!(p.db.cell(other[0], count), "8");
    assert_eq!(p.db.cell(y, count), "8");
    assert_eq!(p.db.cell(pair[1], count), "31");
}

#[test]
fn wrong_table_owner_repeated_ids_and_calculation_errors_cannot_publish_half_a_transfer() {
    let Case {
        mut p,
        q,
        t,
        source,
        dest,
        lines: [x, y],
        price,
        total,
        ..
    } = sample();
    let foreign = p.add_catalog("Дополнения").unwrap();
    let outside = p.add_item(foreign, -1, "Другое").unwrap();
    let other = p.add_table_row(dest, t).unwrap();
    let before = p.rsf().unwrap();
    for op in [Copy, Move] {
        for (attr, to, rows) in [
            (t, source, vec![x]),
            (price, dest, vec![y]),
            (t, dest, vec![]),
            (t, dest, vec![x, x]),
            (t, dest, vec![x, other]),
            (t, outside, vec![y]),
        ] {
            assert!(p.transfer_table_rows(source, attr, &rows, to, op).is_err());
            assert_eq!(p.rsf().unwrap(), before);
        }
    }
    p.set_formula(
        Target::Table {
            qualifier: q,
            table: t,
            attribute: total,
        },
        "[Работы.Часы] / [Тариф]",
        true,
    )
    .unwrap();
    let empty = p.add_item(q, -1, "Без тарифа").unwrap();
    p.db.set_cell(empty, price, "0").unwrap();
    let before = p.rsf().unwrap();
    for op in [Move, Copy] {
        assert!(
            p.transfer_table_rows(source, t, &[x, y], empty, op)
                .is_err()
        );
        assert_eq!(p.rsf().unwrap(), before);
    }
}
