//! User qualifiers, typed attributes and many-to-many projections.
use crate::{Database, Id, Project, Row, model::timestamp};
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, NaiveDate};
use std::collections::{BTreeMap, BTreeSet};

pub const KINDS: [(&str, &str); 13] = [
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
];

// Trim only floating point noise within a single representable step.
// Retain real high-precision values and never feed this back into storage.
pub fn for_display(kind: &str, value: String) -> String {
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

fn scalar(kind: &str) -> Option<&'static str> {
    match kind {
        "Text" => Some("texts"),
        "Long" => Some("longs"),
        "Double" => Some("doubles"),
        "Boolean" => Some("booleans"),
        "Date" => Some("dates"),
        "Currency" => Some("currencies"),
        "Price" => Some("prices"),
        "Variant" => Some("variants"),
        "OtherElement" => Some("other_elements"),
        "File" => Some("attached_files"),
        _ => None,
    }
}

impl Database {
    pub fn attribute(&self, id: Id) -> Option<&Row> {
        self.rows("attributes")
            .iter()
            .find(|r| r.attr() == id && r.live())
    }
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
        let ids = self
            .items(q)
            .into_iter()
            .map(Row::element)
            .collect::<BTreeSet<_>>();
        let mut levels: BTreeMap<Id, BTreeMap<Id, Id>> = BTreeMap::new();
        let hier = self.attr("HierarchicalAttribute");
        for r in self
            .rows("hierarchicals")
            .iter()
            .filter(|r| r.attr() == hier && ids.contains(&r.element()))
        {
            let parent = r.id("PARENT_ELEMENT_ID");
            let prev = r.id("PREVIOUS_ELEMENT_ID");
            levels
                .entry(if ids.contains(&parent) { parent } else { -1 })
                .or_default()
                .insert(if ids.contains(&prev) { prev } else { -1 }, r.element());
        }
        let mut ordered = vec![];
        let mut seen = BTreeSet::new();
        let mut queue = vec![(-1, 0)];
        while let Some((parent, depth)) = queue.pop() {
            let Some(mut links) = levels.remove(&parent) else {
                continue;
            };
            let mut list = vec![];
            let mut last = -1;
            while let Some(id) = links.remove(&last) {
                list.push(id);
                last = id;
            }
            list.extend(links.into_values());
            // Append children in linked-list order; the depth-first pass below
            // also preserves siblings of a collapsed node.
            for id in list.iter().rev() {
                queue.push((*id, depth + 1));
            }
            for id in list {
                if seen.insert(id) {
                    ordered.push((id, parent, depth));
                }
            }
        }
        let mut children = BTreeMap::<Id, Vec<Id>>::new();
        for (id, parent, _) in ordered {
            children.entry(parent).or_default().push(id);
        }
        let mut out = vec![];
        let mut walk = vec![(-1, 0)];
        while let Some((id, d)) = walk.pop() {
            if id >= 0 {
                out.push((id, d - 1));
            }
            if let Some(sub) = children.get(&id) {
                walk.extend(sub.iter().rev().map(|n| (*n, d + 1)));
            }
        }
        out.extend(ids.difference(&seen).map(|id| (*id, 0)));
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
        for_display(self.kind(attr), self.cell(id, attr))
    }

    pub fn cell(&self, id: Id, attr: Id) -> String {
        let kind = self.kind(attr);
        if kind == "Table" {
            return format!("Строк: {}", self.table_rows(id, attr).len());
        }
        if kind == "HTMLText" {
            return self
                .file(&format!("elements/{id}/{attr}/Core/index.html"))
                .map_or_else(String::new, |v| String::from_utf8_lossy(v).into_owned());
        }
        if kind == "ElementList" {
            return self
                .connected(attr, id)
                .iter()
                .map(|n| self.label(*n))
                .collect::<Vec<_>>()
                .join(", ");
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
            "Boolean" => if r.flag("VALUE") { "Да" } else { "Нет" }.into(),
            "OtherElement" => self.label(r.id("OTHER_ELEMENT")).into(),
            "Variant" => self
                .rows("variant_properties")
                .iter()
                .find(|v| v.id("ATTRIBUTE") == attr && v.id("VARIANT_ID") == r.id("VARIANT_ID"))
                .map_or("", |v| v.get("VALUE"))
                .into(),
            "File" => r.get("NAME").into(),
            "Price" => self
                .rows("prices")
                .iter()
                .filter(|r| r.element() == id && r.attr() == attr)
                .max_by_key(|r| r.get("START_DATE"))
                .map_or("", |r| r.get("VALUE"))
                .into(),
            "Date" => r
                .get("VALUE")
                .strip_suffix("T00:00:00.000Z")
                .unwrap_or(r.get("VALUE"))
                .into(),
            _ => r.get("VALUE").into(),
        }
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
        let table = scalar(&kind).context("У этого атрибута специальный редактор")?;
        if text.is_empty() {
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
                    row! {"VALUE":date.to_utc().to_rfc3339_opts(chrono::SecondsFormat::Millis,true)}
                }
            }
            "Boolean" => row! {"VALUE":match v.to_lowercase().as_str(){
            "да"|"истина"|"true"|"1"=>1,"нет"|"ложь"|"false"|"0"=>0,_=>bail!("Укажите «Да» или «Нет»")}},
            "Variant" => {
                let n = if let Some(option) = self
                    .rows("variant_properties")
                    .iter()
                    .find(|r| r.id("ATTRIBUTE") == attr && r.get("VALUE") == text)
                {
                    option.id("VARIANT_ID")
                } else {
                    let id = self.next("variant_properties", "VARIANT_ID");
                    let pos = self
                        .rows("variant_properties")
                        .iter()
                        .filter(|r| r.id("ATTRIBUTE") == attr)
                        .count();
                    self.push(
                        "variant_properties",
                        row! {"ATTRIBUTE":attr,"VARIANT_ID":id,"VALUE":text,"POSITION":pos},
                    );
                    id
                };
                row! {"VARIANT_ID":n}
            }
            "OtherElement" => {
                let dest = self
                    .rows("other_element_properties")
                    .iter()
                    .find(|r| r.id("ATTRIBUTE") == attr)
                    .context("Нет цели ссылки")?
                    .id("QUALIFIER");
                let matches = self
                    .items(dest)
                    .into_iter()
                    .filter(|r| {
                        r.get("ELEMENT_NAME") == text || format!("#{}", r.element()) == text
                    })
                    .collect::<Vec<_>>();
                ensure!(
                    matches.len() == 1,
                    "Укажите точное имя или #номер связанного элемента"
                );
                row! {"OTHER_ELEMENT":matches[0].element()}
            }
            _ => bail!("Используйте специальный редактор атрибута"),
        };
        self.put_value(table, id, attr, row);
        Ok(())
    }

    pub fn set_price(&mut self, id: Id, attr: Id, date: &str, value: f64) -> Result<()> {
        self.update_sources(&[(id, attr)], |db| db.set_price_raw(id, attr, date, value))
    }
    fn set_price_raw(&mut self, id: Id, attr: Id, date: &str, value: f64) -> Result<()> {
        ensure!(
            self.kind(attr) == "Price" && value.is_finite(),
            "Некорректная цена"
        );
        let day = NaiveDate::parse_from_str(date, "%Y-%m-%d")?;
        let key = format!("{day}T00:00:00.000Z");
        let pos = self
            .rows("prices")
            .iter()
            .filter(|r| r.element() == id && r.attr() == attr)
            .count();
        let pos = self
            .rows("prices")
            .iter()
            .find(|r| r.element() == id && r.attr() == attr && r.get("START_DATE") == key)
            .map_or(pos as Id, |r| r.id("POSITION"));
        self.upsert("prices",&["ELEMENT_ID","ATTRIBUTE_ID","START_DATE"],
            row!{"ELEMENT_ID":id,"ATTRIBUTE_ID":attr,"START_DATE":key,"VALUE":value,"POSITION":pos});
        Ok(())
    }

    pub fn attach_file(&mut self, id: Id, attr: Id, name: &str, bytes: Vec<u8>) -> Result<()> {
        ensure!(
            self.kind(attr) == "File" && self.element(id).is_some(),
            "Некорректный атрибут файла"
        );
        ensure!(
            !name.contains(['/', '\\']) && !name.trim().is_empty(),
            "Требуется имя файла"
        );
        self.put_file(&format!("elements/{id}/{attr}/Core/file"), bytes)?;
        let time = timestamp();
        self.put_value(
            "attached_files",
            id,
            attr,
            row! {"UPLOAD_TIME":&time,"LAST_MODIFIED_TIME":&time,"NAME":name,"PATH":""},
        );
        Ok(())
    }

    pub fn connected(&self, attr: Id, id: Id) -> Vec<Id> {
        self.rows("element_lists")
            .iter()
            .filter(|r| r.attr() == attr)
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

    pub fn link(&mut self, attr: Id, a: Id, b: Id, kind: Option<&str>) -> Result<()> {
        self.update_sources(&[(a, attr), (b, attr)], |db| db.link_raw(attr, a, b, kind))
    }
    fn link_raw(&mut self, attr: Id, a: Id, b: Id, kind: Option<&str>) -> Result<()> {
        let config = self
            .rows("element_list_properties")
            .iter()
            .find(|r| r.attr() == attr)
            .context("Матрица не найдена")?;
        ensure!(
            self.element(a).context("Нет строки")?.qualifier() == config.id("QUALIFIER1")
                && self.element(b).context("Нет столбца")?.qualifier() == config.id("QUALIFIER2"),
            "Несовместимые классификаторы"
        );
        self.edit("element_lists")
            .retain(|r| r.attr() != attr || r.id("ELEMENT1_ID") != a || r.id("ELEMENT2_ID") != b);
        if let Some(s) = kind {
            self.push(
                "element_lists",
                row! {"ATTRIBUTE_ID":attr,"ELEMENT1_ID":a,"ELEMENT2_ID":b,"CONNECTION_TYPE":s},
            );
        }
        Ok(())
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
        self.tree_entry("QualifiersQualifier", q, name, -1);
        Ok(q)
    }
    pub fn add_item(&mut self, q: Id, parent: Id, name: &str) -> Result<Id> {
        ensure!(
            self.catalogs().iter().any(|r| r.qualifier() == q),
            "Нет классификатора"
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
        ensure!(KINDS.iter().any(|(s, _)| *s == kind), "Неизвестный тип");
        ensure!(
            !name.trim().is_empty()
                && !self
                    .db
                    .columns(q)
                    .iter()
                    .any(|r| r.get("ATTRIBUTE_NAME") == name),
            "Пустое или занятое имя"
        );
        if matches!(kind, "OtherElement" | "ElementList") {
            ensure!(
                self.db.qualifier(target).is_some(),
                "Укажите второй классификатор"
            );
        }
        self.db.expand_schema()?;
        let attr = self.db.next("attributes", "ATTRIBUTE_ID");
        let comparable = matches!(
            kind,
            "Text" | "Long" | "Double" | "Date" | "Currency" | "Boolean"
        );
        self.db.push("attributes",row!{"ATTRIBUTE_ID":attr,"ATTRIBUTE_NAME":name,"ATTRIBUTE_TYPE_PLUGIN_NAME":"Core",
            "ATTRIBUTE_TYPE_NAME":kind,"ATTRIBUTE_TYPE_COMPARABLE":if comparable{"TRUE"}else{"FALSE"},"ATTRIBUTE_SYSTEM":"FALSE"});
        self.db.associate(q, attr, false);
        match kind {
            "ElementList" => {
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
                let name = self.name_attribute();
                self.db.associate(table, name, false);
            }
            "Currency" => self
                .db
                .push("currency_properties", row! {"ATTRIBUTE":attr,"CODE":"RUB"}),
            _ => {}
        }
        let aid = self.allocate();
        let group = self.db.system("AttributesQualifier");
        let prev = self.db.children(group, -1).last().copied().unwrap_or(-1);
        self.db.put_element(aid, group, name, -1, prev);
        self.db.set_simple("longs", aid, "AttributeId", attr);
        self.db
            .set_simple("texts", aid, "AttributeTypeName", format!("Core.{kind}"));
        let matrix = self.db.attr("QualifierAttributes");
        for id in BTreeSet::from([q, if kind == "ElementList" { target } else { q }]) {
            if let Some(node) = self.db.qualifier_node("QualifiersQualifier", id) {
                self.db.link(matrix, node, aid, Some(""))?;
            }
        }
        Ok(attr)
    }

    pub fn delete_item(&mut self, id: Id) -> Result<()> {
        let q = self.db.element(id).context("Нет элемента")?.qualifier();
        ensure!(
            self.catalogs().iter().any(|r| r.qualifier() == q),
            "Элемент не принадлежит классификатору"
        );
        ensure!(
            self.db.children(q, id).is_empty(),
            "Сначала переместите дочерние элементы"
        );
        let parent = self.db.parent(id);
        let mut siblings = self.db.children(q, parent);
        siblings.retain(|n| *n != id);
        self.db.reorder(parent, &siblings);
        let mut deleted = BTreeSet::from([id]);
        for a in self
            .db
            .columns(q)
            .into_iter()
            .filter(|r| r.get("ATTRIBUTE_TYPE_NAME") == "Table")
        {
            deleted.extend(self.db.table_rows(id, a.attr()));
        }
        self.db.remove_elements(&deleted);
        for b in self
            .models
            .iter_mut()
            .flat_map(|m| m.pages.values_mut())
            .flat_map(|d| &mut d.blocks)
        {
            if b.owner == id {
                b.owner = -1
            }
            if b.link == id {
                b.link = -1
            }
        }
        self.refresh_titles();
        Ok(())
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
            .filter(|r| r.element() == stream && r.attr() == a)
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
            .filter(|r| r.attr() == a)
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
            let shown = status.split_once('|').map_or(status, |(_, title)| title);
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
        let titles = self.db.stream_titles();
        for e in self
            .models
            .iter_mut()
            .flat_map(|m| m.pages.values_mut())
            .flat_map(|p| &mut p.arrows)
        {
            if e.derived && !e.alternative {
                e.name = titles.get(&e.stream).cloned().unwrap_or_default();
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
        for (id, _) in items {
            self.db.element(*id).context("Нет связанного элемента")?;
        }
        let a = self.db.attr("F_STREAM_ADDED");
        ensure!(a >= 0, "Атрибут потока отсутствует");
        self.db
            .edit("any_to_any_elements")
            .retain(|r| r.element() != stream || r.attr() != a);
        for (id, status) in items {
            self.db.add_stream_link(stream, a, *id, status);
        }
        for e in self
            .models
            .iter_mut()
            .flat_map(|m| m.pages.values_mut())
            .flat_map(|p| &mut p.arrows)
        {
            if e.stream == stream && !e.alternative {
                e.derived = automatic;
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
            children.sort_by_cached_key(|id| self.label(*id).to_lowercase());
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
        self.qualifier(q).context("Не найден классификатор")?;
        let attr = self.attribute(a).context("Не найден атрибут")?;
        ensure!(
            !attr.flag("ATTRIBUTE_SYSTEM") && !matches!(self.kind(a), "ElementList" | "Table"),
            "Неподходящий тип столбца"
        );
        let name = attr.get("ATTRIBUTE_NAME");
        ensure!(
            !self
                .columns(q)
                .iter()
                .any(|r| r.get("ATTRIBUTE_NAME") == name),
            "Атрибут с таким именем уже есть"
        );
        self.associate(q, a, false);
        if let Some(node) = self.qualifier_node("QualifiersQualifier", q) {
            let id = self.attr("AttributeId");
            if let Some(elem) = self
                .rows("longs")
                .iter()
                .find(|r| r.attr() == id && r.id("VALUE") == a)
                .map(Row::element)
            {
                self.link(self.attr("QualifierAttributes"), node, elem, Some(""))?;
            }
        }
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
                copy.set_report(r.id, &r.name, &t)?;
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
    pub fn delete_table_row(&mut self, id: Id, a: Id, row: Id) -> Result<()> {
        ensure!(self.db.table_rows(id, a).contains(&row), "Нет строки");
        self.db.remove_elements(&BTreeSet::from([row]));
        Ok(())
    }
    pub fn materialize(&mut self) -> Result<()> {
        // Make newly drawn functions addressable as classifier elements.
        // Keep the allocator even when an ID was reserved and later deleted.
        let db = self.to_database()?;
        self.next_id = self.next_id.max(db.next_element());
        self.db = db;
        self.original = std::sync::Arc::new(self.models.clone());
        Ok(())
    }
}
