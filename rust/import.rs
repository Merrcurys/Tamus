//! Build the diagram view over the relational file. System attribute and
//! qualifier numbers depend on the plugin installation order of each file.
use crate::{Database, Id, Row, legacy, model::*};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet, HashMap};

fn color(r: &Row) -> u32 {
    r.id("COLOR") as u32 & 0x00ff_ffff
}
fn font(r: &Row, prefix: &str) -> Font {
    Font {
        name: r.get(&format!("{prefix}NAME")).to_string(),
        size: r.id(&format!("{prefix}SIZE")).clamp(1, 300) as i32,
        style: r.id(&format!("{prefix}STYLE")).max(0) as i32,
    }
}

fn order(blocks: &mut Vec<Block>, hier: &HashMap<Id, &Row>) {
    let mut remaining = blocks
        .drain(..)
        .map(|b| (b.id, b))
        .collect::<BTreeMap<_, _>>();
    let ids = crate::project::sibling_order(remaining.keys().map(|&id| {
        let prev = hier.get(&id).map_or(-1, |r| r.id("PREVIOUS_ELEMENT_ID"));
        (id, prev)
    }));
    blocks.extend(ids.into_iter().filter_map(|id| remaining.remove(&id)));
}

impl Database {
    pub fn models(&self) -> Result<Vec<Model>> {
        let base = self.attr("F_BASE_FUNCTION_QUALIFIER_ID");
        let roots = self
            .rows("longs")
            .iter()
            .filter(|r| base >= 0 && r.attr() == base)
            .filter_map(|r| {
                self.qualifier(r.id("VALUE"))
                    .filter(|q| !q.flag("QUALIFIER_SYSTEM"))
                    .map(|q| (r.element(), q))
            });
        let mut models = Vec::new();
        let mut owners = HashMap::new();
        let mut by_qualifier = HashMap::new();
        let map = |table: &str| {
            self.rows(table)
                .iter()
                .filter(|r| r.live())
                .map(|r| (r.element(), r))
                .collect::<HashMap<_, _>>()
        };
        let preferences = map("model_preferences");
        for (root, q) in roots {
            ensure!(
                owners.insert(root, models.len()).is_none(),
                "Повторяется корень модели {root}"
            );
            ensure!(
                by_qualifier.insert(q.qualifier(), models.len()).is_none(),
                "Повторяется модель {}",
                q.qualifier()
            );
            let mut model = Model::new(
                root,
                q.qualifier(),
                q.get("QUALIFIER_NAME"),
                Notation::Idef0,
            );
            model.created.clear();
            model.updated.clear();
            if let Some(r) = preferences.get(&root) {
                model.author = r.get("PROJECT_AUTOR").into();
                model.project = r.get("PROJECT_NAME").into();
                model.description = r.get("DEFINITION").into();
                model.used_at = r.get("USED_AT").into();
                model.term_attribute = r.id("TERM_ATTRIBUTE");
                model.created = r.get("CREATE_DATE").into();
                model.updated = r.get("CHANGE_DATE").into();
                if !r.get("MODEL_LETTER").is_empty() {
                    model.letter = r.get("MODEL_LETTER").into();
                }
                if !r.get("DIAGRAM_SIZE").is_empty() {
                    model.default_size = r.get("DIAGRAM_SIZE").into();
                }
            }
            models.push(model);
        }

        let elements = map("elements");
        let hier = map("hierarchicals");
        let types = map("function_types");
        let fonts = map("fonts");
        let responsible = map("function_ouners");
        let index = |table: &str| {
            self.rows(table)
                .iter()
                .map(|r| ((r.element(), r.attr()), r))
                .collect::<HashMap<_, _>>()
        };
        let colors = index("colors");
        let longs = index("longs");
        let foreground = self.attr("F_FOREGROUND");
        let background = self.attr("F_BACKGROUND");
        let link = self.attr("F_LINK");
        for r in self.rows("rectangles") {
            if let Some(&i) = elements
                .get(&r.element())
                .and_then(|e| by_qualifier.get(&e.qualifier()))
            {
                owners.insert(r.element(), i);
            }
        }
        let dfds_names = index("dfds_names");
        let titles = self
            .rows("qualifiers")
            .iter()
            .filter(|q| q.live())
            .map(|q| (q.qualifier(), q.id("ATTRIBUTE_FOR_NAME")))
            .collect::<HashMap<_, _>>();
        for r in self.rows("rectangles") {
            let id = r.element();
            let Some(&i) = owners.get(&id) else { continue };
            let m = &mut models[i];
            if id == m.root {
                continue;
            }
            let parent = hier.get(&id).map_or(-1, |r| r.id("PARENT_ELEMENT_ID"));
            let parent = if owners.get(&parent) == Some(&i) {
                parent
            } else {
                m.root
            };
            let rect = Rect::new(r.num("X"), r.num("Y"), r.num("WIDTH"), r.num("HEIGHT"));
            ensure!(rect.valid(), "Недопустимый размер блока {id}");
            let mut block = Block::new(id, elements[&id].get("ELEMENT_NAME"), rect.center());
            if let Some(name) = titles
                .get(&m.qualifier)
                .and_then(|a| dfds_names.get(&(id, *a)))
            {
                if name.contains("SHORT_NAME") {
                    block.name = name.get("SHORT_NAME").into();
                }
                block.long_name = name.get("LONG_NAME").into();
            }
            block.rect = rect;
            block.kind = types.get(&id).map_or(1, |r| r.id("TYPE"));
            block.fill = colors.get(&(id, background)).map_or(WHITE, |r| color(r));
            block.ink = colors.get(&(id, foreground)).map_or(0, |r| color(r));
            block.owner = responsible.get(&id).map_or(-1, |r| r.id("OUNER_ID"));
            block.link = longs.get(&(id, link)).map_or(-1, |r| r.id("VALUE"));
            if let Some(f) = fonts.get(&id) {
                block.font = font(f, "");
            }
            m.pages
                .entry(parent)
                .or_insert_with(|| Page::new(parent, Notation::Idef0))
                .blocks
                .push(block);
        }

        let mut legacy_routes = BTreeMap::new();
        let statuses = map("statuses");
        let notation = map("decomposition_types");
        let texts = index("texts");
        let dates = index("dates");
        let size = self.attr("F_PAGE_SIZE");
        let author = self.attr("F_AUTHOR");
        let created = self.attr("F_CREATE_DATE");
        let revision = self.attr("F_REV_DATE");
        let system_revision = self.attr("F_SYSTEM_REV_DATE");
        for table in [
            "visual_datas",
            "decomposition_types",
            "text_labels",
            "readers",
            "statuses",
        ] {
            // Ramus writes text_labels in arbitrary physical order. The
            // drawing order (and the index used by selection and diffs)
            // follows the numeric POSITION field within each diagram.
            let mut rows = std::borrow::Cow::Borrowed(self.rows(table));
            if table == "text_labels" {
                rows.to_mut()
                    .sort_by_cached_key(|r| (r.element(), r.id("POSITION")));
            }
            for r in rows.iter() {
                let id = r.element();
                let Some(&i) = owners.get(&id) else { continue };
                let page = models[i]
                    .pages
                    .entry(id)
                    .or_insert_with(|| Page::new(id, Notation::Idef0));
                match table {
                    "visual_datas" => {
                        page.notes.extend(
                            legacy::page(r.get("DATA"), &mut legacy_routes)
                                .with_context(|| format!("Маршруты Ramus на листе {id}"))?,
                        );
                    }
                    "text_labels" => page.notes.push(Note {
                        text: r.get("TEXT").into(),
                        rect: Rect::new(r.num("X"), r.num("Y"), r.num("WIDTH"), r.num("HEIGHT")),
                        color: color(r),
                        font: font(r, "FONT_"),
                    }),
                    "readers" => page.readers.push(Reader {
                        name: r.get("READER").into(),
                        date: crate::dates::calendar(r.get("DATE"))
                            .map_or_else(|| r.get("DATE").to_owned(), |d| d.to_string()),
                    }),
                    _ => {}
                }
            }
        }
        let links = index("other_elements");
        let page_attr = self.attr("F_FUNCTION_SECTOR");
        let stream_attr = self.attr("F_SECTOR_STREAM");
        let other = |id, attr| links.get(&(id, attr)).map_or(-1, |r| r.id("OTHER_ELEMENT"));
        for r in self.rows("sectors") {
            let owner = other(r.element(), page_attr);
            if let Some(&i) = owners.get(&owner) {
                models[i]
                    .pages
                    .entry(owner)
                    .or_insert_with(|| Page::new(owner, Notation::Idef0));
            }
        }
        for model in &mut models {
            for (&id, p) in &mut model.pages {
                order(&mut p.blocks, &hier);
                if let Some(s) = statuses.get(&id) {
                    p.status = s.id("TYPE").clamp(0, 4) as i32;
                    p.other_status = s.get("OTHER_NAME").into();
                }
                if let Some(d) = notation.get(&id) {
                    p.notation = Notation::from_code(d.id("TYPE"));
                }
                p.size = texts
                    .get(&(id, size))
                    .map(|r| r.get("VALUE"))
                    .filter(|value| !value.is_empty())
                    .unwrap_or(&model.default_size)
                    .to_owned();
                if let Some(f) = texts.get(&(id, author)) {
                    p.author = f.get("VALUE").into();
                }
                if let Some(f) = dates.get(&(id, created)) {
                    p.created = f.get("VALUE").into();
                }
                if let Some(f) = dates.get(&(id, revision)) {
                    p.revised = f.get("VALUE").into();
                }
                if let Some(f) = dates.get(&(id, system_revision)) {
                    p.system_revised = f.get("VALUE").into();
                }
            }
        }

        let borders = index("sector_borders");
        let directions = [
            self.attr("F_SECTOR_BORDER_START"),
            self.attr("F_SECTOR_BORDER_END"),
        ];
        let props = map("sector_properties");
        let mut point_rows: HashMap<Id, Vec<&Row>> = HashMap::new();
        for row in self.rows("sector_points") {
            point_rows.entry(row.element()).or_default().push(row);
        }
        let titles = self.stream_titles();
        let mut seen = BTreeSet::new();
        let mut shared = BTreeSet::new();
        for r in borders.values() {
            if r.id("FUNCTION") < 0 && r.id("BORDER_TYPE") < 0 && r.id("CROSSPOINT") >= 0 {
                let pair = (other(r.element(), page_attr), r.id("CROSSPOINT"));
                if !seen.insert(pair) {
                    shared.insert(pair);
                }
            }
        }
        for r in self.rows("sectors") {
            let id = r.element();
            let owner = other(id, page_attr);
            let Some(&i) = owners.get(&owner) else {
                continue;
            };
            let page = models[i].pages.get_mut(&owner).unwrap();
            let stream = other(id, stream_attr);
            let alt = r.get("ALTERNATIVE_TEXT");
            let explicit = elements.get(&stream).map_or("", |r| r.get("ELEMENT_NAME"));
            let derived =
                alt.is_empty() && explicit.trim().is_empty() && titles.contains_key(&stream);
            let name = if derived {
                titles[&stream].as_str()
            } else if alt.is_empty() {
                explicit
            } else {
                alt
            };
            let old = legacy_routes.remove(&id);
            let mut points = if let Some(mut rows) = point_rows.remove(&id) {
                rows.sort_by_key(|r| r.id("POSITION"));
                rows.into_iter()
                    .map(|pt| Point::new(pt.num("X_POSITION"), pt.num("Y_POSITION")))
                    .collect()
            } else {
                old.as_ref().map(|r| r.points.clone()).unwrap_or_default()
            };
            let border = directions.map(|key| borders.get(&(id, key)).copied());
            // STATE_IN is a pending interface copied from a parent function.
            // These have no point records, only one border and CREATE_POS.
            if points.is_empty() && r.id("CREATE_STATE") == 1 {
                for (n, b) in border.iter().enumerate() {
                    let Some(side) = b.and_then(|r| Side::from_code(r.id("BORDER_TYPE"))) else {
                        continue;
                    };
                    let span = if side.vertical() {
                        page.area().w
                    } else {
                        page.area().h
                    };
                    let port = page.pos(End::Border(side, r.num("CREATE_POS") / span));
                    let free = port - side.normal() * 30.;
                    points = if n == 0 {
                        vec![port, free]
                    } else {
                        vec![free, port]
                    };
                    break;
                }
            }
            let anchor = |n: usize, pt: Option<&Point>| {
                let Some(b) = border[n] else {
                    // Older IDL imports can omit a border record entirely.
                    // A normal free end still has a record with both types -1.
                    if r.id("CREATE_STATE") == 0
                        && let Some(&v) = pt
                    {
                        let (s, t, distance) = page.area().nearest(v);
                        if (distance - 7.).abs() < 0.5 {
                            return End::Border(s, t);
                        }
                    }
                    return End::Free(pt.copied().unwrap_or(page.area().center()));
                };
                let joint = b.id("CROSSPOINT");
                if let Some(block) = page.block(b.id("FUNCTION"))
                    && let Some(s) = Side::from_code(b.id("FUNCTION_TYPE"))
                {
                    return End::Block(block.id, s, pt.map_or(0.5, |p| s.fraction(block.rect, *p)));
                }
                if let Some(s) = Side::from_code(b.id("BORDER_TYPE")) {
                    return End::Border(s, pt.map_or(0.5, |p| s.fraction(page.area(), *p)));
                }
                let p = pt.copied().unwrap_or(page.area().center());
                if shared.contains(&(owner, joint)) {
                    End::Joint(joint, p)
                } else {
                    End::Free(p)
                }
            };
            let mut e = Arrow::new(
                id,
                stream,
                anchor(0, points.first()),
                anchor(1, points.last()),
                name,
            );
            e.alternative = !alt.is_empty();
            e.derived = derived;
            e.cross = border.map(|b| b.map_or(-1, |r| r.id("CROSSPOINT")));
            e.tunnel = border.map(|b| b.map_or(0, |r| r.id("TUNNEL_SOFT").max(0)));
            e.hidden = !r.flag("SHOW_TEXT");
            e.points = points;
            if !r.get("STROKE_KIND").is_empty() {
                e.color = color(r);
                e.font = font(r, "FONT_");
                e.stroke = crate::line::Stroke::read(r);
                e.width = if r.get("STROKE_WIDTH").is_empty() {
                    1.
                } else {
                    r.num("STROKE_WIDTH").clamp(0.1, 50.)
                };
                e.dash = r.get("STROKE_DASH").into();
            } else if let Ok(style) = legacy::style(r.get("VISUAL_ATTRIBUTES")) {
                e.width = style.width.clamp(0.1, 50.);
                e.dash = style.dash;
                e.stroke = style.stroke;
                e.font = style.font;
                e.color = style.color;
            }
            if let Some(p) = props.get(&id) {
                e.hidden = !p.flag("SHOW_TEXT");
                e.leader = p.flag("SHOW_TILDA");
                e.leader_at = p.num("TILDA_POS");
                e.transparent = p.flag("TRANSPARENT");
                let label = Rect::new(
                    p.num("TEXT_X"),
                    p.num("TEXT_Y"),
                    p.num("TEXT_WIDTH"),
                    p.num("TEXT_HIEGHT"),
                );
                if label.valid() {
                    // IDL import in older Java releases stores one placeholder
                    // rectangle for every label, regardless of text length.
                    // Let the joint layout consider nearby captions and lines.
                    let java_label = label.w == 40.
                        && label.h == 20.
                        && r.id("CREATE_STATE") == 0
                        && r.num("CREATE_POS") == -1.
                        && r.get("STROKE_KIND").is_empty()
                        && r.get("VISUAL_ATTRIBUTES").is_empty();
                    if java_label && !e.hidden && !e.name.is_empty() {
                        // Placeholder bounds and a missing anchor give no
                        // usable manual location. Rebuild the leader as well.
                        if e.leader_at == 0. {
                            e.leader = false;
                        }
                    } else {
                        e.label = Some(label);
                        if r.id("CREATE_STATE") == -1 && !r.get("STROKE_KIND").is_empty() {
                            e.check_materialized_label(label);
                        }
                    }
                }
            } else if let Some(old) = old {
                e.hidden = old.label.is_none();
                e.label = old.label;
                e.leader = old.leader;
                e.leader_at = old.leader_at;
                e.transparent = old.transparent;
            }
            page.arrows.push(e);
        }
        for model in &mut models {
            model.ensure_consistent()?;
            model.refresh_display(self);
            for page in model.pages.values_mut() {
                page.recognize_captions();
            }
        }
        self.sort_models(&mut models);
        Ok(models)
    }
}

