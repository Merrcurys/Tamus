//! Human-readable differences between two revisions of the same model.
//! Match by persistent ID. Names and sheet numbers can change independently.
//! Binary files are summarized, never executed, rendered or dumped as text.
mod extensions;
use crate::{Database, End, Id, Point, Project, Rect, Side, model::Font, search::Target};
use anyhow::Result;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap as Map, BTreeSet as Set};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Folder,
    Model,
    Sheet,
    Block,
    Arrow,
    Note,
    Catalog,
    Item,
    Column,
    Matrix,
    Formula,
    Report,
    Chart,
    File,
    Extension,
}
impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Folder => "Папка",
            Self::Model => "Модель",
            Self::Sheet => "Лист",
            Self::Block => "Блок",
            Self::Arrow => "Стрелка",
            Self::Note => "Надпись",
            Self::Catalog => "Классификатор",
            Self::Item => "Элемент",
            Self::Column => "Атрибут",
            Self::Matrix => "Матрица",
            Self::Formula => "Формула",
            Self::Report => "Отчёт",
            Self::Chart => "График",
            Self::File => "Вложение",
            Self::Extension => "Данные модуля",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Added,
    Edited,
    Removed,
}
impl State {
    pub fn title(self) -> &'static str {
        match self {
            Self::Added => "Добавлено",
            Self::Edited => "Изменено",
            Self::Removed => "Удалено",
        }
    }
}
#[derive(Debug, Serialize)]
pub struct Field {
    pub name: String,
    pub before: Option<String>,
    pub after: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct Change {
    pub kind: Kind,
    pub state: State,
    pub id: String,
    pub title: String,
    pub context: String,
    pub before: Option<Target>,
    pub after: Option<Target>,
    pub fields: Vec<Field>,
}
#[derive(Debug, Default, Serialize)]
pub struct Diff {
    pub added: usize,
    pub edited: usize,
    pub removed: usize,
    pub changes: Vec<Change>,
}
impl Diff {
    pub fn summary(&self) -> String {
        format!(
            "Добавлено {}   ·   Изменено {}   ·   Удалено {}",
            self.added, self.edited, self.removed
        )
    }
}
#[derive(Default)]
struct Record {
    title: String,
    context: String,
    target: Option<Target>,
    fields: Map<String, String>,
}
impl Record {
    fn new(name: &str, context: &str, target: Option<Target>) -> Self {
        Self {
            title: name.into(),
            context: context.into(),
            target,
            ..Default::default()
        }
    }
    fn put(&mut self, field: impl Into<String>, value: impl ToString) {
        self.fields.insert(field.into(), value.to_string());
    }
    fn named(name: &str, context: &str, target: Option<Target>) -> Self {
        let mut r = Self::new(name, context, target);
        r.put("Название", name);
        r
    }
}
type Key = (Kind, String);
#[derive(Default)]
struct Records {
    all: Map<Key, Record>,
    objects: Map<Id, Key>,
    sources: Map<Id, Key>,
}
fn card(key: &Key, a: Option<&Record>, b: Option<&Record>) -> Option<Change> {
    let (state, current) = match (a, b) {
        (Some(old), Some(new)) if old.fields != new.fields => (State::Edited, new),
        (Some(old), None) => (State::Removed, old),
        (None, Some(new)) => (State::Added, new),
        _ => return None,
    };
    let keys = a
        .into_iter()
        .chain(b)
        .flat_map(|r| r.fields.keys())
        .collect::<Set<_>>();
    let fields = keys
        .into_iter()
        .filter_map(|name| {
            let left = a.and_then(|r| r.fields.get(name));
            let right = b.and_then(|r| r.fields.get(name));
            if left == right
                || (state != State::Edited && left.or(right).is_none_or(String::is_empty))
            {
                return None;
            }
            Some(Field {
                name: name.clone(),
                before: left.cloned(),
                after: right.cloned(),
            })
        })
        .collect();
    Some(Change {
        kind: key.0,
        state,
        id: key.1.clone(),
        title: current.title.clone(),
        context: current.context.clone(),
        before: a.and_then(|r| r.target),
        after: b.and_then(|r| r.target),
        fields,
    })
}
impl Project {
    pub fn compare(&self, new: &Project) -> Result<Diff> {
        let old = Records::read(self)?;
        let new = Records::read(new)?;
        let keys = old.all.keys().chain(new.all.keys()).collect::<Set<_>>();
        let mut result = Diff::default();
        for key in keys {
            if let Some(change) = card(key, old.all.get(key), new.all.get(key)) {
                match change.state {
                    State::Added => result.added += 1,
                    State::Removed => result.removed += 1,
                    State::Edited => result.edited += 1,
                }
                result.changes.push(change);
            }
        }
        Ok(result)
    }
}

fn point(p: Point) -> String {
    format!("{:.3}, {:.3}", p.x, p.y)
}
fn rect(r: Rect) -> String {
    format!("{}  ·  {:.3} × {:.3}", point(r.min()), r.w, r.h)
}
fn font(f: &Font) -> String {
    format!(
        "{} {} · {}",
        f.name,
        f.size,
        match f.style {
            1 => "полужирный",
            2 => "курсив",
            3 => "полужирный курсив",
            _ => "обычный",
        }
    )
}
fn color(c: u32) -> String {
    format!("#{:06X}", c & 0xffffff)
}
fn side(s: Side) -> &'static str {
    match s {
        Side::Left => "слева",
        Side::Right => "справа",
        Side::Bottom => "снизу",
        Side::Top => "сверху",
    }
}
fn end(e: End) -> String {
    match e {
        End::Block(i, s, t) => format!("Блок #{i} · {} · {:.3}%", side(s), t * 100.),
        End::Border(s, t) => format!("Граница {} · {:.3}%", side(s), t * 100.),
        End::Joint(i, p) => format!("Узел #{i} · {}", point(p)),
        End::Free(p) => format!("Свободный конец · {}", point(p)),
    }
}
fn flag(b: bool) -> &'static str {
    if b { "Да" } else { "Нет" }
}
fn id(i: Id) -> String {
    if i < 0 {
        String::new()
    } else {
        format!("#{i}")
    }
}
fn file_summary(data: &[u8]) -> String {
    let hash = format!("{:x}", Sha256::digest(data));
    format!("{} байт · SHA-256 {hash}", data.len())
}
struct Icons(Map<Id, String>);
impl Icons {
    fn new(db: &Database) -> Self {
        Self(
            db.icon_entries()
                .map(|r| {
                    let hash = format!("{:x}", Sha256::digest(r.get("ICON").as_bytes()));
                    (
                        r.element(),
                        format!("{} · #{} · {}", r.get("NAME"), r.element(), &hash[..12]),
                    )
                })
                .collect(),
        )
    }
    fn label(&self, id: Id) -> String {
        self.0
            .get(&id)
            .cloned()
            .unwrap_or_else(|| format!("Значок #{id}"))
    }

