//! Copy visual fields by identity of shared classifier members. Neither
//! matching names nor two empty streams imply a shared business object.
use crate::{Arrow, Block, Id, Project, Rect, hierarchy::BlockStyle};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Appearance {
    Arrow(Id),
    Role {
        id: Id,
        fields: BlockStyle,
        size: bool,
    },
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Changes {
    /// Number of other objects sharing at least one source member.
    pub matches: usize,
    /// Number of objects whose style or size will actually change per sheet.
    pub sheets: BTreeMap<Id, usize>,
}
impl Changes {
    pub fn count(&self) -> usize {
        self.sheets.values().sum()
    }
    fn changed(&mut self, page: Id) {
        *self.sheets.entry(page).or_default() += 1;
    }
}

impl Project {
    fn matching_streams(&self, stream: Id) -> Result<BTreeSet<Id>> {
        ensure!(stream >= 0, "Сначала заполните состав потока");
        let records = self
            .db
            .stream_items(stream)
            .into_iter()
            .map(|(id, _)| id)
            .filter(|&id| self.db.element(id).is_some_and(|r| r.live()))
            .collect::<BTreeSet<_>>();
        ensure!(
            !records.is_empty(),
            "В составе нет связанных записей. Сначала добавьте запись классификатора."
        );
        let attr = self.db.attr("F_STREAM_ADDED");
        Ok(self
            .db
            .rows("any_to_any_elements")
            .iter()
            .filter(|r| {
                r.live()
                    && r.attr() == attr
                    && r.element() >= 0
                    && records.contains(&r.id("OTHER_ELEMENT"))
            })
            .map(|r| r.element())
            .collect())
    }

    /// The preview follows the exact mutation path on a private copy. When
    /// size is requested, validate all sheets before changing any of them.
    pub fn preview_appearance(&self, page: Id, appearance: Appearance) -> Result<Changes> {
        self.clone().copy_appearance(page, appearance)
    }

    pub fn copy_appearance(&mut self, page: Id, appearance: Appearance) -> Result<Changes> {
        let d = self.page(page).context("Нет листа")?;
        let mut result = Changes::default();
        match appearance {
            Appearance::Arrow(id) => {
                let source = d.arrow(id).context("Выберите стрелку")?.clone();
                let streams = self.matching_streams(source.stream)?;
                for d in self.models.iter_mut().flat_map(|m| m.pages.values_mut()) {
                    for a in d
                        .arrows
                        .iter_mut()
                        .filter(|a| a.id != id && streams.contains(&a.stream))
                    {
                        result.matches += 1;
                        if copy_line(&source, a) {
                            result.changed(d.id);
                        }
                    }
                }
            }
            Appearance::Role { id, fields, size } => {
                let source = d
                    .block(id)
                    .filter(|b| b.dfds_role())
                    .context("Выберите роль DFDS")?
                    .clone();
                let streams = self.matching_streams(source.link)?;
                let target = |b: &Block| b.id != id && b.dfds_role() && streams.contains(&b.link);
                let mut sizes = BTreeMap::new();
                if size {
                    let mut budget = 4_000_000usize;
                    for d in self.models.iter().flat_map(|m| m.pages.values()) {
                        let mut rects = BTreeMap::new();
                        let mut area = None;
                        for b in d.blocks.iter().filter(|b| target(b)) {
                            let rect = Rect::new(b.rect.x, b.rect.y, source.rect.w, source.rect.h);
                            if rect != b.rect {
                                ensure!(
                                    rect.valid()
                                        && rect.inside(*area.get_or_insert_with(|| d.block_area()))
                                            == rect,
                                    "Роль «{}» выйдет за поля листа. Снимите флажок «Размер».",
                                    b.name
                                );
                                rects.insert(b.id, rect);
                            }
                        }
                        if rects.is_empty() {
                            continue;
                        }
                        for b in d.blocks.iter().filter(|b| rects.contains_key(&b.id)) {
                            budget = budget.checked_sub(d.blocks.len()).context("Слишком много объектов для проверки размеров. Снимите флажок «Размер».")?;
                            let rect = rects[&b.id];
                            for other in d.blocks.iter().filter(|v| v.id != b.id) {
                                let area = rects.get(&other.id).copied().unwrap_or(other.rect);
                                ensure!(
                                    !rect.overlaps(area) || b.rect.overlaps(other.rect),
                                    "Роль «{}» перекроет «{}». Снимите флажок «Размер».",
                                    b.name,
                                    other.name
                                );
                            }
                        }
                        sizes.insert(d.id, rects);
                    }
                }
                for d in self.models.iter_mut().flat_map(|m| m.pages.values_mut()) {
                    let moved = sizes.remove(&d.id).unwrap_or_default();
                    for b in d.blocks.iter_mut().filter(|b| target(b)) {
                        result.matches += 1;
                        if fields.apply(&source, b) || moved.contains_key(&b.id) {
                            result.changed(d.id);
                        }
                    }
                    d.place_blocks(moved, None);
                }
            }
        }
        Ok(result)
    }
}

/// Matches the contents of Ramus Sector.visualAttributes. An alternative
/// caption, pinned rectangle, callout and the line geometry are local data.
fn copy_line(source: &Arrow, target: &mut Arrow) -> bool {
    if source.width == target.width
        && source.dash == target.dash
        && source.stroke == target.stroke
        && source.font == target.font
        && source.color == target.color
    {
        return false;
    }
    if source.font != target.font {
        target.invalidate_caption();
        target.font.clone_from(&source.font);
    }
    target.width = source.width;
    target.dash.clone_from(&source.dash);
    target.stroke.clone_from(&source.stroke);
    target.color = source.color;
    true
}
