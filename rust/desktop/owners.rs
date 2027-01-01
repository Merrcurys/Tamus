//! Resolve role assignments once per edit, independent of the active view.
use super::*;
use std::collections::BTreeSet;
use tamus::search::Target;
use tamus::{Block, responsibility::Responsibilities};

#[derive(Default)]
pub(super) struct Cache {
    revision: Option<u64>,
    owners: Responsibilities,
}
impl Cache {
    pub fn preview(&mut self, ui: &mut Ui, doc: &Session, b: &Block) -> bool {
        if self.revision != Some(doc.revision()) {
            self.owners = doc.project().responsibilities().unwrap_or_default();
            self.revision = Some(doc.revision());
        }
        if b.owner >= 0 {
            return self.owners.review_manual_owner(doc.project(), b)
                && ui.link("Проверить для Java Ramus")
                    .on_hover_text("В XML-отчёте Java Ramus ручное назначение может не отображаться. Проверить ответственных по механизмам.")
                    .clicked();
        }
        let people = self.owners.mechanisms(b.id);
        if people.is_empty() {
            return false;
        }
        let names = people
            .iter()
            .map(|&id| doc.project().db.label(id))
            .collect::<Vec<_>>()
            .join(", ");
        let source = if doc.page().is_some_and(|p| p.notation == Notation::Dfds) {
            "По ролям DFDS"
        } else {
            "По механизму"
        };
        ui.add(egui::Label::new(subtle(format!("{source} · {names}"))).truncate())
            .on_hover_text(names);
        false
    }
}

#[derive(Default)]
struct Summary {
    auto: usize,
    direct: usize,
    review: Vec<(Id, Id)>,
}

pub(super) struct Form {
    selected: BTreeSet<Id>,
    options: Vec<(Id, String)>,
    summary: Result<Summary>,
    initial: BTreeSet<Id>,
}
impl Form {
    fn new(p: &Project) -> Result<Self> {
        let selected = p.owner_catalogs()?;
        let mut options = p
            .catalogs()
            .into_iter()
            .map(|r| (r.qualifier(), r.get("QUALIFIER_NAME").to_string()))
            .collect::<Vec<_>>();
        let available = options.iter().map(|&(id, _)| id).collect::<BTreeSet<_>>();
        for id in selected.difference(&available) {
            options.push((*id, format!("Недоступный классификатор #{id}")));
        }
        let summary = Self::count(p, &selected);
        Ok(Self {
            initial: selected.clone(),
            selected,
            options,
            summary,
        })
    }
    fn count(p: &Project, groups: &BTreeSet<Id>) -> Result<Summary> {
        let owners = p.responsibilities_for(groups)?;
        let mut result = Summary::default();
        for page in p.models.iter().flat_map(|m| m.pages.values()) {
            for b in page.blocks.iter().filter(|b| !b.dfds_role()) {
                if b.owner >= 0 {
                    result.direct += 1;
                    if owners.review_manual_owner(p, b) {
                        result.review.push((page.id, b.id));
                    }
                } else if !owners.get(b).is_empty() {
                    result.auto += 1;
                }
            }
        }
        Ok(result)
    }
}
impl Editor {
    pub(super) fn open_owners(&mut self) {
        if let Some(form) = self.result(Form::new(self.project())) {
            self.dialog = Some(Dialog::Owners(form));
        }
    }
    pub(super) fn owners_dialog(&mut self, ui: &mut Ui, f: &mut Form) -> bool {
        ui.set_width((ui.ctx().screen_rect().width() - 110.).clamp(420., 560.));
        ui.heading("Ответственные по механизмам");
        ui.label("Выберите классификаторы ролей или сотрудников. Если у блока не указан ответственный, Tamus возьмёт их элементы из стрелок, входящих в блок снизу.");
        ui.label(subtle(
            "На DFDS учитываются связанные роли. Ручное назначение имеет приоритет.",
        ));
        ui.separator();
        let mut changed = false;
        let h = ui.ctx().screen_rect().height();
        let review_height = (h - 470.).clamp(54., 135.);
        let reserve = if f.summary.as_ref().is_ok_and(|s| !s.review.is_empty()) {
            review_height + 84.
        } else {
            0.
        };
        egui::ScrollArea::vertical()
            .id_salt("owner-groups")
            .max_height((h - 299. - reserve).clamp(60., 300.))
            .show(ui, |ui| {
                for (id, name) in &f.options {
                    let mut selected = f.selected.contains(id);
                    if ui.checkbox(&mut selected, name.as_str()).changed() {
                        if selected {
                            f.selected.insert(*id);
                        } else {
                            f.selected.remove(id);
                        }
                        changed = true;
                    }
                }
            });
        if changed {
            f.summary = Form::count(self.project(), &f.selected);
        }
        ui.separator();
        let mut jump = None;
        match &f.summary {
            Ok(s) => {
                ui.label(subtle(format!(
                    "Блоков с ответственными по механизму — {}, вручную — {}.",
                    s.auto, s.direct
                )));
                if !s.review.is_empty() {
                    ui.label(bold(
                        format!("Проверить для Java Ramus · {}", s.review.len()),
                        14.,
                    ));
                    ui.label("Ручное назначение отличается от состава механизма. В XML-отчёте Java Ramus ответственный может отличаться или отсутствовать.");
                    let can_jump = f.initial == f.selected;
                    if !can_jump {
                        ui.label(subtle("Примените выбор перед переходом к блоку."));
                    }
                    ui.add_enabled_ui(can_jump, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("owner-review")
                            .max_height(review_height)
                            .show_rows(ui, 24., s.review.len(), |ui, rows| {
                                for &(page, block) in &s.review[rows] {
                                    if let Some(b) =
                                        self.project().page(page).and_then(|d| d.block(block))
                                    {
                                        let owner = self.project().db.label(b.owner);
                                        let label = format!("К блоку «{}» · {owner}  →", b.name);
                                        let row =
                                            egui::Button::selectable(false, &label).truncate();
                                        if ui
                                            .add_sized([ui.available_width(), 24.], row)
                                            .on_hover_text(format!("{label}\nПерейти к блоку"))
                                            .clicked()
                                        {
                                            jump = Some(Target::Block { page, block });
                                        }
                                    }
                                }
                            });
                    });
                }
            }
            Err(err) => {
                ui.colored_label(palette().danger, err.to_string());
            }
        }
        if let Some(target) = jump {
            self.open_target(target, false);
            return false;
        }
        let mut keep = true;
        ui.horizontal(|ui| {
            if ui
                .add_enabled_ui(f.summary.is_ok(), |ui| primary(ui, "Применить"))
                .inner
                .clicked()
            {
                if self
                    .project()
                    .owner_catalogs()
                    .is_ok_and(|s| s != f.selected)
                {
                    self.edit(
                        "Ответственные по механизмам",
                        |p| p.set_owner_catalogs(&f.selected),
                    );
                }
                keep = false;
            }
            if ui.button("Отмена").clicked() {
                keep = false;
            }
        });
        keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tamus::{End, Side};