#[cfg(test)]
mod tests {
    use crate::{Database, End, Project};

    #[test]
    fn java_reordered_labels_keep_paint_order_and_do_not_conflict() {
        use crate::{
            Notation, Rect,
            merge::{Choices, Outcome, prepare},
            model::Note,
        };
        let mut p = Project::new("Позиции", Notation::Idef0);
        let id = p.models[0].root;
        let notes: Vec<_> = (0..12)
            .map(|i| Note {
                text: format!("Текст {i}"),
                rect: Rect::new(72., 30. * i as f64, 150., 28.),
                color: 0,
                font: Default::default(),
            })
            .collect();
        p.page_mut(id).unwrap().notes.clone_from(&notes);
        let base = Project::from_rsf(&p.rsf().unwrap()).unwrap();
        let mut db = base.db.clone();
        db.edit("text_labels").reverse();
        let raw = db.encode().unwrap();
        let reopened = Project::from_rsf(&raw).unwrap();
        assert_eq!(reopened.page(id).unwrap().notes, notes);
        assert_eq!(reopened.db.rows("text_labels")[0].id("POSITION"), 11);
        assert_eq!(reopened.rsf().unwrap(), raw);
        let mut edited = base.clone();
        edited.page_mut(id).unwrap().notes[10].text = "Исправлено".into();
        for (local, remote) in [(&reopened, &edited), (&edited, &reopened)] {
            let plan = prepare(&base, local, remote, &Choices::new()).unwrap();
            let Outcome::Ready(result) = plan.outcome else {
                panic!("Лишний конфликт надписей")
            };
            assert_eq!(
                result.page(id).unwrap().notes,
                edited.page(id).unwrap().notes
            );
        }
    }

