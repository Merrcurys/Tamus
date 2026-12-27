use tamus::{Id, Project, formula::Target};

fn demo() -> (Project, Id, Id, Id, Id) {
    let mut p = Project::demo();
    let q = p.add_catalog("Заявки").unwrap();
    let a = p.add_column(q, "Бланк", "File", -1).unwrap();
    let desc = p.add_column(q, "Заголовок", "Text", -1).unwrap();
    let item = p.add_item(q, -1, "Заявка на ремонт").unwrap();
    p.set_formula(
        Target::Column {
            qualifier: q,
            attribute: desc,
        },
        "'Файл — '+[Бланк]",
        true,
    )
    .unwrap();
    (p, q, a, desc, item)
}

#[test]
fn replacing_renaming_and_clearing_recomputes_names_and_preserves_binary_data() {
    let (mut p, _, a, desc, item) = demo();
    p.db.attach_file(item, a, "Приложение 1.pdf", vec![0, 255, 1, 7])
        .unwrap();
    assert_eq!(p.db.cell(item, desc), "Файл — Приложение 1.pdf");
    let upload =
        p.db.value("attached_files", item, a)
            .unwrap()
            .get("UPLOAD_TIME")
            .to_owned();
    assert!(!upload.is_empty());
    p.db.rename_attachment(item, a, "Смета.pdf").unwrap();
    assert_eq!(p.db.cell(item, desc), "Файл — Смета.pdf");
    let mut q = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(q.db.attachment(item, a).unwrap(), [0, 255, 1, 7]);
    let row = q.db.value("attached_files", item, a).unwrap();
    assert_eq!(row.get("UPLOAD_TIME"), upload);
    assert_eq!(row.get("PATH"), "");
    q.db.attach_file(item, a, "README", Vec::new()).unwrap();
    assert_eq!(q.db.cell(item, desc), "Файл — README");
    let mut q = Project::from_rsf(&q.rsf().unwrap()).unwrap();
    assert!(q.db.attachment(item, a).unwrap().is_empty());
    q.set_user_cell(item, a, "").unwrap();
    assert_eq!(q.db.cell(item, desc), "Файл — ");
    assert_eq!(q.db.attachment(item, a), None);
    assert!(q.db.value("attached_files", item, a).is_none());
    assert!(q.db.rename_attachment(item, a, "Пусто").is_err());
}
#[test]
fn invalid_targets_and_unsafe_names_leave_the_old_file_and_all_metadata_untouched() {
    let (mut p, _, a, desc, item) = demo();
    let other = p.add_catalog("Клиенты").unwrap();
    let company = p.add_item(other, -1, "Ветер").unwrap();
    p.db.attach_file(item, a, "Анкета", vec![17]).unwrap();
    let before = p.rsf().unwrap();
    for invalid in [
        "",
        "  ",
        "..",
        ".",
        "../файл",
        "папка\\файл",
        "текст\0",
        "один\nдва",
    ] {
        assert!(p.db.attach_file(item, a, invalid, vec![77]).is_err());
        assert!(p.db.rename_attachment(item, a, invalid).is_err());
    }
    assert!(p.db.attach_file(company, a, "Другое", vec![41]).is_err());
    assert!(p.db.attach_file(item, desc, "Другое", vec![43]).is_err());
    assert_eq!(p.rsf().unwrap(), before);
}
#[test]
fn a_failed_recalculation_rolls_back_both_the_name_and_the_bytes() {
    let (mut p, q, a, _, item) = demo();
    p.db.attach_file(item, a, "План", vec![1, 2, 3]).unwrap();
    let c = p.add_column(q, "Индекс", "Double", -1).unwrap();
    p.set_formula(
        Target::Cell {
            element: item,
            attribute: c,
        },
        "1/(LENGTH([Бланк])-3)",
        true,
    )
    .unwrap();
    let before = p.rsf().unwrap();
    assert!(p.db.rename_attachment(item, a, "Акт").is_err());
    assert!(p.db.attach_file(item, a, "Акт", vec![44, 55]).is_err());
    assert_eq!(p.rsf().unwrap(), before);
}
