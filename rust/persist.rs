//! Save only changed models into the source schema, retaining user-defined
//! attributes of existing blocks, sectors, streams and classifiers.
use crate::{Database, Id, Project, Row, model::*};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const MODERN_VISUAL_DATA: &str = "83808080";

pub(crate) fn normalize_points(pts: &mut Vec<Point>) {
    // An imported manual route can repeat a bend. Java identifies a
    // point by its pair of ordinate IDs, independently of POSITION.
    pts.dedup();
    if pts.len() == 1 {
        // An overlapped or temporary zero-length sector still has two ends.
        pts.push(pts[0]);
    }
}

pub(crate) fn point_type(points: &[Point], i: usize) -> Id {
    let n = points[if i + 1 == points.len() { i - 1 } else { i + 1 }];
    Id::from(n.x == points[i].x)
}

fn rgb(color: u32) -> i32 {
    (color | 0xff000000) as i32
}
fn iso(value: &str) -> String {
    if value.len() == 10 && value.as_bytes()[4] == b'-' {
        format!("{value}T00:00:00.000Z")
    } else {
        value.to_string()
    }
}

/// Names are classifier values. Editing them alone must not upgrade a
/// binary v1 diagram, allocate ordinates or introduce new system attributes.
/// Compare the full models after applying the patch to catch *any* other
/// modification, including future fields, and fall back to regular storage.
fn only_names<'a>(old: &Model, new: &'a Model) -> Option<Vec<(Id, &'a str)>> {
    if old.root != new.root || old.pages.len() != new.pages.len() {
        return None;
    }
    let mut changes = vec![];
    for (id, page) in &new.pages {
        let before = old.pages.get(id)?;
        if before.blocks.len() != page.blocks.len() {
            return None;
        }
        for (i, (a, b)) in before.blocks.iter().zip(&page.blocks).enumerate() {
            if a.id != b.id || a.rect != b.rect {
                return None;
            }
            if a.name != b.name {
                changes.push((*id, i, b));
            }
        }
    }
    if changes.is_empty() && old.display == new.display && old.name == new.name {
        return None;
    }
    let mut candidate = old.clone();
    // The title is already held by the qualifier after rename_model_entry.
    candidate.name.clone_from(&new.name);
    // Display data is already held in the source attribute tables.
    candidate.display.clone_from(&new.display);
    for &(id, i, b) in &changes {
        candidate.pages.get_mut(&id)?.blocks[i]
            .name
            .clone_from(&b.name);
    }
    (&candidate == new).then(|| {
        changes
            .into_iter()
            .map(|(_, _, b)| (b.id, b.name.as_str()))
            .collect()
    })
}

impl Project {
    pub fn to_database(&self) -> Result<Database> {
        self.database_keeping_streams(BTreeSet::new())
    }

