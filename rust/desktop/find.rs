//! Project-wide search and the lightweight command menu share the same
//! index and matching logic. Only rows in the scroll viewport are drawn.
use super::*;
use egui::{Align, Align2, Frame, Layout, ScrollArea, Sense, TextEdit};
use tamus::search::{Group, Hit, Index, Match, Query, Target};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Action {
    Open,
    Create,
    SaveAs,
    Undo,
    Redo,
    Search,
    Checks,
    NextIssue,
    Diagrams,
    FoldAll(bool),
    Locate,
    Navigator,
    Versions,
    Team,
    Catalogs,
    Exchange(bool),
    ImportH2,
    Matrix,
    Reports,
    Console,
    Modules,
    Charts,
    Reflow,
    SeparateLines,
    CenterArrows,
    Leader,
    RamusKeys(bool),
    Dates,
    Processes,
    Trace,
    Fit,
    Print,
    ExportPdf,
    ExportHtml,
    ProgramOptions,
    ProjectOptions,
    Browser,
    Preview,
    Appearance(egui::ThemePreference),
    Help,
}
#[derive(Clone, Copy)]
struct Command {
    action: Action,
    label: &'static str,
    keywords: &'static str,
    key: &'static str,
    icon: Glyph,
}
impl Command {
    fn all(doc: &Session) -> Vec<Self> {
        use Action::*;
        let diagram = doc.page().is_some();
        let mut commands = vec![];
        let mut add = |allowed, action, label, keywords, key, icon| {
            if allowed {
                commands.push(Self {
                    action,
                    label,
                    keywords,
                    key,
                    icon,
                })
            }
        };
        add(
            true,
            Search,
            "Найти в проекте",
            "поиск найти слово search find",
            "Ctrl+F",
            Glyph::Search,
        );
        add(
            true,
            Checks,
            "Проверить проект",
            "ошибки замечания диагностика check",
            "",
            Glyph::Check,
        );
        add(
            diagram,
            NextIssue,
            "Следующее замечание на листе",
            "ошибки проверка диагностика check",
            "F8",
            Glyph::Check,
        );
        add(
            diagram,
            Diagrams,
            "Перейти к диаграмме",
            "модель схема лист IDEF0 DFD",
            "",
            Glyph::Tree,
        );
        for (command, label, words) in [
            (
                FoldAll(true),
                "Свернуть все ветки моделей",
                "дерево папки collapse",
            ),
            (
                FoldAll(false),
                "Развернуть все ветки моделей",
                "дерево папки expand",
            ),
            (
                Locate,
                "Показать текущее место в дереве",
                "найти блок текущий лист модель locate",
            ),
        ] {
            add(diagram, command, label, words, "", Glyph::Tree);
        }
        add(
            true,
            Team,
            "Совместная работа",
            "общий проект сервер команда опубликовать team",
            "Ctrl+Shift+J",
            Glyph::Links,
        );
        add(
            true,
            Versions,
            "История версий",
            "история сохранения сравнить восстановить версии diff history",
            "Ctrl+Shift+H",
            Glyph::Undo,
        );
        add(
            true,
            Navigator,
            "Открыть навигатор",
            "связи карточка карта путь ссылки зависимость links",
            "F4",
            Glyph::Links,
        );
        add(
            true,
            Catalogs,
            "Открыть классификаторы",
            "таблицы данные справочник классификатор catalog",
            "",
            Glyph::Rows,
        );
        add(
            true,
            ImportH2,
            "Перенести проект из H2",
            "выгрузка импорт база данных sql h2 ramus rsf",
            "",
            Glyph::Folder,
        );
        add(
            true,
            Exchange(true),
            "Импорт классификаторов",
            "из файла обмен данными справочник rsf import",
            "",
            Glyph::Rows,
        );
        add(
            !doc.project().catalogs().is_empty(),
            Exchange(false),
            "Экспорт классификаторов",
            "выбранные записи в файл rsf export",
            "",
            Glyph::Rows,
        );
        add(
            true,
            Matrix,
            "Показать матрицы",
            "проекции связи матрица matrix RACI",
            "",
            Glyph::Matrix,
        );
        add(
            true,
            Console,
            "Выполнить команду",
            "консоль скрипт JS JavaScript запустить команда файл строки",
            "",
            Glyph::Report,
        );
        add(
            true,
            Modules,
            "Функции проекта",
            "формула модуль JavaScript js функция",
            "",
            Glyph::Report,
        );
        add(
            true,
            Reports,
            "Перейти к отчётам",
            "report отчёт отчёты",
            "",
            Glyph::Report,
        );
        add(
            true,
            Charts,
            "Открыть графики",
            "набор графиков chart",
            "",
            Glyph::Chart,
        );
        add(
            matches!(doc.selected(), Some(Selection::Arrow(_))),
            Trace,
            "Проследить поток",
            "стрелка путь откуда куда источник получатели trace",
            "F6",
            Glyph::Arrow,
        );
        add(
            diagram,
            Fit,
            "Показать лист целиком",
            "масштаб вписать zoom fit",
            "Ctrl+0",
            Glyph::Fit,
        );
        add(
            diagram,
            Processes,
            "Добавить процессы из списка",
            "таблица вставить блоки Excel TSV буфер список",
            "",
            Glyph::Rows,
        );
        add(
            diagram,
            Leader,
            "Поставить выноску подписи",
            "стрелка тильда зигзаг привязка leader squiggle",
            "",
            Glyph::Leader,
        );
        add(
            diagram,
            Dates,
            "Изменить даты модели и листа",
            "создание ревизия рамка штамп дата",
            "",
            Glyph::Rows,
        );
        for (ramus, label, keys) in [
            (
                true,
                "Включить классические клавиши",
                "раскладка сочетания горячие клавиши ramus z x c v b n",
            ),
            (
                false,
                "Включить клавиши Tamus",
                "раскладка сочетания горячие клавиши v b a l t g",
            ),
        ] {
            add(true, RamusKeys(ramus), label, keys, "", Glyph::Select);
        }
        add(
            diagram,
            CenterArrows,
            "Центрировать все стрелки",
            "выравнивание равномерно распределить точки подключения центрование порты ramus",
            "Alt+C",
            Glyph::Arrow,
        );
        add(
            diagram,
            SeparateLines,
            "Развести линии стрелок",
            "наложение совпадают вместе пересечение маршруты параллельно сливаются lanes",
            "",
            Glyph::Arrow,
        );
        add(
            diagram,
            Reflow,
            "Разместить подписи стрелок заново",
            "автоматически выноски расставить текст reflow",
            "",
            Glyph::Arrow,
        );
        add(
            diagram,
            Print,
            "Предпросмотр и печать",
            "принтер ветка выбранные листы print pdf",
            "Ctrl+P",
            Glyph::Report,
        );
        add(
            diagram,
            ExportPdf,
            "Экспорт модели в PDF",
            "печать все листы print",
            "",
            Glyph::Report,
        );
        add(
            true,
            ProgramOptions,
            "Настройки Tamus",
            "параметры программы приложение сервер таблицы цвета оформление шрифт блоки",
            "Ctrl+,",
            Glyph::Display,
        );
        add(
            diagram,
            ProjectOptions,
            "Параметры проекта",
            "формат A4 A3 размер листов статус читатели автор префикс масштаб",
            "",
            Glyph::Tree,
        );
        add(
            true,
            Browser,
            "Просмотр страниц",
            "встроенный браузер проект сайт назад вперёд ссылка адрес URL HTML домой",
            "",
            Glyph::Display,
        );
        add(
            true,
            Preview,
            "Локальный просмотр в браузере",
            "сервер web сайт открыть localhost просмотр обновить остановить",
            "",
            Glyph::Tree,
        );
        add(
            true,
            ExportHtml,
            "Экспорт проекта в HTML",
            "сайт браузер публикация web",
            "",
            Glyph::Tree,
        );
        add(
            true,
            SaveAs,
            "Сохранить проект как…",
            "копия save as tamus",
            "Ctrl+Shift+S",
            Glyph::Save,
        );
        add(
            true,
            Open,
            "Открыть файл…",
            "проект загрузить open",
            "Ctrl+O",
            Glyph::Folder,
        );
        add(
            true,
            Create,
            "Создать проект…",
            "новая модель new",
            "Ctrl+N",
            Glyph::Plus,
        );
        add(
            doc.can_undo().is_some(),
            Undo,
            "Отменить действие",
            "назад undo",
            "Ctrl+Z",
            Glyph::Undo,
        );
        add(
            doc.can_redo().is_some(),
            Redo,
            "Повторить действие",
            "вернуть redo",
            "Ctrl+Shift+Z",
            Glyph::Redo,
        );
        for (mode, label, keywords, icon) in [
            (
                egui::ThemePreference::System,
                "Тема как в системе",
                "системная оформление system auto",
                Glyph::Display,
            ),
            (
                egui::ThemePreference::Light,
                "Светлая тема",
                "дневной режим оформление light",
                Glyph::Sun,
            ),
            (
                egui::ThemePreference::Dark,
                "Тёмная тема",
                "темная ночной режим оформление dark",
                Glyph::Moon,
            ),
        ] {
            add(true, Appearance(mode), label, keywords, "", icon);
        }
        add(
            true,
            Help,
            "Показать справку",
            "управление клавиши помощь руководство help",
            "F1",
            Glyph::Inspect,
        );
        commands
    }
}
#[derive(Clone, Copy)]
enum ResultItem {
    Found(Hit),
    Command(Command),
}
#[derive(Clone, Copy)]
enum Jump {
    Object(Target),
    Action(Action),
}
impl ResultItem {
    fn jump(self, index: &Index) -> Jump {
        match self {
            Self::Found(h) => Jump::Object(index.entries[h.index].target),
            Self::Command(c) => Jump::Action(c.action),
        }
    }
}

