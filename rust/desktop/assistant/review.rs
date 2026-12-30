use super::*;
use tamus::validate::{Issue, Severity};

pub(super) struct Review {
    pub(super) draft: Workspace,
    pub(super) from_inbox: bool,
    pub(super) entry_count: usize,
    pub(super) doc: Session,
    pub(super) canvas: Canvas,
    board: objects::Board,
    pages: Vec<(Id, String)>,
    issues: Vec<Issue>,
    checking: bool,
    current_issue: Option<usize>,
    reveal_issue: bool,
    details: bool,
    plan_open: bool,
    checks_open: bool,
    tree_filter: String,
    expanded: bool,
}

fn property(key: &str) -> &str {
    match key {
        "title" => "Название",
        "notation" => "Нотация",
        "page" => "Лист",
        "block" => "Блок",
        "arrow" => "Стрелка",
        "name" => "Имя",
        "size" => "Размер",
        "status" => "Статус",
        "custom_status" => "Свой статус",
        "author" => "Автор листа",
        "model_author" => "Автор модели",
        "model_title" => "Модель",
        "description" => "Описание",
        "prefix" => "Префикс",
        "leader" => "Выноска",
        "transparent" => "Прозрачный фон",
        "project" => "Проект",
        "used_at" => "Используется",
        "created" => "Создан",
        "revised" => "Изменён",
        "readers" => "Читатели",
        "date" => "Дата",
        "blocks" => "Блоки",
        "flows" => "Потоки",
        "width" => "Ширина",
        "height" => "Высота",
        "ink" => "Текст",
        "fill" => "Заливка",
        "font" => "Шрифт",
        "bold" => "Полужирный",
        "italic" => "Курсив",
        "line" => "Линия",
        "color" => "Цвет",
        "show_label" => "Подпись",
        "names" => "Работы",
        "transitions" => "Связи",
        "from" => "От",
        "to" => "К",
        "from_block" => "Из блока",
        "to_block" => "В блок",
        "boundary" => "Граница",
        "interfaces" => "Привязки",
        "kind" => "Тип",
        "layout" => "Размещение",
        "position" => "Позиция",
        other => other,
    }
}
fn value(v: &serde_json::Value) -> String {
    use serde_json::Value;
    match v {
        Value::Array(a) => a.iter().map(value).collect::<Vec<_>>().join("  •  "),
        Value::Object(o) => o
            .iter()
            .map(|(k, v)| format!("{} — {}", property(k), value(v)))
            .collect::<Vec<_>>()
            .join(", "),
        Value::String(s) => s.clone(),
        Value::Bool(true) => "Да".into(),
        Value::Bool(false) => "Нет".into(),
        other => other.to_string(),
    }
}
impl Review {
    pub fn new(mut draft: Workspace) -> Self {
        let pages: Vec<_> = draft
            .project()
            .models
            .iter()
            .flat_map(|m| {
                tamus::printing::sheets(m)
                    .into_iter()
                    .map(|p| (p.id, format!("{}  {}", p.code, p.name)))
            })
            .collect();
        let mut doc = Session::new(draft.project().clone(), true);
        if let Some(page) = draft.page() {
            // A new IDEF0 plan opens on its decomposition. A returned edit
            // always opens on the actual sheet the provider worked on.
            let page = if !draft.edits_original() && draft.changes().count() == 1 {
                doc.project()
                    .page(page)
                    .filter(|d| d.notation == Notation::Idef0 && d.blocks.len() == 1)
                    .and_then(|d| d.blocks.first())
                    .filter(|b| doc.project().page(b.id).is_some_and(Page::has_content))
                    .map_or(page, |b| b.id)
            } else {
                page
            };
            if doc.navigate(page) {
                let _ = draft.focus(page);
            }
        }
        Self {
            pages,
            doc,
            issues: draft.issues(),
            draft,
            canvas: Canvas::default(),
            board: objects::Board::default(),
            checking: false,
            current_issue: None,
            reveal_issue: false,
            from_inbox: false,
            entry_count: 0,
            details: false,
            plan_open: false,
            checks_open: false,
            tree_filter: String::new(),
            expanded: true,
        }
    }

