//! A table from a third-party module is indivisible. Rows and column
//! types alone are not lossless for XML that has private annotations.
use super::{Database, Pick, Result, automatic, bail, ensure, short};
use sha2::{Digest, Sha256};
use std::borrow::Cow;

#[derive(PartialEq)]
struct Source<'a> {
    path: &'a str,
    bytes: Cow<'a, [u8]>,
    rows: usize,
    columns: usize,
}

fn source<'a>(db: &'a Database, name: &str) -> Result<Option<Source<'a>>> {
    let Some(table) = db.tables.get(name) else {
        return Ok(None);
    };
    Ok(Some(Source {
        path: &table.path,
        bytes: table.snapshot(db)?,
        rows: table.rows().len(),
        columns: table.fields.len(),
    }))
}

fn describe(snapshot: &Option<Source<'_>>) -> String {
    let Some(t) = snapshot else {
        return "Таблица отсутствует".into();
    };
    let hash = format!("{:x}", Sha256::digest(&t.bytes));
    format!(
        "{} стр. × {} ст. · {} байт · {}",
        t.rows,
        t.columns,
        t.bytes.len(),
        &hash[..12]
    )
}

pub(super) fn pick(name: &str, dbs: [&Database; 3]) -> Result<Pick> {
    // When a table turns into a non-table stream, the ordinary file
    // resolver would skip its path. Reject rather than discard either side.
    for table in dbs.iter().filter_map(|db| db.tables.get(name)) {
        for db in dbs {
            let path = &table.path;
            let stored = db.tables.get(name).is_some_and(|t| t.path == *path);
            ensure!(
                stored || db.file(path).is_none(),
                "В одной из версий таблица «{}» стала файлом. Сверьте копии вручную.",
                short(name)
            );
        }
    }
    let [base, mine, remote] = dbs.map(|db| source(db, name));
    let (b, l, s) = (base?, mine?, remote?);
    if let Some(side) = automatic(&b, &l, &s) {
        return Ok(side);
    }
    bail!(
        "Обе версии изменили таблицу «{}». Сохраните локальную копию и сравните данные модуля.\nИсходная · {}\nУ меня · {}\nНа сервере · {}\nПоказаны первые 12 знаков SHA-256. Автоматический перенос остановлен.",
        short(name),
        describe(&b),
        describe(&l),
        describe(&s)
    )
}
