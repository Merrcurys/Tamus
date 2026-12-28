use super::*;

pub(super) enum Change {
    Names,
    Field(Id),
    NewField,
    Edit(Id, Id),
}
impl Editor {
    pub(super) fn dfds_options(
        &self,
        ui: &mut Ui,
        mut block: Option<&mut tamus::Block>,
    ) -> Option<Change> {
        let m = self.doc.model()?;
        let p = self.project();
        let mut action = None;
        if p.db.dfds_title(m.qualifier).is_some(){
            if let Some(b)=block.as_deref_mut(){
                caption(ui,&mut b.long_name,"Описание DFDS",&mut false,3);
            }
        }else if ui.button("Добавить описания DFDS").on_hover_text(
            "Новый столбец для заголовков и описаний станет основным для всей модели. Прежний столбец и его значения сохранятся.").clicked(){
            action=Some(Change::Names);
        }
        let attr = m.term_attribute;
        let label =
            p.db.attribute(attr)
                .map_or("Не показывать", |a| a.get("ATTRIBUTE_NAME"));
        let selected = if let Some(b) = block {
            if attr >= 0 {
                let term = m.term(b.id);
                ui.horizontal(|ui| {
                    ui.label(subtle("Срок"));
                    let caption = if term.is_empty() {
                        "Указать…"
                    } else {
                        term
                    };
                    if ui
                        .add(egui::Button::new(caption).truncate())
                        .on_hover_text(format!("Изменить значение в столбце «{label}»"))
                        .clicked()
                    {
                        action = Some(Change::Edit(b.id, attr));
                    }
                });
            }
            if attr < 0 {
                "Добавить сроки…".to_owned()
            } else {
                "Настроить сроки".to_owned()
            }
        } else {
            format!("Сроки модели · {label}")
        };
        ui.menu_button(selected, |ui| {
            ui.set_width(226.);
            ui.label(subtle("Столбец сроков для всех листов DFDS"));
            if ui.selectable_label(attr < 0, "Не показывать").clicked() {
                action = Some(Change::Field(-1));
                ui.close();
            }
            egui::ScrollArea::vertical()
                .max_height(190.)
                .show(ui, |ui| {
                    for a in p.term_columns(self.doc.page_id()) {
                        if ui
                            .selectable_label(attr == a.attr(), a.get("ATTRIBUTE_NAME"))
                            .clicked()
                        {
                            action = Some(Change::Field(a.attr()));
                            ui.close();
                        }
                    }
                });
            ui.separator();
            if ui.button("+ Создать столбец «Срок»").clicked() {
                action = Some(Change::NewField);
                ui.close();
            }
        });
        action
    }

    pub(super) fn change_dfds(&mut self, change: Change) {
        let page = self.doc.page_id();
        match change {
            Change::Names => {
                self.edit("Составные названия DFDS", |p| {
                    p.enable_dfds_names(page)
                });
            }
            Change::Field(attr) => {
                if self.doc.model().is_some_and(|m| m.term_attribute != attr) {
                    self.edit("Столбец сроков", |p| {
                        p.set_term_attribute(page, attr)
                    });
                }
            }
            Change::NewField => {
                if let Some(a) = self
                    .edit("Добавление столбца сроков", |p| {
                        p.create_term_column(page)
                    })
                    && let Some(Selection::Block(id)) = self.doc.selected()
                {
                    self.change_dfds(Change::Edit(id, a));
                }
            }
            Change::Edit(id, attr) => {
                let result = self.doc.materialize();
                if self.result(result).is_some() {
                    self.edit_cell(id, attr);
                }
            }
        }
    }
}
