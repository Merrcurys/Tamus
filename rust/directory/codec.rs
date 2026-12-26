//! Field names and types come from the Java-generated RSF template. The
//! context (element, attribute and branch) is implicit in each YAML path.
use super::{
    Mapping, Y,
    ids::{numeric, token},
    yaml::put,
};
use crate::{Database, Id, Row, storage::BASE};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

pub(super) fn type_name(a: &Row) -> String {
    format!(
        "{}.{}",
        a.get("ATTRIBUTE_TYPE_PLUGIN_NAME"),
        a.get("ATTRIBUTE_TYPE_NAME")
    )
}
struct Field {
    name: String,
    column: String,
    kind: Id,
    reference: Option<&'static str>,
}
pub(super) struct Definition {
    name: String,
    attr_key: &'static str,
    fields: Vec<Field>,
    property: bool,
}
type TypeMap = BTreeMap<(String, bool), Vec<Definition>>;
static DEFINITIONS: LazyLock<TypeMap> = LazyLock::new(|| {
    let mut defs = TypeMap::new();
    for persistent in BASE.rows("persistents") {
        let Some(table) = persistent
            .get("TABLE_NAME")
            .strip_prefix("ramus_attribute_")
        else {
            continue;
        };
        let all: Vec<_> = BASE
            .rows("persistent_fields")
            .iter()
            .filter(|f| {
                f.id("PERSISTENT_ID") == persistent.id("PERSISTENT_ID") && f.flag("FIELD_EXISTS")
            })
            .collect();
        let has = |k: &str| all.iter().any(|f| f.get("FIELD_NAME") == k);
        let property = !has("elementId") && table != "element_lists";
        let attr_key = if has("attributeId") {
            "ATTRIBUTE_ID"
        } else {
            "ATTRIBUTE"
        };
        let mut fields = Vec::new();
        for field in all {
            let column = field.get("FIELD_DATABASE_NAME").to_ascii_uppercase();
            let name = field.get("FIELD_NAME");
            if matches!(name, "elementId" | "attributeId" | "valueBranchId") {
                continue;
            }
            let kind = field.id("FIELD_TYPE");
            let reference = match (table, name, kind) {
                (_, _, 0)
                | ("hierarchicals", "parentElementId" | "previousElementId", _)
                | ("other_elements" | "any_to_any_elements", "otherElement", _)
                | ("sector_borders", "function", _)
                | ("chart_links" | "table_charts", "otherElementId", _) => Some("element"),
                (_, _, 1) => Some("attribute"),
                (_, _, 7) => Some("qualifier"),
                _ => None,
            };
            fields.push(Field {
                name: name.into(),
                column,
                kind,
                reference,
            });
        }
        let ty = format!(
            "{}.{}",
            persistent.get("PLUGIN_NAME"),
            persistent.get("TYPE_NAME")
        );
        defs.entry((ty, property)).or_default().push(Definition {
            name: table.into(),
            attr_key,
            fields,
            property,
        });
    }
    defs
});

type Records<'a> = BTreeMap<(Id, Id), BTreeMap<&'static str, Vec<&'a Row>>>;
pub(super) struct Encoder<'a> {
    values: Records<'a>,
    known: BTreeMap<&'static str, BTreeSet<Id>>,
    types: BTreeMap<Id, String>,
}