    pub(crate) fn database_keeping_streams(
        &self,
        mut still_used: BTreeSet<Id>,
    ) -> Result<Database> {
        let mut db = self.db.clone();
        let mut next_id = self.next_id;
        let changed: Vec<_> = self
            .models
            .iter()
            .filter(|m| !self.original.iter().any(|o| o == *m))
            .collect();
        if self.original.len() == self.models.len() {
            let patches = changed
                .iter()
                .map(|model| {
                    let old = self.original.iter().find(|old| old.root == model.root)?;
                    if old.name != model.name
                        && db.qualifier(model.qualifier)?.get("QUALIFIER_NAME") != model.name
                    {
                        // A direct field edit still needs the ordinary write path.
                        return None;
                    }
                    only_names(old, model)
                })
                .collect::<Option<Vec<_>>>();
            if let Some(patches) = patches {
                for (id, name) in patches.into_iter().flatten() {
                    ensure!(db.element(id).is_some(), "Нет блока {id}");
                    db.rename_element(id, name);
                }
                db.fill_model_tree(&self.models, &mut next_id)?;
                return Ok(db);
            }
        }
        db.expand_schema()?;
        db.fill_model_tree(&self.models, &mut next_id)?;
        let mut retired = BTreeSet::new();
        let mut sheets = BTreeSet::new();
        let mut seen = BTreeSet::new();
        let mut highest_cross = self.next_cross;
        for m in &self.models {
            ensure!(seen.insert(m.root), "Совпадают номера моделей");
            m.ensure_consistent()?;
            for d in m.pages.values() {
                sheets.insert(d.id);
                for b in &d.blocks {
                    ensure!(seen.insert(b.id), "Повтор блока {}", b.id);
                    if b.link >= 0 {
                        still_used.insert(b.link);
                    }
                }
                for a in &d.arrows {
                    ensure!(seen.insert(a.id), "Повтор стрелки {}", a.id);
                    if a.stream >= 0 {
                        still_used.insert(a.stream);
                    }
                    for id in a
                        .cross
                        .into_iter()
                        .chain(a.ends().into_iter().filter_map(|e| {
                            if let End::Joint(id, _) = e {
                                Some(id)
                            } else {
                                None
                            }
                        }))
                    {
                        highest_cross = highest_cross
                            .max(id.checked_add(1).context("Слишком большой номер узла")?);
                    }
                }
            }
        }
        let max_ord = db
            .rows("sector_points")
            .iter()
            .map(|r| r.id("X_ORDINATE_ID").max(r.id("Y_ORDINATE_ID")))
            .max()
            .unwrap_or(0);
        for (key, next) in [
            ("crosspoint_sequence", highest_cross),
            (
                "ordinates__sequence",
                max_ord
                    .checked_add(1)
                    .context("Слишком большой номер ординаты")?,
            ),
        ] {
            if db
                .sequences
                .get(key)
                .and_then(|v| v.parse::<Id>().ok())
                .unwrap_or(0)
                < next
            {
                db.sequences.insert(key.into(), next.to_string());
            }
        }
        let mut removed_sheets = BTreeSet::new();
        for old in self.original.iter() {
            if !seen.contains(&old.root) {
                retired.insert(old.root);
                let node = db.qualifier_node("F_MODEL_TREE", old.qualifier);
                if let Some(node) = node {
                    retired.insert(node);
                }
                for key in ["qualifiers_attributes", "qualifiers"] {
                    db.edit(key).retain(|q| q.qualifier() != old.qualifier);
                }
            }
            for d in old.pages.values() {
                if seen.contains(&d.id) && !sheets.contains(&d.id) {
                    removed_sheets.insert(d.id);
                }
                retired.extend(
                    d.blocks
                        .iter()
                        .map(|b| b.id)
                        .filter(|id| !seen.contains(id)),
                );
                for e in &d.arrows {
                    if !seen.contains(&e.id) {
                        retired.insert(e.id);
                    }
                    if e.stream >= 0
                        && !still_used.contains(&e.stream)
                        && !seen.contains(&e.id)
                        && !db
                            .rows("any_to_any_elements")
                            .iter()
                            .any(|r| r.element() == e.stream)
                    {
                        retired.insert(e.stream);
                    }
                }
            }
        }
        db.remove_elements(&retired);
        db.remove_retired_sheets(&removed_sheets);
        for m in changed {
            let previous = self.original.iter().find(|old| old.root == m.root);
            db.store_model(m, previous, &self.opened_at)?;
        }
        Ok(db)
    }

    pub fn rsf(&self) -> Result<Vec<u8>> {
        self.to_database()?.encode()
    }
    pub fn from_rsf(bytes: &[u8]) -> Result<Self> {
        Self::from_database(Database::decode(bytes)?)
    }
}

impl Database {
    pub(crate) fn qualifier_node(&self, tree: &str, q: Id) -> Option<Id> {
        let group = self.system(tree);
        let id = self.attr("QualifierId");
        self.rows("longs")
            .iter()
            .find(|r| {
                r.attr() == id
                    && r.id("VALUE") == q
                    && self
                        .element(r.element())
                        .is_some_and(|e| e.qualifier() == group)
            })
            .map(Row::element)
    }

