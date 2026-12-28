use tamus::{
    Id, Notation, Point, Project,
    editing::{Selection, Session},
    merge::{Choices, Outcome, reconcile},
    render,
    search::{Index, Target},
    transfer::Options,
};

fn example() -> (Project, Id, Id, Id) {
    let mut p = Project::new("Работа по заявке", Notation::Dfds);
    let root = p.models[0].root;
    let id = p
        .add_block(root, Point::new(322., 130.), "Принять заявку", 1)
        .unwrap();
    let roles = p.add_catalog("Роли").unwrap();
    let owner = p.add_item(roles, -1, "Логистика").unwrap();
    let b = &mut p.page_mut(root).unwrap().blocks[0];
    b.long_name = r"\role · проверить код документа".into();
    b.owner = owner;
    let term = p.create_term_column(root).unwrap();
    p.materialize().unwrap();
    p.set_user_cell(id, term, "три дня").unwrap();
    (p, root, id, term)
}

fn reopen(p: &Project) -> Project {
    Project::from_rsf(&p.rsf().unwrap()).unwrap()
}

fn check(p: &Project) {
    let m = &p.models[0];
    let b = &m.pages[&m.root].blocks[0];
    let title = p.db.dfds_title(m.qualifier).unwrap();
    assert_eq!(p.db.kind(title), "DFDSName");
    assert_eq!(p.db.cell(b.id, title), b.name);
    assert_eq!(p.db.label(b.id), b.name);
    assert_eq!(m.term(b.id), "три дня");
    let row = p.db.value("dfds_names", b.id, title).unwrap();
    assert_eq!(row.get("SHORT_NAME"), b.name);
    assert_eq!(row.get("LONG_NAME"), b.long_name);
    assert!(p.db.value("texts", b.id, title).is_none());
    let svg = render::svg(m, m.root).unwrap();
    assert!(
        svg.contains("Сроки  три дня") || svg.contains("Сроки три дня"),
        "{svg}"
    );
    assert!(svg.contains("Логистика"));
    assert!(svg.contains("документа"));
    assert_eq!(svg.matches("stroke-dasharray=\"1 2\"").count(), 2);
    assert!(render::pdf(m, &[m.root]).unwrap().starts_with(b"%PDF-"));
}

