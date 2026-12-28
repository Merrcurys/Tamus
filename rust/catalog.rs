//! User qualifiers, typed attributes and many-to-many projections.
use crate::{Database, Id, Project, Row, model::timestamp};
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, NaiveDate};
use std::collections::{BTreeMap, BTreeSet};

/// Deterministic ordering for Russian names. Ramus puts a leading number
/// before a larger number, regardless of its digit count. Avoid integer
/// conversion so even imported identifiers longer than 64 bits sort safely.
pub fn name_key(name: &str) -> impl Ord + use<> {
    let text = name.trim().to_lowercase().replace("е\u{308}", "ё");
    let size = text.bytes().take_while(u8::is_ascii_digit).count();
    let number = text[..size].trim_start_matches('0');
    (
        size == 0,
        number.len(),
        number.to_owned(),
        text.replace('ё', "е"),
        text,
    )
}

mod attachments;
mod attributes;
pub use attributes::{AttributeUse, MatrixInfo, NamePlan, NameRow};
mod combine;
pub mod currency;
mod groups;
mod join;
mod links;
mod list_fields;
pub use join::{ArrowJoin, JoinedMember};
pub use links::MatrixCells;
mod hierarchy;
mod history;
pub use groups::{CatalogDrop, CatalogEntry};
pub use hierarchy::{GroupRow, Grouped, Hierarchies, Hierarchy};
pub use history::CellEvent;
pub mod icons;
pub(crate) mod numeric;
mod position;
pub use position::ItemPosition;
mod prices;
pub use prices::PriceHistory;
mod reference;
mod relocate;
mod removal;
pub use removal::CatalogCheck;
mod register;
pub use register::{StreamRecord, StreamUse};
mod streams;
pub use streams::{StreamMember, StreamSource, stream_status};
mod table_rows;
pub use table_rows::TableOperation;
mod tables;
mod transform;
pub use transform::{CatalogTransform, TransformBranch, TransformMode};
mod usage;
mod variants;
pub use combine::{ItemMerge, MergeField, MergeValue};
pub use relocate::{FieldAction, ItemMove, MoveField, MovePolicy};
pub use usage::{CatalogUsage, ItemUsage};
pub use variants::VariantOption;

pub(crate) fn check_branch(r: &Row, table: &str) -> Result<()> {
    ensure!(
        r.live()
            && r.id("BRANCH_ID") <= 0
            && r.id("CREATED_BRANCH_ID") <= 0
            && r.id("VALUE_BRANCH_ID") <= 0,
        "В таблице «{table}» есть история веток. Нужна ручная проверка."
    );
    Ok(())
}
const META: &[&str] = &[
    "attributes_data_metadata",
    "formulas_data_metadata",
    "formula_dependences_data_metadata",
];

pub const KINDS: [(&str, &str); 15] = [
    ("Text", "Текст"),
    ("Long", "Целое число"),
    ("Double", "Число"),
    ("Boolean", "Логическое"),
    ("Date", "Дата"),
    ("HTMLText", "Описание"),
    ("Currency", "Деньги"),
    ("Price", "Цена"),
    ("Variant", "Набор вариантов"),
    ("OtherElement", "Ссылка"),
    ("ElementList", "Матричная проекция"),
    ("File", "Файл"),
    ("Table", "Таблица"),
    ("Link", "Ссылка на график"),
    ("TableChart", "График по таблице"),
];

// Trim only floating point noise within a single representable step.
// Retain real high-precision values and never feed this back into storage.
pub fn for_display(kind: &str, value: String) -> String {
    if kind == "HTMLText" {
        return crate::description::visible(&value);
    }
    if !matches!(kind, "Double" | "Price" | "Currency") {
        return value;
    }
    if let Some(integer) = value.strip_suffix(".0")
        && integer.parse::<i64>().is_ok()
    {
        return integer.to_owned();
    }
    if value.len() > 15
        && let Ok(v) = value.parse::<f64>()
        && v.is_finite()
        && v.fract() != 0.
        && let Ok(short) = format!("{v:.14e}").parse::<f64>()
        && v.to_bits().abs_diff(short.to_bits()) <= 1
        && short.to_string().len() + 2 < value.len()
    {
        return short.to_string();
    }
    value
}

pub(crate) fn scalar(kind: &str) -> Option<&'static str> {
    match kind {
        "Text" => Some("texts"),
        "DFDSName" => Some("dfds_names"),
        "Long" => Some("longs"),
        "Double" => Some("doubles"),
        "Boolean" => Some("booleans"),
        "Date" => Some("dates"),
        "Currency" => Some("currencies"),
        "Price" => Some("prices"),
        "Variant" => Some("variants"),
        "OtherElement" => Some("other_elements"),
        "Link" => Some("chart_links"),
        "File" => Some("attached_files"),
        _ => None,
    }
}

