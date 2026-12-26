use tamus::{
    Project,
    search::{Group, Index, Match, Target},
    templates::Example,
};
fn first(index: &Index, text: &str) -> (Target, String, Match) {
    let hits = index.search(text, None);
    let hit = hits.first().unwrap_or_else(|| panic!("{text}"));
    let e = &index.entries[hit.index];
    (e.target, e.title.clone(), hit.matched)
}
#[test]
fn codes_point_to_filled_sheets_and_leaf_blocks() {
    let p = Example::Order.build().unwrap();
    let m = &p.models[0];
    let child = m.pages[&m.root].blocks[0].id;
    let leaf = m.pages[&child].blocks[0].id;
    let index = Index::new(&p);
    for code in ["A-0", "а-0", "ф-0"] {
        assert_eq!(first(&index, code).0, Target::Sheet { page: m.root });
    }
    assert_eq!(first(&index, "A0").0, Target::Sheet { page: child });
    for code in ["A1", "а1", "Ф1"] {
        assert_eq!(
            first(&index, code).0,
            Target::Block {
                page: child,
                block: leaf
            }
        );
    }
    assert_eq!(first(&index, "А0 выдать").1, "Выдать заказ");
    assert_eq!(
        first(&index, &format!("#{leaf}")).0,
        Target::Block {
            page: child,
            block: leaf
        }
    );
    assert!(index.search("#9876543210", None).is_empty());
}
#[test]
fn normalizes_letters_layout_transpositions_and_titles() {
    let index = Index::new(&Example::Order.build().unwrap());
    assert_eq!(first(&index, "pfrfp").1, "Заказ");
    assert_eq!(first(&index, "pfrfp").2, Match::Layout);
    assert_eq!(first(&index, "принтяь заказ").1, "Принять заказ");
    assert_eq!(first(&index, "принтяь заказ").2, Match::Typo);
    assert_eq!(first(&index, "выдат заказ").1, "Выдать заказ");
    assert!(index.search("три совершенно других слова", None).is_empty());
    assert!(
        index
            .search("заказ", Some(Group::Blocks))
            .iter()
            .all(|h| matches!(index.entries[h.index].target, Target::Block { .. }))
    );
    let cost = Index::new(&Example::Cost.build().unwrap());
    assert_eq!(first(&cost, "верстка").1, "Вёрстка");
    assert_eq!(first(&cost, "ве\u{308}рстка").1, "Вёрстка");
    let pattern = tamus::search::Query::new("ыфму");
    assert!(pattern.label("Сохранить", "save").is_some());
}
#[test]
fn all_workspaces_have_destinations_and_data_is_live() {
    let mut p = Example::Order.build().unwrap();
    let index = Index::new(&p);
    assert!(matches!(
        first(&index, "исполнители").0,
        Target::Catalog { .. }
    ));
    assert!(matches!(
        first(&index, "этапы обработки").0,
        Target::Report { .. }
    ));
    assert!(matches!(first(&index, "накладная").0, Target::Item { .. }));
    assert_eq!(first(&index, "внутренний 101").1, "Оператор");
    let q = p.add_catalog("Особые документы").unwrap();
    p.add_item(q, -1, "Новый черновик").unwrap();
    assert!(index.search("новый черновик", None).is_empty());
    assert!(
        matches!(first(&Index::new(&p),"новый черновик").0,Target::Item{qualifier,..} if qualifier==q)
    );
    let roles = Index::new(&Example::Team.build().unwrap());
    assert!(matches!(first(&roles, "RACI").0, Target::Matrix { .. }));
    let chart = Index::new(&Example::Cost.build().unwrap());
    assert!(matches!(
        first(&chart, "затраты по этапам").0,
        Target::Chart { .. }
    ));
    let support = Index::new(&Example::Helpdesk.build().unwrap());
    assert_eq!(first(&support, "D2").1, "База знаний");
}
#[test]
#[ignore = "needs upstream Ramus in ../ramus"]
fn every_legacy_flow_is_reachable_and_leaf_codes_resolve() {
    let p = Project::open(std::path::Path::new(
        "../ramus/dest/doc/ru/Model example.rsf",
    ))
    .unwrap();
    let index = Index::new(&p);
    let m = &p.models[0];
    let node = m.tree().into_iter().find(|n| n.code == "A111").unwrap();
    assert_eq!(
        first(&index, "А111").0,
        Target::Block {
            page: node.parent,
            block: node.id
        }
    );
    assert_eq!(
        index.search("", Some(Group::Flows)).len(),
        m.pages.values().map(|d| d.arrows.len()).sum::<usize>()
    );
    assert!(!index.search("транспорт", Some(Group::Blocks)).is_empty());
}

#[test]
fn preview_shows_remote_match_in_long_multiline_value() {
    let value = format!(
        "{}Подъёмник\n№52{}",
        "дерево · ".repeat(120),
        " — отгрузка".repeat(90)
    );
    let query = tamus::search::Query::new("подъем");
    let preview = query.excerpt(&value, Match::Direct);
    assert!(preview.contains("Подъёмник №52"));
    assert!(preview.starts_with('…') && preview.ends_with('…'));
    assert!(preview.chars().count() <= 182);
    assert_eq!(
        tamus::search::Query::new("gjl]tv").excerpt(&value, Match::Layout),
        preview
    );
}
