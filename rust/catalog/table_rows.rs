//! Move nested table rows by changing their owner, or copy typed values
//! and allocate new row keys. Nothing is committed until links, files and
//! automatic formulas have all been validated on the same working copy.
use super::*;
use crate::formula::{Reference, Target};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TableOperation {
    Copy,
    Move,
}

const OWNER: &str = "TableElementIdAttribute";
const VALUES: &[&str] = &[
    "texts",
    "dfds_names",
    "longs",
    "doubles",
    "dates",
    "booleans",
    "currencies",
    "prices",
    "variants",
    "attached_files",
    "other_elements",
    "chart_links",
];

impl Database {
    fn check_table_rows(&self, source: Id, table: Id, rows: &[Id], dest: Id) -> Result<Vec<Id>> {
        ensure!(source != dest, "Выберите другую запись");
        let from = self.element(source).context("Исходная запись не найдена")?;
        let to = self.element(dest).context("Запись назначения не найдена")?;
        check_branch(from, "elements")?;
        check_branch(to, "elements")?;
        ensure!(
            from.qualifier() == to.qualifier(),
            "Записи должны быть из одного классификатора"
        );
        let attr = self.attribute(table).context("Таблица не найдена")?;
        check_branch(attr, "attributes")?;
        let nested = self.table_group(table);
        ensure!(
            self.kind(table) == "Table"
                && nested >= 0
                && self
                    .columns(from.qualifier())
                    .iter()
                    .any(|a| a.attr() == table),
            "В классификаторе нет такой вложенной таблицы"
        );
        let keys = rows.iter().copied().collect::<BTreeSet<_>>();
        ensure!(
            !rows.is_empty() && keys.len() == rows.len(),
            "Выберите одну или несколько разных строк"
        );
        let sorted = self
            .table_rows(source, table)
            .into_iter()
            .filter(|id| keys.contains(id))
            .collect::<Vec<_>>();
        ensure!(
            sorted.len() == keys.len(),
            "Состав таблицы изменился или выбраны строки другой записи"
        );
        for &id in &sorted {
            let item = self.element(id).context("Не найдена строка")?;
            check_branch(item, "elements")?;
            ensure!(
                item.qualifier() == nested,
                "Строка не относится к этой таблице"
            );
        }
        let link = self.attr(OWNER);
        let mut seen = BTreeSet::new();
        for r in self
            .rows("longs")
            .iter()
            .filter(|r| r.attr() == link && keys.contains(&r.element()))
        {
            check_branch(r, "longs")?;
            ensure!(
                r.id("VALUE") == source && seen.insert(r.element()),
                "Неоднозначная принадлежность строки №{}",
                r.element()
            );
        }
        ensure!(seen == keys, "Не удалось проверить владельца строки");
        Ok(sorted)
    }
}

impl Project {
    /// The returned IDs are ordered as in the source table. A move keeps
    /// IDs and absolute references intact. Copies of references between
    /// selected rows point at one another, not at the original records.
    pub fn transfer_table_rows(
        &mut self,
        source: Id,
        table: Id,
        rows: &[Id],
        destination: Id,
        operation: TableOperation,
    ) -> Result<Vec<Id>> {
        let sorted = self.db.check_table_rows(source, table, rows, destination)?;
        let mut next = self.clone();
        let result = match operation {
            TableOperation::Move => {
                let owner = self.db.attr(OWNER);
                let keys = sorted.iter().copied().collect::<BTreeSet<_>>();
                for r in next.db.edit("longs") {
                    if r.attr() == owner && keys.contains(&r.element()) {
                        r.set("VALUE", destination);
                    }
                }
                sorted
            }
            TableOperation::Copy => {
                next.next_id
                    .checked_add(Id::try_from(sorted.len())?)
                    .context("Нет свободных номеров для копий")?;
                let mapping = sorted
                    .iter()
                    .map(|&id| (id, next.allocate()))
                    .collect::<BTreeMap<_, _>>();
                next.clone_table_records(&self.db, table, &sorted, &mapping, destination)?;
                sorted.iter().map(|id| mapping[id]).collect()
            }
        };
        let moved = result.iter().copied().collect::<BTreeSet<_>>();
        next.db
            .recalculate_moved(&moved, &[(source, table), (destination, table)])?;
        next.refresh_titles();
        *self = next;
        Ok(result)
    }