impl Database {
    pub fn columns(&self, q: Id) -> Vec<&Row> {
        let mut cols = self
            .rows("qualifiers_attributes")
            .iter()
            .filter(|r| r.qualifier() == q && !r.flag("ATTRIBUTE_SYSTEM"))
            .collect::<Vec<_>>();
        cols.sort_by_key(|r| r.id("ATTRIBUTE_POSITION"));
        cols.into_iter()
            .filter_map(|r| self.attribute(r.attr()))
            .collect()
    }
    pub fn items(&self, q: Id) -> Vec<&Row> {
        self.rows("elements")
            .iter()
            .filter(|e| e.qualifier() == q && e.live())
            .collect()
    }
    pub fn item_tree(&self, q: Id) -> Vec<(Id, usize)> {
        Self::ordered_items(self.levels(q))
    }
    fn ordered_items(mut levels: BTreeMap<Id, Vec<(Id, Id)>>) -> Vec<(Id, usize)> {
        let mut out = vec![];
        let mut walk = vec![(-1, 0)];
        while let Some((id, depth)) = walk.pop() {
            if id >= 0 {
                out.push((id, depth - 1));
            }
            if let Some(group) = levels.remove(&id) {
                let sub = crate::project::sibling_order(group);
                walk.extend(sub.into_iter().rev().map(|child| (child, depth + 1)));
            }
        }
        // Keep every member of an invalid parent cycle accessible for repair.
        let mut disconnected = levels
            .into_values()
            .flatten()
            .map(|(id, _)| id)
            .collect::<Vec<_>>();
        disconnected.sort_unstable();
        out.extend(disconnected.into_iter().map(|id| (id, 0)));
        out
    }
    pub fn parent(&self, id: Id) -> Id {
        self.value("hierarchicals", id, self.attr("HierarchicalAttribute"))
            .map_or(-1, |r| r.id("PARENT_ELEMENT_ID"))
    }
    pub fn label(&self, id: Id) -> &str {
        self.element(id).map_or("", |r| r.get("ELEMENT_NAME"))
    }
    pub fn kind(&self, a: Id) -> &str {
        self.attribute(a)
            .map_or("", |r| r.get("ATTRIBUTE_TYPE_NAME"))
    }

    pub fn display_cell(&self, id: Id, attr: Id) -> String {
        if self.kind(attr) == "OtherElement" {
            return self
                .reference_id(id, attr)
                .map_or_else(String::new, |to| self.reference_caption(attr, to));
        }
        let value = for_display(self.kind(attr), self.cell(id, attr));
        if let Some(code) = self.currency_code(attr) {
            return currency::display(&value, code);
        }
        value
    }

    pub fn cell(&self, id: Id, attr: Id) -> String {
        let kind = self.kind(attr);
        if matches!(kind, "Link" | "TableChart") {
            return self.chart_caption(id, attr);
        }
        if kind == "Table" {
            return format!("Строк: {}", self.table_rows(id, attr).len());
        }
        if kind == "HTMLText" {
            return self
                .file(&format!("elements/{id}/{attr}/Core/index.html"))
                .map_or_else(String::new, |v| {
                    crate::description::decode(v)
                        .unwrap_or_else(|_| String::from_utf8_lossy(v).into_owned())
                });
        }
        if kind == "ElementList" {
            return self
                .connected(attr, id)
                .iter()
                .map(|n| self.label(*n))
                .collect::<Vec<_>>()
                .join(", ");
        }
        if kind == "Price" {
            return self.latest_price(id, attr).to_owned();
        }
        let Some(table) = scalar(kind) else {
            return String::new();
        };
        let Some(r) = self.value(table, id, attr) else {
            if let Some(q) = self.element(id).and_then(|e| self.qualifier(e.qualifier()))
                && q.id("ATTRIBUTE_FOR_NAME") == attr
            {
                return self.label(id).into();
            }
            return String::new();
        };
        match kind {
            "DFDSName" => r.get("SHORT_NAME").into(),
            "Boolean" => if r.flag("VALUE") { "Да" } else { "Нет" }.into(),
            "OtherElement" => self.label(r.id("OTHER_ELEMENT")).into(),
            "Variant" => self
                .rows("variant_properties")
                .iter()
                .find(|v| {
                    v.live()
                        && v.id("ATTRIBUTE") == attr
                        && v.id("VARIANT_ID") == r.id("VARIANT_ID")
                })
                .map_or("", |v| v.get("VALUE"))
                .into(),
            "File" => r.get("NAME").into(),
            "Date" => r
                .get("VALUE")
                .strip_suffix("T00:00:00.000Z")
                .unwrap_or(r.get("VALUE"))
                .into(),
            _ => r.get("VALUE").into(),
        }
    }