    pub(crate) fn rename_element(&mut self, id: Id, name: &str) {
        let Some(row) = self.edit("elements").iter_mut().find(|e| e.element() == id) else {
            return;
        };
        row.set("ELEMENT_NAME", name);
        let q = row.qualifier();
        if let Some(a) = self
            .qualifier(q)
            .map(|r| r.id("ATTRIBUTE_FOR_NAME"))
            .filter(|a| *a >= 0)
        {
            self.put_primary_name(id, a, name);
        }
    }

    fn store_model(&mut self, m: &Model, previous: Option<&Model>, opened_at: &str) -> Result<()> {
        self.attach_function_attrs(m.qualifier);
        let node = self.qualifier_node("F_MODEL_TREE", m.qualifier);
        let q = self
            .edit("qualifiers")
            .iter_mut()
            .find(|r| r.qualifier() == m.qualifier)
            .context("Отсутствует классификатор модели")?;
        q.set("QUALIFIER_NAME", &m.name);
        if let Some(id) = node {
            self.rename_element(id, &m.name);
        }
        // Legacy models can have no model_preferences record. In this case
        // Java supplies defaults. An explicit row with NULL dates prevents
        // ArrowPainter from printing any sheet, including unmodified ones.
        let changed = previous.is_none_or(|old| {
            old.project != m.project
                || old.author != m.author
                || old.description != m.description
                || old.used_at != m.used_at
                || old.created != m.created
                || old.updated != m.updated
                || old.letter != m.letter
                || old.term_attribute != m.term_attribute
                || old.default_size != m.default_size
        });
        // Ramus returns null for ProjectOptions without model_preferences,
        // even if the readers table has rows. Create the record with valid
        // dates when adding the first project reader to a legacy model.
        let needs_preferences = m.pages.get(&m.root).is_some_and(|page| {
            !page.readers.is_empty()
                && previous
                    .and_then(|m| m.pages.get(&m.root))
                    .is_some_and(|old| old.readers != page.readers)
                && self
                    .value(
                        "model_preferences",
                        m.root,
                        self.attr("F_PROJECT_PREFERENCES"),
                    )
                    .is_none()
        });
        if changed || needs_preferences {
            let created = if m.created.trim().is_empty() {
                opened_at
            } else {
                &m.created
            };
            let updated = if m.updated.trim().is_empty() {
                created
            } else {
                &m.updated
            };
            let attr = self.attr("F_PROJECT_PREFERENCES");
            let term = m.term_attribute;
            self.put_value(
                "model_preferences",
                m.root,
                attr,
                row! {
                    "PROJECT_NAME":&m.project,"PROJECT_AUTOR":&m.author,"DEFINITION":&m.description,
                    "USED_AT":&m.used_at,"CREATE_DATE":iso(created),"CHANGE_DATE":iso(updated),
                    "MODEL_LETTER":&m.letter,"TERM_ATTRIBUTE":term,"DIAGRAM_SIZE":&m.default_size
                },
            );
        }
        for (&page_id, d) in &m.pages {
            let original = previous.and_then(|m| m.pages.get(&page_id));
            // A page setting equal to the model default is inherited in
            // Ramus. Record an explicit override when a different default
            // would change the size of an otherwise untouched sheet.
            let before = original
                .zip(previous)
                .map(|(page, model)| page.size != model.default_size);
            let custom = d.size != m.default_size;
            if original.is_none_or(|old| old.size != d.size) || before != Some(custom) {
                if custom {
                    self.set_simple("texts", page_id, "F_PAGE_SIZE", d.size.clone());
                } else {
                    let attr = self.attr("F_PAGE_SIZE");
                    self.edit("texts")
                        .retain(|r| r.element() != page_id || r.attr() != attr);
                }
            }
            if original != Some(d) {
                self.store_page(m, d, original)?;
            }
        }
        Ok(())
    }

