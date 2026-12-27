use super::*;
use report::{Column, Properties, Section, escape_name};

fn prop(ui: &mut Ui, p: &mut Properties, key: &str, label: &str, width: f32) {
    let mut value = p.get(key).to_owned();
    ui.horizontal_wrapped(|ui| {
        ui.label(subtle(label));
        let edit = TextEdit::singleline(&mut value)
            .desired_width(width.min((ui.available_width() - 4.).max(40.)));
        if ui.add(edit).changed() {
            p.set(key, &value);
        }
    });
}
fn choice(ui: &mut Ui, p: &mut Properties, key: &str, options: &[(&str, &str)]) {
    let mut value = p.get(key).to_string();
    let label = options
        .iter()
        .find(|r| r.0 == value)
        .map_or(options[0].1, |r| r.1);
    ComboBox::from_id_salt(key)
        .selected_text(label)
        .show_ui(ui, |ui| {
            for &(name, text) in options {
                if ui
                    .selectable_value(&mut value, name.to_string(), text)
                    .changed()
                {
                    p.set(key, &value);
                }
            }
        });
}
fn flag(ui: &mut Ui, p: &mut Properties, key: &str, label: &str) -> bool {
    let mut v = p.yes(key);
    if ui.checkbox(&mut v, label).changed() {
        p.set(key, v);
        true
    } else {
        false
    }
}
fn style(ui: &mut Ui, p: &mut Properties) {
    ui.horizontal_wrapped(|ui| {
        let mut selected = p.get("Font").to_owned();
        egui::ComboBox::from_id_salt("family")
            .width(134.)
            .selected_text(if selected.is_empty() {
                "По умолчанию"
            } else {
                &selected
            })
            .show_ui(ui, |ui| {
                for (family, label) in [
                    ("", "По умолчанию"),
                    ("Arial", "Arial · без засечек"),
                    ("Times New Roman", "Times New Roman · с засечками"),
                    ("Courier New", "Courier New · моноширинный"),
                ] {
                    if ui
                        .selectable_value(&mut selected, family.to_owned(), label)
                        .changed()
                    {
                        p.set("Font", family);
                    }
                }
            })
            .response
            .on_hover_text("При печати Tamus использует совместимые по ширине шрифты Liberation.");
        prop(ui, p, "FontSize", "Размер", 48.);
        choice(
            ui,
            p,
            "FontType",
            &[
                ("", "По стилю"),
                ("0", "Обычный"),
                ("1", "Жирный"),
                ("2", "Курсив"),
                ("3", "Жирный курсив"),
            ],
        );
        choice(
            ui,
            p,
            "TextAlign",
            &[
                ("", "По стилю"),
                ("left", "По левому краю"),
                ("center", "По центру"),
                ("right", "По правому краю"),
            ],
        );
    });
    ui.collapsing("Цвет и стиль", |ui| {
        prop(ui, p, "Style", "CSS", 560.);
        ui.label(subtle(
            "Например, color: #155990; background-color: #edf5ff; text-decoration: underline",
        ));
    });
}
fn text(ui: &mut Ui, p: &mut Properties, label: &str, base: &str, fields: &[String]) {
    ui.horizontal_wrapped(|ui| {
        ui.label(subtle(label));
        if !base.is_empty() {
            ui.menu_button("+ Поле", |ui| {
                ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                    for f in fields {
                        if ui.button(f).clicked() {
                            let path = base.trim().trim_start_matches('[').trim_end_matches(']');
                            p.set(
                                "Text",
                                format!("{}[{path}.{}]", p.get("Text"), escape_name(f)),
                            );
                            ui.close();
                        }
                    }
                });
            });
        }
    });
    let mut value = p.get("Text").to_string();
    if ui
        .add(
            TextEdit::multiline(&mut value)
                .desired_width(f32::INFINITY)
                .desired_rows(2),
        )
        .changed()
    {
        p.set("Text", value);
    }
}
fn reorder<T>(ui: &mut Ui, items: &mut Vec<T>, index: &mut usize, allow_empty: bool) -> bool {
    if items.is_empty() {
        return false;
    }
    let i = (*index).min(items.len() - 1);
    if ui
        .add_enabled(i > 0, egui::Button::new("↑"))
        .on_hover_text("Переместить выше")
        .clicked()
    {
        items.swap(i, i - 1);
        *index = i - 1;
    }
    if ui
        .add_enabled(i + 1 < items.len(), egui::Button::new("↓"))
        .on_hover_text("Переместить ниже")
        .clicked()
    {
        items.swap(i, i + 1);
        *index = i + 1;
    }
    if ui
        .add_enabled(allow_empty || items.len() > 1, egui::Button::new("Убрать"))
        .clicked()
    {
        items.remove(i);
        *index = i.saturating_sub(1);
        return true;
    }
    false
}