impl<'a> Encoder<'a> {
    pub(super) fn new(db: &'a Database) -> Self {
        let mut values = Records::new();
        for desc in DEFINITIONS.values().flatten() {
            for row in db.rows(&desc.name).iter().filter(|r| r.live()) {
                let attr = row.id(desc.attr_key);
                let mut insert = |element| {
                    values
                        .entry((element, attr))
                        .or_default()
                        .entry(desc.name.as_str())
                        .or_default()
                        .push(row)
                };
                if desc.name == "element_lists" {
                    let a = row.id("ELEMENT1_ID");
                    let b = row.id("ELEMENT2_ID");
                    insert(a);
                    if b != a {
                        insert(b);
                    }
                } else {
                    insert(if desc.property { -1 } else { row.element() });
                }
            }
        }
        let keys = |table: &str, column: &str| {
            db.rows(table)
                .iter()
                .filter(|r| r.live())
                .map(|r| r.id(column))
                .collect()
        };
        let known = BTreeMap::from([
            ("element", keys("elements", "ELEMENT_ID")),
            ("attribute", keys("attributes", "ATTRIBUTE_ID")),
            ("qualifier", keys("qualifiers", "QUALIFIER_ID")),
        ]);
        let types = db
            .rows("attributes")
            .iter()
            .map(|a| (a.attr(), type_name(a)))
            .collect();
        Self {
            values,
            known,
            types,
        }
    }
    fn encode_row(&self, def: &Definition, row: &Row) -> Result<Y> {
        let mut map = Mapping::new();
        for field in &def.fields {
            let column = &field.column;
            if !row.contains(column) || row.get(column).is_empty() && !matches!(field.kind, 2 | 8) {
                continue;
            }
            let value = row.get(column);
            let item = if let Some(kind) = field.reference {
                let id = row.id(column);
                if id >= 0 && self.known[kind].contains(&id) {
                    Y::String(token(kind, id))
                } else {
                    Y::from(-1)
                }
            } else {
                match field.kind {
                    8 => Y::String(STANDARD.encode(crate::legacy::decode_hex(value)?)),
                    5 => Y::from(value.parse::<f64>()?),
                    3 | 6 | 9 => Y::from(value.parse::<i64>()?),
                    _ => Y::String(value.to_owned()),
                }
            };
            put(&mut map, &field.name, item);
        }
        if def.fields.len() == 1 && map.len() == 1 {
            Ok(map.into_iter().next().unwrap().1)
        } else {
            Ok(Y::Mapping(map))
        }
    }
    pub(super) fn value(&self, element: Id, attr: Id) -> Result<Option<Y>> {
        let Some(data) = self.values.get(&(element, attr)) else {
            return Ok(None);
        };
        let ty = self.types.get(&attr).context("Неизвестный тип атрибута")?;
        let defs = DEFINITIONS
            .get(&(ty.clone(), element < 0))
            .with_context(|| format!("Неизвестный тип {ty}"))?;
        let mut tables = Vec::new();
        for def in defs {
            let mut rows = Vec::new();
            if let Some(values) = data.get(def.name.as_str()) {
                for row in values {
                    rows.push(self.encode_row(def, row)?);
                }
            }
            if defs.len() == 1 {
                return Ok(if rows.len() == 1 {
                    rows.pop()
                } else if rows.is_empty() {
                    None
                } else {
                    Some(Y::Sequence(rows))
                });
            }
            tables.push(Y::Sequence(rows));
        }
        Ok(Some(Y::Sequence(tables)))
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let n = *b ^ 128;
        s.push(HEX[(n >> 4) as usize] as char);
        s.push(HEX[(n & 15) as usize] as char);
    }
    s
}
fn decode_field(field: &Field, v: &Y) -> Result<String> {
    if let Some(ty) = field.reference {
        if let Some(n) = v.as_i64() {
            return Ok(n.to_string());
        }
        return Ok(numeric(ty, v.as_str().context("Неверная ссылка")?)?.to_string());
    }
    let raw = match v {
        Y::String(s) => s.clone(),
        Y::Bool(b) => b.to_string(),
        Y::Number(n) => n.to_string(),
        _ => bail!("Ожидалось простое значение «{}»", field.name),
    };
    Ok(match field.kind {
        8 => encode_hex(&STANDARD.decode(raw)?),
        5 => {
            ensure!(raw.parse::<f64>()?.is_finite(), "Некорректное число");
            raw
        }
        3 | 6 => raw.parse::<i64>()?.to_string(),
        9 => raw.parse::<i32>()?.to_string(),
        _ => raw,
    })
}
#[derive(Default)]
pub(super) struct Decoder {
    links: BTreeSet<(Id, Id, Id)>,
}
impl Decoder {
    pub(super) fn apply(
        &mut self,
        db: &mut Database,
        element: Id,
        attr: Id,
        value: &Y,
    ) -> Result<()> {
        let ty = type_name(db.attribute(attr).context("Нет атрибута")?);
        let defs = DEFINITIONS
            .get(&(ty.clone(), element < 0))
            .with_context(|| format!("Нет описания типа {ty}"))?;
        let tables = if defs.len() == 1 {
            std::slice::from_ref(value)
        } else {
            value
                .as_sequence()
                .context("Ожидалось несколько таблиц")?
                .as_slice()
        };
        ensure!(tables.len() <= defs.len(), "Лишние таблицы атрибута {ty}");
        for (def, table) in defs.iter().zip(tables) {
            let records = table
                .as_sequence()
                .map_or_else(|| std::slice::from_ref(table), Vec::as_slice);
            for rec in records {
                let mut row = Row::default();
                row.set(def.attr_key, attr);
                if element >= 0 && def.name != "element_lists" {
                    row.set("ELEMENT_ID", element);
                }
                if let Some(fields) = rec.as_mapping() {
                    for (name, raw) in fields {
                        if raw.is_null() {
                            continue;
                        }
                        let field = def
                            .fields
                            .iter()
                            .find(|f| Some(f.name.as_str()) == name.as_str())
                            .with_context(|| format!("Неизвестное поле {name:?} в {ty}"))?;
                        row.set(&field.column, decode_field(field, raw)?);
                    }
                } else {
                    ensure!(def.fields.len() == 1, "Нет карты полей {ty}");
                    let field = &def.fields[0];
                    row.set(&field.column, decode_field(field, rec)?);
                }
                ensure!(
                    row.id(def.attr_key) == attr,
                    "Не совпадают ключи атрибута {ty}"
                );
                if def.name == "element_lists"
                    && !self
                        .links
                        .insert((attr, row.id("ELEMENT1_ID"), row.id("ELEMENT2_ID")))
                {
                    continue;
                }
                db.push(&def.name, row);
            }
        }
        Ok(())
    }
}