    fn clone_table_records(
        &mut self,
        src: &Database,
        table: Id,
        order: &[Id],
        mapping: &BTreeMap<Id, Id>,
        dest: Id,
    ) -> Result<()> {
        let key = src.attr(OWNER);
        let fields = src
            .columns(src.table_group(table))
            .into_iter()
            .map(Row::attr)
            .collect::<BTreeSet<_>>();
        // Preserve the row name and native data types. The system owner
        // belongs to the new record and must never be copied as a value.
        for id in order {
            let mut element = src.element(*id).context("Нет строки таблицы")?.clone();
            let new = mapping[id];
            ensure!(src.element(new).is_none(), "Номер строки №{new} занят");
            element.set("ELEMENT_ID", new);
            self.db.push("elements", element);
            self.db.set_simple("longs", new, OWNER, dest);
        }
        for name in src.table_names() {
            if name == "elements"
                || META.contains(&name)
                || matches!(name, "formulas" | "formula_dependences")
            {
                continue;
            }
            for r in src.rows(name) {
                let Some(&next) = mapping.get(&r.element()) else {
                    continue;
                };
                if name == "longs" && r.attr() == key {
                    continue;
                }
                check_branch(r, name)?;
                ensure!(
                    VALUES.contains(&name) && fields.contains(&r.attr()),
                    "У строки №{} есть дополнительные данные «{name}». Нужна проверка перед копированием",
                    r.element()
                );
                let mut value = r.clone();
                value.set("ELEMENT_ID", next);
                if name == "other_elements"
                    && let Some(&target) = mapping.get(&r.id("OTHER_ELEMENT"))
                {
                    value.set("OTHER_ELEMENT", target);
                }
                if name == "chart_links" {
                    ensure!(
                        src.cell_chart_id(r.element(), r.attr()) == Some(r.id("OTHER_ELEMENT_ID")),
                        "Проверьте ссылку на график"
                    );
                    src.check_chart_ref(r.id("OTHER_ELEMENT_ID"))?;
                }
                if name == "attached_files" {
                    ensure!(
                        src.attachment(r.element(), r.attr()).is_some(),
                        "Не найдено содержимое вложения «{}»",
                        r.get("NAME")
                    );
                    value.set("PATH", "");
                    value.set(
                        "NAME",
                        r.get("NAME").rsplit(['/', '\\']).next().unwrap_or_default(),
                    );
                }
                self.db.push(name, value);
            }
        }
        for (path, data) in src.files() {
            let Some(name) = path.trim_start_matches('/').strip_prefix("elements/") else {
                continue;
            };
            let Some((id, suffix)) = name.split_once('/') else {
                continue;
            };
            let Some(&new) = id.parse::<Id>().ok().and_then(|v| mapping.get(&v)) else {
                continue;
            };
            let a = suffix.split('/').next().unwrap_or_default().parse::<Id>()?;
            ensure!(
                fields.contains(&a) && matches!(src.kind(a), "File" | "HTMLText"),
                "У строки №{id} есть файлы неизвестного поля"
            );
            let dest = format!("elements/{new}/{suffix}");
            ensure!(self.db.file(&dest).is_none(), "Файл копии уже существует");
            self.db.put_file(&dest, data.to_vec())?;
        }
        // Column rules are shared by all rows. Clone only overrides on the
        // selected cells. Remap parsed references, keeping quoted text intact.
        for r in src
            .rows("formulas")
            .iter()
            .filter(|r| mapping.contains_key(&r.element()))
        {
            check_branch(r, "formulas")?;
            let element = mapping[&r.element()];
            let attribute = r.attr();
            let expr = src.parse_stored(r.get("FORMULA"))?;
            let code = expr.names(|reference| match reference {
                Reference::Cell(id, a) => {
                    Reference::Cell(mapping.get(&id).copied().unwrap_or(id), a).code()
                }
                other => other.code(),
            });
            self.put_formula(
                Target::Cell { element, attribute },
                &code,
                r.flag("AUTORECALCULATE"),
                false,
            )?;
        }
        Ok(())
    }
}