#[test]
fn title_rename_in_table_then_movement_keeps_two_part_values_in_both_formats() {
    let (p, root, id, _) = example();
    let mut p = reopen(&p);
    let a = p.db.dfds_title(p.models[0].qualifier).unwrap();
    p.set_user_cell(id, a, "Разобрать заявку").unwrap();
    p.page_mut(root).unwrap().blocks[0].rect.x += 27.;
    let mut p = reopen(&p);
    check(&p);
    assert_eq!(p.db.label(id), "Разобрать заявку");
    p.page_mut(root).unwrap().blocks[0].name = "Согласовать".into();
    let p = reopen(&p);
    check(&p);
    assert_eq!(p.db.label(id), "Согласовать");
    let index = Index::new(&p);
    assert!(
        index
            .search("код документа", None)
            .iter()
            .any(|hit| index.entries[hit.index].target
                == Target::Block {
                    page: root,
                    block: id
                })
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Проект.ramus");
    p.write_directory(&path).unwrap();
    let q = Project::open(&path).unwrap();
    check(&q);
    assert_eq!(q.db.label(id), "Согласовать");
}

#[test]
fn a_mixed_model_enables_composite_names_without_discarding_the_old_column() {
    let mut p = Project::new("Документы", Notation::Idef0);
    let root = p.models[0].root;
    let a = p
        .add_block(root, Point::new(260., 200.), "Заявка", 1)
        .unwrap();
    p.decompose(root, a, Notation::Dfds).unwrap();
    let b = p
        .add_block(a, Point::new(461., 180.), "Направить", 1)
        .unwrap();
    let q = p.models[0].qualifier;
    let old = p.db.qualifier(q).unwrap().id("ATTRIBUTE_FOR_NAME");
    let title = p.enable_dfds_names(a).unwrap();
    assert_ne!(old, title);
    assert_eq!(p.enable_dfds_names(root).unwrap(), title);
    p.page_mut(a).unwrap().blocks[0].long_name = "Копию приложить к делу".into();
    let mut p = reopen(&p);
    p.set_user_cell(b, title, "Отправить").unwrap();
    let p = reopen(&p);
    assert_eq!(p.db.cell(a, old), "Заявка");
    assert_eq!(p.db.cell(b, old), "Направить");
    assert_eq!(p.db.cell(b, title), "Отправить");
    assert_eq!(
        p.page(a).unwrap().block(b).unwrap().long_name,
        "Копию приложить к делу"
    );
}

#[test]
fn selecting_a_different_term_column_never_deletes_the_values() {
    let (mut p, root, id, term) = example();
    let q = p.models[0].qualifier;
    let date = p.add_column(q, "Окончание", "Date", -1).unwrap();
    p.set_user_cell(id, date, "2027-01-19").unwrap();
    p.set_term_attribute(root, date).unwrap();
    assert_eq!(p.models[0].term(id), "2027-01-19");
    p.set_term_attribute(root, -1).unwrap();
    assert_eq!(p.models[0].term(id), "");
    let mut p = reopen(&p);
    assert_eq!(p.db.cell(id, date), "2027-01-19");
    assert_eq!(p.db.cell(id, term), "три дня");
    assert!(p.set_term_attribute(root, 900001).is_err());
    assert!(
        p.set_term_attribute(root, p.db.dfds_title(q).unwrap())
            .is_err()
    );
    p.set_term_attribute(root, term).unwrap();
    check(&reopen(&p));
}

#[test]
fn copies_remap_the_preference_and_recalculate_labels() {
    let (p, root, id, _) = example();
    for selected in [root, id] {
        let (q, _) = p.copy_branch(selected, Options::default()).unwrap();
        check(&reopen(&q));
    }
    let mut to = Project::demo();
    let summary = to.import_model(&p, root, None, Options::default()).unwrap();
    let copy = reopen(&to);
    let m = copy.model(summary.root).unwrap();
    let b = &m.pages[&m.root].blocks[0];
    assert_eq!(m.term(b.id), "три дня");
    assert!(b.long_name.contains("документа"));
    assert!(render::svg(m, m.root).unwrap().contains("Логистика"));
}

#[test]
fn descriptions_are_searchable_comparable_and_follow_clipboard_undo() {
    let (p, root, id, _) = example();
    let mut next = p.clone();
    next.page_mut(root).unwrap().blocks[0].long_name = "Выписать чек".into();
    let diff = p.compare(&next).unwrap();
    assert!(
        diff.changes
            .iter()
            .flat_map(|c| &c.fields)
            .any(|c| c.name == "Описание DFDS")
    );
    let mut editor = Session::new(next, true);
    editor.select(Some(Selection::Block(id)));
    let frag = editor.copy().unwrap();
    editor.paste(&frag, Point::new(198., 0.)).unwrap();
    let copy = reopen(editor.project());
    let duplicate = &copy.page(root).unwrap().blocks[1];
    assert_eq!(duplicate.long_name, "Выписать чек");
    assert_eq!(copy.models[0].term(duplicate.id), "три дня");
    assert!(editor.undo());
    assert_eq!(editor.page().unwrap().blocks.len(), 1);
    let mut other = Session::new(Project::new("План", Notation::Idef0), true);
    other.paste(&frag, Point::default()).unwrap();
    let inserted = reopen(other.project());
    assert_eq!(
        inserted.models[0].pages[&other.page_id()].blocks[0].long_name,
        "Выписать чек"
    );
    assert!(other.undo());
    assert!(
        other
            .project()
            .db
            .dfds_title(other.project().models[0].qualifier)
            .is_none()
    );
}

#[test]
fn a_conflict_over_one_title_keeps_the_cached_and_typed_values_together() {
    let (base, root, id, _) = example();
    let (mut local, mut remote) = (base.clone(), base.clone());
    local.page_mut(root).unwrap().blocks[0].name = "Принять".into();
    remote.page_mut(root).unwrap().blocks[0].name = "Проверить".into();
    let result = reconcile(&base, &local, &remote, &Choices::new()).unwrap();
    let Outcome::Review(v) = result else {
        panic!("ожидается конфликт");
    };
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].key, format!("name/{id}"));
}