pub(super) fn glyph_for(target: Target) -> Glyph {
    use Target::*;
    match target {
        Sheet { .. } => Glyph::Tree,
        Block { .. } => Glyph::Block,
        Arrow { .. } => Glyph::Arrow,
        Note { .. } => Glyph::Note,
        Catalog { .. } => Glyph::Folder,
        Item { .. } => Glyph::Rows,
        Matrix { .. } => Glyph::Matrix,
        Chart { .. } => Glyph::Chart,
        Report { .. } => Glyph::Report,
    }
}
#[derive(Default)]
struct Excerpts(std::collections::BTreeMap<usize, (String, String, String)>);
impl Excerpts {
    fn get(
        &mut self,
        hit: Hit,
        entry: &tamus::search::Entry,
        text: &str,
    ) -> &(String, String, String) {
        self.0.entry(hit.index).or_insert_with(|| {
            let query = Query::new(text);
            let extract = |s: &str| query.excerpt(s, hit.matched);
            (
                extract(&entry.title),
                extract(&entry.context),
                extract(&entry.extra),
            )
        })
    }
}
fn row(
    ui: &mut Ui,
    index: &Index,
    item: ResultItem,
    selected: bool,
    height: f32,
    excerpts: &mut Excerpts,
    text: &str,
) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let hover = response.hovered() || response.has_focus();
    let (icon, title, context, side, extra) = match item {
        ResultItem::Command(c) => (
            c.icon,
            c.label.to_string(),
            "Команда".to_string(),
            guide::shortcut(c.key),
            "",
        ),
        ResultItem::Found(h) => {
            let e = &index.entries[h.index];
            let (title, context, extra) = excerpts.get(h, e, text);
            let title = if e.code.is_empty() {
                title.clone()
            } else {
                format!("{}   {title}", e.code)
            };
            let tag = match h.matched {
                Match::Layout => "Раскладка",
                Match::Typo => "Похожее",
                Match::Direct => e.target.kind(),
            };
            (
                glyph_for(e.target),
                title,
                context.clone(),
                tag.to_string(),
                extra.as_str(),
            )
        }
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &title));
    let p = ui.painter();
    let col = if selected {
        palette().accent
    } else {
        palette().ink
    };
    if selected || hover {
        p.rect_filled(
            r,
            7.,
            if selected {
                palette().select
            } else {
                palette().base
            },
        );
    }
    let a = r.left_center();
    let b = r.right_center();
    let bg = egui::Rect::from_center_size(a + vec2(23., 0.), Vec2::splat(32.));
    p.rect_filled(
        bg,
        6.,
        if selected {
            palette().paper
        } else {
            palette().base
        },
    );
    glyph(
        p,
        bg.shrink(6.),
        if selected {
            palette().accent
        } else {
            palette().muted
        },
        icon,
    );
    let note = if extra.is_empty() || context.contains(extra) {
        context
    } else {
        format!("{context}    ·    {extra}")
    };
    let size = FontId::proportional(12.5);
    let width = p
        .layout_no_wrap(side.clone(), size.clone(), palette().muted)
        .size()
        .x;
    let right = b.x - width - 24.;
    label_at(
        ui,
        a + vec2(49., -10.),
        right,
        &title.replace(['\r', '\n'], " "),
        14.5,
        true,
        col,
    );
    label_at(
        ui,
        a + vec2(49., 10.),
        right,
        &note.replace(['\r', '\n'], " "),
        12.5,
        false,
        palette().muted,
    );
    p.text(
        b - vec2(12., 0.),
        Align2::RIGHT_CENTER,
        side,
        size,
        if selected {
            palette().accent
        } else {
            palette().muted
        },
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("{title}\n{note}"))
        .clicked()
}

