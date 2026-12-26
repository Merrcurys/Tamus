//! Resolve role assignments once per edit, independent of the active view.
use super::*;
use std::collections::BTreeSet;
use tamus::{Block, responsibility::Responsibilities};

#[derive(Default)]
pub(super) struct Cache {
    revision: Option<u64>,
    owners: Responsibilities,
}
impl Cache {
    pub fn preview(&mut self, ui: &mut Ui, doc: &Session, b: &Block) {
        if self.revision != Some(doc.revision()) {
            self.owners = doc.project().responsibilities().unwrap_or_default();
            self.revision = Some(doc.revision());
        }
        let people = self.owners.get(b);
        if people.is_empty() {
            return;
        }
        let names = people
            .iter()
            .map(|&id| doc.project().db.label(id))
            .collect::<Vec<_>>()
            .join(", ");
        ui.add(egui::Label::new(subtle(format!("По механизму · {names}"))).truncate())
            .on_hover_text(format!("{names}\nМодель → Ответственные по механизмам"));
    }
}

pub(super) struct Form {
    selected: BTreeSet<Id>,
    options: Vec<(Id, String)>,
    summary: Result<String>,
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
            selected,
            options,
            summary,
        })
    }
    fn count(p: &Project, groups: &BTreeSet<Id>) -> Result<String> {
        let owners = p.responsibilities_for(groups)?;
        let mut auto = 0;
        let mut direct = 0;
        for b in p
            .models
            .iter()
            .flat_map(|m| m.pages.values())
            .flat_map(|d| &d.blocks)
        {
            if b.owner >= 0 {
                direct += 1;
            } else if !owners.get(b).is_empty() {
                auto += 1;
            }
        }
        Ok(format!(
            "Блоков с ответственными по механизму — {auto}, вручную — {direct}."
        ))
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
            "Явное назначение в свойствах блока имеет приоритет.",
        ));
        ui.separator();
        let mut changed = false;
        egui::ScrollArea::vertical()
            .id_salt("owner-groups")
            .max_height((ui.ctx().screen_rect().height() - 300.).clamp(120., 300.))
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
        match &f.summary {
            Ok(msg) => {
                ui.label(subtle(msg));
            }
            Err(err) => {
                ui.colored_label(palette().danger, err.to_string());
            }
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