#[test]
fn pasting_text_deadlines_into_a_date_column_is_atomic() {
    let (p, _, id, _) = example();
    let mut source = Session::new(p, true);
    source.select(Some(Selection::Block(id)));
    let frag = source.copy().unwrap();
    let mut p = Project::new("Запрос", Notation::Dfds);
    let root = p.models[0].root;
    let date = p
        .add_column(p.models[0].qualifier, "Дата", "Date", -1)
        .unwrap();
    p.set_term_attribute(root, date).unwrap();
    let mut target = Session::new(p, true);
    assert!(target.paste(&frag, Point::default()).is_err());
    assert!(target.page().unwrap().blocks.is_empty());
    assert!(!target.dirty());
    target
        .edit("Убрать срок", |p| p.set_term_attribute(root, -1))
        .unwrap();
    target.paste(&frag, Point::default()).unwrap();
    let copy = reopen(target.project());
    let m = &copy.models[0];
    let b = &m.pages[&root].blocks[0];
    assert_eq!(m.term(b.id), "три дня");
    assert_eq!(b.owner, -1);
    assert_eq!(copy.db.kind(m.term_attribute), "Text");
    assert_eq!(copy.db.cell(b.id, date), "");
}

#[test]
fn dfds_labels_are_derived_without_rewriting_source_fields() {
    let (mut p, root, id, a) = example();
    let b = &mut p.page_mut(root).unwrap().blocks[0];
    b.long_name = r"\role — \term".into();
    let owner = b.owner;
    let attr =
        p.db.qualifier(p.db.element(owner).unwrap().qualifier())
            .unwrap()
            .id("ATTRIBUTE_FOR_NAME");
    p.set_user_cell(owner, attr, r"Новая \term").unwrap();
    p.set_user_cell(id, a, "до 15 мая").unwrap();
    let q = reopen(&p);
    let m = &q.models[0];
    let b = m.pages[&root].block(id).unwrap();
    assert_eq!(b.long_name, r"\role — \term");
    assert_eq!(m.dfds_text(b, &b.long_name), r"Новая \term — до 15 мая");
    assert_eq!(m.dfds_text(b, r"\unrelated"), r"\unrelated");
}

fn member(id: Id) -> tamus::catalog::StreamMember {
    tamus::catalog::StreamMember {
        source: tamus::catalog::StreamSource::Record(id),
        status: "На смене".into(),
    }
}

#[test]
fn dfds_role_detach_is_independent_of_stream_data_and_explicit_owner() {
    let mut p = Project::new("Рассмотрение", Notation::Dfds);
    let root = p.models[0].root;
    let id = p
        .add_block(root, Point::new(240., 150.), r"\role", 1)
        .unwrap();
    let role = p.add_block(root, Point::new(425., 245.), "", 1003).unwrap();
    assert!(p.set_role_process(root, id, Some(role)).is_err());
    assert!(p.set_role_process(root, role, Some(role)).is_err());
    assert_eq!(p.set_role_process(root, role, Some(id)).unwrap(), 1);
    assert_eq!(p.set_role_process(root, role, None).unwrap(), 1);
    assert_eq!(p.set_role_process(root, role, None).unwrap(), 0);
    p.set_role_process(root, role, Some(id)).unwrap();
    let q = p.add_catalog("Исполнители").unwrap();
    let who = p.add_item(q, -1, "Инженер").unwrap();
    let old = p.rsf().unwrap();
    assert!(
        p.apply_role_members(root, role, &[member(who), member(who)], true)
            .is_err()
    );
    assert_eq!(old, p.rsf().unwrap());
    assert!(
        p.apply_role_members(root, id, &[member(who)], true)
            .is_err()
    );
    p.apply_role_members(root, role, &[member(who)], true)
        .unwrap();
    let p = reopen(&p);
    let m = &p.models[0];
    let b = p.page(root).unwrap().block(id).unwrap();
    assert_eq!(b.owner, -1);
    assert_eq!(m.dfds_text(b, &b.name), "Инженер");
    assert_eq!(p.responsibilities().unwrap().get(b), &[who]);
    let r = p.page(root).unwrap().block(role).unwrap();
    assert_eq!(r.owner, id);
    assert_eq!(m.role_title(r), "Инженер (На смене)");
    assert!(!m.issues().iter().any(|issue| issue.object == Some(role)));
    assert!(render::svg(m, root).unwrap().contains("Инженер"));
    let link = r.link;
    assert_eq!(p.db.stream_members(link), [member(who)]);
    let mut doc = Session::new(p, true);
    assert_eq!(
        doc.edit_counted("Отвязать", |p| p.set_role_process(root, role, None))
            .unwrap(),
        1
    );
    let detached = reopen(doc.project());
    let b = detached.page(root).unwrap().block(id).unwrap();
    assert!(detached.responsibilities().unwrap().get(b).is_empty());
    assert_eq!(detached.models[0].dfds_text(b, &b.name), "");
    let r = detached.page(root).unwrap().block(role).unwrap();
    assert_eq!((r.owner, r.link), (-1, link));
    assert_eq!(detached.db.stream_members(link), [member(who)]);
    let warnings = detached.models[0].issues();
    let role_warnings = warnings
        .iter()
        .filter(|issue| issue.object == Some(role))
        .collect::<Vec<_>>();
    assert_eq!(role_warnings.len(), 1);
    assert_eq!(role_warnings[0].rule, tamus::validate::Rule::IsolatedObject);
    assert!(doc.undo());
    assert!(!doc.dirty());
    assert_eq!(doc.page().unwrap().block(role).unwrap().owner, id);
}

