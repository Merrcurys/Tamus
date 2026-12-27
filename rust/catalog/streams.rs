//! The Ramus stream relation points at an element ID. A classifier is
//! represented by its tree entry, not by all of the records in that group.
use super::*;

const TREE: &str = "QualifiersQualifier";
const LINKS: &str = "any_to_any_elements";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamSource {
    Record(Id),
    Catalog(Id),
    New {
        catalog: Id,
        parent: Id,
        name: String,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamMember {
    pub source: StreamSource,
    /// Only the part visible in the editor. Ramus may put a sector key
    /// before the first vertical bar in the physical record.
    pub status: String,
}
pub fn stream_status(raw: &str) -> &str {
    raw.split_once('|').map_or(raw, |(_, title)| title)
}
fn stored_status(raw: &str, text: &str, sector: Id) -> String {
    if stream_status(raw) == text {
        return raw.to_owned();
    }
    if text.trim().is_empty() {
        return String::new();
    }
    if let Some((key, _)) = raw.split_once('|') {
        return format!("{key}|{text}");
    }
    // SectorRowsEditor.getRows stores the numeric sector ID with a trailing 3.
    format!("{sector}3|{text}")
}
impl Database {
    pub fn stream_catalog(&self, node: Id) -> Option<Id> {
        let row = self.element(node)?;
        if row.qualifier() != self.system(TREE) {
            return None;
        }
        let q = self
            .value("longs", node, self.attr("QualifierId"))?
            .id("VALUE");
        self.qualifier(q)
            .filter(|r| !r.flag("QUALIFIER_SYSTEM"))
            .map(Row::qualifier)
    }
    pub fn stream_members(&self, stream: Id) -> Vec<StreamMember> {
        self.stream_items(stream)
            .into_iter()
            .map(|(id, raw)| StreamMember {
                source: self
                    .stream_catalog(id)
                    .map_or(StreamSource::Record(id), StreamSource::Catalog),
                status: stream_status(&raw).to_owned(),
            })
            .collect()
    }
    pub(super) fn write_stream_items(&mut self, stream: Id, items: &[(Id, String)]) -> Result<()> {
        let attr = self.attr("F_STREAM_ADDED");
        ensure!(attr >= 0, "Атрибут потока отсутствует");
        let matches = |r: &Row| r.element() == stream && r.attr() == attr;
        let mut old = BTreeMap::new();
        for r in self.rows(LINKS).iter().filter(|r| matches(r)) {
            check_branch(r, LINKS)?;
            ensure!(
                old.insert(r.id("OTHER_ELEMENT"), r.clone()).is_none(),
                "Ссылка в потоке повторяется. Проверьте проект в исходном редакторе."
            );
        }
        let mut seen = BTreeSet::new();
        let mut next = Vec::with_capacity(items.len());
        for (id, status) in items {
            self.element(*id)
                .with_context(|| format!("Нет записи #{id}"))?;
            ensure!(seen.insert(*id), "Запись #{id} уже добавлена в поток");
            let mut r = old.remove(id).unwrap_or_else(
                || row! {"ELEMENT_ID":stream,"ATTRIBUTE_ID":attr,"OTHER_ELEMENT":id},
            );
            if r.get("ELEMENT_STATUS") != status {
                if status.is_empty() {
                    r.clear("ELEMENT_STATUS");
                } else {
                    r.set("ELEMENT_STATUS", status);
                }
            }
            next.push(r);
        }
        if self
            .rows(LINKS)
            .iter()
            .filter(|r| matches(r))
            .eq(next.iter())
        {
            return Ok(());
        }
        let rows = self.edit(LINKS);
        let at = rows.iter().position(matches).unwrap_or(rows.len());
        rows.retain(|r| !matches(r));
        rows.splice(at..at, next);
        Ok(())
    }
}
impl Project {
    pub(crate) fn stream_catalog_node(&mut self, q: Id) -> Result<Id> {
        let name = self
            .catalogs()
            .into_iter()
            .find(|r| r.qualifier() == q)
            .context("Нет связанного классификатора")?
            .get("QUALIFIER_NAME")
            .to_owned();
        if let Some(node) = self.db.qualifier_node(TREE, q) {
            return Ok(node);
        }
        if self.db.system(TREE) < 0 || self.db.attr("QualifierId") < 0 {
            self.db.expand_schema()?;
        }
        ensure!(
            self.db.system(TREE) >= 0 && self.db.attr("QualifierId") >= 0,
            "Нет дерева классификаторов"
        );
        Ok(self.tree_entry(TREE, q, &name, -1))
    }

    /// The new records, links and automatic captions are a single change.
    /// No IDs are reserved in the original project if any later entry fails.
    pub fn apply_stream_members(
        &mut self,
        stream: Id,
        sector: Id,
        members: &[StreamMember],
        automatic: bool,
    ) -> Result<()> {
        ensure!(
            sector >= 0
                && self
                    .models
                    .iter()
                    .flat_map(|m| m.pages.values())
                    .any(|d| d.arrow(sector).is_some_and(|a| a.stream == stream)),
            "Стрелка больше не относится к выбранному потоку"
        );
        let mut next = self.clone();
        let rows = next.resolve_members(stream, sector, members)?;
        next.set_stream_items(stream, &rows, automatic)?;
        *self = next;
        Ok(())
    }

    /// The role's process assignment and its stream are independent. Delay
    /// allocating the stream until the user actually accepts a composition.
    pub fn apply_role_members(
        &mut self,
        page: Id,
        role: Id,
        members: &[StreamMember],
        automatic: bool,
    ) -> Result<()> {
        let linked = self
            .page(page)
            .and_then(|d| d.block(role))
            .filter(|b| b.dfds_role())
            .context("Выберите роль DFDS")?
            .link;
        let mut next = self.clone();
        let q = next.db.system("F_STREAMS");
        ensure!(q >= 0, "В проекте нет таблицы потоков");
        let stream = if linked < 0 {
            if members.is_empty() {
                return Ok(());
            }
            let stream = next.allocate();
            next.db.put_element(stream, q, "", -1, -1);
            next.page_mut(page)
                .unwrap()
                .blocks
                .iter_mut()
                .find(|b| b.id == role)
                .unwrap()
                .link = stream;
            stream
        } else {
            ensure!(
                next.db
                    .element(linked)
                    .is_some_and(|r| r.live() && r.qualifier() == q),
                "Ссылка роли ведёт не к потоку. Сначала проверьте связь в свойствах."
            );
            linked
        };
        let rows = next.resolve_members(stream, role, members)?;
        if next
            .models
            .iter()
            .flat_map(|m| m.pages.values())
            .any(|d| d.arrows.iter().any(|a| a.stream == stream))
        {
            next.set_stream_items(stream, &rows, automatic)?;
        } else {
            next.db.write_stream_items(stream, &rows)?;
        }
        if automatic && !next.db.label(stream).is_empty() {
            next.db.rename_element(stream, "");
        }
        next.refresh_display();
        *self = next;
        Ok(())
    }

    fn resolve_members(
        &mut self,
        stream: Id,
        sector: Id,
        members: &[StreamMember],
    ) -> Result<Vec<(Id, String)>> {
        let original = self
            .db
            .stream_items(stream)
            .into_iter()
            .collect::<BTreeMap<_, _>>();
        let mut rows = Vec::with_capacity(members.len());
        for member in members {
            let id = match &member.source {
                StreamSource::Record(id) => *id,
                StreamSource::Catalog(q) => self.stream_catalog_node(*q)?,
                StreamSource::New {
                    catalog,
                    parent,
                    name,
                } => self.add_item(*catalog, *parent, name.trim())?,
            };
            let old = original.get(&id).map_or("", String::as_str);
            rows.push((id, stored_status(old, &member.status, sector)));
        }
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editing_status_preserves_extensions_and_will_not_rewrite_branch_history() {
        let mut p = Project::demo();
        let a = &p.page(p.models[0].root).unwrap().arrows[0];
        let (s, id) = (a.stream, a.id);
        let q = p.add_catalog("Реестр").unwrap();
        let r = p.add_item(q, -1, "Разрешение").unwrap();
        p.set_stream_items(s, &[(r, "5413|Проект".to_owned())], true)
            .unwrap();
        let row = |db: &Database| {
            db.rows(LINKS)
                .iter()
                .position(|v| v.element() == s)
                .unwrap()
        };
        let index = row(&p.db);
        p.db.edit(LINKS)[index].set("EXT_NOTE", "сохранить");
        let mut members = p.db.stream_members(s);
        members[0].status = "Подписано".to_string();
        p.apply_stream_members(s, id, &members, true).unwrap();
        assert_eq!(p.db.rows(LINKS)[index].get("EXT_NOTE"), "сохранить");
        assert_eq!(p.db.stream_items(s)[0].1, "5413|Подписано");
        for key in [
            "BRANCH_ID",
            "CREATED_BRANCH_ID",
            "VALUE_BRANCH_ID",
            "REMOVED_BRANCH_ID",
        ] {
            let mut clone = p.clone();
            clone.db.edit(LINKS)[index].set(key, 16);
            let before = clone.db.rows(LINKS).to_vec();
            assert!(clone.apply_stream_members(s, id, &[], true).is_err());
            assert_eq!(clone.db.rows(LINKS), before);
            if key == "REMOVED_BRANCH_ID" {
                assert!(clone.db.stream_members(s).is_empty());
                assert!(!clone.db.stream_titles().contains_key(&s));
            }
        }
    }
}
