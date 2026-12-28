//! Project-wide stream register. Use a materialized copy for both the
//! preview and the removal guard. The open diagram can be newer than its RSF.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamUse {
    pub page: Id,
    pub object: Id,
    pub role: bool,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamRecord {
    pub id: Id,
    pub name: String,
    /// Names generated from the composition are hidden by default in Ramus.
    pub automatic: bool,
    pub members: Vec<(Id, String, String)>,
    pub uses: Vec<StreamUse>,
    /// None means safe to offer the user an explicit removal.
    pub protected: Option<&'static str>,
}

impl Project {
    pub fn stream_register(&self) -> Result<Vec<StreamRecord>> {
        let mut current = self.clone();
        current.materialize()?;
        Ok(current.list_streams())
    }

    fn list_streams(&self) -> Vec<StreamRecord> {
        let db = &self.db;
        let q = db.system("F_STREAMS");
        if q < 0 {
            return Vec::new();
        }
        let titles = db.stream_titles();
        let usage = CatalogUsage::new(self);
        let mut records = BTreeMap::new();
        for row in db
            .rows("elements")
            .iter()
            .filter(|r| r.live() && r.qualifier() == q)
        {
            let id = row.element();
            let raw = row.get("ELEMENT_NAME").trim();
            let automatic = raw.is_empty();
            let name = if automatic {
                titles.get(&id).cloned().unwrap_or_default()
            } else {
                raw.to_owned()
            };
            let protected = if !usage.get(id).unlinked() {
                Some("Есть связи с данными проекта")
            } else if usage.unread > 0 {
                Some("Не все формулы или источники удалось проверить")
            } else if id < 0 || records.contains_key(&id) || check_branch(row, "elements").is_err()
            {
                Some("Неоднозначная запись или история веток")
            } else {
                None
            };
            records.insert(
                id,
                StreamRecord {
                    id,
                    name,
                    automatic,
                    members: vec![],
                    uses: vec![],
                    protected,
                },
            );
        }
        let membership = db.attr("F_STREAM_ADDED");
        for r in db
            .rows("any_to_any_elements")
            .iter()
            .filter(|r| r.live() && r.attr() == membership)
        {
            if let Some(record) = records.get_mut(&r.element()) {
                let key = r.id("OTHER_ELEMENT");
                record.members.push((
                    key,
                    db.label(key).to_owned(),
                    stream_status(r.get("ELEMENT_STATUS")).to_owned(),
                ));
            }
        }
        for m in &self.models {
            let codes = m
                .tree()
                .into_iter()
                .map(|n| (n.id, n.code))
                .collect::<BTreeMap<_, _>>();
            for d in m.pages.values() {
                let code = codes.get(&d.id).map_or("", String::as_str);
                let mut add = |stream, object, role, name: &str| {
                    if let Some(record) = records.get_mut(&stream) {
                        record.uses.push(StreamUse {
                            page: d.id,
                            object,
                            role,
                            label: format!(
                                "{} · {code} · {} #{} · {name}",
                                m.name,
                                if role { "роль" } else { "стрелка" },
                                object
                            ),
                        });
                        record.protected = Some("Используется на диаграмме");
                    }
                };
                for a in &d.arrows {
                    add(a.stream, a.id, false, &a.name);
                }
                for b in d.blocks.iter().filter(|b| b.dfds_role()) {
                    add(b.link, b.id, true, m.role_title(b));
                }
            }
        }
        // Keep unknown extension rows and references intact. In particular
        // deleting the owner of a custom table would delete its data as well.
        let primary = db.qualifier(q).map_or(-1, |r| r.id("ATTRIBUTE_FOR_NAME"));
        let hierarchy = db.attr("HierarchicalAttribute");
        let link = db.attr("F_LINK");
        for (key, t) in &db.tables {
            for r in t.rows() {
                if let Some(record) = records
                    .get_mut(&r.element())
                    .filter(|v| v.protected.is_none())
                {
                    let allowed = match key.as_str() {
                        "elements" => r.qualifier() == q,
                        "texts" => r.attr() == primary,
                        "hierarchicals" => {
                            r.attr() == hierarchy
                                && r.id("ICON_ID") < 0
                                && r.id("PARENT_ELEMENT_ID") < 0
                        }
                        "any_to_any_elements" => r.attr() == membership,
                        _ => false,
                    };
                    if !allowed || check_branch(r, key).is_err() {
                        record.protected = Some("Есть дополнительные свойства или история веток");
                    }
                }
                for (field, raw) in r.fields() {
                    if field != "ELEMENT_ID"
                        && (field.contains("ELEMENT")
                            || field == "OUNER_ID"
                            || key == "longs" && field == "VALUE" && r.attr() == link)
                        && let Ok(id) = raw.parse::<Id>()
                        && let Some(v) = records.get_mut(&id).filter(|v| v.protected.is_none())
                    {
                        v.protected = Some("На поток ссылается другая запись");
                    }
                }
            }
        }
        for file in db
            .streams
            .keys()
            .map(String::as_str)
            .chain(db.rows("streams").iter().map(|r| r.get("STREAM_ID")))
        {
            if let Some(id) = file
                .trim_start_matches('/')
                .strip_prefix("elements/")
                .and_then(|s| s.split('/').next()?.parse::<Id>().ok())
                && let Some(v) = records.get_mut(&id)
            {
                v.protected = Some("Есть вложенные файлы");
            }
        }
        let mut rows = records.into_values().collect::<Vec<_>>();
        rows.sort_by_cached_key(|r| (r.name.to_lowercase().replace('ё', "е"), r.id));
        rows
    }

