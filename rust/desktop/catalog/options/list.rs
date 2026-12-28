use super::*;
use std::collections::BTreeMap;

struct Field {
    id: Id,
    name: String,
    kind: String,
    editable: bool,
    count: usize,
    before: String,
    value: String,
    search: String,
}
pub(super) struct List {
    q: Id,
    fields: Vec<Field>,
    original: Vec<Id>,
    order: Vec<Id>,
    selected: Option<usize>,
    query: String,
    node: bool,
    has_value: bool,
}
impl List {
    pub(super) fn new(p: &Project, q: Id) -> Self {
        let db = &p.db;
        let tree = db.system("QualifiersQualifier");
        let node = p
            .catalog_tree()
            .iter()
            .find(|r| r.qualifier == q)
            .and_then(|r| r.node);
        let counts = db.attribute_usage();
        let order = db.catalog_list_fields();
        let fields = db
            .list_field_options()
            .iter()
            .map(|r| {
                let id = r.attr();
                let name = r.get("ATTRIBUTE_NAME").to_owned();
                let kind = library::type_label(db, id);
                let editable = node.is_some() && db.editable_list_value(id);
                let value = node.map_or_else(String::new, |n| {
                    if editable {
                        db.cell(n, id)
                    } else {
                        db.display_cell(n, id)
                    }
                });
                let count = counts
                    .get(&id)
                    .and_then(|u| u.columns.get(&tree))
                    .copied()
                    .unwrap_or(0);
                let search = format!("{name}  {kind}  {value}").to_lowercase();
                Field {
                    id,
                    name,
                    kind,
                    editable,
                    count,
                    before: value.clone(),
                    value,
                    search,
                }
            })
            .collect::<Vec<_>>();
        let selected = fields
            .iter()
            .position(|f| order.first() == Some(&f.id))
            .or((!fields.is_empty()).then_some(0));
        Self {
            q,
            original: order.clone(),
            order,
            fields,
            selected,
            query: String::new(),
            node: node.is_some(),
            has_value: false,
        }
    }
    pub(super) fn changed(&self) -> bool {
        self.order != self.original || self.fields.iter().any(|f| f.value != f.before)
    }
    pub(super) fn apply(&self, p: &mut Project) -> Result<bool> {
        let edits = self
            .fields
            .iter()
            .filter(|f| f.editable && f.value != f.before)
            .map(|f| (f.id, f.value.clone()))
            .collect::<BTreeMap<_, _>>();
        p.set_catalog_list_fields(self.q, &self.order, &edits)
    }
    pub(super) fn show(&mut self, ui: &mut Ui, height: f32) {
        ui.label(subtle("Выбор столбцов действует на весь список. Значение относится только к текущему классификатору."));
        ui.horizontal_wrapped(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.query)
                    .desired_width(210.)
                    .hint_text("Поле, тип или значение"),
            );
            ui.checkbox(&mut self.has_value, "Только выбранные");
            ui.label(subtle(format!("В списке · {}", self.order.len())));
        });
        let needle = self.query.trim().to_lowercase();
        let rank = self
            .order
            .iter()
            .enumerate()
            .map(|(i, &a)| (a, i))
            .collect::<BTreeMap<_, _>>();
        let mut visible = (0..self.fields.len())
            .filter(|&i| {
                let f = &self.fields[i];
                (!self.has_value || rank.contains_key(&f.id)) && f.search.contains(&needle)
            })
            .collect::<Vec<_>>();
        visible.sort_by_key(|&i| rank.get(&self.fields[i].id).copied().unwrap_or(usize::MAX));
        if self.selected.is_none_or(|i| !visible.contains(&i)) {
            self.selected = visible.first().copied();
        }
        ui.separator();
        if visible.is_empty() {
            ui.label(if self.fields.is_empty() {
                "Нет подходящих полей. Добавьте поле в набор атрибутов."
            } else {
                "Не найдено ни одного поля."
            });
            return;
        }
        let mut pick = None;
        ui.scope(|ui|{
            ui.spacing_mut().item_spacing.y=4.;
            ScrollArea::vertical().id_salt(("list-fields",&self.query,self.has_value)).max_height(height).auto_shrink([false,true]).show_rows(ui,26.,visible.len(),|ui,range|{
                for n in range{
                    let i=visible[n];
                    let field=&self.fields[i];
                    let pos=rank.get(&field.id);
                    let mut enabled=pos.is_some();
                    let active=self.selected==Some(i);
                    let locked=enabled && (field.count>0||field.before!=field.value);
                    ui.horizontal(|ui|{
                        if ui.add_enabled(!locked,egui::Checkbox::without_text(&mut enabled))
                            .on_disabled_hover_text("Сначала очистите и сохраните все значения этого столбца списка.").changed(){
                            pick=Some((i,enabled));
                        }
                        let w=ui.available_width();
                        let name=pos.map_or_else(||field.name.clone(),|j|format!("{}   {}",j+1,field.name));
                        for (label,k) in [(&name,0.42),(&field.kind,0.23),(&field.value,0.28)]{
                            if ui.add_sized([w*k,26.],egui::Button::selectable(active,label).truncate())
                                .on_hover_text(label).clicked(){self.selected=Some(i);}
                        }
                    });
                }
            });
        });
        if let Some((i, on)) = pick {
            let id = self.fields[i].id;
            if on {
                self.order.push(id)
            } else {
                self.order.retain(|&a| a != id)
            }
            self.selected = Some(i);
        }
        ui.separator();
        if let Some(f) = self.selected.map(|i| &mut self.fields[i]) {
            if let Some(i) = self.order.iter().position(|&a| a == f.id) {
                ui.horizontal(|ui| {
                    if ui.add_enabled(i > 0, egui::Button::new("Выше")).clicked() {
                        self.order.swap(i, i - 1)
                    }
                    if ui
                        .add_enabled(i + 1 < self.order.len(), egui::Button::new("Ниже"))
                        .clicked()
                    {
                        self.order.swap(i, i + 1)
                    }
                    ui.add(
                        egui::Label::new(subtle(format!(
                            "{}  ·  заполнено в списке · {}",
                            f.name, f.count
                        )))
                        .truncate(),
                    );
                });
                if f.editable {
                    ui.add(
                        TextEdit::singleline(&mut f.value)
                            .desired_width(f32::INFINITY)
                            .hint_text("Значение для этого классификатора"),
                    );
                } else {
                    ui.label(subtle("Значение доступно для просмотра."));
                }
            } else {
                ui.label(subtle(
                    "Отметьте поле, чтобы добавить столбец в список классификаторов.",
                ));
            }
        }
        if !self.node {
            ui.colored_label(palette().amber, "В файле нет узла этого классификатора.");
        }
    }
}

#[cfg(test)]
impl List {
    pub(super) fn test_edit(&mut self, a: Id, text: &str) {
        let Some(f) = self.fields.iter_mut().find(|f| f.id == a) else {
            panic!()
        };
        self.order.push(a);
        f.value = text.to_owned();
    }
}