    // When a former decomposition becomes a leaf, its block still exists.
    // Leaving even the status/visual record would make Ramus and Tamus
    // recreate a blank sheet on the next open. Keep all other block fields.
    fn remove_retired_sheets(&mut self, ids: &BTreeSet<Id>) {
        if ids.is_empty() {
            return;
        }
        let text = [self.attr("F_PAGE_SIZE"), self.attr("F_AUTHOR")];
        let dates = [
            self.attr("F_CREATE_DATE"),
            self.attr("F_REV_DATE"),
            self.attr("F_SYSTEM_REV_DATE"),
        ];
        for key in [
            "visual_datas",
            "decomposition_types",
            "text_labels",
            "readers",
            "statuses",
            "texts",
            "dates",
        ] {
            let removed = |r: &Row| {
                ids.contains(&r.element())
                    && match key {
                        "texts" => r.attr() >= 0 && text.contains(&r.attr()),
                        "dates" => r.attr() >= 0 && dates.contains(&r.attr()),
                        _ => true,
                    }
            };
            if self.rows(key).iter().any(removed) {
                self.edit(key).retain(|row| !removed(row));
            }
        }
    }

    fn store_page(&mut self, m: &Model, page: &Page, original: Option<&Page>) -> Result<()> {
        let id = page.id;
        // A title-block edit has no effect on a v1 page's packed routes.
        // Leave that stream and all manual/automatic captions untouched.
        let same_routes = original.is_some_and(|p| {
            p.area() == page.area()
                && p.notes == page.notes
                && p.arrows == page.arrows
                && p.blocks
                    .iter()
                    .map(|b| (b.id, b.rect))
                    .eq(page.blocks.iter().map(|b| (b.id, b.rect)))
        });
        let frame_only = same_routes && original.is_some_and(|p| p.blocks == page.blocks);
        if !frame_only
            || original
                .is_some_and(|p| p.status != page.status || p.other_status != page.other_status)
        {
            self.put_value(
                "statuses",
                id,
                self.attr("F_STATUS"),
                row! {"TYPE":page.status,"OTHER_NAME":&page.other_status},
            );
        }
        if !frame_only || original.is_some_and(|p| p.notation != page.notation) {
            self.put_value(
                "decomposition_types",
                id,
                self.attr("F_DECOMPOSITION_TYPE"),
                row! {"TYPE":page.notation as i32},
            );
        }
        for (table, name, v, previous) in [
            (
                "texts",
                "F_AUTHOR",
                &page.author,
                original.map(|p| &p.author),
            ),
            (
                "dates",
                "F_CREATE_DATE",
                &page.created,
                original.map(|p| &p.created),
            ),
            (
                "dates",
                "F_REV_DATE",
                &page.revised,
                original.map(|p| &p.revised),
            ),
            (
                "dates",
                "F_SYSTEM_REV_DATE",
                &page.system_revised,
                original.map(|p| &p.system_revised),
            ),
        ] {
            if previous == Some(v) && (frame_only || table == "dates") {
                continue;
            }
            if v.is_empty() {
                let attr = self.attr(name);
                self.edit(table)
                    .retain(|r| r.element() != id || r.attr() != attr);
            } else {
                self.set_simple(
                    table,
                    id,
                    name,
                    if table == "dates" { iso(v) } else { v.clone() },
                );
            }
        }
        if original.is_none_or(|p| p.readers != page.readers) {
            self.edit("readers").retain(|r| r.element() != id);
            let mut days = BTreeMap::new();
            for reader in &page.readers {
                let n = days.entry(&reader.date).or_insert(0);
                let date = chrono::NaiveDate::parse_from_str(&reader.date, "%Y-%m-%d")
                    .context("Некорректная дата читателя")?;
                let time = date
                    .and_hms_milli_opt(
                        *n / 3_600_000,
                        (*n / 60_000) % 60,
                        (*n / 1_000) % 60,
                        *n % 1_000,
                    )
                    .context("Слишком много читателей в один день")?;
                self.push(
                    "readers",
                    row! {"ATTRIBUTE_ID":self.attr("F_PROJECT_PREFERENCES"),"ELEMENT_ID":id,
                    "READER":&reader.name,"DATE":time.format("%Y-%m-%dT%H:%M:%S%.3fZ")},
                );
                *n += 1;
            }
        }
        if frame_only {
            return Ok(());
        }
        if !same_routes {
            self.put_value(
                "visual_datas",
                id,
                self.attr("F_VISUAL_DATA"),
                row! {"DATA":MODERN_VISUAL_DATA},
            );
            self.edit("text_labels").retain(|r| r.element() != id);
            for (i, n) in page.notes.iter().enumerate() {
                self.push("text_labels",row!{"ATTRIBUTE_ID":self.attr("F_TEXT_LABELS"),"ELEMENT_ID":id,"POSITION":i,
                "TEXT":&n.text,"X":n.rect.x,"Y":n.rect.y,"WIDTH":n.rect.w,"HEIGHT":n.rect.h,
                "COLOR":rgb(n.color),"FONT_SIZE":n.font.size,"FONT_NAME":&n.font.name,"FONT_STYLE":n.font.style});
            }
        }
        let parent = if id == m.root { -1 } else { id };
        let mut prev = -1;
        let title = self.dfds_title(m.qualifier);
        for block in &page.blocks {
            let b = block.id;
            self.put_element(b, m.qualifier, &block.name, parent, prev);
            if let Some(attr) = title {
                self.put_long_name(b, attr, &block.long_name);
            } else {
                ensure!(
                    block.long_name.is_empty(),
                    "Включите составные названия DFDS для модели «{}»",
                    m.name
                );
            }
            prev = b;
            self.put_value(
                "rectangles",
                b,
                self.attr("F_BOUNDS"),
                row! {"X":block.rect.x,"Y":block.rect.y,
                "WIDTH":block.rect.w,"HEIGHT":block.rect.h},
            );
            self.put_value(
                "function_types",
                b,
                self.attr("F_TYPE"),
                row! {"TYPE":block.kind},
            );
            for (name, value) in [("F_FOREGROUND", block.ink), ("F_BACKGROUND", block.fill)] {
                self.put_value("colors", b, self.attr(name), row! {"COLOR":rgb(value)});
            }
            self.put_value(
                "fonts",
                b,
                self.attr("F_FONT"),
                row! {"SIZE":block.font.size,"NAME":&block.font.name,"STYLE":block.font.style},
            );
            if block.owner >= 0 {
                self.put_value(
                    "function_ouners",
                    b,
                    self.attr("F_OUNER_ID"),
                    row! {"OUNER_ID":block.owner},
                );
            } else {
                self.edit("function_ouners").retain(|r| r.element() != b);
            }
            if block.link >= 0 {
                self.set_simple("longs", b, "F_LINK", block.link);
            } else {
                let link = self.attr("F_LINK");
                self.edit("longs")
                    .retain(|r| r.element() != b || r.attr() != link);
            }
        }
        if same_routes {
            return Ok(());
        }
        // A v1 page had no point table and must be promoted as a whole.
        let mut coords = BTreeMap::new();
        for (e, geometry) in page.arrows.iter().zip(page.arrow_geometry()) {
            self.store_arrow(page, e, geometry, &mut coords)?;
        }
        Ok(())
    }