    #[test]
    fn preview_recognizes_an_exact_match_without_assigning_or_editing() {
        let mut p = Project::demo();
        let q = p.add_catalog("Мастера").unwrap();
        let who = p.add_item(q, -1, "Иван").unwrap();
        let root = p.models[0].root;
        let sheet = p.page(root).unwrap();
        let stream = sheet
            .arrows
            .iter()
            .find(|a| matches!(a.b, End::Block(_, Side::Bottom, _)))
            .unwrap()
            .stream;
        let id = sheet.blocks[0].id;
        p.set_stream_items(stream, &[(who, String::new())], false)
            .unwrap();
        p.page_mut(root).unwrap().blocks[0].owner = who;
        let mut editor = Editor::new(Preferences::default());
        editor.doc = Session::new(p, true);
        let before = editor.project().rsf().unwrap();
        let mut form = Form::new(editor.project()).unwrap();
        let s = form.summary.as_ref().unwrap();
        assert_eq!(s.review, [(root, id)]);
        assert_eq!(s.direct, 1);
        assert_eq!(s.auto, 0);
        let ctx = Context::default();
        theme::install(&ctx);
        for groups in [BTreeSet::new(), BTreeSet::from([q])] {
            form.selected = groups;
            form.summary = Form::count(editor.project(), &form.selected);
            assert_eq!(
                form.summary.as_ref().unwrap().review.is_empty(),
                form.selected.contains(&q)
            );
            for _ in 0..3 {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(820., 560.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        let modal = crate::desktop::theme::dialog_surface(ctx, "owners".into())
                            .show(ctx, |ui| {
                                ui.spacing_mut().item_spacing.y = 9.;
                                editor.owners_dialog(ui, &mut form)
                            });
                        assert!(modal.inner);
                        assert!(
                            modal.response.rect.height() < 560.,
                            "{:?}",
                            modal.response.rect
                        );
                    },
                );
            }
        }
        assert_eq!(editor.project().rsf().unwrap(), before);
        assert!(editor.doc.can_undo().is_none());
    }
}