    fn name(&self) -> &str {
        self.doc.model().map_or("Черновик", |m| m.name.as_str())
    }
    fn notation(&self) -> &str {
        self.doc.page().map_or("", |p| p.notation.title())
    }
    fn page_name(&self, id: Id) -> &str {
        self.pages
            .iter()
            .find(|p| p.0 == id)
            .map_or("Лист", |p| p.1.as_str())
    }
    pub(super) fn select(&mut self, page: Id, selection: Option<Selection>) {
        if self.doc.page_id() != page {
            if !self.doc.navigate(page) {
                return;
            }
            let _ = self.draft.focus(page);
            self.canvas.stop();
            self.canvas.fit();
        }
        self.doc.select(selection);
        self.details = false;
        if let Some(target) = selection
            && !self.canvas.fitted()
        {
            self.canvas.locate(target);
        }
    }
    fn errors(&self) -> usize {
        self.issues
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .count()
    }
    fn outcome(&self) -> String {
        let errors = self.errors();
        if self.issues.is_empty() {
            "Проверка пройдена".into()
        } else if errors == 0 {
            format!("Проверка · подсказок {}", self.issues.len())
        } else {
            format!(
                "Проверка · ошибок {errors} · подсказок {}",
                self.issues.len() - errors
            )
        }
    }
    fn show_issue(&mut self, index: usize) {
        let issue = &self.issues[index];
        let selection = self
            .doc
            .project()
            .page(issue.page)
            .and_then(|p| checks::target(p, issue));
        self.select(issue.page, selection);
        self.current_issue = Some(index);
        self.reveal_issue = true;
    }
    fn issue_list(&mut self, ui: &mut Ui, panel: bool) {
        let mut target = None;
        if self.issues.is_empty() {
            ui.colored_label(palette().ocean, "Структурных ошибок не обнаружено");
        }
        for (i, issue) in self.issues.iter().enumerate() {
            let color = if issue.severity == Severity::Error {
                palette().danger
            } else {
                palette().amber
            };
            let text = format!(
                "{} · {} · {}",
                issue.severity.title(),
                self.page_name(issue.page),
                issue.message
            );
            let selected = self.current_issue == Some(i);
            let row = ui
                .add(
                    egui::Button::selectable(selected, RichText::new(text).color(color).size(13.))
                        .wrap(),
                )
                .on_hover_text(issue.rule.advice());
            if panel && selected && self.reveal_issue {
                row.scroll_to_me(Some(Align::Center));
                self.reveal_issue = false;
            }
            if row.clicked() {
                target = Some(i);
            }
        }
        if let Some(i) = target {
            self.show_issue(i);
        }
        ui.label(subtle("Смысл диаграммы проверьте вручную."));
    }
    fn changes(&self, ui: &mut Ui) {
        ScrollArea::vertical()
            .id_salt("draft-details")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                Frame::NONE.inner_margin(14).show(ui, |ui| {
                    ui.heading("Изменения в черновике");
                    for (i, (name, args)) in self.draft.changes().enumerate() {
                        ui.separator();
                        ui.label(bold(format!("{}. {}", i + 1, action_label(name)), 15.));
                        if let Some(fields) = args.as_object() {
                            for (key, v) in fields {
                                ui.horizontal_top(|ui| {
                                    ui.add_sized(
                                        [110., 20.],
                                        egui::Label::new(subtle(property(key)))
                                            .halign(Align::Min)
                                            .truncate(),
                                    );
                                    ui.add(egui::Label::new(value(v)).wrap());
                                });
                            }
                        }
                        ui.add_space(6.);
                    }
                });
            });
    }
    fn sheet_list(&mut self, ui: &mut Ui) {
        let page = self.doc.page_id();
        let mut next = page;
        let width = (ui.available_width() - 208.).clamp(72., 250.);
        egui::ComboBox::from_id_salt("review-pages")
            .width(width)
            .truncate()
            .selected_text(self.page_name(page))
            .show_ui(ui, |ui| {
                for (id, label) in &self.pages {
                    ui.selectable_value(&mut next, *id, label);
                }
            });
        if next != page {
            self.select(next, None);
        }
    }
    fn tools(&mut self, ui: &mut Ui, focus: &mut bool) {
        ui.spacing_mut().item_spacing = vec2(4., 0.);
        ui.horizontal_centered(|ui| {
            self.sheet_list(ui);
            let wide = ui.available_width() > 286.;
            let name = if self.details {
                "Лист"
            } else {
                "Изменения"
            };
            if command(
                ui,
                Glyph::Rows,
                if wide { name } else { "" },
                name,
                palette().ink,
                self.details,
            )
            .clicked()
            {
                self.details = !self.details;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if tool(ui, Glyph::Focus, "Фокус на схеме", *focus).clicked() {
                    *focus = !*focus;
                }
                if ui.available_width() > 113.
                    && tool(ui, Glyph::Plus, "Увеличить", false).clicked()
                {
                    self.canvas.zoom(1.2);
                }
                if ui
                    .button(format!("{:.0} %", self.canvas.scale * 100.))
                    .on_hover_text("Весь лист  ·  Ctrl+0")
                    .clicked()
                {
                    self.canvas.fit();
                }
                if ui.available_width() > 31.
                    && tool(ui, Glyph::Minus, "Уменьшить", false).clicked()
                {
                    self.canvas.zoom(1. / 1.2);
                }
                if ui.available_width() > 69. {
                    ui.separator();
                    ui.label(subtle(self.notation()));
                }
            });
        });
    }

    fn tree(&mut self, ui: &mut Ui) {
        use panels::tree_row;
        let c = palette();
        ui.horizontal(|ui| {
            ui.label(bold("Модели", 15.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(bold("Черновик", 13.).color(c.amber))
                    .on_hover_text("Предпросмотр. Проект не изменён.");
            });
        });
        search_box(
            ui,
            &mut self.tree_filter,
            "Поиск по черновику",
            ui.available_width(),
        );
        let filter = self.tree_filter.trim().to_lowercase();
        let mut pick = None;
        let current = self.doc.page_id();
        let selected = self.doc.selected();
        let follow = self.board.leaves.follow(&self.doc);
        ScrollArea::vertical()
            .id_salt("draft-tree")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                if tree_row(
                    ui,
                    0,
                    self.name(),
                    Glyph::File,
                    c.amber,
                    Some(self.expanded),
                    false,
                )
                .clicked()
                {
                    self.expanded = !self.expanded;
                }
                if self.expanded || !filter.is_empty() {
                    for m in &self.doc.project().models {
                        for n in m.tree() {
                            let name = format!("{}  {}", n.code, n.name);
                            if !name.to_lowercase().contains(&filter) {
                                continue;
                            }
                            let sheet =
                                m.pages.get(&n.id).is_some_and(Page::has_content) || m.root == n.id;
                            let active = current == n.id && selected.is_none()
                                || n.parent == current && selected == Some(Selection::Block(n.id));
                            let row = tree_row(
                                ui,
                                1 + n.depth.min(5),
                                &name,
                                Glyph::File,
                                c.success,
                                None,
                                active,
                            );
                            if follow && active && !ui.clip_rect().contains_rect(row.rect) {
                                ui.scroll_to_rect(row.rect, Some(Align::Center));
                            }
                            if row.clicked() {
                                pick = Some(if sheet {
                                    (n.id, None)
                                } else {
                                    (n.parent, Some(Selection::Block(n.id)))
                                });
                            }
                        }
                    }
                }
                if let Some(target) = self.board.leaves.show(ui, &self.doc, &filter, follow) {
                    pick = Some((current, Some(target)));
                }
            });
        if let Some((page, target)) = pick {
            self.select(page, target);
        }
    }
    fn read_only_properties(&mut self, ui: &mut Ui) {
        ui.label(bold("Черновик · только чтение", 14.).color(palette().amber));
        let Some(p) = self.doc.page() else { return };
        let id = self.doc.page_id();
        let title = self.page_name(id).to_string();
        let name = self.name().to_owned();
        let notation = self.notation().to_owned();
        ScrollArea::vertical()
            .id_salt("draft-properties")
            .show(ui, |ui| {
                ui.label(subtle(title));
                if let Some(Selection::Arrow(arrow)) = self.doc.selected()
                    && let Some(a) = p.arrow(arrow)
                {
                    ui.heading(&a.name);
                    if let Some(route) = self.board.objects.route(&self.doc, arrow) {
                        ui.label(subtle(route.kind));
                        for (i, ends) in route.ends.iter().enumerate() {
                            section(
                                ui,
                                if i == 0 {
                                    "Источник"
                                } else {
                                    "Получатель"
                                },
                            );
                            for t in ends {
                                ui.label(objects::terminal_label(t));
                            }
                        }
                    }
                } else if let Some(Selection::Block(block)) = self.doc.selected()
                    && let Some(b) = p.block(block)
                {
                    ui.heading(&b.name);
                    ui.label(subtle(format!(
                        "X {:.1}   Y {:.1}     {:.1} × {:.1}",
                        b.rect.x, b.rect.y, b.rect.w, b.rect.h
                    )));
                } else {
                    ui.heading(name);
                    ui.label(format!(
                        "{}  ·  Блоков {}  ·  Стрелок {}",
                        notation,
                        p.blocks.len(),
                        p.arrows.len()
                    ));
                }
            });
    }
    fn table(&mut self, ctx: &Context) {
        let panel = self.board.panel(ctx, self.checking);
        panel.show(ctx, |ui| {
            self.board.header(ui, &mut self.checking);
            if self.board.collapsed {
                return;
            }
            if self.checking {
                ScrollArea::vertical()
                    .id_salt("draft-validation")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        Frame::NONE
                            .inner_margin(10)
                            .show(ui, |ui| self.issue_list(ui, true));
                    });
            } else if let Some(target) = self.board.read_only_list(ui, &self.doc) {
                self.select(self.doc.page_id(), Some(target));
            }
        });
    }
    fn tabs(&mut self, ui: &mut Ui, project: &str) -> bool {
        let c = palette();
        let mut back = false;
        ui.horizontal(|ui| {
            ui.add_space(5.);
            let compact = ui.available_width() < 555.;
            let size = if compact { 13. } else { 14. };
            if compact {
                ui.spacing_mut().item_spacing.x = 4.;
            }
            let width = (ui.available_width() - 294.).clamp(74., 232.);
            let (r, hit) = ui.allocate_exact_size(vec2(width, TAB_HEIGHT), egui::Sense::click());
            glyph(
                ui.painter(),
                egui::Rect::from_center_size(r.left_center() + vec2(14., 0.), Vec2::splat(18.)),
                c.success,
                Glyph::File,
            );
            label_at(
                ui,
                r.left_center() + vec2(30., 0.),
                r.right() - 3.,
                project,
                size,
                false,
                c.ink,
            );
            selectable_name(&hit, project, false);
            back |= hit
                .on_hover_text(format!("{project}\nПерейти к открытому проекту"))
                .clicked();
            let title = self.page_name(self.doc.page_id());
            let width = ui.available_width().min(347.);
            let (r, hit) = ui.allocate_exact_size(vec2(width, TAB_HEIGHT), egui::Sense::click());
            ui.painter().rect(
                r,
                4.,
                c.board,
                Stroke::new(1_f32, c.edge),
                StrokeKind::Inside,
            );
            let mut end = r.right_center() - vec2(if compact { 15. } else { 22. }, 0.);
            glyph(
                ui.painter(),
                egui::Rect::from_center_size(end, Vec2::splat(15.)),
                c.ink,
                Glyph::Close,
            );
            end.x -= if compact { 16. } else { 21. };
            let tag = ui.painter().text(
                end,
                egui::Align2::RIGHT_CENTER,
                "Черновик",
                FontId::proportional(size),
                c.amber,
            );
            if r.width() > 168. {
                glyph(
                    ui.painter(),
                    egui::Rect::from_center_size(r.left_center() + vec2(16., 0.), Vec2::splat(17.)),
                    c.success,
                    Glyph::File,
                );
                label_at(
                    ui,
                    r.left_center() + vec2(32., 0.),
                    tag.left() - 8.,
                    title,
                    size,
                    true,
                    c.ink,
                );
            }
            selectable_name(&hit, "Черновик", true);
            back |= hit.middle_clicked()
                || (hit.clicked() && hit.interact_pointer_pos().is_some_and(|p| p.x > end.x + 3.));
            hit.on_hover_text(format!(
                "{title}\nЗакрыть предпросмотр · Ctrl+W. Черновик останется в чате."
            ));
        });
        back
    }
    fn canvas(&mut self, ui: &mut Ui, prefs: &Preferences) {
        if self.details {
            self.changes(ui);
            return;
        }
        if let Some(id) = self.canvas.preview(ui, &mut self.doc, prefs.grid) {
            self.select(id, None);
        }
    }
}