#[derive(Default)]
struct List {
    text: String,
    group: Option<Group>,
    selected: usize,
    focus: bool,
    rows: Vec<ResultItem>,
    excerpts: Excerpts,
    last: Option<(String, Option<Group>, u64)>,
    scroll: f32,
}
impl List {
    fn refresh(&mut self, doc: &Session, index: &Index, quick: bool) -> bool {
        if self
            .last
            .as_ref()
            .is_some_and(|(q, g, r)| q == &self.text && g == &self.group && *r == doc.revision())
        {
            return false;
        }
        self.last = Some((self.text.clone(), self.group, doc.revision()));
        self.selected = 0;
        self.excerpts.0.clear();
        self.scroll = 0.;
        let q = self.text.trim();
        let commands = quick && q.starts_with('>');
        let mut rows = Vec::new();
        if !commands {
            for h in index.search(q, self.group) {
                if quick
                    && q.is_empty()
                    && !matches!(index.entries[h.index].target, Target::Sheet { .. })
                {
                    continue;
                }
                rows.push((h.score, ResultItem::Found(h)));
            }
        }
        if quick {
            let query = Query::new(q.trim_start_matches('>'));
            for c in Command::all(doc) {
                if let Some(score) = query.label(c.label, c.keywords) {
                    let score = if q.is_empty() { 0 } else { score + 2 };
                    rows.push((score, ResultItem::Command(c)));
                }
            }
            if q.is_empty() {
                // Keep commands within reach even in projects with hundreds
                // of sheets. The full list remains searchable by name.
                let cap = rows
                    .iter()
                    .take_while(|(_, r)| matches!(r, ResultItem::Found(_)))
                    .count();
                if cap > 3 {
                    rows.drain(3..cap);
                }
            }
        }
        rows.sort_by_key(|r| r.0);
        self.rows = rows.into_iter().map(|(_, r)| r).collect();
        true
    }
    fn show(
        &mut self,
        ui: &mut Ui,
        doc: &Session,
        index: &Index,
        quick: bool,
    ) -> Option<(Jump, bool)> {
        let id = ui.id().with(("find", quick));
        let active = quick || ui.memory(|m| m.has_focus(id)) || self.focus;
        let (up, down, enter, keep) = ui.input(|i| {
            (
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::Enter),
                i.modifiers.command,
            )
        });
        let mut choice = None;
        ui.spacing_mut().item_spacing.y = 6.;
        let hint = if quick {
            "Найти объект или команду"
        } else {
            "Фраза, код листа или номер объекта"
        };
        let field = Frame::NONE
            .fill(palette().base)
            .corner_radius(8.)
            .stroke(Stroke::new(1_f32, palette().line))
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(20.), Sense::hover());
                    glyph(ui.painter(), r, palette().muted, Glyph::Search);
                    let width = (ui.available_width() - 35.).max(40.);
                    let input = ui.add_sized(
                        [width, 28.],
                        TextEdit::singleline(&mut self.text)
                            .id(id)
                            .hint_text(hint)
                            .font(FontId::proportional(16.))
                            .frame(false),
                    );
                    if !self.text.is_empty()
                        && ui.small_button("×").on_hover_text("Очистить").clicked()
                    {
                        self.text.clear();
                        self.focus = true;
                    }
                    input
                })
                .inner
            })
            .inner;
        if self.focus {
            field.request_focus();
            self.focus = false;
        }
        if !quick {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.group, None, "Всё");
                for g in Group::ALL {
                    ui.selectable_value(&mut self.group, Some(g), g.label());
                }
            });
        }
        let changed = self.refresh(doc, index, quick);
        let count = self.rows.len();
        if !quick {
            ui.label(subtle(format!("Найдено {count}")));
        }
        if active && count > 0 {
            if up {
                self.selected = if self.selected == 0 {
                    count - 1
                } else {
                    self.selected - 1
                };
            }
            if down {
                self.selected = (self.selected + 1) % count;
            }
            if enter {
                choice = self.rows.get(self.selected).copied();
            }
        }
        let h = if quick {
            (ui.ctx().screen_rect().height() - 190.).clamp(194., 374.)
        } else {
            ui.available_height().max(64.)
        };
        let row_height = 51.;
        let spacing = 2.;
        let pitch = row_height + spacing;
        let mut view = ScrollArea::vertical()
            .id_salt(("search-items", quick))
            .auto_shrink([false, false])
            .max_height(h);
        if changed {
            view = view.vertical_scroll_offset(0.);
        } else if active && (down || up) {
            let first = self.selected as f32 * pitch;
            let bound = (first + pitch - h).max(0.);
            self.scroll = self.scroll.clamp(bound, first.max(bound));
            view = view.vertical_scroll_offset(self.scroll);
            field.request_focus();
        }
        if count == 0 {
            ui.allocate_ui(vec2(ui.available_width(), h), |ui| {
                ui.centered_and_justified(|ui| {
                    ui.label(subtle(
                        "Совпадений нет. Попробуйте часть названия или код листа.",
                    ))
                })
            });
        } else {
            ui.spacing_mut().item_spacing.y = spacing;
            let response = view.show_rows(ui, row_height, count, |ui, range| {
                for n in range {
                    let item = self.rows[n];
                    ui.push_id(n, |ui| {
                        if row(
                            ui,
                            index,
                            item,
                            n == self.selected,
                            row_height,
                            &mut self.excerpts,
                            &self.text,
                        ) {
                            choice = Some(item);
                        }
                    });
                }
            });
            self.scroll = response.state.offset.y;
            ui.spacing_mut().item_spacing.y = 6.;
        }
        if quick {
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(subtle(
                    "↑ ↓   Выбор       Enter   Открыть       Esc   Закрыть",
                ));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.link(">  Команды").clicked() {
                        self.text = "> ".into();
                        self.focus = true;
                    }
                });
            });
        }
        if choice.is_some() {
            field.surrender_focus();
        }
        choice.map(|item| (item.jump(index), keep))
    }
}