    /// A calendar selection changes the local day while keeping any time,
    /// offset and fractional precision from the original RSF.
    pub fn set_calendar_day(&mut self, id: Id, attr: Id, day: NaiveDate) -> Result<()> {
        let q = self.element(id).context("Элемент не найден")?.qualifier();
        ensure!(
            self.kind(attr) == "Date" && self.columns(q).iter().any(|a| a.attr() == attr),
            "Поле даты не входит в этот классификатор"
        );
        ensure!(
            crate::dates::day(&day.to_string()) == Some(day),
            "Год должен быть в диапазоне от 1 до 9999"
        );
        let cells = self.cell_rows("dates", id, attr);
        ensure!(
            cells.len() <= 1,
            "У даты несколько значений. Проверьте проект в исходном редакторе."
        );
        let previous = if let Some(row) = cells.first() {
            check_branch(row, "dates")?;
            row.get("VALUE")
        } else {
            ""
        };
        let stamp = crate::dates::with_day(previous, day);
        if stamp == previous {
            return Ok(());
        }
        self.update_sources(&[(id, attr)], |db| {
            db.put_value("dates", id, attr, row! {"VALUE":stamp});
            Ok(())
        })
    }

    pub fn set_cell(&mut self, id: Id, attr: Id, text: &str) -> Result<()> {
        self.update_sources(&[(id, attr)], |db| db.set_cell_raw(id, attr, text))
    }
    pub(crate) fn set_cell_raw(&mut self, id: Id, attr: Id, text: &str) -> Result<()> {
        let q = self.element(id).context("Элемент не найден")?.qualifier();
        ensure!(
            self.columns(q).iter().any(|a| a.attr() == attr),
            "Атрибут не входит в классификатор"
        );
        let kind = self.kind(attr).to_owned();
        if self
            .qualifier(q)
            .is_some_and(|r| r.id("ATTRIBUTE_FOR_NAME") == attr)
        {
            ensure!(!text.trim().is_empty(), "Укажите название элемента");
            self.rename_element(id, text);
            return Ok(());
        }
        if kind == "HTMLText" {
            let path = format!("elements/{id}/{attr}/Core/index.html");
            if text.is_empty() {
                return self.remove_file(&path);
            }
            return self.put_file(&path, text.as_bytes().to_vec());
        }
        if kind == "Link" {
            return self.write_chart_link(id, attr, text);
        }
        if kind == "TableChart" {
            anyhow::bail!("График выбирается в параметрах поля сразу для всех записей");
        }
        let table = scalar(&kind).context("У этого атрибута специальный редактор")?;
        if text.is_empty() {
            if kind == "Price" {
                ensure!(
                    self.cell_rows(table, id, attr).is_empty(),
                    "Выберите в истории строку цены, которую хотите удалить."
                );
                return Ok(());
            }
            if kind == "File" {
                self.check_file_cell(id, attr)?;
            }
            self.edit(table)
                .retain(|r| r.element() != id || r.attr() != attr);
            if kind == "File" {
                self.remove_file(&format!("elements/{id}/{attr}/Core/file"))?;
            }
            return Ok(());
        }
        let v = text.trim();
        let row = match kind.as_str() {
            "Text" => row! {"VALUE":text},
            "DFDSName" => row! {"SHORT_NAME":text},
            "Long" => row! {"VALUE":v.parse::<i64>().context("Ожидалось целое число")?},
            "Double" | "Currency" | "Price" => {
                let f = v
                    .replace(',', ".")
                    .parse::<f64>()
                    .context("Ожидалось число")?;
                ensure!(f.is_finite(), "Некорректное число");
                if kind == "Price" {
                    return self.set_price_raw(id, attr, &timestamp()[..10], f);
                }
                row! {"VALUE":f}
            }
            "Date" => {
                if let Ok(date) = NaiveDate::parse_from_str(v, "%Y-%m-%d")
                    .or_else(|_| NaiveDate::parse_from_str(v, "%d.%m.%Y"))
                {
                    row! {"VALUE":format!("{date}T00:00:00.000Z")}
                } else {
                    let date = DateTime::parse_from_rfc3339(v)
                        .context("Введите дату в формате ГГГГ-ММ-ДД")?;
                    ensure!(
                        crate::dates::exact_millis(v)
                            && date.timestamp_subsec_nanos() < 1_000_000_000,
                        "Ramus поддерживает точность до миллисекунд. Укажите не более трёх значащих разрядов после секунд."
                    );
                    row! {"VALUE":date.to_utc().to_rfc3339_opts(chrono::SecondsFormat::Millis,true)}
                }
            }
            "Boolean" => row! {"VALUE":match v.to_lowercase().as_str(){
            "да"|"истина"|"true"|"1"=>1,"нет"|"ложь"|"false"|"0"=>0,_=>bail!("Укажите «Да» или «Нет»")}},
            "Variant" => row! {"VARIANT_ID":self.variant_for_value(attr,text)?},
            "OtherElement" => {
                let dest = self
                    .rows("other_element_properties")
                    .iter()
                    .find(|r| r.id("ATTRIBUTE") == attr)
                    .context("Нет цели ссылки")?
                    .id("QUALIFIER");
                let other = if let Some(id) =
                    text.strip_prefix('#').and_then(|s| s.parse::<Id>().ok())
                    && self.element(id).is_some_and(|e| e.qualifier() == dest)
                {
                    id
                } else {
                    let mut matches = self
                        .items(dest)
                        .into_iter()
                        .filter(|r| r.get("ELEMENT_NAME") == text);
                    let other = matches
                        .next()
                        .context("Укажите точное имя или #номер связанного элемента")?;
                    ensure!(
                        matches.next().is_none(),
                        "Есть несколько элементов с таким именем. Укажите #номер элемента."
                    );
                    other.element()
                };
                row! {"OTHER_ELEMENT":other}
            }
            _ => bail!("Используйте специальный редактор атрибута"),
        };
        self.put_value(table, id, attr, row);
        Ok(())
    }