impl Chat {
    pub(in crate::desktop) fn has_draft(&self) -> bool {
        self.review.is_some()
    }
    pub(in crate::desktop) fn show_draft(&mut self) {
        if self.has_draft() {
            self.screen = Screen::Review;
        }
    }
    pub(in crate::desktop) fn show_project(&mut self) {
        self.screen = Screen::Chat;
    }
    pub(in crate::desktop) fn draft_tree(&mut self, ui: &mut Ui) {
        if let Some(r) = &mut self.review {
            r.tree(ui);
        }
    }
    pub(in crate::desktop) fn draft_properties(&mut self, ui: &mut Ui) {
        if let Some(r) = &mut self.review {
            r.read_only_properties(ui);
        }
    }
    pub(in crate::desktop) fn draft_status(&mut self, ui: &mut Ui, focus: &mut bool) {
        let Some(r) = &mut self.review else { return };
        ui.horizontal_centered(|ui| {
            let c = if r.errors() > 0 {
                palette().danger
            } else if r.issues.is_empty() {
                palette().success
            } else {
                palette().amber
            };
            if command(ui, Glyph::Check, "Черновик", &r.outcome(), c, false).clicked() {
                r.checking = *focus || !r.checking;
                *focus = false;
                r.details = false;
            }
            ui.separator();
            ui.label(r.notation());
            ui.separator();
            ui.label(subtle(r.page_name(r.doc.page_id())));
            if ui.available_width() > 258. {
                ui.separator();
                ui.label(subtle(r.outcome()).color(c));
            }
        });
    }
    pub(in crate::desktop) fn draft_keys(
        &mut self,
        ctx: &Context,
        mods: egui::Modifiers,
        focus: &mut bool,
    ) {
        let key = |k| ctx.input(|i| i.key_pressed(k));
        if mods.command && key(Key::W) {
            self.show_project();
        } else if let Some(r) = &mut self.review {
            if mods.command && key(Key::Num0) {
                r.canvas.fit();
            }
            if key(Key::Escape) {
                r.details = false;
                r.doc.select(None);
            }
            if key(Key::F8) && !mods.command && !mods.alt {
                *focus = false;
                r.checking = true;
                r.details = false;
                if let Some(i) = checks::next_issue(r.current_issue, r.issues.len(), mods.shift) {
                    r.show_issue(i);
                }
            }
            if key(Key::PageUp)
                && let Some(parent) = r
                    .doc
                    .model()
                    .and_then(|m| m.tree().into_iter().find(|n| n.id == r.doc.page_id()))
                    .map(|n| n.parent)
                && r.doc.project().page(parent).is_some()
            {
                r.select(parent, None);
            }
        }
    }
    pub(super) fn previous_version(&mut self, doc: &Session) -> Result<()> {
        ensure!(!self.busy(), "Сначала завершите запрос");
        let (snapshot, count) = self.previous.last().context("Нет предыдущего варианта")?;
        let mut review = Review::new(snapshot.restore(doc.project())?);
        review.entry_count = *count;
        self.active.entries.push(Entry::Reverted(*count));
        self.review = Some(review);
        self.previous.pop();
        self.show_draft();
        Ok(())
    }
    pub(super) fn reject(&mut self) {
        self.show_project();
        self.review = None;
        self.previous.clear();
        self.active
            .entries
            .push(Entry::Info("Черновик отклонён. Проект не изменён.".into()));
        self.error = None;
    }
    pub(super) fn apply(&mut self, editor: &mut Editor) -> Result<()> {
        ensure!(!self.busy(), "Дождитесь ответа или остановите запрос");
        let review = self.review.as_ref().context("Нет черновика")?;
        ensure!(
            self.screen == Screen::Review,
            "Откройте черновик перед добавлением"
        );
        let page = editor.doc.edit("Изменения из чата", |p| {
            review.draft.apply_to(p)
        })?;
        self.active.entries.push(Entry::Info(
            "Применено. Для сохранения файла нажмите «Сохранить».".into(),
        ));
        editor.go_tab(page, None, true);
        editor.canvas.fit();
        editor.checks.open = !review.issues.is_empty();
        editor.notify("Изменения из чата применены. Их можно отменить одним действием.");
        self.show_project();
        self.review = None;
        self.previous.clear();
        self.error = None;
        Ok(())
    }
}

