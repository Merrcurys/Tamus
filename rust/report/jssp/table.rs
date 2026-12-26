//! A query keeps the position of each result in the preceding collection.
//! Materializing or sorting a table therefore leaves the iterators intact.
use super::*;
use std::cmp::Ordering;

pub(super) struct Table {
    columns: usize,
    rows: Vec<Vec<usize>>,
}

fn compare(a: &Val, b: &Val) -> Ordering {
    match (a, b) {
        (Val::Null, Val::Null) => Ordering::Equal,
        (Val::Null, _) => Ordering::Greater,
        (_, Val::Null) => Ordering::Less,
        (Val::Number(x), Val::Number(y)) => x.total_cmp(y),
        (Val::Bool(x), Val::Bool(y)) => x.cmp(y),
        (Val::Date(x), Val::Date(y)) => x.cmp(y),
        (Val::Text(x), Val::Text(y)) => x.cmp(y),
        _ => rank(a).cmp(&rank(b)),
    }
}
fn rank(v: &Val) -> u8 {
    match v {
        Val::Number(_) => 0,
        Val::Bool(_) => 1,
        Val::Date(_) => 2,
        Val::Text(_) => 3,
        _ => 4,
    }
}

impl<'a> View<'a> {
    pub(super) fn seek(&mut self, mut i: usize, mut pos: usize) -> Result<()> {
        self.charge(self.collections[i].depth)?;
        loop {
            let r = &mut self.collections[i];
            r.position = pos;
            let Some(parent) = r.parent else { break };
            if pos > r.items.len() {
                break;
            }
            if pos != 0 {
                pos = r.origins[pos - 1] + 1;
            }
            i = parent;
        }
        Ok(())
    }
    fn identity(&self, key: usize) -> Result<(Id, &'a str)> {
        let r = self.get_row(key)?;
        Ok((r.id, self.graph.status(&[r.from, r.id])))
    }
    pub(super) fn index_of(&mut self, i: usize, v: &Val) -> Result<Val> {
        self.charge(self.collections[i].items.len() + 1)?;
        if let Val::Host(k) = v
            && matches!(self.object(*k)?, Object::Item(_))
        {
            let needle = self.identity(*k)?;
            for (p, &key) in self.collections[i].items.iter().enumerate() {
                if self.identity(key)? == needle {
                    return Ok(numeric(p as i64));
                }
            }
        }
        Ok(numeric(-1))
    }
    pub(super) fn join_rows(&mut self, i: usize) -> Result<Val> {
        let mut text = String::new();
        self.charge(self.collections[i].items.len() + 1)?;
        for p in 0..self.collections[i].items.len() {
            let row = self.get_row(self.collections[i].items[p])?;
            let field = self.name(row)?.string()?;
            self.charge(field.len() / 16 + 1)?;
            ensure!(
                text.len() + field.len() + 2 <= PAGE_LIMIT,
                "Слишком большой список значений"
            );
            if p > 0 {
                text.push_str("; ");
            }
            text.push_str(&field);
        }
        Val::text(text)
    }
    fn sorted(&mut self, items: &[usize], field: Option<&str>) -> Result<Vec<usize>> {
        let mut values = Vec::with_capacity(items.len());
        self.charge(items.len() * items.len().max(1).ilog2() as usize + 1)?;
        for (i, &item) in items.iter().enumerate() {
            let row = self.get_row(item)?;
            let value = if let Some(field) = field {
                self.attribute(row, field)?
            } else {
                self.name(row)?
            };
            let key = match value {
                Val::Text(s) => {
                    self.charge(s.len() / 16 + 1)?;
                    // Russian Ё collates with Е rather than after Я.
                    Val::text(s.to_lowercase().replace('ё', "е\u{308}"))?
                }
                v => v,
            };
            values.push((i, key));
        }
        values.sort_by(|a, b| compare(&a.1, &b.1));
        Ok(values.into_iter().map(|(i, _)| i).collect())
    }
    pub(super) fn copy_rows(&mut self, i: usize, sort: bool) -> Result<Val> {
        self.charge(self.collections[i].items.len() + 1)?;
        let mut r = self.collections[i].clone();
        let indices = if sort {
            self.sorted(&r.items, None)?
        } else {
            let mut seen = BTreeSet::new();
            let mut order = Vec::new();
            for (idx, &key) in r.items.iter().enumerate() {
                if seen.insert(self.identity(key)?) {
                    order.push(idx);
                }
            }
            order
        };
        r.items = indices.iter().map(|&j| r.items[j]).collect();
        if r.parent.is_some() {
            r.origins = indices.iter().map(|&j| r.origins[j]).collect();
        }
        r.position = 0;
        let j = self.store_rows(r)?;
        Ok(self.collections[j].handle.clone())
    }
    pub(super) fn make_table(&mut self, i: usize) -> Result<Val> {
        let columns = self.collections[i].depth;
        let len = self.collections[i].items.len();
        self.charge(len * (columns + 1) + 1)?;
        let mut rows = Vec::with_capacity(len);
        for mut j in 0..len {
            let mut k = i;
            let mut row = Vec::with_capacity(columns);
            loop {
                let r = &self.collections[k];
                row.push(r.items[j]);
                let Some(parent) = r.parent else { break };
                j = r.origins[j];
                k = parent;
            }
            row.reverse();
            rows.push(row);
        }
        let idx = self.tables.len();
        self.tables.push(Table { columns, rows });
        self.save(Object::Table(idx))
    }
    pub(super) fn table(&mut self, i: usize, name: &str, args: &[Val]) -> Result<Val> {
        let columns = self.tables[i].columns;
        let len = self.tables[i].rows.len();
        match (name, args) {
            ("getColumnCount", []) => Ok(numeric(columns as i64)),
            ("getRowCount" | "size" | "length", []) => Ok(numeric(len as i64)),
            ("isEmpty", []) => Ok(Val::Bool(len == 0)),
            ("getCell" | "getCellAt", [r, c]) => {
                let row = usize::try_from(ident(r)?)?;
                let col = usize::try_from(ident(c)?)?;
                let key = self.tables[i]
                    .rows
                    .get(row)
                    .and_then(|v| v.get(col))
                    .context("Ячейка за границами таблицы запроса")?;
                Ok(Val::Host(*key))
            }
            ("removeDuplicates" | "removeDublicates", []) => {
                self.charge(len * (columns + 1) + 1)?;
                let mut seen = BTreeSet::new();
                let mut rows = Vec::new();
                for row in std::mem::take(&mut self.tables[i].rows) {
                    let keys = row
                        .iter()
                        .map(|&key| self.identity(key))
                        .collect::<Result<Vec<_>>>()?;
                    if seen.insert(keys) {
                        rows.push(row);
                    }
                }
                self.tables[i].rows = rows;
                Ok(Val::Null)
            }
            ("sort", [c] | [c, _]) => {
                let col = usize::try_from(ident(c)?)?;
                ensure!(
                    col < columns,
                    "Столбец сортировки за границами таблицы запроса"
                );
                self.charge(len * (columns + 1) + 1)?;
                let items = self.tables[i]
                    .rows
                    .iter()
                    .map(|row| row[col])
                    .collect::<Vec<_>>();
                let field = args.get(1).map(Val::string).transpose()?;
                let indices = self.sorted(&items, field.as_deref())?;
                let rows = &mut self.tables[i].rows;
                *rows = indices
                    .into_iter()
                    .map(|idx| std::mem::take(&mut rows[idx]))
                    .collect();
                Ok(Val::Null)
            }
            _ => bail!("Недоступный метод таблицы {name}"),
        }
    }
}