    #[test]
    fn java_idl_import_missing_cache_and_border_leave_raw_archive_untouched() {
        let mut db = Project::demo().to_database().unwrap();
        let p = Project::from_database(db.clone()).unwrap();
        let m = &p.models[0];
        let context = &m.pages[&m.root];
        let process = context.blocks[0].id;
        let a = &context.arrows[0];
        let end = if matches!(a.a, End::Border(..)) { 0 } else { 1 };
        let key = db.attr(["F_SECTOR_BORDER_START", "F_SECTOR_BORDER_END"][end]);
        for r in db.edit("elements") {
            if r.element() == process {
                r.clear("ELEMENT_NAME");
            } else if r.element() == a.stream {
                r.set("ELEMENT_NAME", "");
            }
        }
        let row = db
            .edit("sectors")
            .iter_mut()
            .find(|r| r.element() == a.id)
            .unwrap();
        row.set("CREATE_STATE", 0);
        db.edit("sector_borders")
            .retain(|r| r.element() != a.id || r.attr() != key);
        let source = db.encode().unwrap();
        let restored = Project::from_rsf(&source).unwrap();
        let copy = restored.page(m.root).unwrap();
        assert_eq!(copy.blocks[0].name, context.blocks[0].name);
        assert_eq!(copy.arrows[0].name, a.name);
        assert!(matches!(copy.arrows[0].ends()[end], End::Border(..)));
        assert_eq!(restored.db.label(process), context.blocks[0].name);
        let saved = Database::decode(&restored.rsf().unwrap()).unwrap();
        assert!(!saved.element(process).unwrap().contains("ELEMENT_NAME"));
        assert_eq!(saved.encode().unwrap(), source);
    }
}