impl Editor {
    pub(in crate::desktop) fn check_draft(&mut self) {
        if let Some(r) = &mut self.chat.review {
            self.board.focus = false;
            r.checking = true;
            r.details = false;
        }
    }

    pub(in crate::desktop) fn in_draft(&self) -> bool {
        self.view == View::Diagram && self.chat.screen == Screen::Review && self.chat.has_draft()
    }

    pub(in crate::desktop) fn draft_workspace(&mut self, ctx: &Context) {
        use egui::{CentralPanel, TopBottomPanel};
        let project = self
            .doc
            .model()
            .and_then(|m| m.tree().into_iter().find(|n| n.id == self.doc.page_id()))
            .map(|n| format!("{}  {}", n.code, n.name))
            .unwrap_or_else(|| self.display_name());
        let Some(r) = &mut self.chat.review else {
            return;
        };
        if !self.board.focus {
            r.table(ctx);
        }
        let back = TopBottomPanel::top("draft-tabs")
            .frame(panels::panel(palette().paper, 0, 2))
            .show(ctx, |ui| r.tabs(ui, &project))
            .inner;
        TopBottomPanel::top("draft-tools")
            .exact_height(39.)
            .frame(panels::panel(palette().paper, 9, 3))
            .show(ctx, |ui| r.tools(ui, &mut self.board.focus));
        CentralPanel::default()
            .frame(Frame::NONE.fill(palette().board))
            .show(ctx, |ui| r.canvas(ui, &self.prefs));
        if back {
            self.chat.show_project();
        }
    }
}

