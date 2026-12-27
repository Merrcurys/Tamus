//! Clipboard / workbook review. Only this last screen may apply a patch.
//! Comparing the session revision also protects changes outside the matrix.
use super::*;
use egui::{Label, Modifiers};
use tamus::tabular::{MatrixBlock, MatrixOptions, MatrixPlan};

pub(in crate::desktop) struct Draft {
    revision: u64,
    attribute: Id,
    anchor: (Id, Id),
    file: bool,
    source: Option<Box<super::super::WorkbookDraft>>,
    options: MatrixOptions,
    block: MatrixBlock,
    plan: Option<MatrixPlan>,
    error: String,
}

impl Draft {
    fn new(doc: &Session, attribute: Id, anchor: (Id, Id), block: MatrixBlock, file: bool) -> Self {
        let (rows, cols) = block.dimensions();
        let options = MatrixOptions {
            headers: file || (rows >= 2 && cols >= 2),
            ..MatrixOptions::default()
        };
        let mut d = Self {
            revision: doc.revision(),
            attribute,
            anchor,
            file,
            source: None,
            options,
            block,
            plan: None,
            error: String::new(),
        };
        d.refresh(doc);
        d
    }
    fn refresh(&mut self, doc: &Session) {
        self.plan = None;
        self.error.clear();
        if self.revision != doc.revision() {
            self.error = "Проект уже изменился. Откройте диапазон заново.".into();
            return;
        }
        let db = &doc.project().db;
        match self
            .block
            .plan(db, self.attribute, self.anchor, self.options)
        {
            Ok(plan) => self.plan = Some(plan),
            Err(e) => self.error = format!("{e:#}"),
        }
    }
    fn apply(&self, doc: &mut Session) -> anyhow::Result<usize> {
        anyhow::ensure!(
            self.revision == doc.revision(),
            "Проект изменился. Проверьте диапазон заново."
        );
        let Some(plan) = &self.plan else {
            anyhow::bail!("Проверьте диапазон")
        };
        let count = plan.changes().len();
        anyhow::ensure!(count > 0, "В матрице нет изменений");
        doc.edit("Вставка связей", |p| plan.apply(&mut p.db))?;
        Ok(count)
    }
}
fn describe(value: Option<&str>) -> &str {
    match value {
        None => "Нет связи",
        Some("") => "Без метки",
        Some(s) => s,
    }
}
fn view(ui: &mut Ui, db: &tamus::Database, plan: &MatrixPlan, height: f32) {
    let c = plan.changes();
    ui.horizontal_wrapped(|ui| {
        ui.label(bold(format!("Добавить · {}", plan.added), 14.));
        ui.label(format!("Заменить · {}", plan.replaced));
        let color = if plan.removed > 0 {
            palette().danger
        } else {
            palette().ink
        };
        ui.label(RichText::new(format!("Снять · {}", plan.removed)).color(color));
        if plan.kept > 0 {
            ui.label(subtle(format!("Защищено · {}", plan.kept)))
                .on_hover_text(
                    "Существующие связи, которые остались без изменения из-за настроек вставки",
                );
        }
    });
    if c.is_empty() {
        ui.label("По выбранным условиям изменений нет.");
        return;
    }
    ui.columns(4, |cols| {
        for (ui, caption) in cols
            .iter_mut()
            .zip(["Строка", "Столбец", "Сейчас", "После вставки"])
        {
            ui.label(bold(caption, 14.));
        }
    });
    ScrollArea::vertical()
        .id_salt("matrix-changes")
        .auto_shrink([false, true])
        .max_height(height)
        .show_rows(ui, 22., c.len(), |ui, range| {
            for n in range {
                let change = &c[n];
                let (x, y) = change.pair;
                ui.columns(4, |cols| {
                    for (col, id) in cols.iter_mut().take(2).zip([x, y]) {
                        let name = db.label(id);
                        col.add(Label::new(name).truncate())
                            .on_hover_text(format!("{name} · #{id}"));
                    }
                    let old = describe(change.before.as_deref());
                    let new = describe(change.after.as_deref());
                    let color = if change.after.is_none() {
                        palette().danger
                    } else {
                        palette().accent
                    };
                    cols[2]
                        .add(Label::new(subtle(old)).truncate())
                        .on_hover_text(old);
                    cols[3]
                        .add(Label::new(RichText::new(new).color(color)).truncate())
                        .on_hover_text(new);
                });
            }
        });
}

