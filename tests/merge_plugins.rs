//! A collaborator may have a plugin that Tamus cannot interpret. Preserve
//! the original XML in a one-sided change. Never blend two incompatible edits.
use std::io::{Cursor, Write};
use tamus::{
    Project,
    merge::{Choices, Outcome, Pick, prepare},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

fn plugin(p: &Project, kind: &str, value: &str) -> Project {
    const NAME: &str = "data/Control/attribute_review_log.xml";
    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    let mut src = ZipArchive::new(Cursor::new(p.rsf().unwrap())).unwrap();
    for i in 0..src.len() {
        let f = src.by_index(i).unwrap();
        if f.name() != NAME {
            out.raw_copy_file(f).unwrap();
        }
    }
    out.start_file(NAME, SimpleFileOptions::default()).unwrap();
    write!(
        out,
        r#"<table name="review_log"><fields>
        <field id="0" name="STAGE" type="{kind}"/>
        </fields><data><row><f id="0">{value}</f></row></data></table>"#
    )
    .unwrap();
    Project::from_rsf(&out.finish().unwrap().into_inner()).unwrap()
}

fn blocked(base: &Project, first: &Project, second: &Project) {
    for (a, b) in [(first, second), (second, first)] {
        let message = match prepare(base, a, b, &Choices::new()) {
            Err(err) => format!("{err:#}"),
            Ok(_) => panic!("Нельзя смешивать изменения неизвестной таблицы"),
        };
        assert!(message.contains("review_log"), "{message}");
    }
}

#[test]
fn an_unknown_table_never_loses_a_column_type_change_during_a_concurrent_value_edit() {
    let base = plugin(&Project::demo(), "VARCHAR", "7");
    let mine = plugin(&base, "BIGINT", "7");
    let other = plugin(&base, "VARCHAR", "Согласовано");
    blocked(&base, &mine, &other);
    let text = plugin(&base, "VARCHAR", "8");
    let number = plugin(&base, "BIGINT", "8");
    blocked(&base, &text, &number);
}

#[test]
fn adjacent_swaps_and_a_shared_name_conflict_are_independent_of_plugin_data() {
    let mut p = Project::demo();
    let q = p.add_catalog("Этапы").unwrap();
    let a = p.add_item(q, -1, "Проверить").unwrap();
    let b = p.add_item(q, -1, "Согласовать").unwrap();
    let c = p.add_item(q, -1, "Отправить").unwrap();
    let base = plugin(&p, "VARCHAR", "Черновик");
    let (mut mine, mut other) = (base.clone(), base.clone());
    let root = base.models[0].root;
    mine.page_mut(root).unwrap().blocks[0].name = "Согласовать смету".into();
    other.page_mut(root).unwrap().blocks[0].name = "Проверить затраты".into();
    mine.db.move_item(b, -1, 0).unwrap();
    other.db.move_item(c, -1, 1).unwrap();
    assert_eq!(mine.db.children(q, -1), [b, a, c]);
    assert_eq!(other.db.children(q, -1), [a, c, b]);
    let mine = plugin(&mine, "VARCHAR", "Отдел продаж");
    let other_extra = plugin(&other, "VARCHAR", "Юристы");
    let original = [&base, &mine, &other, &other_extra].map(|p| p.rsf().unwrap());
    blocked(&base, &mine, &other_extra);

    let proposal = |picks: &Choices| prepare(&base, &mine, &other, picks).unwrap().outcome;
    let Outcome::Review(items) = proposal(&Choices::new()) else {
        panic!()
    };
    assert_eq!(items.len(), 2, "{items:?}");
    let order = items.iter().find(|c| c.order.is_some()).unwrap();
    let title = items.iter().find(|c| c.order.is_none()).unwrap();
    assert_eq!(title.local, "Согласовать смету");
    assert_eq!(title.remote, "Проверить затраты");
    for (side, expected) in [(Pick::Local, [b, a, c]), (Pick::Remote, [a, c, b])] {
        let mut picks = Choices::from([(order.key.clone(), side)]);
        let Outcome::Review(rest) = proposal(&picks) else {
            panic!()
        };
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].key, title.key);
        let labels = [(Pick::Local, &title.local), (Pick::Remote, &title.remote)];
        for (choice, name) in labels {
            picks.insert(title.key.clone(), choice);
            let Outcome::Ready(answer) = proposal(&picks) else {
                panic!()
            };
            let bytes = answer.rsf().unwrap();
            let reopened = Project::from_rsf(&bytes).unwrap();
            assert_eq!(reopened.db.children(q, -1), expected);
            assert_eq!(&reopened.page(root).unwrap().blocks[0].name, name);
            let review = &reopened.db.rows("review_log")[0];
            assert_eq!(review.get("STAGE"), "Отдел продаж");
        }
    }
    let unchanged = [&base, &mine, &other, &other_extra].map(|p| p.rsf().unwrap());
    assert_eq!(unchanged, original);
}