    fn store_arrow(
        &mut self,
        page: &Page,
        e: &Arrow,
        geometry: crate::layout::ArrowGeometry,
        coords: &mut BTreeMap<(Id, usize), Id>,
    ) -> Result<()> {
        let id = e.id;
        if self.element(id).is_none() {
            self.put_element(id, self.system("F_SECTORS"), "", -1, -1);
        }
        self.put_value(
            "other_elements",
            id,
            self.attr("F_FUNCTION_SECTOR"),
            row! {"OTHER_ELEMENT":page.id},
        );
        if e.stream >= 0 {
            let raw_name = if e.derived { "" } else { &e.name };
            if self.element(e.stream).is_none() {
                self.put_element(e.stream, self.system("F_STREAMS"), raw_name, -1, -1);
            } else if !e.alternative {
                self.rename_element(e.stream, raw_name);
            }
            self.put_value(
                "other_elements",
                id,
                self.attr("F_SECTOR_STREAM"),
                row! {"OTHER_ELEMENT":e.stream},
            );
        }
        let show = i32::from(!e.name.is_empty() && !e.hidden);
        let mut style = row! {
            "ALTERNATIVE_TEXT":if e.alternative||e.stream<0{&e.name}else{""},
            "COLOR":rgb(e.color),"CREATE_STATE":-1,"CREATE_POS":0,
            "FONT_NAME":&e.font.name,"FONT_SIZE":e.font.size,"FONT_STYLE":e.font.style,
            "SHOW_TEXT":show,"STROKE_DASH":&e.dash,"STROKE_WIDTH":e.width
        };
        let attr = self.attr("F_SECTOR_ATTRIBUTE");
        if self
            .value("sectors", id, attr)
            .is_none_or(|r| r.get("STROKE_KIND").is_empty())
        {
            style.set("TEXT_ALIGMENT", 0);
        }
        e.stroke.save(&mut style);
        self.put_value("sectors", id, attr, style);
        let mut pts = geometry.points;
        ensure!(pts.len() >= 2, "Не задан путь стрелки {id}");
        normalize_points(&mut pts);
        let l = geometry.label;
        self.put_value("sector_properties",id,self.attr("F_SECTOR_PROPERTIES"),row!{
            "SHOW_TEXT":show,"SHOW_TILDA":i32::from(geometry.leader.is_some()),"TILDA_POS":geometry.leader.unwrap_or(e.leader_at),"TRANSPARENT":i32::from(e.transparent),
            "TEXT_X":l.x,"TEXT_Y":l.y,"TEXT_WIDTH":l.w,"TEXT_HIEGHT":l.h
        });
        let mut ends = [-1; 2];
        for (i, anchor) in e.ends().into_iter().enumerate() {
            let (block, side, border) = match anchor {
                End::Block(id, s, _) => (id, s as Id, -1),
                End::Border(s, _) => (-1, -1, s as Id),
                _ => (-1, -1, -1),
            };
            let cross = match anchor {
                End::Joint(j, _) => j,
                _ if e.cross[i] >= 0 => e.cross[i],
                _ => self.sequence("crosspoint_sequence")?,
            };
            if matches!(anchor, End::Joint(..)) {
                ends[i] = cross;
            }
            let key = ["F_SECTOR_BORDER_START", "F_SECTOR_BORDER_END"][i];
            self.put_value(
                "sector_borders",
                id,
                self.attr(key),
                row! {"FUNCTION":block,"FUNCTION_TYPE":side,"BORDER_TYPE":border,
                "CROSSPOINT":cross,"TUNNEL_SOFT":e.tunnel[i]},
            );
        }
        self.edit("sector_points").retain(|r| r.element() != id);
        let mut xy = [-1; 2];
        let mut written = BTreeSet::new();
        for (i, p) in pts.iter().enumerate() {
            for (axis, value) in xy.iter_mut().enumerate() {
                let ordinate = |p: Point| if axis == 0 { p.x } else { p.y };
                if i == 0 || ordinate(pts[i - 1]) != ordinate(*p) {
                    *value = self.sequence("ordinates__sequence")?;
                }
                let joint = if i == 0 {
                    ends[0]
                } else if i + 1 == pts.len() {
                    ends[1]
                } else {
                    -1
                };
                if joint >= 0 {
                    *value = *coords.entry((joint, axis)).or_insert(*value);
                }
            }
            if !written.insert(xy) {
                // Both ends can coincide, including a return to the same
                // junction. Keep their geometry and give the last row its own key.
                xy[1] = self.sequence("ordinates__sequence")?;
                ensure!(written.insert(xy), "Повтор точки стрелки {id}");
            }
            self.push("sector_points",row!{"ATTRIBUTE_ID":self.attr("F_SECTOR_POINTS"),"ELEMENT_ID":id,
                "POINT_TYPE":point_type(&pts, i),"POSITION":i,"X_ORDINATE_ID":xy[0],"X_POSITION":p.x,
                "Y_ORDINATE_ID":xy[1],"Y_POSITION":p.y});
        }
        Ok(())
    }
}