impl Editor {
    pub(super) fn report_form(&mut self, ui: &mut Ui, mut t: Template) {
        let old = t.clone();
        let db = &self.doc.project().db;
        let r = &mut self.report;
        ScrollArea::vertical().id_salt(("report-form",r.id)).auto_shrink([false,false]).show(ui,|ui|{
            let selector=((ui.available_width()-255.)*0.5).clamp(132.,204.);
            ui.horizontal_wrapped(|ui|{
                ui.label(subtle("Базовый классификатор"));
                let mut base=t.qualifier().unwrap_or(-1);
                ComboBox::from_id_salt("report-form-q").width(selector).truncate()
                    .selected_text(db.qualifier(base).map_or("Не выбран",|q|q.get("QUALIFIER_NAME")))
                    .show_ui(ui,|ui|{
                        for row in self.doc.project().report_sources(){
                            if ui.selectable_value(&mut base,row.qualifier(),row.get("QUALIFIER_NAME")).changed(){
                                t.props.set("BaseRow",base);
                                r.selected.clear();
                            }
                        }
                    });
                ui.label(subtle("Модель"));
                let mut model=t.props.get("ReportFunction").to_string();
                let label=match model.as_str(){""|"[ALL MODELS]"=>"Все модели",s=>s};
                ComboBox::from_id_salt("report-form-model").width(selector).truncate().selected_text(label).show_ui(ui,|ui|{
                    if ui.selectable_value(&mut model,"[ALL MODELS]".into(),"Все модели").changed(){t.props.set("ReportFunction",&model);}
                    for m in self.doc.project().model_tree(){
                        let label=format!("{}{}{}", "  ".repeat(m.depth.min(15)), if m.qualifier.is_none(){"Папка · "}else{""},m.name);
                        if ui.selectable_value(&mut model,m.name.clone(),label).changed(){t.props.set("ReportFunction",&model);}
                    }
                });
            });
            if flag(ui,&mut t.props,"SameBaseQualifier","Единый базовый классификатор · одна форма на весь список"){r.selected.clear();}
            let q=t.qualifier().unwrap_or(-1);
            let name=db.qualifier(q).map_or("",|r|r.get("QUALIFIER_NAME"));
            let base=escape_name(name);
            let mut fields=vec!["Название".to_string(),"Код".into(),"НПП".into(),"КодIDEF0".into(),"НазваниеКлассификатора".into()];
            for column in db.columns(q){
                let field=column.get("ATTRIBUTE_NAME").to_string();
                if !fields.contains(&field){fields.push(field);}
            }
            ui.add_space(4.);
            ui.separator();
            ui.horizontal_wrapped(|ui|{
                ui.label(bold("Разделы",15.));
                if ui.button("+ Надпись").clicked(){
                    t.sections.push(Section::label("Новая надпись"));
                    r.section=t.sections.len()-1;
                }
                if ui.button("+ Таблица").clicked(){
                    let value=if base.is_empty(){String::new()}else{format!("[{base}.Название]")};
                    t.sections.push(Section::table(&base,vec![Column::new("Название",value)]));
                    r.section=t.sections.len()-1;r.column=0;
                }
                if !t.sections.is_empty(){
                    r.section=r.section.min(t.sections.len()-1);
                    reorder(ui,&mut t.sections,&mut r.section,true);
                }
            });
            let titles=t.sections.iter().enumerate().map(|(i,s)|{
                let (kind,caption)=match s{Section::Label(p)=>("Надпись",p.get("Text")),Section::Table{props,..}=>("Таблица",props.get("Quary"))};
                format!("{}. {kind}  ·  {}",i+1,caption.lines().next().unwrap_or("").chars().take(80).collect::<String>())
            }).collect::<Vec<_>>();
            if titles.is_empty(){ui.label(subtle("Добавьте надпись или таблицу для вывода данных."));return}
            ComboBox::from_id_salt("report-section").truncate().width((ui.available_width()-24.).max(120.)).selected_text(&titles[r.section]).show_ui(ui,|ui|{
                for (i,s) in titles.iter().enumerate(){
                    if ui.selectable_value(&mut r.section,i,s).changed(){r.column=0;}
                }
            });
            let section=&mut t.sections[r.section];
            ui.push_id(("section",r.section),|ui|{
                ui.horizontal_wrapped(|ui|{
                    ui.label(subtle("Печатать для"));
                    choice(ui,section.props_mut(),"printFor",&[("","Всех элементов"),("haveChilds","Только групп"),("haveNoChilds","Только конечных")]);
                });
                match section{
                    Section::Label(p)=>{
                        text(ui,p,"Текст надписи",&base,&fields);
                        style(ui,p);
                        flag(ui,p,"ConnectWithNextTable","Печатать вместе со следующей таблицей");
                    }
                    Section::Table{props,columns}=>{
                        prop(ui,props,"Quary","Запрос",670.);
                        ui.horizontal_wrapped(|ui|{
                            prop(ui,props,"Border","Толщина границы",54.);
                            ui.label(subtle(format!("Столбцов · {}",columns.len())));
                            if ui.button("+ Столбец").clicked(){
                                columns.push(Column::new("Новый столбец",""));r.column=columns.len()-1;
                            }
                            r.column=r.column.min(columns.len()-1);
                            reorder(ui,columns,&mut r.column,false);
                        });
                        ui.horizontal_wrapped(|ui|{
                            for (i,col) in columns.iter().enumerate(){
                                ui.selectable_value(&mut r.column,i,format!("{}. {}",i+1,col.title.get("Text").chars().take(24).collect::<String>()));
                            }
                        });
                        let col=&mut columns[r.column];
                        ui.push_id(("column",r.column),|ui|{
                            prop(ui,&mut col.title,"Text","Заголовок",450.);
                            ui.horizontal_wrapped(|ui|{
                                prop(ui,&mut col.title,"ColumntWidth","Ширина, например 25%",76.);
                                prop(ui,&mut col.title,"ColumnOrderNumber","Порядок сортировки",54.);
                            });
                            ui.collapsing("Оформление заголовка",|ui|style(ui,&mut col.title));
                            let path=props.get("Quary");
                            text(ui,&mut col.body,"Значение ячейки",path,&fields);
                            style(ui,&mut col.body);
                        });
                    }
                }
            });
            ui.separator();
            ui.label(subtle("Запрос строится из названия классификатора и связей через точку. В квадратных скобках укажите запрос и поле, например [Работы.Входы.Название]. Все правки можно отменить."));
        });
        if t != old {
            let id = r.id;
            let name = db.label(id).to_string();
            let group = ui.memory(|m| m.focused()).map(|f| f.value());
            let result = self.doc.edit_group("Форма отчёта", group, |p| {
                p.set_report(id, &name, &t)
            });
            self.result(result);
        }
    }
}