#[test]
fn dfds_roles_distinguish_ambiguous_names_and_follow_references_after_copy() {
    let mut p = Project::new("Контроль", Notation::Dfds);
    let root = p.models[0].root;
    let id = p
        .add_block(root, Point::new(200., 100.), r"\role", 1)
        .unwrap();
    let role = p
        .add_block(root, Point::new(475., 220.), "Приёмка", 1003)
        .unwrap();
    let q = p.add_catalog("Участники").unwrap();
    let one = p.add_item(q, -1, "Яна").unwrap();
    let two = p.add_item(q, -1, "Антон").unwrap();
    p.set_role_process(root, role, Some(id)).unwrap();
    p.apply_role_members(root, role, &[member(one), member(two)], true)
        .unwrap();
    let p = reopen(&p);
    let b = p.page(root).unwrap().block(id).unwrap();
    assert_eq!(p.responsibilities().unwrap().get(b), &[two, one]);
    assert_eq!(p.models[0].dfds_text(b, &b.name), "");
    let saved_link = p.page(root).unwrap().block(role).unwrap().link;
    let mut other = Project::demo();
    let info = other
        .import_model(&p, root, None, Options::default())
        .unwrap();
    let other = reopen(&other);
    let d = other.page(info.root).unwrap();
    let r = d.blocks.iter().find(|b| b.dfds_role()).unwrap();
    assert!(d.block(r.owner).unwrap().process());
    assert_eq!(other.db.stream_members(r.link).len(), 2);
    let mut doc = Session::new(p, true);
    doc.select_many(vec![Selection::Block(id), Selection::Block(role)]);
    let f = doc.copy().unwrap();
    doc.paste(&f, Point::new(72., 92.)).unwrap();
    let mut p = reopen(doc.project());
    let d = p.page(root).unwrap();
    let r = d
        .blocks
        .iter()
        .find(|b| b.dfds_role() && b.id != role)
        .unwrap();
    assert_ne!(r.link, saved_link);
    assert_ne!(r.owner, id);
    assert!(d.block(r.owner).unwrap().process());
    assert_eq!(p.db.stream_members(r.link), [member(one), member(two)]);
    let (copy, process) = (r.id, r.owner);
    p.apply_role_members(root, copy, &[member(one)], true)
        .unwrap();
    p.delete_block(root, process).unwrap();
    let p = reopen(&p);
    let d = p.page(root).unwrap();
    assert_eq!(d.block(copy).unwrap().owner, -1);
    assert_eq!(p.db.stream_members(saved_link), [member(one), member(two)]);
    assert_eq!(
        p.db.stream_members(d.block(copy).unwrap().link),
        [member(one)]
    );
}
