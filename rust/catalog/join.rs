//! Ramus MovingArea.joinArrows keeps the first selected sector. Preserve
//! the original stream records of removed sectors, including custom data.
use super::*;
use crate::{
    End,
    hierarchy::{Interfaces, Port},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinedMember {
    pub id: Id,
    pub name: String,
    /// Raw values. The physical key before '|' is not part of the label.
    pub statuses: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArrowJoin {
    pub members: Vec<JoinedMember>,
    pub title: String,
    pub separate: bool,
}

impl Database {
    fn check_removed_sectors(&self, removed: &BTreeSet<Id>) -> Result<()> {
        let q = self.system("F_SECTORS");
        let primary = self.qualifier(q).map_or(-1, |r| r.id("ATTRIBUTE_FOR_NAME"));
        let link = self.attr("F_LINK");
        let table = self.attr("TableElementIdAttribute");
        for (key, t) in &self.tables {
            for r in t.rows() {
                let id = r.element();
                if removed.contains(&id) {
                    check_branch(r, key)?;
                    let known = match key.as_str() {
                        "elements" => r.qualifier() == q,
                        "texts" => r.attr() == primary && r.get("VALUE").is_empty(),
                        "hierarchicals" => {
                            r.attr() == self.attr("HierarchicalAttribute")
                                && r.id("ICON_ID") < 0
                                && r.id("PARENT_ELEMENT_ID") < 0
                        }
                        "other_elements" => {
                            [self.attr("F_FUNCTION_SECTOR"), self.attr("F_SECTOR_STREAM")]
                                .contains(&r.attr())
                        }
                        "sector_properties" => r.attr() == self.attr("F_SECTOR_PROPERTIES"),
                        "sectors" => r.attr() == self.attr("F_SECTOR_ATTRIBUTE"),
                        "sector_borders" => [
                            self.attr("F_SECTOR_BORDER_START"),
                            self.attr("F_SECTOR_BORDER_END"),
                        ]
                        .contains(&r.attr()),
                        "sector_points" => r.attr() == self.attr("F_SECTOR_POINTS"),
                        _ => false,
                    };
                    ensure!(
                        known,
                        "У стрелки #{id} есть дополнительные свойства. Оставьте её основной."
                    );
                }
                for (field, raw) in r.fields() {
                    if field != "ELEMENT_ID"
                        && (field.contains("ELEMENT")
                            || field == "OUNER_ID"
                            || (key == "longs"
                                && field == "VALUE"
                                && [link, table].contains(&r.attr())))
                        && let Ok(id) = raw.parse::<Id>()
                    {
                        ensure!(
                            !removed.contains(&id),
                            "На стрелку #{id} есть ссылка в проекте. Оставьте её основной."
                        );
                    }
                }
            }
        }
        for file in self
            .streams
            .keys()
            .map(String::as_str)
            .chain(self.rows("streams").iter().map(|r| r.get("STREAM_ID")))
        {
            if let Some(id) = file
                .trim_start_matches('/')
                .strip_prefix("elements/")
                .and_then(|s| s.split('/').next()?.parse::<Id>().ok())
            {
                ensure!(
                    !removed.contains(&id),
                    "У стрелки #{id} есть вложения. Оставьте её основной."
                );
            }
        }
        Ok(())
    }
}

impl Project {
    pub fn preview_join(&self, sheet: Id, ids: &[Id]) -> Result<ArrowJoin> {
        let selected = ids.iter().copied().collect::<BTreeSet<_>>();
        ensure!(
            ids.len() >= 2 && ids.len() == selected.len() && ids.iter().all(|&id| id >= 0),
            "Выделите несколько разных стрелок на одном листе."
        );
        let page = self.page(sheet).context("Нет листа")?;
        let interfaces = Interfaces::new(self.model(sheet).context("Нет модели")?);
        let first = page.arrow(ids[0]).context("Нет основной стрелки")?;
        let mut members = Vec::<JoinedMember>::new();
        let mut indexes = BTreeMap::<Id, usize>::new();
        let mut titles = Vec::<&str>::new();
        for &id in ids {
            let arrow = page
                .arrow(id)
                .with_context(|| format!("Нет стрелки #{id} на выбранном листе."))?;
            for (end, point) in arrow.ends().into_iter().enumerate() {
                ensure!(
                    !matches!(point, End::Joint(..)),
                    "Стрелка #{id} входит в разветвление. Сначала отделите её от узла."
                );
                ensure!(
                    interfaces
                        .state(Port::new(sheet, id, end))
                        .paired()
                        .is_none(),
                    "Стрелка #{id} продолжается на другом листе. Сначала разорвите связь с этим листом."
                );
            }
            let title = arrow.name.trim();
            if !title.is_empty() && !titles.contains(&title) {
                titles.push(title);
            }
            if arrow.stream < 0 {
                continue;
            }
            for (item, raw) in self.db.stream_items(arrow.stream) {
                self.db.element(item).with_context(|| {
                    format!("В потоке стрелки #{id} отсутствует запись #{item}.")
                })?;
                let index = *indexes.entry(item).or_insert_with(|| {
                    members.push(JoinedMember {
                        id: item,
                        name: self.db.label(item).into(),
                        statuses: Vec::new(),
                    });
                    members.len() - 1
                });
                let choices = &mut members[index].statuses;
                let text = stream_status(&raw);
                if !text.trim().is_empty() && !choices.iter().any(|old| stream_status(old) == text)
                {
                    choices.push(raw);
                }
            }
        }
        self.db
            .check_removed_sectors(&ids[1..].iter().copied().collect())?;
        let separate = first.stream < 0
            || first.alternative
            || self.models.iter().flat_map(|m| m.pages.values()).any(|p| {
                p.arrows
                    .iter()
                    .any(|a| a.stream == first.stream && !selected.contains(&a.id))
                    || p.blocks.iter().any(|b| b.link == first.stream)
            });
        let title = if members.is_empty() {
            titles.join(";\n")
        } else {
            first.name.clone()
        };
        Ok(ArrowJoin {
            members,
            title,
            separate,
        })
    }

    /// Missing title means automatic naming. Ambiguous statuses always
    /// require an explicit choice of one of their original, keyed values.
    pub fn join_arrows(
        &mut self,
        sheet: Id,
        ids: &[Id],
        title: Option<&str>,
        statuses: &BTreeMap<Id, String>,
    ) -> Result<Id> {
        let plan = self.preview_join(sheet, ids)?;
        let name = title.map(str::trim).unwrap_or_default();
        ensure!(
            !name.is_empty() || title.is_none() && !plan.members.is_empty(),
            "Введите название потока или выберите имя по составу."
        );
        let mut items = Vec::new();
        for row in &plan.members {
            let raw = match row.statuses.as_slice() {
                [] => String::new(),
                [only] => only.clone(),
                choices => statuses
                    .get(&row.id)
                    .filter(|v| choices.contains(v))
                    .with_context(|| {
                        format!("Выберите статус записи «{}» · #{}.", row.name, row.id)
                    })?
                    .clone(),
            };
            items.push((row.id, raw));
        }
        let mut next = self.clone();
        next.materialize()?;
        let remove = ids[1..].iter().copied().collect::<BTreeSet<_>>();
        let page = next.page(sheet).context("Нет листа")?;
        let retain = page
            .arrows
            .iter()
            .filter(|a| remove.contains(&a.id) && a.stream >= 0)
            .map(|a| a.stream)
            .collect();
        let stream = if plan.separate {
            next.allocate()
        } else {
            page.arrow(ids[0]).context("Нет стрелки")?.stream
        };
        let page = next.page_mut(sheet).context("Нет листа")?;
        page.arrows.retain(|a| !remove.contains(&a.id));
        let survivor = page
            .arrows
            .iter_mut()
            .find(|a| a.id == ids[0])
            .context("Нет стрелки")?;
        survivor.stream = stream;
        survivor.alternative = false;
        if survivor.name != name {
            survivor.invalidate_caption();
            survivor.name = name.to_owned();
        }
        next.set_stream_items(stream, &items, title.is_none())?;
        next.materialize_keeping_streams(retain)?;
        *self = next;
        Ok(ids[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Notation, Point, Side};

    fn base() -> (Project, Id, [Id; 3], [Id; 3]) {
        let mut p = Project::new("Заказ", Notation::Dfd);
        let d = p.models[0].root;
        let q = p.add_catalog("Документы").unwrap();
        let data = ["Счёт", "Акт", "Счёт"].map(|s| p.add_item(q, -1, s).unwrap());
        let a = p
            .add_block(d, Point::new(220., 215.), "Отправить", 1)
            .unwrap();
        let b = p
            .add_block(d, Point::new(580., 215.), "Проверить", 1)
            .unwrap();
        let ids = [(0.25, "Заказ"), (0.5, "Оплата"), (0.75, "Поставка")].map(|(h, s)| {
            p.connect(
                d,
                End::Block(a, Side::Right, h),
                End::Block(b, Side::Left, h),
                s,
            )
            .unwrap()
        });
        p.page_mut(d).unwrap().arrows[0].color = 0x336699;
        p.materialize().unwrap();
        (p, d, ids, data)
    }
    fn stream(p: &Project, d: Id, a: Id) -> Id {
        p.page(d).unwrap().arrow(a).unwrap().stream
    }

    #[test]
    fn union_by_id_keeps_primary_route_order_distinct_namesakes_and_original_keyed_status() {
        let (mut p, d, ids, [x, y, z]) = base();
        let [a, b, c] = ids.map(|id| stream(&p, d, id));
        p.set_stream_items(a, &[(x, "".into()), (y, "13|Подписан".into())], false)
            .unwrap();
        p.set_stream_items(
            b,
            &[
                (z, "".into()),
                (x, "23|Готов".into()),
                (y, "23|Подписан".into()),
            ],
            false,
        )
        .unwrap();
        let page = p.page(d).unwrap();
        let before = page.arrows[0].clone();
        let preview = p.preview_join(d, &ids).unwrap();
        assert_eq!(preview.members.len(), 3);
        assert!(!preview.separate);
        assert_eq!(
            p.join_arrows(d, &ids, None, &BTreeMap::new()).unwrap(),
            ids[0]
        );
        for state in [&p, &Project::from_rsf(&p.rsf().unwrap()).unwrap()] {
            let arrows = &state.page(d).unwrap().arrows;
            assert_eq!(arrows.len(), 1);
            let one = &arrows[0];
            assert_eq!((one.id, one.stream, one.color), (ids[0], a, before.color));
            assert_eq!(one.ends(), before.ends());
            assert!(one.derived);
            assert_eq!(one.name, "Счёт (Готов);\nАкт (Подписан);\nСчёт");
            assert_eq!(
                state.db.stream_items(a),
                [
                    (x, "23|Готов".into()),
                    (y, "13|Подписан".into()),
                    (z, "".into())
                ]
            );
            assert_eq!(state.db.stream_items(b).len(), 3);
            assert_eq!(state.db.label(c), "Поставка");
            assert!(state.db.element(ids[1]).is_none() && state.db.element(ids[2]).is_none());
        }
    }

    #[test]
    fn conflicting_status_is_resolved_explicitly_and_never_partially_applied() {
        let (mut p, d, ids, [x, ..]) = base();
        for (i, s) in ["13|Принят", "23|Отклонён"].iter().enumerate() {
            p.set_stream_items(stream(&p, d, ids[i]), &[(x, s.to_string())], false)
                .unwrap();
        }
        let saved = p.rsf().unwrap();
        let primary = stream(&p, d, ids[0]);
        for invalid in [BTreeMap::new(), BTreeMap::from([(x, "13|Отклонён".into())])] {
            assert!(p.join_arrows(d, &ids, None, &invalid).is_err());
            assert_eq!(saved, p.rsf().unwrap());
        }
        p.join_arrows(d, &ids, Some("Сводка"), &[(x, "23|Отклонён".into())].into())
            .unwrap();
        assert_eq!(p.db.stream_items(primary), [(x, "23|Отклонён".into())]);
        assert_eq!(p.db.label(primary), "Сводка");
    }

    #[test]
    fn shared_stream_gets_its_own_copy_and_an_unnamed_sector_can_be_the_survivor() {
        let (mut p, d, [a, b, c], [x, ..]) = base();
        let shared = stream(&p, d, a);
        let other = stream(&p, d, b);
        let last = &mut p.page_mut(d).unwrap().arrows[2];
        last.stream = shared;
        last.name = "Заказ".into();
        p.set_stream_items(other, &[(x, "".into())], false).unwrap();
        assert!(p.preview_join(d, &[a, b]).unwrap().separate);
        p.join_arrows(d, &[a, b], Some("Итого"), &BTreeMap::new())
            .unwrap();
        let mut p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        assert_ne!(stream(&p, d, a), shared);
        assert_eq!(stream(&p, d, c), shared);
        assert_eq!(p.db.label(shared), "Заказ");
        assert_eq!(p.db.stream_items(shared), []);
        let arrow = &mut p.page_mut(d).unwrap().arrows[1];
        arrow.stream = -1;
        arrow.name.clear();
        p.join_arrows(d, &[c, a], None, &BTreeMap::new()).unwrap();
        let arrow = &p.page(d).unwrap().arrows[0];
        assert_eq!(arrow.id, c);
        assert!(arrow.stream >= 0 && arrow.derived);
        assert_eq!(arrow.name, "Счёт");
    }

    #[test]
    fn plain_text_and_metadata_are_preserved_and_live_connections_are_protected() {
        let (mut p, d, [a, b, c], _) = base();
        assert!(p.preview_join(d, &[a, a]).is_err());
        assert!(p.preview_join(d, &[b]).is_err());
        assert!(p.preview_join(d, &[b, 99999]).is_err());
        let mut blocked = p.clone();
        let k = blocked.new_joint();
        blocked.page_mut(d).unwrap().arrows[1].a = End::Joint(k, Point::new(320., 200.));
        assert!(blocked.preview_join(d, &[a, b]).is_err());
        let mut linked = p.clone();
        let parent = linked.page(d).unwrap().blocks[0].id;
        linked.decompose(d, parent, Notation::Dfd).unwrap();
        assert!(linked.preview_join(d, &[a, b]).is_err());
        let mut attached = p.clone();
        attached.db.push(
            "longs",
            row! {"ATTRIBUTE_ID":99999,"ELEMENT_ID":b,"VALUE":12},
        );
        assert!(attached.preview_join(d, &[c, b]).is_err());
        let name = p.preview_join(d, &[b, a]).unwrap().title;
        assert_eq!(name, "Оплата;\nЗаказ");
        assert!(p.join_arrows(d, &[b, a], None, &BTreeMap::new()).is_err());
        p.join_arrows(d, &[b, a], Some(&name), &BTreeMap::new())
            .unwrap();
        let p = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        assert_eq!(p.page(d).unwrap().arrow(b).unwrap().name, name);
        assert_eq!(p.page(d).unwrap().arrows.len(), 2);
    }
}