    pub fn connected(&self, attr: Id, id: Id) -> Vec<Id> {
        self.rows("element_lists")
            .iter()
            .filter(|r| r.live() && r.attr() == attr)
            .filter_map(|r| {
                let (a, b) = (r.id("ELEMENT1_ID"), r.id("ELEMENT2_ID"));
                if a == id {
                    Some(b)
                } else if b == id {
                    Some(a)
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn move_item(&mut self, id: Id, parent: Id, index: usize) -> Result<()> {
        let q = self.element(id).context("Нет элемента")?.qualifier();
        let mut ancestor = parent;
        let mut seen = BTreeSet::from([id]);
        while ancestor > 0 {
            ensure!(seen.insert(ancestor), "Нельзя создать цикл в дереве");
            ensure!(
                self.element(ancestor).context("Нет родителя")?.qualifier() == q,
                "Другой классификатор"
            );
            ancestor = self.parent(ancestor);
        }
        let old = self.parent(id);
        let mut from = self.children(q, old);
        from.retain(|n| *n != id);
        let mut to = self.children(q, parent);
        to.retain(|n| *n != id);
        to.insert(index.min(to.len()), id);
        if old != parent {
            self.reorder(old, &from);
        }
        self.reorder(parent, &to);
        Ok(())
    }

    pub(crate) fn reorder(&mut self, parent: Id, items: &[Id]) {
        let a = self.attr("HierarchicalAttribute");
        let mut last = -1;
        for &id in items {
            self.put_value(
                "hierarchicals",
                id,
                a,
                row! {"PARENT_ELEMENT_ID":parent,"PREVIOUS_ELEMENT_ID":last},
            );
            last = id;
        }
    }
}

impl Project {
    pub fn catalogs(&self) -> Vec<&Row> {
        self.db
            .rows("qualifiers")
            .iter()
            .filter(|r| {
                r.live()
                    && !r.flag("QUALIFIER_SYSTEM")
                    && !self.models.iter().any(|m| m.qualifier == r.qualifier())
            })
            .collect()
    }
    pub fn add_catalog(&mut self, name: &str) -> Result<Id> {
        self.add_catalog_at(name, -1)
    }
    // parent is the new group's shortcut node (not the qualifier id).
    pub(crate) fn add_catalog_at(&mut self, name: &str, parent: Id) -> Result<Id> {
        ensure!(!name.trim().is_empty(), "Укажите название классификатора");
        ensure!(
            self.db
                .rows("qualifiers")
                .iter()
                .all(|r| !r.live() || r.get("QUALIFIER_NAME") != name),
            "Это название уже занято"
        );
        self.db.expand_schema()?;
        let q = self.db.next("qualifiers", "QUALIFIER_ID");
        let attr = self.name_attribute();
        self.db.push("qualifiers",row!{"QUALIFIER_ID":q,"QUALIFIER_NAME":name,"QUALIFIER_SYSTEM":"FALSE","ATTRIBUTE_FOR_NAME":attr});
        self.db.associate(q, attr, false);
        self.db
            .associate(q, self.db.attr("HierarchicalAttribute"), true);
        self.tree_entry("QualifiersQualifier", q, name, parent);
        self.bind_catalog_fields(q)?;
        Ok(q)
    }
    pub fn add_item(&mut self, q: Id, parent: Id, name: &str) -> Result<Id> {
        ensure!(
            self.catalogs().iter().any(|r| r.qualifier() == q),
            "Нет классификатора"
        );
        ensure!(
            !self.db.is_catalog_group(q),
            "Выберите классификатор внутри группы"
        );
        ensure!(
            parent == -1 || self.db.element(parent).is_some_and(|r| r.qualifier() == q),
            "Нет родителя"
        );
        ensure!(!name.trim().is_empty(), "Укажите название элемента");
        let prev = self.db.children(q, parent).last().copied().unwrap_or(-1);
        let id = self.allocate();
        if self.db.contains_formulas() {
            let mut next = self.db.clone();
            next.put_element(id, q, name, parent, prev);
            next.init_formulas(id)?;
            self.db = next;
        } else {
            self.db.put_element(id, q, name, parent, prev);
        }
        Ok(id)
    }
    pub fn add_column(&mut self, q: Id, name: &str, kind: &str, target: Id) -> Result<Id> {
        self.create_column(q, name, kind, target, None)
    }
    fn create_column(
        &mut self,
        q: Id,
        name: &str,
        kind: &str,
        target: Id,
        table_columns: Option<&[Id]>,
    ) -> Result<Id> {
        let group = self.db.qualifier(q).context("Нет классификатора")?;
        if group.flag("QUALIFIER_SYSTEM") {
            let attribute = group
                .get("QUALIFIER_NAME")
                .strip_prefix("TableQualifier_")
                .and_then(|n| n.parse::<Id>().ok());
            ensure!(
                attribute
                    .is_some_and(|a| self.db.kind(a) == "Table" && self.db.table_group(a) == q),
                "Нет пользовательской таблицы"
            );
            ensure!(
                !matches!(kind, "Table" | "ElementList"),
                "Вложенные таблицы и матрицы недоступны для строки"
            );
        }
        ensure!(
            !self
                .db
                .columns(q)
                .iter()
                .any(|r| r.get("ATTRIBUTE_NAME") == name),
            "В таблице уже есть поле «{name}»"
        );
        self.define_attribute(Some(q), name, kind, target, table_columns)
    }
    fn define_attribute(
        &mut self,
        owner: Option<Id>,
        name: &str,
        kind: &str,
        target: Id,
        table_columns: Option<&[Id]>,
    ) -> Result<Id> {
        ensure!(KINDS.iter().any(|(s, _)| *s == kind), "Неизвестный тип");
        ensure!(!name.trim().is_empty(), "Укажите название поля");
        if matches!(kind, "OtherElement" | "ElementList") {
            ensure!(
                self.db.qualifier(target).is_some(),
                "Укажите второй классификатор"
            );
        }
        if kind == "TableChart" {
            self.db.check_chart_ref(target)?;
        }
        let plugin = if matches!(kind, "Link" | "TableChart") {
            "Chart"
        } else {
            "Core"
        };
        self.db.expand_schema()?;
        let attr = self.db.next("attributes", "ATTRIBUTE_ID");
        let comparable = matches!(
            kind,
            "Text" | "Long" | "Double" | "Date" | "Currency" | "Boolean"
        );
        self.db.push("attributes",row!{"ATTRIBUTE_ID":attr,"ATTRIBUTE_NAME":name,"ATTRIBUTE_TYPE_PLUGIN_NAME":plugin,
            "ATTRIBUTE_TYPE_NAME":kind,"ATTRIBUTE_TYPE_COMPARABLE":if comparable{"TRUE"}else{"FALSE"},"ATTRIBUTE_SYSTEM":"FALSE"});
        if let Some(q) = owner {
            self.db.associate(q, attr, false);
        }
        match kind {
            "TableChart" => self.db.set_table_chart(attr, target)?,
            "ElementList" => {
                let q = owner.context("Нужны два классификатора")?;
                self.db.associate(target, attr, false);
                self.db.push(
                    "element_list_properties",
                    row! {"ATTRIBUTE_ID":attr,"QUALIFIER1":q,"QUALIFIER2":target},
                );
            }
            "OtherElement" => self.db.push(
                "other_element_properties",
                row! {"ATTRIBUTE":attr,"QUALIFIER":target,
                "QUALIFIER_ATTRIBUTE":self.db.qualifier(target).unwrap().id("ATTRIBUTE_FOR_NAME")},
            ),
            "Table" => {
                let table = self.db.next("qualifiers", "QUALIFIER_ID");
                self.db.push("qualifiers",row!{"QUALIFIER_ID":table,"QUALIFIER_NAME":format!("TableQualifier_{attr}"),"QUALIFIER_SYSTEM":"TRUE","ATTRIBUTE_FOR_NAME":-1});
                self.db
                    .associate(table, self.db.attr("TableElementIdAttribute"), true);
                if let Some(fields) = table_columns {
                    for &field in fields {
                        self.db.associate(table, field, false);
                    }
                } else {
                    let name = self.name_attribute();
                    self.db.associate(table, name, false);
                }
            }
            "Currency" => self
                .db
                .push("currency_properties", row! {"ATTRIBUTE":attr,"CODE":"RUB"}),
            _ => {}
        }
        let aid = self.new_attribute_node(attr)?;
        let matrix = self.db.attr("QualifierAttributes");
        for id in owner
            .into_iter()
            .chain((kind == "ElementList" && Some(target) != owner).then_some(target))
        {
            if let Some(node) = self.db.qualifier_node("QualifiersQualifier", id) {
                self.db.link(matrix, node, aid, Some(""))?;
            }
        }
        Ok(attr)
    }
}

impl Database {
    // Java treats a present empty string as a real status and renders
    // empty parentheses. An unassigned status is SQL NULL in RSF.
    pub(crate) fn add_stream_link(&mut self, stream: Id, attribute: Id, item: Id, status: &str) {
        let mut row = row! {"ELEMENT_ID":stream,"ATTRIBUTE_ID":attribute,"OTHER_ELEMENT":item};
        if !status.is_empty() {
            row.set("ELEMENT_STATUS", status);
        }
        self.push("any_to_any_elements", row);
    }

    pub fn stream_items(&self, stream: Id) -> Vec<(Id, String)> {
        let a = self.attr("F_STREAM_ADDED");
        self.rows("any_to_any_elements")
            .iter()
            .filter(|r| r.live() && r.element() == stream && r.attr() == a)
            .map(|r| (r.id("OTHER_ELEMENT"), r.get("ELEMENT_STATUS").into()))
            .collect()
    }
    // Ramus builds unnamed stream titles from the attached classifier rows.
    // The part preceding '|' in a status is a key and is never displayed.
    pub fn stream_titles(&self) -> BTreeMap<Id, String> {
        let a = self.attr("F_STREAM_ADDED");
        let labels = self
            .rows("elements")
            .iter()
            .filter(|r| r.live())
            .map(|r| (r.element(), r.get("ELEMENT_NAME")))
            .collect::<BTreeMap<_, _>>();
        let mut titles = BTreeMap::<Id, String>::new();
        for r in self
            .rows("any_to_any_elements")
            .iter()
            .filter(|r| r.live() && r.attr() == a)
        {
            let Some(name) = labels.get(&r.id("OTHER_ELEMENT")) else {
                continue;
            };
            let t = titles.entry(r.element()).or_default();
            if !t.is_empty() {
                t.push_str(";\n");
            }
            t.push_str(name);
            let status = r.get("ELEMENT_STATUS");
            let shown = stream_status(status);
            if !shown.trim().is_empty() {
                t.push_str(" (");
                t.push_str(shown);
                t.push(')');
            }
        }
        titles
    }
}
impl Project {
    pub fn refresh_titles(&mut self) {
        self.refresh_display();
        let titles = self.db.stream_titles();
        for e in self
            .models
            .iter_mut()
            .flat_map(|m| m.pages.values_mut())
            .flat_map(|p| &mut p.arrows)
        {
            if e.derived && !e.alternative {
                let title = titles.get(&e.stream).cloned().unwrap_or_default();
                if e.name != title {
                    e.invalidate_caption();
                    e.name = title;
                }
            }
        }
    }

    pub fn set_stream_items(
        &mut self,
        stream: Id,
        items: &[(Id, String)],
        automatic: bool,
    ) -> Result<()> {
        ensure!(
            stream >= 0
                && self
                    .models
                    .iter()
                    .flat_map(|m| m.pages.values())
                    .flat_map(|p| &p.arrows)
                    .any(|a| a.stream == stream),
            "Неизвестный поток"
        );
        self.db.write_stream_items(stream, items)?;
        for e in self
            .models
            .iter_mut()
            .flat_map(|m| m.pages.values_mut())
            .flat_map(|p| &mut p.arrows)
        {
            if e.stream == stream && !e.alternative {
                // Ramus stores no separate flag for automatic captions. Keep the
                // in-memory result identical to reopening the same project.
                if automatic && items.is_empty() && !e.name.is_empty() {
                    e.invalidate_caption();
                    e.name.clear();
                }
                e.derived = !items.is_empty() && (automatic || e.name.trim().is_empty());
            }
        }
        self.refresh_titles();
        Ok(())
    }
}

impl Database {
    pub fn table_group(&self, attr: Id) -> Id {
        self.system(&format!("TableQualifier_{attr}"))
    }
    pub fn table_rows(&self, id: Id, attr: Id) -> Vec<Id> {
        let q = self.table_group(attr);
        let link = self.attr("TableElementIdAttribute");
        let ids = self
            .rows("longs")
            .iter()
            .filter(|r| r.attr() == link && r.id("VALUE") == id)
            .map(Row::element)
            .collect::<BTreeSet<_>>();
        self.items(q)
            .into_iter()
            .map(Row::element)
            .filter(|id| ids.contains(id))
            .collect()
    }
    pub fn sort_children(&mut self, q: Id) {
        let mut groups = BTreeMap::<Id, Vec<Id>>::new();
        for (i, _) in self.item_tree(q) {
            groups.entry(self.parent(i)).or_default().push(i);
        }
        for (parent, mut children) in groups {
            children.sort_by_cached_key(|id| name_key(self.label(*id)));
            self.reorder(parent, &children);
        }
    }
    pub fn rename_attribute(&mut self, a: Id, name: &str) -> Result<()> {
        ensure!(!name.trim().is_empty(), "Укажите имя атрибута");
        ensure!(
            self.attribute(a)
                .is_some_and(|r| !r.flag("ATTRIBUTE_SYSTEM")),
            "Нельзя менять служебный атрибут"
        );
        for group in self
            .rows("qualifiers_attributes")
            .iter()
            .filter(|r| r.attr() == a)
        {
            ensure!(
                !self
                    .columns(group.qualifier())
                    .iter()
                    .any(|r| r.attr() != a && r.get("ATTRIBUTE_NAME") == name),
                "Имя атрибута занято"
            );
        }
        self.edit("attributes")
            .iter_mut()
            .find(|r| r.attr() == a && r.live())
            .unwrap()
            .set("ATTRIBUTE_NAME", name);
        let id = self.attr("AttributeId");
        let elem = self
            .rows("longs")
            .iter()
            .find(|r| r.attr() == id && r.id("VALUE") == a)
            .map(Row::element);
        if let Some(elem) = elem {
            self.rename_element(elem, name);
        }
        Ok(())
    }

    pub fn set_column_order(&mut self, q: Id, order: &[Id]) -> Result<()> {
        let expected = self
            .columns(q)
            .iter()
            .map(|r| r.attr())
            .collect::<BTreeSet<_>>();
        ensure!(
            expected.len() == order.len() && expected == order.iter().copied().collect(),
            "Не совпадают столбцы"
        );
        for row in self
            .edit("qualifiers_attributes")
            .iter_mut()
            .filter(|r| r.qualifier() == q && !r.flag("ATTRIBUTE_SYSTEM"))
        {
            if let Some(i) = order.iter().position(|a| *a == row.attr()) {
                row.set("ATTRIBUTE_POSITION", i);
            }
        }
        Ok(())
    }
    pub fn attach_column(&mut self, q: Id, a: Id) -> Result<()> {
        ensure!(
            self.share_attributes(&[a], &[q])? == 1,
            "Атрибут уже есть в этом классификаторе"
        );
        Ok(())
    }
}

impl Project {
    pub fn rename_catalog(&mut self, q: Id, name: &str) -> Result<()> {
        ensure!(
            self.catalogs().iter().any(|r| r.qualifier() == q),
            "Нет классификатора"
        );
        ensure!(
            !name.trim().is_empty()
                && !self
                    .db
                    .rows("qualifiers")
                    .iter()
                    .any(|r| r.live() && r.qualifier() != q && r.get("QUALIFIER_NAME") == name),
            "Пустое или занятое имя"
        );
        let old = self
            .db
            .qualifier(q)
            .unwrap()
            .get("QUALIFIER_NAME")
            .to_string();
        let mut copy = self.clone();
        for r in self.db.reports() {
            if let Ok(mut t) = self.db.report_template(r.id)
                && crate::report::rename_qualifier(&mut t, &old, name)
            {
                copy.db.update_report_bindings(r.id, &t)?;
            }
        }
        self.db = copy.db;
        self.db
            .edit("qualifiers")
            .iter_mut()
            .find(|r| r.qualifier() == q && r.live())
            .unwrap()
            .set("QUALIFIER_NAME", name);
        if let Some(node) = self.db.qualifier_node("QualifiersQualifier", q) {
            self.db.rename_element(node, name);
            self.refresh_titles();
        }
        Ok(())
    }
    pub fn add_table_row(&mut self, id: Id, a: Id) -> Result<Id> {
        let parent = self
            .db
            .element(id)
            .context("Нет родительского элемента")?
            .qualifier();
        ensure!(
            self.db.columns(parent).iter().any(|r| r.attr() == a),
            "Нет таблицы у этого элемента"
        );
        let q = self.db.table_group(a);
        ensure!(q >= 0 && self.db.kind(a) == "Table", "Нет таблицы");
        let row = self.allocate();
        let mut next = self.db.clone();
        next.push(
            "elements",
            row! {"ELEMENT_ID":row,"QUALIFIER_ID":q,"ELEMENT_NAME":""},
        );
        next.set_simple("longs", row, "TableElementIdAttribute", id);
        next.init_formulas(row)?;
        self.db = next;
        Ok(row)
    }
    pub fn materialize(&mut self) -> Result<()> {
        self.materialize_keeping_streams(BTreeSet::new())
    }

    fn materialize_keeping_streams(&mut self, keep: BTreeSet<Id>) -> Result<()> {
        // Make newly drawn functions addressable as classifier elements.
        // Keep the allocator even when an ID was reserved and later deleted.
        let db = self.database_keeping_streams(keep)?;
        self.next_id = self.next_id.max(db.next_element());
        self.db = db;
        self.original = std::sync::Arc::new(self.models.clone());
        Ok(())
    }
}

#[cfg(test)]
mod date_tests {
    use super::*;
    fn sample() -> (Project, Id, Id) {
        let mut p = Project::demo();
        let q = p.add_catalog("Заказы").unwrap();
        let a = p.add_column(q, "Доставка", "Date", -1).unwrap();
        let item = p.add_item(q, -1, "Монтаж").unwrap();
        (p, item, a)
    }
    #[test]
    fn changing_just_the_day_keeps_the_local_clock_precision_and_zone_on_disk() {
        let (mut p, item, a) = sample();
        let original = "2024-01-31T23:59:59.125+05:30";
        p.db.put_value("dates", item, a, row! {"VALUE":original});
        let mut p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        assert_eq!(p.db.cell(item, a), original);
        let saved = p.rsf().unwrap();
        p.db.set_calendar_day(item, a, crate::dates::day("31.01.2024").unwrap())
            .unwrap();
        assert_eq!(p.rsf().unwrap(), saved);
        p.db.set_calendar_day(item, a, crate::dates::day("29.02.2024").unwrap())
            .unwrap();
        let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        assert_eq!(p.db.cell(item, a), "2024-02-29T23:59:59.125+05:30");
    }
    #[test]
    fn calendar_refuses_wrong_fields_ambiguous_values_and_branch_history() {
        let (mut p, item, a) = sample();
        let day = crate::dates::day("29.02.2024").unwrap();
        let other = p.add_catalog("Поставщики").unwrap();
        let b = p.add_column(other, "Срок", "Date", -1).unwrap();
        assert!(p.db.set_calendar_day(item, b, day).is_err());
        assert!(p.db.set_calendar_day(item, a, NaiveDate::MIN).is_err());
        p.db.set_calendar_day(item, a, day).unwrap();
        assert_eq!(p.db.cell(item, a), "2024-02-29");
        let mut record = p.db.cell_rows("dates", item, a)[0].clone();
        p.db.edit("dates").push(record.clone());
        let next = day.succ_opt().unwrap();
        assert!(p.db.set_calendar_day(item, a, next).is_err());
        p.db.edit("dates").pop();
        record.set("VALUE_BRANCH_ID", 3);
        p.db.put_value("dates", item, a, record);
        assert!(p.db.set_calendar_day(item, a, next).is_err());
        assert_eq!(
            p.db.cell_rows("dates", item, a)[0].get("VALUE"),
            "2024-02-29T00:00:00.000Z"
        );
    }
}
