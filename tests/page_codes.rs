use std::collections::BTreeSet;
use tamus::{
    Id, Notation, Point, Project,
    decomposition::Layout,
    idl::Encoding,
    model::TreeNode,
    printing, render,
    search::{Index, Target},
};

fn example() -> (Project, Id, Id, Id) {
    let mut p = Project::new("Группа процессов", Notation::Idef0);
    let id = p.models[0].root;
    let context = p
        .add_block(id, Point::new(400., 222.), "Выполнить план", 3)
        .unwrap();
    let blocks = p
        .decompose_blocks(
            id,
            context,
            Notation::Idef0,
            Layout::Grid,
            &vec![String::new(); 20],
        )
        .unwrap();
    let children = p
        .decompose_blocks(
            context,
            blocks[0],
            Notation::Idef0,
            Layout::Stairs,
            &["Вложенный".into(), "Следующий".into()],
        )
        .unwrap();
    for (&parent, n) in [(&blocks[10], "Одиннадцатый"), (&children[0], "Вложенный")].into_iter()
    {
        let top = if parent == blocks[10] {
            context
        } else {
            blocks[0]
        };
        p.decompose_blocks(
            top,
            parent,
            Notation::Idef0,
            Layout::Grid,
            &[format!("{n} — ввод"), format!("{n} — вывод")],
        )
        .unwrap();
    }
    (p, context, blocks[10], children[0])
}

fn codes(p: &Project) -> Vec<String> {
    p.models[0].tree().into_iter().map(|n| n.code).collect()
}

#[test]
fn the_eleventh_process_and_the_first_child_of_the_first_process_are_different() {
    let (p, context, eleven, deep) = example();
    let m = &p.models[0];
    let all = m.tree();
    assert_eq!(
        all.iter()
            .map(|n| n.code.as_str())
            .collect::<BTreeSet<_>>()
            .len(),
        all.len()
    );
    for (code, target) in [
        ("A.11.", eleven),
        ("A11", deep),
        ("а.11.", eleven),
        ("a11", deep),
    ] {
        assert_eq!(TreeNode::by_code(&all, code).unwrap().unwrap().id, target);
        assert_eq!(printing::select(m, &[code.into()], None).unwrap(), [target]);
    }
    assert!(all.iter().any(|n| n.code == "A.11.1"));
    assert!(all.iter().any(|n| n.code == "A.20."));
    assert_eq!(
        TreeNode::by_code(&all, "A20").unwrap().unwrap().code,
        "A.20."
    );
    let svg = render::svg(m, context).unwrap();
    assert!(svg.contains(">A.11.</text>"));
    let index = Index::new(&p);
    for (id, query) in [
        (eleven, "A.11."),
        (eleven, "А.11."),
        (eleven, "а.11"),
        (deep, "A11"),
        (deep, "а11"),
    ] {
        let found = index.search(query, None);
        assert_eq!(
            index.entries[found[0].index].target,
            Target::Sheet { page: id },
            "{query}"
        );
    }
}

#[test]
fn long_process_numbers_survive_rsf_directory_and_idl() {
    let (p, _, _, _) = example();
    let expected = codes(&p);
    let next = Project::from_rsf(&p.rsf().unwrap()).unwrap();
    assert_eq!(codes(&next), expected);
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("Номера.ramus");
    p.write_directory(&dest).unwrap();
    assert_eq!(codes(&Project::open(&dest).unwrap()), expected);
    let idl = p.models[0].idl(Encoding::Utf8).unwrap();
    let text = std::str::from_utf8(&idl).unwrap();
    for code in ["A11", "A.11."] {
        assert!(text.contains(&format!("DIAGRAM GRAPHIC {code} ;")));
        assert!(text.contains(&format!("DETAIL REFERENCE N {code} ;")));
    }
    assert_eq!(codes(&Project::from_idl(&idl, None).unwrap()), expected);
}

#[test]
fn shorthand_never_picks_arbitrarily_between_two_dotted_codes() {
    let nodes = ["A1.11.", "A.11.1"]
        .into_iter()
        .enumerate()
        .map(|(i, code)| TreeNode {
            id: i as Id,
            parent: 0,
            depth: 2,
            code: code.into(),
            name: code.into(),
        })
        .collect::<Vec<_>>();
    assert!(TreeNode::by_code(&nodes, "A111").is_err());
    assert_eq!(TreeNode::by_code(&nodes, "a1.11.").unwrap().unwrap().id, 0);
}

#[test]
fn the_preview_and_actual_sheet_have_the_same_order_for_all_sizes() {
    use tamus::decomposition::Order;
    for layout in [Layout::Stairs, Layout::Grid] {
        for count in 2..=20 {
            let mut p = Project::new("Группа", Notation::Idef0);
            let root = p.models[0].root;
            let block = p
                .add_block(root, Point::new(380., 215.), "Этап", 3)
                .unwrap();
            let area = p.page(root).unwrap().area();
            let canonical = layout.boxes(area, count).unwrap();
            assert!(
                canonical
                    .windows(2)
                    .all(|a| a[0].x < a[1].x || a[0].x == a[1].x && a[0].y < a[1].y)
            );
            for order in [Order::Columns, Order::Rows] {
                let mut copy = p.clone();
                let rects = layout.boxes_in(area, count, order).unwrap();
                let names = (1..=count).map(|i| format!("Этап {i}")).collect::<Vec<_>>();
                let ids = copy
                    .decompose_ordered(root, block, Notation::Idef0, layout, order, &names)
                    .unwrap();
                let page = copy.page(block).unwrap();
                for (i, b) in page.blocks.iter().enumerate() {
                    assert_eq!((b.id, b.rect, &b.name), (ids[i], rects[i], &names[i]));
                }
            }
        }
    }
}
