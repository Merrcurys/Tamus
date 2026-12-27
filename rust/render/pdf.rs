//! One vector form per diagram, reused on every piece of a wide sheet.
//! Page coordinates are in points, measured downwards until the final flip.
use super::tree;
use crate::{
    Id,
    printing::{Margins, Placement, PrintedPage},
};
use anyhow::{Result, ensure};
use pdf_writer::{Content, Finish, Name, Pdf, Ref, TextStr};
use std::collections::HashMap;

struct Drawing {
    object: Ref,
    rect: Placement,
    x: f32,
    width: f32,
    clip: bool,
}

fn form(doc: &mut Pdf, remap: &mut Ref, source: &str) -> Result<(Ref, f32, f32)> {
    let scene = tree(source)?;
    let (chunk, drawing) = svg2pdf::to_chunk(&scene, Default::default())
        .map_err(|e| anyhow::anyhow!("Преобразование в PDF: {e:?}"))?;
    let mut map = HashMap::new();
    let data = chunk.renumber(|old| *map.entry(old).or_insert_with(|| remap.bump()));
    doc.extend(&data);
    Ok((map[&drawing], scene.size().width(), scene.size().height()))
}

pub(crate) fn pdf_pages(
    count: usize,
    mut scene_for: impl FnMut(usize) -> Result<(String, f32, f32)>,
) -> Result<Vec<u8>> {
    assemble(count, &[], |i, doc, remap| {
        let (source, w, h) = scene_for(i)?;
        let (object, sw, sh) = form(doc, remap, &source)?;
        let rect = Placement::fit(w, h, sw, sh, Margins::default())?;
        Ok(vec![Drawing {
            object,
            rect,
            x: rect.x,
            width: rect.w,
            clip: false,
        }])
    })
}

pub(crate) fn diagrams(
    sheets: &[PrintedPage],
    labels: &[String],
    mut scene_for: impl FnMut(Id) -> Result<String>,
) -> Result<Vec<u8>> {
    let mut forms = HashMap::new();
    assemble(sheets.len(), labels, |i, doc, remap| {
        let mut draws = Vec::with_capacity(sheets[i].parts().len());
        for &panel in sheets[i].parts() {
            let object = match forms.entry(panel.sheet) {
                std::collections::hash_map::Entry::Occupied(e) => *e.get(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let source = scene_for(panel.sheet)?;
                    *e.insert(form(doc, remap, &source)?.0)
                }
            };
            draws.push(Drawing {
                object,
                rect: panel.placement,
                x: panel.origin(),
                width: panel.placement.w * panel.count as f32,
                clip: panel.count > 1,
            });
        }
        Ok(draws)
    })
}

fn assemble(
    count: usize,
    labels: &[String],
    mut page_for: impl FnMut(usize, &mut Pdf, &mut Ref) -> Result<Vec<Drawing>>,
) -> Result<Vec<u8>> {
    ensure!(count > 0, "Нет листов для печати");
    ensure!(
        labels.is_empty() || labels.len() == count,
        "Количество заголовков не соответствует числу листов"
    );
    let mut doc = Pdf::new();
    let mut remap = Ref::new(1);
    let catalog = remap.bump();
    let pages = remap.bump();
    let kids = (0..count).map(|_| remap.bump()).collect::<Vec<_>>();
    if labels.is_empty() {
        doc.catalog(catalog).pages(pages);
    } else {
        let root = remap.bump();
        let indices = (0..count).map(|_| remap.bump()).collect::<Vec<_>>();
        doc.catalog(catalog).pages(pages).outlines(root);
        doc.outline(root)
            .first(indices[0])
            .last(indices[count - 1])
            .count(count.try_into()?);
        for (i, &item_id) in indices.iter().enumerate() {
            let mut item = doc.outline_item(item_id);
            item.title(TextStr(&labels[i])).parent(root);
            if i > 0 {
                item.prev(indices[i - 1]);
            }
            if i + 1 < count {
                item.next(indices[i + 1]);
            }
            item.dest().page(kids[i]).fit();
        }
    }
    doc.pages(pages)
        .kids(kids.iter().copied())
        .count(count.try_into()?);
    for (i, &kid) in kids.iter().enumerate() {
        let drawings = page_for(i, &mut doc, &mut remap)?;
        ensure!(
            (1..=2).contains(&drawings.len()),
            "На странице ожидается одна или две схемы"
        );
        let Placement {
            width: w,
            height: h,
            ..
        } = drawings[0].rect;
        let stream = remap.bump();
        let mut page = doc.page(kid);
        page.media_box(pdf_writer::Rect::new(0., 0., w, h))
            .parent(pages)
            .contents(stream);
        let mut content = Content::new();
        {
            let mut resources = page.resources();
            let mut objects = resources.x_objects();
            for (drawing, name) in drawings.iter().zip([Name(b"Diagram"), Name(b"Next")]) {
                objects.pair(name, drawing.object);
                let layout = drawing.rect;
                let bottom = h - layout.y - layout.h;
                content.save_state();
                if drawing.clip {
                    content
                        .rect(layout.x, bottom, layout.w, layout.h)
                        .clip_nonzero()
                        .end_path();
                }
                content
                    .transform([drawing.width, 0., 0., layout.h, drawing.x, bottom])
                    .x_object(name)
                    .restore_state();
            }
        }
        page.finish();
        doc.stream(stream, &content.finish());
    }
    Ok(doc.finish())
}