fn step(ui: &mut Ui, open: &mut bool, label: &str, color: Color) {
    let c = palette();
    let (r, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 31.), egui::Sense::click());
    selectable_name(&hit, label, *open);
    ui.painter().rect(
        r,
        6.,
        color.gamma_multiply(if hit.hovered() { 0.15 } else { 0.07 }),
        Stroke::new(
            1_f32,
            color.gamma_multiply(if hit.has_focus() { 0.9 } else { 0.38 }),
        ),
        StrokeKind::Inside,
    );
    glyph(
        ui.painter(),
        egui::Rect::from_center_size(r.left_center() + vec2(23., 0.), Vec2::splat(18.)),
        color,
        if color == c.success {
            Glyph::Check
        } else {
            Glyph::Rows
        },
    );
    glyph(
        ui.painter(),
        egui::Rect::from_center_size(r.right_center() - vec2(17., 0.), Vec2::splat(15.)),
        c.ink,
        if *open {
            Glyph::Collapse
        } else {
            Glyph::Expand
        },
    );
    label_at(
        ui,
        r.left_center() + vec2(45., 0.),
        r.right() - 31.,
        label,
        14.,
        false,
        c.ink,
    );
    if hit
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        *open = !*open;
    }
}

#[derive(Default, Copy, Clone, PartialEq, Eq)]
pub(super) enum ResponseAction {
    #[default]
    None,
    Preview,
    Apply,
    Reject,
    Refine,
    Previous,
    Retry,
}