impl Editor {
    pub(in crate::desktop::catalog) fn preview_matrix_file(
        &mut self,
        a: Id,
        block: MatrixBlock,
        source: super::super::WorkbookDraft,
    ) {
        let mut d = Draft::new(&self.doc, a, (-1, -1), block, true);
        d.source = Some(Box::new(source));
        self.dialog = Some(Dialog::MatrixPaste(Box::new(d)));
    }
    fn place_paste(&mut self, a: Id, anchor: (Id, Id), block: MatrixBlock, file: bool) {
        self.dialog = Some(Dialog::MatrixPaste(Box::new(Draft::new(
            &self.doc, a, anchor, block, file,
        ))));
    }
    pub(super) fn receive_matrix_paste(&mut self, a: Id, text: &str) {
        let Some(anchor) = self.catalog.grid.pair else {
            self.notify("Сначала выберите ячейку матрицы");
            return;
        };
        if let Some(block) = self.result(MatrixBlock::from_clipboard(text)) {
            self.place_paste(a, anchor, block, false);
        }
    }
    pub(in crate::desktop::catalog) fn copy_matrix(&mut self, ctx: &Context, all: bool) {
        let a = self.catalog.projection;
        let db = &self.doc.project().db;
        let result = if all {
            Grid::matrix(db, a)
                .and_then(MatrixBlock::from_grid)
                .and_then(|b| b.clipboard())
        } else if let Some((x, y)) = self.catalog.grid.pair
            && let Some(view) = self
                .catalog
                .matrix
                .as_ref()
                .filter(|v| v.attribute == a && v.revision == self.doc.revision())
        {
            MatrixBlock::cell(view.value(x, y))
        } else {
            self.notify("Сначала выберите ячейку");
            return;
        };
        if let Some(text) = self.result(result) {
            if text.is_empty() {
                self.notify("В ячейке нет связи");
                return;
            }
            ctx.copy_text(text);
            self.notify(if all {
                "Матрица скопирована с заголовками"
            } else {
                "Связь скопирована"
            });
        }
    }
    pub(in crate::desktop::catalog) fn exchange(&mut self, ui: &mut Ui) {
        ui.menu_button("Обмен", |ui| {
            if ui.button("Скопировать ячейку").clicked() {
                self.copy_matrix(ui.ctx(), false);
                ui.close();
            }
            if ui.button("Скопировать всю матрицу").clicked() {
                self.copy_matrix(ui.ctx(), true);
                ui.close();
            }
            ui.separator();
            if ui.button("Из Excel или CSV…").clicked() {
                self.open_matrix_import(self.catalog.projection);
                ui.close();
            }
            if ui.button("Вставить диапазон…").clicked() {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                self.notify("Вставка диапазона · Ctrl+V или ⌘V");
                ui.close();
            }
        });
    }
    pub(in crate::desktop) fn matrix_paste_dialog(&mut self, ui: &mut Ui, d: &mut Draft) -> bool {
        let size = ui.ctx().screen_rect().size();
        let width = (size.x - 90.).clamp(425., 920.);
        let h = (size.y - 335.).clamp(84., 370.);
        ui.set_width(width);
        let db = &self.doc.project().db;
        let attr = db
            .attribute(d.attribute)
            .map_or("—", |r| r.get("ATTRIBUTE_NAME"));
        let (rows, cols) = d.block.dimensions();
        ui.horizontal(|ui| {
            ui.heading("Вставка связей");
            ui.add(Label::new(subtle(format!("{attr} · {rows} × {cols}"))).truncate());
        });
        let old = d.options;
        if !d.file {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut d.options.headers, true, "По заголовкам");
                ui.selectable_value(&mut d.options.headers, false, "С текущей ячейки");
            });
        }
        if d.options.headers {
            ui.label(subtle("Первая строка и первый столбец содержат названия или номера записей, например #32."));
        } else {
            ui.add(
                Label::new(subtle(format!(
                    "Начало · {} → {}",
                    db.label(d.anchor.0),
                    db.label(d.anchor.1)
                )))
                .truncate(),
            );
        }
        ui.checkbox(&mut d.options.replace, "Заменять существующие метки");
        ui.checkbox(
            &mut d.options.clear_blanks,
            "Снимать связи в пустых ячейках",
        );
        if old != d.options || (d.revision != self.doc.revision() && d.plan.is_some()) {
            d.refresh(&self.doc);
        }
        ui.separator();
        if let Some(plan) = &d.plan {
            view(ui, db, plan, h);
        }
        if !d.error.is_empty() {
            ScrollArea::vertical()
                .id_salt("matrix-error")
                .max_height(90.)
                .show(ui, |ui| {
                    ui.add(Label::new(RichText::new(&d.error).color(palette().danger)).wrap());
                });
        }
        ui.separator();
        let mut keep = true;
        let allow = d.plan.as_ref().is_some_and(|p| !p.changes().is_empty());
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled_ui(allow, |ui| primary(ui, "Применить").clicked())
                .inner
                || (allow && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter)))
            {
                match d.apply(&mut self.doc) {
                    Ok(n) => {
                        self.notify(format!("Изменено связей · {n}"));
                        keep = false;
                    }
                    Err(e) => d.error = format!("{e:#}"),
                }
            }
            if keep
                && d.source.is_some()
                && ui.button("К выбору листа").clicked()
                && let Some(src) = d.source.take()
            {
                self.return_to_matrix_book(ui.ctx(), src);
                keep = false;
            }
            if ui.button("Отмена").clicked() {
                keep = false;
            }
            ui.label(subtle("× — связь без метки"));
        });
        keep
    }
    #[cfg(feature = "screenshot")]
    pub(in crate::desktop) fn test_matrix_paste(&mut self, headers: bool) {
        self.switch(View::Matrix);
        let a = self.catalog.projection;
        let Ok(grid) = Grid::matrix(&self.doc.project().db, a) else {
            return;
        };
        if grid.rows.is_empty() || grid.headers.len() < 2 {
            return;
        }
        let db = &self.doc.project().db;
        let Some(m) = db.matrix_info().into_iter().find(|m| m.attribute == a) else {
            return;
        };
        let anchor = (db.item_tree(m.left)[0].0, db.item_tree(m.right)[0].0);
        let mut g = grid;
        g.rows.truncate(3);
        g.headers.truncate(4);
        for (i, row) in g.rows.iter_mut().enumerate() {
            row.truncate(4);
            for (j, cell) in row.iter_mut().skip(1).enumerate() {
                *cell = ["R", "", "C", "×", "I", "A"][(2 * i + j) % 6].into();
            }
        }
        let block = if headers {
            MatrixBlock::from_grid(g)
        } else {
            MatrixBlock::from_clipboard("R\tC\nI\tA")
        };
        if let Ok(block) = block {
            let mut d = Draft::new(&self.doc, a, anchor, block, false);
            d.options = MatrixOptions {
                headers,
                replace: true,
                clear_blanks: true,
            };
            d.refresh(&self.doc);
            self.dialog = Some(Dialog::MatrixPaste(Box::new(d)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> (Session, Id, (Id, Id)) {
        let mut p = Project::demo();
        let a = p.add_catalog("Роли").unwrap();
        let b = p.add_catalog("Документы").unwrap();
        let x = p.add_item(a, -1, "Эксперт").unwrap();
        let y = p.add_item(b, -1, "Счёт").unwrap();
        p.add_item(a, -1, "Заказчик").unwrap();
        p.add_item(b, -1, "Акт").unwrap();
        let attr = p.add_column(a, "Вход", "ElementList", b).unwrap();
        p.db.link(attr, x, y, Some("Действует")).unwrap();
        (Session::new(p, true), attr, (x, y))
    }
    #[test]
    fn preview_switching_modes_and_flags_does_not_change_the_document() {
        let (mut doc, a, xy) = sample();
        let src = doc.project().rsf().unwrap();
        let b = MatrixBlock::from_clipboard("R\tC\nI\t×").unwrap();
        let mut d = Draft::new(&doc, a, xy, b, false);
        assert!(d.plan.is_none());
        assert!(d.apply(&mut doc).is_err());
        d.options.headers = false;
        d.refresh(&doc);
        assert_eq!(d.plan.as_ref().unwrap().kept, 1);
        assert_eq!(d.plan.as_ref().unwrap().added, 3);
        d.options.replace = true;
        d.refresh(&doc);
        assert_eq!(doc.project().rsf().unwrap(), src);
        assert_eq!(d.apply(&mut doc).unwrap(), 4);
        let after = doc.project().rsf().unwrap();
        assert_eq!(doc.project().db.matrix_info()[0].links, 4);
        assert!(d.apply(&mut doc).is_err());
        assert!(doc.undo());
        assert_eq!(doc.project().rsf().unwrap(), src);
        assert!(doc.redo());
        assert_eq!(doc.project().rsf().unwrap(), after);
    }
    #[test]
    fn renamed_or_deleted_matrix_invalidates_the_preview() {
        let (mut doc, a, xy) = sample();
        let b = MatrixBlock::from_clipboard("Матрица\tАкт\nЗаказчик\tR").unwrap();
        let mut d = Draft::new(&doc, a, xy, b, true);
        assert!(d.options.headers);
        assert_eq!(d.plan.as_ref().unwrap().added, 1);
        doc.edit("Удаление", |p| p.db.delete_matrices(&[a].into()))
            .unwrap();
        assert!(d.apply(&mut doc).is_err());
        d.refresh(&doc);
        assert!(d.plan.is_none());
    }
    #[test]
    fn editor_handles_paste_even_if_the_command_key_was_already_released() {
        let (doc, a, _) = sample();
        let ctx = Context::default();
        theme::install(&ctx);
        let mut ed = Editor::new(Preferences::default());
        ed.doc = doc;
        ed.switch(View::Matrix);
        ed.select_data_source(a);
        let text = "Матрица\tАкт\nЗаказчик\tR";
        let _ = ctx.run(
            egui::RawInput {
                events: vec![egui::Event::Paste(text.into())],
                ..Default::default()
            },
            |ctx| {
                ed.keys(ctx);
                ed.show_dialog(ctx);
            },
        );
        let Some(Dialog::MatrixPaste(d)) = ed.dialog else {
            panic!()
        };
        assert_eq!(d.plan.unwrap().added, 1);
        assert_eq!(ed.doc.project().db.matrix_info()[0].links, 1);
    }
}