#[derive(Default)]
pub(super) struct Finder {
    revision: Option<u64>,
    index: Index,
    quick: List,
    full: List,
}
impl Finder {
    fn show(&mut self, ui: &mut Ui, doc: &Session, quick: bool) -> Option<(Jump, bool)> {
        if self.revision != Some(doc.revision()) {
            self.index = Index::new(doc.project());
            self.revision = Some(doc.revision());
            self.quick.last = None;
            self.full.last = None;
        }
        let list = if quick {
            &mut self.quick
        } else {
            &mut self.full
        };
        list.show(ui, doc, &self.index, quick)
    }
}
impl Editor {
    pub(super) fn quick_open(&mut self, text: &str) {
        self.finder.quick = List {
            text: text.to_owned(),
            focus: true,
            ..Default::default()
        };
        self.dialog = Some(Dialog::Quick);
    }
    pub(super) fn open_search(&mut self) {
        self.switch(View::Search);
        self.finder.full.focus = true;
    }
    #[cfg(feature = "screenshot")]
    pub(super) fn test_search(&mut self) {
        self.open_search();
        self.finder.full.text = "план".into();
    }
    pub(super) fn search_results(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.heading("Поиск по проекту");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Команды").clicked() {
                    self.quick_open("> ");
                }
            });
        });
        if let Some((jump, keep)) = self.finder.show(ui, &self.doc, false) {
            self.jump(jump, keep);
        }
    }
    pub(super) fn quick_dialog(&mut self, ui: &mut Ui) -> bool {
        ui.set_width((ui.ctx().screen_rect().width() - 84.).clamp(340., 650.));
        if let Some((jump, keep)) = self.finder.show(ui, &self.doc, true) {
            self.jump(jump, keep);
            return false;
        }
        true
    }
    pub(super) fn quick_button(&mut self, ui: &mut Ui) {
        // Reserve room for the Windows title drag area next to the file actions.
        let space = ui.available_width() - if self.custom_frame { 106. } else { 0. };
        let wide = space > 474.;
        if space < 270. {
            return;
        }
        let (r, response) =
            ui.allocate_exact_size(vec2(if wide { 234. } else { 145. }, 28.), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Быстрый переход")
        });
        let p = ui.painter();
        let hover = response.hovered() || response.has_focus();
        let color = if hover {
            palette().accent
        } else {
            palette().muted
        };
        p.rect(
            r,
            14.,
            if hover {
                palette().select
            } else {
                palette().base
            },
            Stroke::new(
                1_f32,
                if hover {
                    palette().accent
                } else {
                    palette().line
                },
            ),
            StrokeKind::Inside,
        );
        glyph(
            p,
            egui::Rect::from_center_size(r.left_center() + vec2(16., 0.), Vec2::splat(16.)),
            color,
            Glyph::Search,
        );
        label_at(
            ui,
            r.left_center() + vec2(30., 0.),
            r.right() - 53.,
            if wide {
                "Быстрый переход"
            } else {
                "Найти"
            },
            13.,
            false,
            color,
        );
        p.text(
            r.right_center() - vec2(9., 0.),
            Align2::RIGHT_CENTER,
            if cfg!(target_os = "macos") {
                "⌘K"
            } else {
                "Ctrl+K"
            },
            FontId::proportional(12.),
            color,
        );
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Найти объект или команду")
            .clicked()
        {
            self.quick_open("");
        }
    }
    pub(super) fn open_target(&mut self, t: Target, keep: bool) {
        self.jump(Jump::Object(t), keep);
    }
    fn jump(&mut self, jump: Jump, keep: bool) {
        let diagram = |editor: &mut Editor, page: Id, sel: Option<Selection>| {
            editor.go_tab(page, sel, keep);
        };
        match jump {
            Jump::Object(t) => match t {
                Target::Sheet { page } => diagram(self, page, None),
                Target::Block { page, block } => diagram(self, page, Some(Selection::Block(block))),
                Target::Arrow { page, arrow } => diagram(self, page, Some(Selection::Arrow(arrow))),
                Target::Note { page, note } => diagram(self, page, Some(Selection::Note(note))),
                Target::Catalog { qualifier } | Target::Item { qualifier, .. } => {
                    if self.view == View::Catalog {
                        self.remember_location();
                    }
                    self.switch(View::Catalog);
                    self.select_data_source(qualifier);
                    if let Target::Item { item, .. } = t {
                        self.catalog.item = item;
                        self.catalog.reveal_item = true;
                    }
                }
                Target::Matrix { attribute } => {
                    if self.view == View::Matrix {
                        self.remember_location();
                    }
                    self.switch(View::Matrix);
                    self.select_data_source(attribute);
                }
                Target::Report { report } => {
                    if self.view == View::Reports {
                        self.remember_location();
                    }
                    self.switch(View::Reports);
                    self.report.preview(report);
                }
                Target::Chart { chart, .. } => {
                    if self.view == View::Charts {
                        self.remember_location();
                    }
                    self.switch(View::Charts);
                    self.charts.select(chart);
                }
            },
            Jump::Action(action) => match action {
                Action::Open => {
                    self.file_task(FileTask::Open);
                }
                Action::SaveAs => {
                    self.save(true);
                }
                Action::Create => self.dialog = Some(Dialog::model(true)),
                Action::Undo | Action::Redo => self.history(action == Action::Redo),
                Action::Search => self.open_search(),
                Action::Checks => self.switch(View::Issues),
                Action::NextIssue => self.step_issue(false),
                Action::Diagrams => self.switch(View::Diagram),
                Action::FoldAll(closed) => self.fold_models(closed),
                Action::Locate => self.locate_in_tree(),
                Action::Catalogs => self.switch(View::Catalog),
                Action::ImportH2 => self.open_h2(),
                Action::Exchange(true) => {
                    self.file_task(FileTask::ImportCatalogs);
                }
                Action::Exchange(false) => {
                    self.begin_exchange(None);
                }
                Action::Navigator => self.switch(View::Navigator),
                Action::Team => self.open_team(),
                Action::Versions => self.open_versions(),
                Action::Matrix => self.switch(View::Matrix),
                Action::Reports => self.switch(View::Reports),
                Action::Console => self.open_console(),
                Action::Modules => self.open_module(None),
                Action::Charts => self.switch(View::Charts),
                Action::Fit => {
                    self.switch(View::Diagram);
                    self.canvas.fit();
                }
                Action::Trace => self.trace_selected(),
                Action::Processes => self.open_processes(String::new()),
                Action::RamusKeys(enabled) => self.set_ramus_keys(enabled),
                Action::Leader => {
                    self.switch(View::Diagram);
                    self.canvas.select_tool(Tool::Leader);
                }
                Action::Dates => {
                    self.switch(View::Diagram);
                    self.open_dates(None);
                }
                Action::CenterArrows => {
                    self.switch(View::Diagram);
                    self.center_connections(None);
                }
                Action::SeparateLines => {
                    self.switch(View::Diagram);
                    self.separate_lines();
                }
                Action::Reflow => {
                    self.switch(View::Diagram);
                    self.edit_page("Разместить подписи стрелок", Page::reflow_captions);
                }
                Action::Print => self.open_print(),
                Action::ExportPdf => {
                    self.file_task(FileTask::Export("pdf", true));
                }
                Action::ProgramOptions => self.open_settings(),
                Action::ProjectOptions => self.project_options(),
                Action::Browser => self.open_browser(),
                Action::Preview => self.open_preview(),
                Action::ExportHtml => {
                    self.dialog = Some(Dialog::Web(false));
                }
                Action::Appearance(choice) => self.choose_theme(choice),
                Action::Help => self.dialog = Some(Dialog::Help(guide::Guide::new(self.view))),
            },
        }
    }
}
