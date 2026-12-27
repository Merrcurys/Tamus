//! Clipboard / workbook review. Only this last screen may apply a patch.
//! Comparing the session revision also protects changes outside the matrix.
use super::*;
use egui::{Label, Modifiers};
use tamus::tabular::{MatrixBlock, MatrixOptions, MatrixPlan};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Mode {
    Clipboard,
    File,
    Fill,
    Remove,
}
pub(in crate::desktop) struct Draft {
    revision: u64,
    attribute: Id,
    anchor: (Id, Id),
    mode: Mode,
    axes: MatrixAxes,
    source: Option<Box<super::super::WorkbookDraft>>,
    options: MatrixOptions,
    block: MatrixBlock,
    plan: Option<MatrixPlan>,
    error: String,
}

impl Draft {
    fn new(
        doc: &Session,
        attribute: Id,
        anchor: (Id, Id),
        block: MatrixBlock,
        file: bool,
        axes: MatrixAxes,
    ) -> Self {
        Self::for_mode(
            doc,
            attribute,
            anchor,
            block,
            if file { Mode::File } else { Mode::Clipboard },
            axes,
        )
    }
    fn for_mode(
        doc: &Session,
        attribute: Id,
        anchor: (Id, Id),
        block: MatrixBlock,
        mode: Mode,
        axes: MatrixAxes,
    ) -> Self {
        let (rows, cols) = block.dimensions();
        let options = MatrixOptions {
            headers: mode == Mode::File || (mode == Mode::Clipboard && rows >= 2 && cols >= 2),
            clear_blanks: mode == Mode::Remove,
            replace: false,
        };
        let mut d = Self {
            revision: doc.revision(),
            attribute,
            anchor,
            mode,
            axes,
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
            .plan_view(db, self.attribute, self.anchor, self.options, self.axes)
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
fn view(ui: &mut Ui, db: &tamus::Database, plan: &MatrixPlan, height: f32, axes: MatrixAxes) {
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
                let (x, y) = axes.orient(change.pair);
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
        let mut d = Draft::new(&self.doc, a, (-1, -1), block, true, self.catalog.axes(a));
        d.source = Some(Box::new(source));
        self.dialog = Some(Dialog::MatrixPaste(Box::new(d)));
    }
    fn place_paste(&mut self, a: Id, anchor: (Id, Id), block: MatrixBlock, file: bool) {
        self.dialog = Some(Dialog::MatrixPaste(Box::new(Draft::new(
            &self.doc,
            a,
            anchor,
            block,
            file,
            self.catalog.axes(a),
        ))));
    }
    pub(super) fn review_range(
        &mut self,
        a: Id,
        origin: (Id, Id),
        (rows, cols): (usize, usize),
        remove: bool,
    ) {
        let tag = (!remove).then_some(self.catalog.connection.as_str());
        let block = MatrixBlock::from_values(rows, cols, |_, _| tag);
        if let Some(b) = self.result(block) {
            let mode = if remove { Mode::Remove } else { Mode::Fill };
            let d = Draft::for_mode(&self.doc, a, origin, b, mode, self.catalog.axes(a));
            self.dialog = Some(Dialog::MatrixPaste(Box::new(d)));
        }
    }
    pub(super) fn receive_matrix_paste(&mut self, a: Id, origin: Option<(Id, Id)>, text: &str) {
        let Some(anchor) = origin else {
            self.notify("Сначала выберите ячейку матрицы");
            return;
        };
        if let Some(block) = self.result(MatrixBlock::from_clipboard(text)) {
            self.place_paste(a, anchor, block, false);
        }
    }
    pub(in crate::desktop) fn copy_matrix(&mut self, ctx: &Context, all: bool) {
        let a = self.catalog.projection;
        let db = &self.doc.project().db;
        let area = self
            .catalog
            .matrix
            .as_ref()
            .filter(|v| v.attribute == a && v.revision == self.doc.revision())
            .and_then(|v| self.catalog.grid.area(v));
        let all = all || area.is_some_and(|s| s.all);
        let result = if all {
            Grid::matrix_view(db, a, self.catalog.axes(a))
                .and_then(MatrixBlock::from_grid)
                .and_then(|b| b.clipboard())
        } else if let Some((x, y)) = self.catalog.grid.pair
            && let Some(view) = self
                .catalog
                .matrix
                .as_ref()
                .filter(|v| v.attribute == a && v.revision == self.doc.revision())
        {
            if let Some(area) = area {
                area.copy(view)
            } else {
                MatrixBlock::cell(view.value(x, y))
            }
        } else {
            self.notify("Сначала выберите ячейку");
            return;
        };
        if let Some(text) = self.result(result) {
            if text.is_empty() {
                self.notify("В ячейке нет связи. Буфер остался без изменений.");
                return;
            }
            ctx.copy_text(text);
            if all {
                self.notify("Матрица скопирована с заголовками");
            } else if let Some(area) = area {
                let (rows, cols) = area.dimensions();
                self.notify(format!("Скопировано · {rows} × {cols}"));
            } else {
                self.notify("Связь скопирована");
            }
        }
    }
    pub(in crate::desktop::catalog) fn exchange(&mut self, ui: &mut Ui) {
        ui.menu_button("Обмен", |ui| {
            let range = self
                .catalog
                .matrix
                .as_ref()
                .filter(|v| {
                    v.attribute == self.catalog.projection && v.revision == self.doc.revision()
                })
                .and_then(|v| self.catalog.grid.area(v));
            if ui
                .button(if range.is_some() {
                    "Скопировать выделение"
                } else {
                    "Скопировать ячейку"
                })
                .clicked()
            {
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
                self.request_matrix_paste(ui.ctx());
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
            ui.heading(match d.mode {
                Mode::Fill => "Заполнить выделение",
                Mode::Remove => "Снять связи",
                _ => "Вставка связей",
            });
            ui.add(Label::new(subtle(format!("{attr} · {rows} × {cols}"))).truncate());
        });
        let old = d.options;
        let old_axes = d.axes;
        if d.mode == Mode::File {
            ui.horizontal_wrapped(|ui| {
                ui.label(subtle("Порядок в файле"));
                ui.selectable_value(&mut d.axes, MatrixAxes::Original, "Исходный");
                ui.selectable_value(&mut d.axes, MatrixAxes::Transposed, "Оси поменяны");
            });
        }
        if d.mode == Mode::Clipboard {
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
        if d.mode == Mode::Remove {
            ui.label(
                "Только перечисленные связи будут сняты. Записи в классификаторах сохранятся.",
            );
        } else {
            if d.mode == Mode::Fill {
                ui.label(subtle(
                    "Для всех новых связей используется метка из поля над матрицей.",
                ));
            }
            ui.checkbox(&mut d.options.replace, "Заменять существующие метки");
            if d.mode != Mode::Fill {
                ui.checkbox(
                    &mut d.options.clear_blanks,
                    "Снимать связи в пустых ячейках",
                );
            }
        }
        if old_axes != d.axes
            || old != d.options
            || (d.revision != self.doc.revision() && d.plan.is_some())
        {
            d.refresh(&self.doc);
        }
        ui.separator();
        if let Some(plan) = &d.plan {
            view(ui, db, plan, h, d.axes);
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
                .add_enabled_ui(allow, |ui| {
                    primary(
                        ui,
                        if d.mode == Mode::Remove {
                            "Снять связи"
                        } else {
                            "Применить"
                        },
                    )
                    .clicked()
                })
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
        let Ok(grid) = Grid::matrix_view(&self.doc.project().db, a, self.catalog.axes(a)) else {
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
            let mut d = Draft::new(&self.doc, a, anchor, block, false, self.catalog.axes(a));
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
    fn stroke(key: Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            modifiers,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
        }
    }
    fn editor() -> (Context, Editor, Id) {
        let (doc, a, _) = sample();
        let ctx = Context::default();
        theme::install(&ctx);
        let mut ed = Editor::new(Preferences::default());
        ed.doc = doc;
        ed.switch(View::Matrix);
        ed.select_data_source(a);
        (ctx, ed, a)
    }
    fn keys(ctx: &Context, ed: &mut Editor, events: Vec<egui::Event>) -> Option<String> {
        ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| ed.keys(ctx),
        )
        .platform_output
        .commands
        .into_iter()
        .find_map(|e| {
            if let egui::OutputCommand::CopyText(s) = e {
                Some(s)
            } else {
                None
            }
        })
    }
    #[test]
    fn paste_apply_save_and_history_in_one_slow_frame_reopen_exactly() {
        let (ctx, mut ed, _) = editor();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Задачи.rsf");
        ed.file = Some(path.clone());
        ed.working = Some(tamus::working::WorkingCopy::save_as_rsf(&path, ed.project()).unwrap());
        let saved_links = || {
            tamus::working::WorkingCopy::open(&path)
                .unwrap()
                .0
                .db
                .matrix_info()[0]
                .links
        };
        let command = |key| stroke(key, Modifiers::COMMAND);
        let frame = |ed: &mut Editor, events| {
            let mut input = egui::RawInput {
                events,
                focused: true,
                ..Default::default()
            };
            eframe::App::raw_input_hook(ed, &ctx, &mut input);
            let _ = ctx.run(input, |ctx| {
                ed.keys(ctx);
                ed.show_dialog(ctx);
            });
        };
        frame(
            &mut ed,
            vec![
                egui::Event::Paste("Матрица\tАкт\nЗаказчик\tR".into()),
                command(Key::Enter),
                command(Key::S),
            ],
        );
        assert!(matches!(ed.dialog, Some(Dialog::MatrixPaste(_))));
        assert_eq!(saved_links(), 1);
        frame(
            &mut ed,
            vec![
                command(Key::Z),
                command(Key::S),
                command(Key::Y),
                command(Key::S),
            ],
        );
        assert!(ed.dialog.is_none());
        assert!(ed.doc.dirty());
        assert_eq!(saved_links(), 1);
        for links in [2, 1, 2] {
            frame(&mut ed, vec![]);
            assert_eq!(saved_links(), links);
            assert!(!ed.doc.dirty());
            if ed.ordered.has_pending() {
                frame(&mut ed, vec![]);
                assert!(ed.doc.dirty());
                assert_eq!(saved_links(), links);
            }
        }
        assert!(!ed.ordered.has_pending());
    }
    #[test]
    fn menu_selects_and_reviews_without_touching_a_hidden_diagram_or_a_stale_pair() {
        let (ctx, mut ed, _) = editor();
        let before = ed.project().rsf().unwrap();
        keys(&ctx, &mut ed, vec![]);
        assert!(ed.matrix_ready());
        ed.select_matrix();
        assert!(
            ed.catalog
                .grid
                .area(ed.catalog.matrix.as_ref().unwrap())
                .unwrap()
                .all
        );
        ed.remove_matrix_range();
        let Some(Dialog::MatrixPaste(d)) = ed.dialog.take() else {
            panic!()
        };
        assert_eq!(d.plan.unwrap().removed, 1);
        assert_eq!(ed.doc.project().rsf().unwrap(), before);
        ed.catalog.mode = ProjectionMode::Pair;
        assert!(!ed.matrix_ready());
        ed.remove_matrix_range();
        assert!(ed.dialog.is_none());
        ed.catalog.mode = ProjectionMode::Grid;
        ed.doc
            .edit("Изменить", |p| p.add_catalog("Реестр"))
            .unwrap();
        assert!(!ed.matrix_ready());
        ed.remove_matrix_range();
        assert!(ed.dialog.is_none());
    }
    #[test]
    fn swapping_axes_preserves_the_selection_and_writes_only_the_displayed_link() {
        use egui::{Event::Copy, Modifiers as M};
        let (ctx, mut ed, a) = editor();
        let before = ed.project().rsf().unwrap();
        keys(&ctx, &mut ed, vec![stroke(Key::ArrowDown, M::SHIFT)]);
        let (x, y) = ed.catalog.grid.pair.unwrap();
        let rev = ed.doc.revision();
        ed.catalog.flip(a);
        assert_eq!(ed.doc.revision(), rev);
        assert_eq!(ed.catalog.grid.pair, Some((y, x)));
        assert_eq!(keys(&ctx, &mut ed, vec![Copy]).unwrap(), "Действует\t");
        let p = ed.catalog.matrix.as_ref().unwrap();
        assert_eq!(ed.catalog.grid.area(p).unwrap().dimensions(), (1, 2));
        let copy = keys(&ctx, &mut ed, vec![stroke(Key::A, M::COMMAND), Copy]).unwrap();
        assert_eq!(
            copy,
            MatrixBlock::from_grid(
                Grid::matrix_view(&ed.project().db, a, MatrixAxes::Transposed).unwrap()
            )
            .unwrap()
            .clipboard()
            .unwrap()
        );
        assert_eq!(ed.project().rsf().unwrap(), before);
        keys(
            &ctx,
            &mut ed,
            vec![
                stroke(Key::Escape, M::NONE),
                egui::Event::Paste("Проверить".into()),
            ],
        );
        let Some(Dialog::MatrixPaste(d)) = ed.dialog.take() else {
            panic!()
        };
        assert_eq!(d.plan.as_ref().unwrap().changes()[0].pair, (x, y));
        assert_eq!(d.apply(&mut ed.doc).unwrap(), 1);
        assert_eq!(
            Grid::matrix(&ed.project().db, a).unwrap().rows[1][1],
            "Проверить"
        );
        assert!(ed.doc.undo());
        ed.catalog.connection = "R".into();
        keys(&ctx, &mut ed, vec![stroke(Key::Space, M::NONE)]);
        assert_eq!(Grid::matrix(&ed.project().db, a).unwrap().rows[1][1], "R");
        keys(&ctx, &mut ed, vec![stroke(Key::F2, M::NONE)]);
        let Some(Dialog::Data(Form::Link { pair, text, .. })) = ed.dialog.take() else {
            panic!()
        };
        assert_eq!(pair, (x, y));
        assert_eq!(text, "R");
        ed.catalog.flip(a);
        assert_eq!(ed.catalog.grid.pair, Some((x, y)));
        assert!(ed.doc.undo());
        assert_eq!(ed.project().rsf().unwrap(), before);
    }
    #[test]
    fn fast_select_all_copy_uses_headers_but_subranges_only_copy_their_cells() {
        use egui::{Event::Copy, Modifiers as M};
        let (ctx, mut ed, a) = editor();
        let before = ed.project().rsf().unwrap();
        let all = keys(&ctx, &mut ed, vec![stroke(Key::A, M::COMMAND), Copy]).unwrap();
        assert_eq!(
            all,
            MatrixBlock::from_grid(Grid::matrix(&ed.project().db, a).unwrap())
                .unwrap()
                .clipboard()
                .unwrap()
        );
        assert_eq!(
            keys(&ctx, &mut ed, vec![stroke(Key::Escape, M::NONE), Copy]).unwrap(),
            "Действует"
        );
        let s = keys(
            &ctx,
            &mut ed,
            vec![
                stroke(Key::ArrowDown, M::SHIFT),
                stroke(Key::ArrowRight, M::SHIFT),
                Copy,
            ],
        )
        .unwrap();
        assert_eq!(s, "Действует\t\r\n\t");
        let v = ed.catalog.matrix.as_ref().unwrap();
        assert_eq!(ed.catalog.grid.area(v).unwrap().dimensions(), (2, 2));
        assert_eq!(ed.project().rsf().unwrap(), before);
        ed.doc
            .edit("Изменить", |p| p.add_catalog("Реестр"))
            .unwrap();
        keys(&ctx, &mut ed, vec![]);
        assert!(
            ed.catalog
                .grid
                .area(ed.catalog.matrix.as_ref().unwrap())
                .is_none()
        );
    }
    #[test]
    fn reversing_a_range_and_deleting_requires_confirmation_and_one_undo() {
        use egui::Modifiers as M;
        let (ctx, mut ed, _) = editor();
        let before = ed.project().rsf().unwrap();
        keys(
            &ctx,
            &mut ed,
            vec![
                stroke(Key::End, M::COMMAND),
                stroke(Key::ArrowLeft, M::SHIFT),
                stroke(Key::ArrowUp, M::SHIFT),
                stroke(Key::Delete, M::NONE),
            ],
        );
        assert_eq!(ed.project().rsf().unwrap(), before);
        let Some(Dialog::MatrixPaste(d)) = ed.dialog.take() else {
            panic!()
        };
        assert!(d.mode == Mode::Remove);
        assert!(d.options.clear_blanks && !d.options.headers);
        assert_eq!(d.plan.as_ref().unwrap().removed, 1);
        assert_eq!(d.apply(&mut ed.doc).unwrap(), 1);
        assert_eq!(ed.project().db.matrix_info()[0].links, 0);
        assert!(ed.doc.undo());
        assert_eq!(ed.project().rsf().unwrap(), before);
    }
    #[test]
    fn filling_a_selection_keeps_existing_labels_unless_replacement_is_requested() {
        use egui::Modifiers as M;
        let (ctx, mut ed, a) = editor();
        ed.catalog.connection = "R".into();
        keys(
            &ctx,
            &mut ed,
            vec![stroke(Key::A, M::COMMAND), stroke(Key::Space, M::NONE)],
        );
        let Some(Dialog::MatrixPaste(d)) = ed.dialog.take() else {
            panic!()
        };
        assert!(d.mode == Mode::Fill);
        assert_eq!(d.plan.as_ref().unwrap().kept, 1);
        assert_eq!(d.apply(&mut ed.doc).unwrap(), 3);
        let rows = Grid::matrix(&ed.project().db, a).unwrap().rows;
        assert_eq!(rows[0][1], "Действует");
        assert_eq!(rows[1][1], "R");
    }
    #[test]
    fn paste_into_a_selection_uses_the_top_left_corner_even_when_the_cursor_is_below() {
        use egui::Modifiers as M;
        let (ctx, mut ed, _) = editor();
        keys(
            &ctx,
            &mut ed,
            vec![
                stroke(Key::ArrowDown, M::SHIFT),
                egui::Event::Paste("R\nA".into()),
            ],
        );
        let Some(Dialog::MatrixPaste(d)) = ed.dialog.take() else {
            panic!()
        };
        assert_eq!(d.plan.as_ref().unwrap().added, 1);
        assert_eq!(d.plan.as_ref().unwrap().kept, 1);
    }
    #[test]
    fn preview_switching_modes_and_flags_does_not_change_the_document() {
        let (mut doc, a, xy) = sample();
        let src = doc.project().rsf().unwrap();
        let b = MatrixBlock::from_clipboard("R\tC\nI\t×").unwrap();
        let mut d = Draft::new(&doc, a, xy, b, false, MatrixAxes::Original);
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
        let mut d = Draft::new(&doc, a, xy, b, true, MatrixAxes::Original);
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
