use super::*;
use tamus::formula::{self, Reference, Target};

pub(super) struct FormulaEditor {
    target: Target,
    source: String,
    automatic: bool,
    example: Option<Id>,
    error: Option<String>,
    other_group: Id,
    other_row: Id,
}

impl Editor {
    pub(super) fn column_target(&self, q: Id, attribute: Id) -> Target {
        if let Some((id, table)) = self.catalog.nested
            && self.project().db.table_group(table) == q
            && let Some(parent) = self.project().db.element(id)
        {
            return Target::Table {
                qualifier: parent.qualifier(),
                table,
                attribute,
            };
        }
        Target::Column {
            qualifier: q,
            attribute,
        }
    }
    pub(super) fn start_formula(&mut self, target: Target) {
        let f = self.project().db.formula(target);
        self.dialog = Some(Dialog::Formula(FormulaEditor {
            target,
            source: f.as_ref().map_or_else(String::new, |f| f.source.clone()),
            automatic: f.is_none_or(|f| f.automatic),
            error: None,
            example: Some(self.catalog.item),
            other_group: self.catalog.q,
            other_row: -1,
        }));
    }
    pub(super) fn formula_button(&mut self, ui: &mut Ui, target: Target) {
        let db = &self.project().db;
        if !formula::supports(db.kind(target.attribute())) {
            return;
        }
        let existing = db.formula(target);
        let label = if matches!(target, Target::Cell { .. }) {
            "Формула ячейки…"
        } else {
            "Формула столбца…"
        };
        let clicked = ui
            .horizontal(|ui| {
                let clicked = ui.button(label).clicked();
                if let Some(f) = existing {
                    ui.add(
                        egui::Label::new(RichText::new(&f.source).color(palette().accent))
                            .truncate(),
                    )
                    .on_hover_text(f.source);
                }
                clicked
            })
            .inner;
        if clicked {
            self.start_formula(target);
        }
    }
    pub(super) fn formula_dialog(&mut self, ui: &mut Ui, f: &mut FormulaEditor) -> bool {
        let target = f.target;
        let db = &self.project().db;
        let a = target.attribute();
        let name = db.attribute(a).map_or("", |r| r.get("ATTRIBUTE_NAME"));
        let category = match target {
            Target::Cell { .. } => "Формула ячейки",
            Target::Column { .. } => "Формула столбца",
            Target::Table { .. } => "Формула в таблице",
        };
        ui.heading(format!("{category} · {name}"));
        let q = match target {
            Target::Cell { element, .. } => {
                ui.label(subtle(format!(
                    "Элемент «{}». Эта формула имеет приоритет над формулой столбца.",
                    db.label(element)
                )));
                db.element(element).map_or(-1, |r| r.qualifier())
            }
            Target::Column { qualifier, .. } | Target::Table { qualifier, .. } => qualifier,
        };
        let response = ui.add(
            egui::TextEdit::multiline(&mut f.source)
                .font(egui::TextStyle::Monospace)
                .desired_width(f32::INFINITY)
                .desired_rows(3)
                .hint_text("Например, [Количество] * [Цена]"),
        );
        if response.changed() {
            f.error = None;
        }
        let mut insert = None;
        ui.horizontal_wrapped(|ui| {
            ui.menu_button("Вставить поле", |ui| {
                egui::ScrollArea::vertical()
                    .max_height(240.)
                    .show(ui, |ui| {
                        let mut field = |r| {
                            let label = db.reference_label(target, r);
                            if ui.button(&label).clicked() {
                                insert = Some(label);
                                ui.close();
                            }
                        };
                        if let Target::Table { table, .. } = target {
                            for col in db
                                .columns(db.table_group(table))
                                .into_iter()
                                .filter(|c| c.attr() != a)
                            {
                                field(Reference::Table(table, col.attr()));
                            }
                        }
                        for col in db.columns(q) {
                            if col.attr() == a && !matches!(target, Target::Table { .. }) {
                                continue;
                            }
                            if db.kind(col.attr()) == "Table" {
                                continue;
                            }
                            field(if let Target::Cell { element, .. } = target {
                                Reference::Cell(element, col.attr())
                            } else {
                                Reference::Attribute(col.attr())
                            });
                        }
                    });
            });
            ui.menu_button("Другая ячейка", |ui| {
                ui.set_min_width(230.);
                let groups = self.project().catalogs();
                egui::ComboBox::from_id_salt("formula-groups")
                    .selected_text(
                        db.qualifier(f.other_group)
                            .map_or("Классификатор", |r| r.get("QUALIFIER_NAME")),
                    )
                    .show_ui(ui, |ui| {
                        for group in groups {
                            if ui
                                .selectable_value(
                                    &mut f.other_group,
                                    group.qualifier(),
                                    group.get("QUALIFIER_NAME"),
                                )
                                .changed()
                            {
                                f.other_row = -1;
                            }
                        }
                    });
                egui::ComboBox::from_id_salt("formula-items")
                    .selected_text(if f.other_row >= 0 {
                        db.label(f.other_row)
                    } else {
                        "Элемент"
                    })
                    .show_ui(ui, |ui| {
                        for e in db.items(f.other_group) {
                            ui.selectable_value(
                                &mut f.other_row,
                                e.element(),
                                e.get("ELEMENT_NAME"),
                            );
                        }
                    });
                if f.other_row >= 0 {
                    egui::ScrollArea::vertical()
                        .max_height(185.)
                        .show(ui, |ui| {
                            for col in db.columns(f.other_group) {
                                let label = db.reference_label(
                                    target,
                                    Reference::Cell(f.other_row, col.attr()),
                                );
                                if ui
                                    .button(col.get("ATTRIBUTE_NAME"))
                                    .on_hover_text(&label)
                                    .clicked()
                                {
                                    insert = Some(label);
                                    ui.close();
                                }
                            }
                        });
                }
            });
            ui.menu_button("Функции", |ui| {
                egui::ScrollArea::vertical()
                    .max_height(240.)
                    .show(ui, |ui| {
                        for (function, help) in [
                            ("ROUND()", "Округление"),
                            ("ABS()", "Модуль"),
                            ("MIN(;)", "Минимум"),
                            ("MAX(;)", "Максимум"),
                            ("SQRT()", "Корень"),
                            ("FLOOR()", "Округлить вниз"),
                            ("CEIL()", "Округлить вверх"),
                            ("NUMBER()", "В число"),
                            ("STRING()", "В текст"),
                            ("LENGTH()", "Длина"),
                            ("SUBSTRING(;;)", "Фрагмент строки"),
                            ("NOW()", "Дата"),
                            ("RANDOM()", "Случайное число"),
                            ("()?0:1", "Условие"),
                        ] {
                            if ui.button(format!("{function}   {help}")).clicked() {
                                insert = Some(function.to_owned());
                                ui.close();
                            }
                        }
                        for m in self.project().db.modules() {
                            ui.separator();
                            ui.label(subtle(&m.name));
                            if let Some(issue) = m.issue {
                                ui.colored_label(palette().amber, issue);
                                continue;
                            }
                            for f in m.functions {
                                if ui.button(f.label()).clicked() {
                                    insert = Some(format!(
                                        "{}({})",
                                        f.name,
                                        ";".repeat(f.arguments.len().saturating_sub(1))
                                    ));
                                    ui.close();
                                }
                            }
                        }
                    });
            });
            for op in ["+", "−", "×", "/", "^"] {
                if ui.small_button(op).clicked() {
                    insert = Some(
                        match op {
                            "×" => "*",
                            "−" => "-",
                            x => x,
                        }
                        .to_owned(),
                    );
                }
            }
        });
        if let Some(insert) = insert {
            // egui's cursor is a character offset, not a byte index.
            let mut state = egui::TextEdit::load_state(ui.ctx(), response.id).unwrap_or_default();
            let offset = state.cursor.char_range().map(|r| r.sorted_cursors());
            let pos = |n: usize| {
                f.source
                    .char_indices()
                    .nth(n)
                    .map_or(f.source.len(), |(i, _)| i)
            };
            let start = offset.as_ref().map_or(f.source.len(), |r| pos(r[0].index));
            let end = offset.as_ref().map_or(start, |r| pos(r[1].index));
            let cursor = f.source[..start].chars().count()
                + insert
                    .find('(')
                    .map_or_else(|| insert.chars().count(), |i| insert[..=i].chars().count());
            f.source.replace_range(start..end, &insert);
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(cursor),
                )));
            state.store(ui.ctx(), response.id);
            response.request_focus();
            f.error = None;
        }
        ui.checkbox(
            &mut f.automatic,
            "Пересчитывать при изменении исходных данных",
        );
        ui.separator();
        if let Some(error) = &f.error {
            ui.colored_label(palette().danger, error);
        } else if f.source.trim().is_empty() {
            ui.label(subtle(
                "Пустая формула удаляет правило и оставляет текущее значение.",
            ));
        } else {
            match db.preview_formula(target, &f.source, f.example) {
                Ok(result) => {
                    ui.add(
                        egui::Label::new(
                            bold(format!("Результат · {result}"), 15.).color(palette().ocean),
                        )
                        .truncate(),
                    )
                    .on_hover_text(&result);
                }
                Err(e) => {
                    ui.colored_label(palette().amber, format!("{e:#}"));
                }
            }
        }
        ui.label(subtle("Аргументы отделяются точкой с запятой. Для подстановки в строку используйте \"Сумма #{[Итого]}\"."));
        let mut keep = true;
        ui.horizontal(|ui| {
            if primary(ui, "Применить").clicked()
                || ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter))
            {
                match self.doc.edit("Изменение формулы", |p| {
                    p.set_formula(target, &f.source, f.automatic)
                }) {
                    Ok(n) => {
                        self.notify(format!("Пересчитано ячеек · {n}"));
                        keep = false;
                    }
                    Err(e) => f.error = Some(format!("{e:#}")),
                }
            }
            if ui.button("Отмена").clicked() {
                keep = false
            }
            if ui.button("Очистить формулу").clicked() {
                f.source.clear();
                f.error = None;
            }
        });
        keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, RawInput};
    #[test]
    fn formula_editor_applies_one_undoable_change() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut p = Project::empty();
        let q = p.add_catalog("Магазин").unwrap();
        let price = p.add_column(q, "Цена", "Double", -1).unwrap();
        let total = p.add_column(q, "Итого", "Double", -1).unwrap();
        let id = p.add_item(q, -1, "Заказ").unwrap();
        p.db.set_cell(id, price, "4,5").unwrap();
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(p, true);
        app.switch(View::Catalog);
        app.sync_catalog();
        let target = app.column_target(q, total);
        app.start_formula(target);
        let Dialog::Formula(f) = app.dialog.as_mut().unwrap() else {
            unreachable!()
        };
        f.source = "[Цена] * 2".into();
        let mods = Modifiers::COMMAND;
        for pressed in [false, true] {
            let input = RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(1024., 768.))),
                focused: true,
                modifiers: mods,
                events: vec![Event::Key {
                    key: Key::Enter,
                    physical_key: Some(Key::Enter),
                    pressed,
                    repeat: false,
                    modifiers: mods,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| app.frame(ctx));
        }
        assert!(app.dialog.is_none());
        assert_eq!(app.project().db.cell(id, total), "9");
        assert!(app.doc.undo());
        assert!(app.project().db.formula(target).is_none());
        assert_eq!(app.project().db.cell(id, total), "");
    }
}