    /// Reject a stale, partially protected or invalid selection as a whole.
    /// Only stream objects and their own rows go away, never catalog entries.
    pub fn remove_unused_streams(&mut self, ids: &BTreeSet<Id>) -> Result<usize> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut next = self.clone();
        next.materialize()?;
        let mut missing = ids.clone();
        for row in next
            .list_streams()
            .into_iter()
            .filter(|r| ids.contains(&r.id))
        {
            if let Some(reason) = row.protected {
                bail!("Нельзя удалить поток #{} · {reason}", row.id);
            }
            missing.remove(&row.id);
        }
        ensure!(
            missing.is_empty(),
            "Список потоков изменился. Откройте его заново."
        );
        next.db.remove_elements(ids);
        *self = next;
        Ok(ids.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        End, Notation, Point, Side,
        catalog::{StreamMember, StreamSource},
    };
    fn base() -> (Project, Id, Id, Id) {
        let mut p = Project::new("Склад", Notation::Dfds);
        let root = p.models[0].root;
        let role = p
            .add_block(root, Point::new(240., 205.), "Получатель", 1003)
            .unwrap();
        let q = p.add_catalog("Роли").unwrap();
        let item = p.add_item(q, -1, "Эксперт").unwrap();
        p.apply_role_members(
            root,
            role,
            &[StreamMember {
                source: StreamSource::Record(item),
                status: "Дежурный".into(),
            }],
            true,
        )
        .unwrap();
        let id = p.page(root).unwrap().block(role).unwrap().link;
        let arrow = p
            .connect(
                root,
                End::Border(Side::Left, 0.5),
                End::Free(Point::new(105., 250.)),
                "Накладная",
            )
            .unwrap();
        let stream = p.page(root).unwrap().arrow(arrow).unwrap().stream;
        p.set_stream_items(stream, &[(item, "5|Проверено".to_owned())], false)
            .unwrap();
        (p, id, item, stream)
    }

    #[test]
    fn register_tracks_unsaved_names_links_and_roles_and_removes_only_unreferenced_rows() {
        let (mut p, role, item, stream) = base();
        let root = p.models[0].root;
        assert!(p.db.element(stream).is_none());
        let index = p.stream_register().unwrap();
        assert_eq!(index.len(), 2);
        let named = index.iter().find(|r| r.id == stream).unwrap();
        assert_eq!(named.name, "Накладная");
        assert!(!named.automatic);
        assert!(named.protected.is_some());
        assert_eq!(named.members[0].2, "Проверено");
        assert_eq!(named.uses.len(), 1);
        assert!(!named.uses[0].role);
        let unnamed = index.iter().find(|r| r.id == role).unwrap();
        assert!(unnamed.automatic);
        assert!(unnamed.uses[0].role);
        assert!(unnamed.name.contains("Дежурный"));
        assert!(unnamed.protected.is_some());
        assert!(p.db.element(stream).is_none());
        p.materialize().unwrap();
        p.rename_stream(stream, "Счёт");
        p.materialize().unwrap();
        p.page_mut(root).unwrap().arrows.clear();
        let list = p.stream_register().unwrap();
        let free = list.iter().find(|r| r.id == stream).unwrap();
        assert_eq!(free.name, "Счёт");
        assert!(free.protected.is_none(), "{free:?}");
        let before = p.rsf().unwrap();
        assert!(
            p.remove_unused_streams(&BTreeSet::from([stream, role]))
                .is_err()
        );
        assert!(
            p.remove_unused_streams(&BTreeSet::from([stream, item]))
                .is_err()
        );
        assert_eq!(p.rsf().unwrap(), before);
        assert_eq!(
            p.remove_unused_streams(&BTreeSet::from([stream])).unwrap(),
            1
        );
        let saved = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        assert!(saved.db.element(stream).is_none());
        assert_eq!(saved.db.label(item), "Эксперт");
        assert_eq!(saved.db.stream_items(role).len(), 1);
        assert_eq!(saved.stream_register().unwrap().len(), 1);
    }

    #[test]
    fn unused_stream_with_history_extra_values_or_reference_is_protected() {
        let (mut p, role, item, stream) = base();
        p.materialize().unwrap();
        p.page_mut(p.models[0].root).unwrap().arrows.clear();
        p.materialize().unwrap();
        for kind in 0..4 {
            let mut clone = p.clone();
            match kind {
                0 => clone
                    .db
                    .edit("elements")
                    .iter_mut()
                    .find(|r| r.element() == stream)
                    .unwrap()
                    .set("BRANCH_ID", 2),
                1 => clone
                    .db
                    .put_value("texts", stream, 28194, row! {"VALUE":"Нельзя терять"}),
                2 => {
                    clone
                        .db
                        .put_value("other_elements", item, 28195, row! {"OTHER_ELEMENT":stream})
                }
                _ => clone.db.put_value(
                    "any_to_any_elements",
                    role,
                    28196,
                    row! {"OTHER_ELEMENT":stream},
                ),
            }
            assert!(
                clone
                    .remove_unused_streams(&BTreeSet::from([stream]))
                    .is_err(),
                "case {kind}"
            );
            assert!(clone.db.element(stream).is_some());
        }
    }
}