    fn defaults(&self, r: &mut Record, db: &Database, code: Id) {
        if !self.0.is_empty() {
            let defaults = db.icon_defaults(code);
            for (field, value) in [
                ("Значок записи", defaults.leaf),
                ("Значок раскрытой ветки", defaults.open),
                ("Значок свёрнутой ветки", defaults.closed),
            ] {
                if let Some(i) = value {
                    r.put(field, self.label(i));
                }
            }
        }
    }
}
impl Records {
    fn read(p: &Project) -> Result<Self> {
        // Use the writer's interpretation on both sides. A freshly created
        // diagram then compares equal to the exact same diagram after saving.
        let p = Project::from_database(p.to_database()?)?;
        let mut result = Self::default();
        result.models(&p);
        let icons = Icons::new(&p.db);
        result.classifiers(&p, &icons);
        result.values(&p.db);
        result.outputs(&p.db, &icons);
        result.extensions(&p.db)?;
        Ok(result)
    }
    fn models(&mut self, p: &Project) {
        let attached = p.db.attr("F_STREAM_ADDED");
        let mut streams = Map::<Id, Vec<(Id, &str)>>::new();
        for row in
            p.db.rows("any_to_any_elements")
                .iter()
                .filter(|row| row.live() && row.attr() == attached)
        {
            streams.entry(row.element()).or_default().push((
                row.id("OTHER_ELEMENT"),
                crate::catalog::stream_status(row.get("ELEMENT_STATUS")),
            ));
        }
        let mut positions = Map::new();
        let mut siblings = Map::<Id, usize>::new();
        for item in p.model_tree() {
            let count = siblings.entry(item.parent).or_default();
            *count += 1;
            if item.qualifier.is_none() {
                let mut rec = Record::named(&item.name, "Дерево моделей", None);
                rec.put("Папка", id(item.parent));
                rec.put("Порядок", *count);
                self.all.insert((Kind::Folder, item.key.to_string()), rec);
            } else {
                positions.insert(item.key, (item.parent, *count));
            }
        }
        for m in &p.models {
            let codes = m
                .tree()
                .into_iter()
                .map(|n| (n.id, n.code))
                .collect::<Map<_, _>>();
            let key = (Kind::Model, m.root.to_string());
            let mut r = Record::named(&m.name, "Модели", Some(Target::Sheet { page: m.root }));
            if let Some((parent, num)) = positions.get(&m.root) {
                r.put("Папка", id(*parent));
                r.put("Порядок", num);
            }
            for (name, value) in [
                ("Проект", &m.project),
                ("Автор", &m.author),
                ("Описание", &m.description),
                ("Используется в", &m.used_at),
                ("Код модели", &m.letter),
                ("Формат по умолчанию", &m.default_size),
            ] {
                r.put(name, value);
            }
            r.put("Дата создания", crate::dates::comparable(&m.created));
            r.put("Дата изменения", crate::dates::comparable(&m.updated));
            if m.term_attribute >= 0 {
                r.put("Атрибут срока", id(m.term_attribute));
            }
            self.sources.insert(m.qualifier, key.clone());
            self.all.insert(key, r);
            for d in m.pages.values() {
                let page = d.id;
                let code = codes.get(&page).cloned().unwrap_or_else(|| id(page));
                let scope = format!("{} · {code}", m.name);
                let mut r = Record::new(&code, &m.name, Some(Target::Sheet { page }));
                r.put("Нотация", d.notation.title());
                r.put("Формат", &d.size);
                r.put("Статус", d.status);
                r.put("Другой статус", &d.other_status);
                r.put("Автор", &d.author);
                r.put("Создан", crate::dates::comparable(&d.created));
                r.put("Изменён", crate::dates::comparable(&d.revised));
                r.put(
                    "Системная ревизия",
                    crate::dates::comparable(&d.system_revised),
                );
                // Ramus writes this table in date order. Preserve order
                // within a day because it determines the three visible rows.
                let mut reviews: Vec<_> = d.readers.iter().collect();
                reviews.sort_by_key(|review| &review.date);
                r.put(
                    "Читатели",
                    reviews
                        .iter()
                        .map(|v| format!("{} · {}", v.name, v.date))
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
                self.all.insert((Kind::Sheet, page.to_string()), r);
                for (i, b) in d.blocks.iter().enumerate() {
                    let key = (Kind::Block, b.id.to_string());
                    let mut r =
                        Record::named(&b.name, &scope, Some(Target::Block { page, block: b.id }));
                    r.put("Лист", id(page));
                    r.put("Порядок", i + 1);
                    r.put("Положение и размер", rect(b.rect));
                    r.put("Описание DFDS", &b.long_name);
                    r.put("Тип", b.kind);
                    r.put("Ответственный", id(b.owner));
                    r.put("Ссылка", id(b.link));
                    r.put("Заливка", color(b.fill));
                    r.put("Текст", color(b.ink));
                    r.put("Шрифт", font(&b.font));
                    self.objects.insert(b.id, key.clone());
                    self.all.insert(key, r);
                }
                for arrow in &d.arrows {
                    let mut r = Record::new(
                        &arrow.name,
                        &scope,
                        Some(Target::Arrow {
                            page,
                            arrow: arrow.id,
                        }),
                    );
                    // Ramus can change the order of the sources of a
                    // derived label just by reading its classifier links.
                    // Expose the visible change without implying a rename.
                    r.put(
                        if arrow.derived && !arrow.alternative {
                            "Подпись по составу"
                        } else {
                            "Название"
                        },
                        &arrow.name,
                    );
                    if r.title.is_empty() {
                        r.title = format!("Стрелка #{}", arrow.id);
                    }
                    r.put("Лист", id(page));
                    r.put("Поток", id(arrow.stream));
                    r.put("Своя подпись", flag(arrow.alternative));
                    r.put("Начало", end(arrow.a));
                    r.put("Конец", end(arrow.b));
                    r.put(
                        "Связи листов",
                        format!("{} → {}", id(arrow.cross[0]), id(arrow.cross[1])),
                    );
                    r.put(
                        "Туннели",
                        format!("{} · {}", arrow.tunnel[0], arrow.tunnel[1]),
                    );
                    r.put(
                        "Маршрут",
                        arrow
                            .points
                            .iter()
                            .copied()
                            .map(point)
                            .collect::<Vec<_>>()
                            .join(" → "),
                    );
                    r.put("Подпись", arrow.label.map(rect).unwrap_or_default());
                    r.put("Скрыта", flag(arrow.hidden));
                    r.put(
                        "Выноска",
                        if arrow.leader {
                            format!("{:.3}", arrow.leader_at)
                        } else {
                            String::new()
                        },
                    );
                    r.put("Прозрачный фон", flag(arrow.transparent));
                    r.put("Цвет", color(arrow.color));
                    r.put("Толщина", arrow.width);
                    r.put("Штрихи", &arrow.dash);
                    r.put("Вид линии", arrow.stroke.kind.title());
                    let s = &arrow.stroke;
                    r.put(
                        "Параметры линии",
                        format!(
                            "{} · {} · {} · {} · {}",
                            s.variant, s.cap, s.join, s.miter, s.phase
                        ),
                    );
                    r.put("Шрифт", font(&arrow.font));
                    for &(doc, status) in streams.get(&arrow.stream).into_iter().flatten() {
                        r.put(
                            format!("Состав · #{doc}"),
                            if status.is_empty() {
                                "В потоке"
                            } else {
                                status
                            },
                        );
                    }
                    self.all.insert((Kind::Arrow, arrow.id.to_string()), r);
                }
                for (note, n) in d.notes.iter().enumerate() {
                    let mut r = Record::new(&n.text, &scope, Some(Target::Note { page, note }));
                    r.put("Текст", &n.text);
                    r.put("Положение и размер", rect(n.rect));
                    r.put("Шрифт", font(&n.font));
                    r.put("Цвет", color(n.color));
                    self.all.insert((Kind::Note, format!("{page}/{note}")), r);
                }
            }
        }
    }
    fn classifiers(&mut self, p: &Project, icons: &Icons) {
        let db = &p.db;
        let owners = p.owner_catalogs().unwrap_or_default();
        let mut labels = Map::new();
        let mut attrs = Set::new();
        let mut nested = Set::new();
        let mut positions = Map::new();
        let mut previous = Map::new();
        for entry in p.catalog_tree() {
            let prev = previous.insert(entry.parent, entry.qualifier).unwrap_or(-1);
            positions.insert(entry.qualifier, (entry.parent, prev, entry.node));
        }
        for q in db.rows("qualifiers").iter().filter(|q| q.live()) {
            let code = q.qualifier();
            let name = q.get("QUALIFIER_NAME");
            labels.insert(code, (name, q.id("ATTRIBUTE_FOR_NAME")));
            if self.sources.contains_key(&code) {
                continue;
            }
            if name.starts_with("TableQualifier_") {
                nested.insert(code);
            }
            if q.flag("QUALIFIER_SYSTEM") && !nested.contains(&code) {
                continue;
            }
            let key = (Kind::Catalog, code.to_string());
            let mut r = Record::named(
                name,
                "Классификаторы",
                (!nested.contains(&code)).then_some(Target::Catalog { qualifier: code }),
            );
            r.put("Название элемента", id(q.id("ATTRIBUTE_FOR_NAME")));
            if let Some(&(parent, prev, node)) = positions.get(&code) {
                r.put("Группа", id(parent));
                r.put("После", id(prev));
                if let Some(i) = node.and_then(|n| db.item_icon(n)) {
                    r.put("Значок классификатора", icons.label(i));
                }
            }
            icons.defaults(&mut r, db, code);
            if owners.contains(&code) {
                r.put("Определять ответственных по механизмам", "Да");
            }
            self.sources.insert(code, key.clone());
            self.all.insert(key, r);
        }
        let hierarchy = db.attr("HierarchicalAttribute");
        let parents = db
            .rows("hierarchicals")
            .iter()
            .filter(|r| r.attr() == hierarchy)
            .map(|r| {
                // Both the Java and Rust schema-4 writers represent missing
                // references by -1. A removed predecessor cannot position a row.
                let current = |field| {
                    let id = r.id(field);
                    if id > 0 && db.element(id).is_some_and(|e| e.live()) {
                        id
                    } else {
                        -1
                    }
                };
                (
                    r.element(),
                    (
                        current("PARENT_ELEMENT_ID"),
                        current("PREVIOUS_ELEMENT_ID"),
                        r.id("ICON_ID"),
                    ),
                )
            })
            .collect::<Map<_, _>>();
        for row in db.rows("elements").iter().filter(|r| r.live()) {
            let (qualifier, item) = (row.qualifier(), row.element());
            if !self.sources.contains_key(&qualifier) || self.objects.contains_key(&item) {
                continue;
            }
            let Some(&(scope, _)) = labels.get(&qualifier) else {
                continue;
            };
            let key = (Kind::Item, item.to_string());
            let mut r = Record::named(
                row.get("ELEMENT_NAME"),
                scope,
                (!nested.contains(&qualifier)).then_some(Target::Item { qualifier, item }),
            );
            if r.title.is_empty() {
                r.title = format!("Строка #{item}");
            }
            r.put("Классификатор", id(qualifier));
            if let Some(&(parent, prev, i)) = parents.get(&item) {
                if i >= 0 {
                    r.put("Значок", icons.label(i));
                }
                r.put("Родитель", id(parent));
                r.put("После", id(prev));
            }
            self.objects.insert(item, key.clone());
            self.all.insert(key, r);
        }
        // A saved view belongs to the table, including model tables. Read
        // meaningful properties only, independently of XML order/formatting.
        for (&q, key) in &self.sources {
            let Some(data) = db.table_view_bytes(q) else {
                continue;
            };
            let Some(r) = self.all.get_mut(key) else {
                continue;
            };
            match db.table_hierarchies(q) {
                Ok(settings) => {
                    if let Some(active) = settings.active {
                        r.put("Выбранный вид", active + 1);
                    }
                    for (n, h) in settings.views.iter().enumerate() {
                        let fields = h
                            .fields
                            .iter()
                            .map(|&a| id(a))
                            .collect::<Vec<_>>()
                            .join(" → ");
                        r.put(format!("Вид {} · уровни", n + 1), fields);
                        r.put(
                            format!("Вид {} · дочерние записи", n + 1),
                            flag(h.show_base),
                        );
                    }
                }
                Err(_) => r.put("Непрочитанные настройки таблицы", file_summary(data)),
            }
        }
        for relation in db
            .rows("qualifiers_attributes")
            .iter()
            .filter(|r| !r.flag("ATTRIBUTE_SYSTEM"))
        {
            let q = relation.qualifier();
            let Some(group) = self.sources.get(&q) else {
                continue;
            };
            let a = relation.attr();
            let Some(&(context, _)) = labels.get(&q) else {
                continue;
            };
            let Some(attr) = db.attribute(a) else {
                continue;
            };
            attrs.insert(a);
            let name = attr.get("ATTRIBUTE_NAME");
            let matrix = attr.get("ATTRIBUTE_TYPE_NAME") == "ElementList";
            let kind = if matrix { Kind::Matrix } else { Kind::Column };
            let target = if matrix {
                Some(Target::Matrix { attribute: a })
            } else {
                self.all[group].target
            };
            let key = (kind, a.to_string());
            let r = self
                .all
                .entry(key)
                .or_insert_with(|| Record::named(name, context, target));
            r.put("Тип", attr.get("ATTRIBUTE_TYPE_NAME"));
            r.put(
                format!("Порядок в #{q}"),
                relation.id("ATTRIBUTE_POSITION").saturating_add(1),
            );
        }
        // A definition can exist before it is added to any table. Adding a
        // binding changes the same field, independent of its first owner.
        for attr in db
            .rows("attributes")
            .iter()
            .filter(|r| r.live() && !r.flag("ATTRIBUTE_SYSTEM"))
        {
            let a = attr.attr();
            let kind = if db.kind(a) == "ElementList" {
                Kind::Matrix
            } else {
                Kind::Column
            };
            let r = self.all.entry((kind, a.to_string())).or_insert_with(|| {
                Record::named(attr.get("ATTRIBUTE_NAME"), "Набор атрибутов", None)
            });
            r.put("Тип", db.kind(a));
            let plugin = attr.get("ATTRIBUTE_TYPE_PLUGIN_NAME");
            if !plugin.is_empty() && plugin != "Core" {
                r.put("Модуль", plugin);
            }
        }
        for row in db
            .rows("other_element_properties")
            .iter()
            .filter(|r| r.live())
        {
            if let Some(r) = self
                .all
                .get_mut(&(Kind::Column, row.id("ATTRIBUTE").to_string()))
            {
                r.put("Связанный классификатор", id(row.id("QUALIFIER")));
                r.put("Отображаемое поле", id(row.id("QUALIFIER_ATTRIBUTE")));
            }
        }
        for row in db.rows("currency_properties").iter().filter(|r| r.live()) {
            if let Some(r) = self
                .all
                .get_mut(&(Kind::Column, row.id("ATTRIBUTE").to_string()))
            {
                r.put("Валюта", row.get("CODE"));
            }
        }
        for row in db.rows("variant_properties").iter().filter(|r| r.live()) {
            if let Some(r) = self
                .all
                .get_mut(&(Kind::Column, row.id("ATTRIBUTE").to_string()))
            {
                r.put(
                    format!("Вариант #{}", row.id("VARIANT_ID")),
                    row.get("VALUE"),
                );
                r.put(
                    format!("Порядок варианта #{}", row.id("VARIANT_ID")),
                    row.id("POSITION").saturating_add(1).to_string(),
                );
            }
        }
        for row in db
            .rows("element_list_properties")
            .iter()
            .filter(|r| r.live())
        {
            if let Some(r) = self.all.get_mut(&(Kind::Matrix, row.attr().to_string())) {
                r.put("Строки", id(row.id("QUALIFIER1")));
                r.put("Столбцы", id(row.id("QUALIFIER2")));
                for (n, label) in db.matrix_labels(row.attr()).into_iter().enumerate() {
                    r.put(format!("Вариант метки №{}", n + 1), label);
                }
            }
        }
        for row in db.rows("element_lists").iter().filter(|r| r.live()) {
            if let Some(r) = self.all.get_mut(&(Kind::Matrix, row.attr().to_string())) {
                let key = format!("#{} → #{}", row.id("ELEMENT1_ID"), row.id("ELEMENT2_ID"));
                let role = row.get("CONNECTION_TYPE");
                r.put(
                    key,
                    if role.is_empty() {
                        "Связь".to_owned()
                    } else if role == "Связь" || role.starts_with('«') {
                        format!("«{role}»")
                    } else {
                        role.to_owned()
                    },
                );
            }
        }
        let names = db
            .rows("attributes")
            .iter()
            .filter(|r| attrs.contains(&r.attr()))
            .map(|r| (r.attr(), r.get("ATTRIBUTE_NAME")))
            .collect::<Map<_, _>>();
        let mut owners = Map::new();
        for row in db.rows("elements") {
            if let Some(&(_, a)) = labels.get(&row.qualifier()) {
                owners.insert(row.element(), a);
            }
        }
        let variants = db
            .rows("variant_properties")
            .iter()
            .map(|r| ((r.id("ATTRIBUTE"), r.id("VARIANT_ID")), r.get("VALUE")))
            .collect::<Map<_, _>>();
        // A price cell can contain repeated instants. Ramus preserves their
        // relative order through POSITION, even if the XML is out of order.
        let mut prices = db.rows("prices").iter().collect::<Vec<_>>();
        prices.sort_by_key(|r| r.id("POSITION"));
        let mut occurrences = Map::new();
        for row in prices {
            let (i, a) = (row.element(), row.attr());
            let Some(name) = names.get(&a) else { continue };
            let Some(record) = self.objects.get(&i).and_then(|k| self.all.get_mut(k)) else {
                continue;
            };
            let stamp = crate::dates::comparable(row.get("START_DATE"));
            let date = if stamp.is_empty() {
                "без даты"
            } else {
                &stamp
            };
            let count = occurrences.entry((i, a, stamp.clone())).or_insert(0usize);
            *count += 1;
            let number = if *count > 1 {
                format!(" · запись {count}")
            } else {
                String::new()
            };
            record.put(
                format!("{name} · {date}{number} · #{a}"),
                crate::catalog::numeric::comparable(row.get("VALUE")),
            );
        }
        let table_id = db.attr("TableElementIdAttribute");
        for table in [
            "texts",
            "longs",
            "doubles",
            "dates",
            "currencies",
            "booleans",
            "variants",
            "attached_files",
            "other_elements",
        ] {
            for row in db.rows(table) {
                let (i, a) = (row.element(), row.attr());
                let Some(key) = self.objects.get(&i) else {
                    continue;
                };
                if table == "longs"
                    && a == table_id
                    && let Some(r) = self.all.get_mut(key)
                {
                    let parent = row.id("VALUE");
                    r.put("Строка таблицы в", id(parent));
                    if let Some(target) = self.objects.get(&parent).and_then(|k| self.all[k].target)
                    {
                        self.all.get_mut(key).unwrap().target = Some(target);
                    }
                }
                let Some(&name) = names.get(&a) else {
                    continue;
                };
                if owners.get(&i) == Some(&a) {
                    continue;
                }
                let Some(r) = self.all.get_mut(key) else {
                    continue;
                };
                let value = match table {
                    "other_elements" => id(row.id("OTHER_ELEMENT")),
                    "attached_files" => row.get("NAME").into(),
                    "dates" => crate::dates::comparable(row.get("VALUE")),
                    "doubles" | "currencies" => {
                        crate::catalog::numeric::comparable(row.get("VALUE"))
                    }
                    "booleans" => flag(row.flag("VALUE")).into(),
                    "variants" => variants
                        .get(&(a, row.id("VARIANT_ID")))
                        .copied()
                        .unwrap_or("")
                        .into(),
                    _ => row.get("VALUE").to_owned(),
                };
                r.put(format!("{name} · #{a}"), value);
            }
        }
    }
    fn values(&mut self, db: &Database) {
        use crate::formula::Target as F;
        for code in db.formula_targets() {
            let Some(rule) = db.formula(code) else {
                continue;
            };
            let a = code.attribute();
            let (address, base) = match code {
                F::Cell { element, .. } => {
                    (format!("cell/{element}/{a}"), self.objects.get(&element))
                }
                F::Column { qualifier, .. } => (
                    format!("column/{qualifier}/{a}"),
                    self.sources.get(&qualifier),
                ),
                F::Table {
                    qualifier, table, ..
                } => (
                    format!("table/{qualifier}/{table}/{a}"),
                    self.sources.get(&qualifier),
                ),
            };
            let name = db
                .attribute(a)
                .map_or("Формула", |r| r.get("ATTRIBUTE_NAME"));
            let source = base.and_then(|k| self.all.get(k));
            let mut r = Record::new(
                name,
                source.map_or("", |v| &v.title),
                source.and_then(|v| v.target),
            );
            r.put("Выражение", rule.source);
            r.put("Пересчитывать автоматически", flag(rule.automatic));
            self.all.insert((Kind::Formula, address), r);
        }
    }
    fn outputs(&mut self, db: &Database, icons: &Icons) {
        let mut previous = Map::new();
        if db.report_group() >= 0 {
            let mut defaults = Record::new("Значки отчётов", "Отчёты", None);
            icons.defaults(&mut defaults, db, db.report_group());
            if !defaults.fields.is_empty() {
                self.all
                    .insert((Kind::Report, "icons".to_owned()), defaults);
            }
        }
        let mut owners = Map::new();
        for report in db.reports() {
            let key = (Kind::Report, report.id.to_string());
            let mut r = Record::named(
                &report.name,
                "Отчёты",
                Some(Target::Report { report: report.id }),
            );
            r.put("Тип", report.kind);
            r.put("Родитель", id(report.parent));
            r.put(
                "После",
                id(previous.insert(report.parent, report.id).unwrap_or(-1)),
            );
            if let Some(i) = db.item_icon(report.id) {
                r.put("Значок", icons.label(i));
            }
            owners.insert(report.id, key.clone());
            self.all.insert(key, r);
        }
        for chart in db.charts() {
            let key = (Kind::Chart, chart.id.to_string());
            let mut r = Record::named(
                &chart.name,
                "Графики",
                Some(Target::Chart {
                    chart: chart.id,
                    set: chart.set,
                }),
            );
            if chart.set
                && let Ok(items) = db.placements(chart.id)
            {
                r.put(
                    "Расположение",
                    items
                        .iter()
                        .map(|p| format!("#{} · {}", p.chart, rect(p.rect)))
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            }
            owners.insert(chart.id, key.clone());
            self.all.insert(key, r);
        }
        for (name, data) in db.files() {
            if name.starts_with("user/") {
                continue;
            }
            let mut target = None;
            let mut context = "Файлы проекта";
            if let Some(path) = name.strip_prefix("elements/")
                && let Some((id, file)) = path.split_once('/')
                && let Ok(e) = id.parse::<Id>()
            {
                if let Some(key) = owners.get(&e)
                    && let Some(r) = self.all.get_mut(key)
                {
                    r.put(format!("Шаблон · {file}"), file_summary(data));
                    continue;
                }
                if let Some(r) = self.objects.get(&e).and_then(|k| self.all.get(k)) {
                    target = r.target;
                    context = &r.title;
                }
            }
            let mut r = Record::new(name, context, target);
            if let Some((id, a)) = crate::description::address(name)
                && db.kind(a) == "HTMLText"
                && db.element(id).is_some()
                && let Some(attr) = db.attribute(a)
            {
                r.title = format!("Описание · {}", attr.get("ATTRIBUTE_NAME"));
                if let Ok(d) = crate::description::decode(data)
                    .and_then(|s| crate::description::Description::parse(&s))
                {
                    r.put("Текст", d.into_text());
                }
            }
            r.put("Содержимое", file_summary(data));
            self.all.insert((Kind::File, name.to_string()), r);
        }
    }
}