impl Review {
    pub(super) fn steps(&mut self, ui: &mut Ui) -> ResponseAction {
        let c = palette();
        let mut action = ResponseAction::None;
        let label = if self.draft.edits_original() {
            "Изменения подготовлены"
        } else {
            "План составлен"
        };
        step(ui, &mut self.plan_open, label, c.success);
        if self.plan_open {
            ui.label(subtle(format!(
                "Листов {}   ·   Изменений {}",
                self.pages.len(),
                self.draft.changes().count()
            )));
            if ui.link("Проверить изменения").clicked() {
                self.details = true;
                action = ResponseAction::Preview;
            }
        }
        let color = if self.errors() > 0 {
            c.danger
        } else if !self.issues.is_empty() {
            c.amber
        } else {
            c.success
        };
        let outcome = self.outcome();
        step(ui, &mut self.checks_open, &outcome, color);
        if self.checks_open {
            self.issue_list(ui, false);
        }
        ui.add_space(2.);
        action
    }
    fn card_title(&self, ui: &mut Ui) -> bool {
        let c = palette();
        let (r, hit) =
            ui.allocate_exact_size(vec2(ui.available_width(), 27.), egui::Sense::click());
        hit.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, hit.enabled(), "Открыть черновик")
        });
        glyph(
            ui.painter(),
            egui::Rect::from_center_size(r.left_center() + vec2(14., 0.), Vec2::splat(18.)),
            c.ink,
            Glyph::File,
        );
        let tag = ui.painter().text(
            r.right_center() - vec2(3., 0.),
            egui::Align2::RIGHT_CENTER,
            self.notation(),
            FontId::proportional(13.),
            c.muted,
        );
        label_at(
            ui,
            r.left_center() + vec2(35., 0.),
            tag.left() - 10.,
            self.name(),
            15.,
            true,
            c.ink,
        );
        hit.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("Открыть черновик · {}", self.name()))
            .clicked()
    }

    fn card_row(ui: &mut Ui, code: &str, block: &tamus::Block, active: bool) -> bool {
        let c = palette();
        let (r, hit) =
            ui.allocate_exact_size(vec2(ui.available_width(), 32.), egui::Sense::click());
        if !ui.is_rect_visible(r) {
            return false;
        }
        let name = block.name.replace(['\r', '\n'], " ");
        let label = format!("{code}  {name}");
        selectable_name(&hit, &label, active);
        if active || hit.hovered() || hit.has_focus() {
            let border = if active || hit.has_focus() {
                c.accent
            } else {
                c.line
            };
            ui.painter().rect(
                r,
                5.,
                if active { c.select } else { c.board },
                Stroke::new(1_f32, border),
                StrokeKind::Inside,
            );
        }
        glyph(
            ui.painter(),
            egui::Rect::from_center_size(r.left_center() + vec2(22., 0.), Vec2::splat(18.)),
            c.success,
            objects::block_glyph(block),
        );
        label_at(
            ui,
            r.left_center() + vec2(42., 0.),
            r.left() + 89.,
            code,
            14.,
            false,
            c.ink,
        );
        label_at(
            ui,
            r.left_center() + vec2(91., 0.),
            r.right() - 30.,
            &name,
            14.,
            false,
            c.ink,
        );
        if active {
            glyph(
                ui.painter(),
                egui::Rect::from_center_size(r.right_center() - vec2(16., 0.), Vec2::splat(17.)),
                c.accent,
                Glyph::Target,
            );
        }
        hit.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{label} · Показать на схеме"))
            .clicked()
    }

    fn card_actions(
        &mut self,
        ui: &mut Ui,
        preview: bool,
        refine: bool,
        action: &mut ResponseAction,
    ) {
        ui.horizontal(|ui| {
            if !refine {
                if ui.button("Отклонить").clicked() {
                    *action = ResponseAction::Reject;
                }
            } else if ui
                .add(egui::Button::new("Уточнить").frame(false))
                .on_hover_text("Опишите, что изменить в этом варианте")
                .clicked()
            {
                *action = ResponseAction::Refine;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let width = ui.available_width();
                if !preview {
                    let label = if width >= 176. {
                        "Открыть черновик"
                    } else {
                        "Открыть"
                    };
                    if dialog_button(ui, None, label, true).clicked() {
                        self.details = false;
                        *action = ResponseAction::Preview;
                    }
                    return;
                }
                let attached = self.draft.edits_original();
                let (name, short, min) = if attached {
                    ("Применить изменения", "Применить", 201.)
                } else {
                    ("Добавить модель", "Добавить", 160.)
                };
                let label = if width < min { short } else { name };
                let icon = (!attached && width >= min + 26.).then_some(Glyph::Plus);
                if dialog_button(ui, icon, label, true)
                    .on_hover_text("Применить просмотренный черновик одним действием")
                    .clicked()
                {
                    *action = ResponseAction::Apply;
                }
            });
        });
    }

    pub(super) fn card(
        &mut self,
        ui: &mut Ui,
        preview: bool,
        history: bool,
        refine: bool,
    ) -> ResponseAction {
        let c = palette();
        let mut action = ResponseAction::None;
        let mut select = None;
        let page = self.doc.page_id();
        let current = self.doc.selected();
        Frame::NONE
            .fill(c.base)
            .inner_margin(egui::Margin::symmetric(10, 9))
            .stroke(Stroke::new(1_f32, c.edge))
            .corner_radius(8)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.;
                if self.card_title(ui) {
                    self.details = false;
                    action = ResponseAction::Preview;
                }
                ui.separator();
                if let Some(sheet) = self.doc.page() {
                    let codes = self.board.objects.codes(&self.doc);
                    for b in &sheet.blocks {
                        let code = codes
                            .get(&b.id)
                            .cloned()
                            .unwrap_or_else(|| format!("#{}", b.id));
                        let target = Selection::Block(b.id);
                        let active = preview && current == Some(target);
                        if Self::card_row(ui, &code, b, active) {
                            select = Some(target);
                        }
                    }
                    if sheet.blocks.is_empty() {
                        ui.label(subtle("На этом листе нет блоков"));
                    }
                }
                if self.draft.edits_original() || self.from_inbox || history {
                    ui.horizontal_wrapped(|ui| {
                        if !self.from_inbox
                            && self.draft.edits_original()
                            && ui.link("Проверить изменения").clicked()
                        {
                            self.details = true;
                            action = ResponseAction::Preview;
                        }
                        if history && ui.link("Предыдущий вариант").clicked() {
                            action = ResponseAction::Previous;
                        }
                        if self.from_inbox {
                            ui.label(subtle("Входящий черновик MCP"));
                        }
                    });
                }
                ui.separator();
                self.card_actions(ui, preview, refine, &mut action);
            });
        if let Some(target) = select {
            self.select(page, Some(target));
            action = ResponseAction::Preview;
        }
        action
    }
}
