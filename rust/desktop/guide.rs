//! In-app help is built directly from the Russian manual distributed with
//! this binary. Examples and commands are selectable text, never executed.
use super::*;
use egui::{Align, Layout, ScrollArea, TextEdit, TextFormat, text::LayoutJob};
use std::sync::OnceLock;

struct Chapter {
    title: &'static str,
    terms: String,
    rows: Vec<Line>,
}

struct Line {
    terms: String,
    content: Content,
}
enum Content {
    Paragraph(String),
    Table(String, String),
    Code(String),
}
impl Content {
    fn plain(&self) -> String {
        match self {
            Self::Table(key, description) => format!("{key}   {description}"),
            Self::Paragraph(text) | Self::Code(text) => text.clone(),
        }
    }
}

fn fold(value: &str) -> String {
    value
        .to_lowercase()
        .replace('ё', "е")
        .replace("command", "ctrl")
        .replace("cmd", "ctrl")
        .replace("option+", "alt+")
}

fn aliases(title: &str) -> &'static str {
    match title {
        "Чат с ИИ и MCP" => {
            "интеллект function calling агент провайдер модель доступ токены нейросеть"
        }
        "Подключить модель через API" => {
            "openai responses anthropic messages ключ ollama lm studio рассуждение"
        }
        "Работа с файлами и Git" => {
            "сохранить tamus rsf расширение копия формат экспорт"
        }
        "Обновление Tamus" => {
            "github releases обновить новая версия установка ошибка сеть"
        }
        "Первые шаги" => "запуск пример светлая темная тема оформление рамка окна",
        "Горячие клавиши" => "сочетания клавиатура управление shortcuts",
        "Декомпозиция" => "дочерние блоки сколько количество новый лист",
        "Проверка диаграмм" => "ошибки предупреждения замечания исправления f8",
        "Подписи и линии стрелок" => {
            "стрелки надписи подпись толщина цвет стиль"
        }
        "Вставка списка на текущий лист" => {
            "вставить excel список блоков таблица ctrl+v"
        }
        "Перенос между листами" => "вырезать ctrl+x переместить процесс",
        "Если окно закрылось с несохранёнными изменениями" => {
            "восстановить резервная копия автосохранение"
        }
        "Пробное сохранение" => {
            "копия проверка целостности расхождения check-copy"
        }
        "Если изменился внешний модуль" => {
            "объединить конфликт xml версия sha-256"
        }
        "Как сравнить и восстановить сохранения" => {
            "история версии откат сравнение"
        }
        "Матрицы и два списка" => "матрица проекция связь роли",
        "Клавиатура в матрице" => {
            "матрица перемещение ячейка связь f2 delete пробел home end"
        }
        "Управление матрицами и метками" => {
            "матрица метка роль роли ответственность raci удалить переименовать"
        }
        "Копирование и вставка связей" => {
            "матрица excel ctrl+a ctrl+c ctrl+v импорт таблица диапазон выделить"
        }
        "Связи в Excel и командной строке" => {
            "матрица xlsx csv tsv экспорт импорт номер заголовок"
        }
        "Обмен данными" => {
            "классификаторы таблицы импорт экспорт дерево скрыть столбцы f2 повторы названий дубли объединение объединить совпадения без связей удаление перенести перенос веток общие поля группы перетащить порядок иконки значки папки png jpeg книга excel листы xlsx тарифы стоимость история цен цена на дату"
        }
        "Вложенные диаграммы и связи" => "читатель дата dfd dfds сроки",
        "Предпросмотр и печать диаграмм" => {
            "принтер пдф pdf чёрно-белый формат бумага"
        }
        _ => "",
    }
}

// The offline reader displays and indexes link labels, not Markdown destinations.
pub(super) fn link_labels(value: &str) -> String {
    let mut text = value.to_owned();
    while let Some(end) = text.find("](") {
        let Some(start) = text[..end].rfind('[') else {
            break;
        };
        let Some(n) = text[end..].find(')') else {
            break;
        };
        text.replace_range(end..=end + n, "");
        text.remove(start);
    }
    text
}

fn content(line: &str, code: bool) -> Option<Content> {
    if code {
        return Some(Content::Code(line.to_owned()));
    }
    if line.starts_with('|') {
        let mut cells = line.trim_matches('|').split('|').map(str::trim);
        let key = cells.next()?;
        if matches!(key, "Клавиши" | "Система" | "Задача" | "---") {
            return None;
        }
        return Some(Content::Table(
            link_labels(key),
            cells.map(link_labels).collect::<Vec<_>>().join(" · "),
        ));
    }
    let text = line.strip_prefix("- ").map_or_else(
        || link_labels(line),
        |body| format!("•  {}", link_labels(body)),
    );
    Some(Content::Paragraph(text))
}

fn manual() -> &'static [Chapter] {
    static INDEX: OnceLock<Vec<Chapter>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut result = Vec::<Chapter>::new();
        let mut code = false;
        for line in include_str!(concat!(env!("OUT_DIR"), "/guide.md")).lines() {
            if line.starts_with("```") {
                code = !code;
                continue;
            }
            if !code
                && let Some(title) = line
                    .strip_prefix("## ")
                    .or_else(|| line.strip_prefix("### "))
            {
                result.push(Chapter {
                    title,
                    terms: fold(&format!("{} {}", title, aliases(title))),
                    rows: Vec::new(),
                });
            } else if !line.trim().is_empty()
                && let Some(section) = result.last_mut()
                && let Some(content) = content(line, code)
            {
                section.rows.push(Line {
                    terms: fold(&content.plain()),
                    content,
                });
            }
        }
        result
    })
}

fn initial(view: View) -> &'static str {
    match view {
        View::Home => "Первые шаги",
        View::Diagram => "Горячие клавиши",
        View::Catalog => "Обмен данными",
        View::Matrix => "Матрицы и два списка",
        View::Reports => "Стандартные отчёты Ramus",
        View::Charts => "Графики и наборы",
        View::Navigator => "Связи объектов",
        View::Versions => "Как сравнить и восстановить сохранения",
        View::Issues => "Проверка диаграмм",
        View::Search => "Найти объект или команду",
        View::Chat => "Чат с ИИ и MCP",
    }
}

pub(super) fn shortcut(key: &str) -> String {
    present(key, cfg!(target_os = "macos"))
}
pub(super) fn present(text: &str, mac: bool) -> String {
    if mac {
        text.replace("Ctrl+", "Cmd+").replace("Alt+", "Option+")
    } else {
        text.to_owned()
    }
}

fn paragraph(text: &str) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut strong = false;
    for span in present(text, cfg!(target_os = "macos")).split("**") {
        for (i, piece) in span.split('`').enumerate() {
            let code = i % 2 == 1;
            let font_id = if code {
                FontId::monospace(13.)
            } else if strong {
                bold_font(14.)
            } else {
                FontId::proportional(14.)
            };
            let color = if code {
                palette().accent
            } else {
                palette().ink
            };
            job.append(
                piece,
                0.,
                TextFormat {
                    font_id,
                    color,
                    ..Default::default()
                },
            );
        }
        strong = !strong;
    }
    job
}

impl Chapter {
    fn relevant(&self, words: &[&str]) -> Option<(i32, Vec<usize>)> {
        let left = words
            .iter()
            .copied()
            .filter(|w| !self.terms.contains(*w))
            .collect::<Vec<_>>();
        let mut rows = vec![];
        for (i, row) in self.rows.iter().enumerate() {
            if left.iter().all(|w| row.terms.contains(*w)) {
                rows.push(i);
            }
        }
        if rows.is_empty() {
            return None;
        }
        let score = if words.is_empty() {
            0
        } else if left.is_empty() {
            2
        } else if left.len() < words.len() {
            1
        } else {
            0
        };
        Some((score, rows))
    }
}

impl Editor {
    pub(super) fn open_guide(&mut self) {
        let view = if self.in_draft()
            || self.view == View::Diagram && self.board.assistant && self.visible_sides().1
        {
            View::Chat
        } else {
            self.view
        };
        self.dialog = Some(Dialog::Help(Guide::new(view)));
    }
}

pub(super) struct Guide {
    title: &'static str,
    search: String,
    focus: bool,
    requested: Option<usize>,
}
impl Guide {
    pub(super) fn new(view: View) -> Self {
        Self {
            title: initial(view),
            search: String::new(),
            focus: true,
            requested: None,
        }
    }

    fn show_row(&self, ui: &mut Ui, content: &Content) {
        match content {
            Content::Paragraph(value) => {
                ui.add(egui::Label::new(paragraph(value)).wrap().selectable(true));
            }
            Content::Table(key, value) => {
                let w = (ui.available_width() * 0.32).clamp(115., 190.);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(vec2(w, 17.), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(w);
                        ui.add(
                            egui::Label::new(
                                bold(present(key, cfg!(target_os = "macos")), 13.)
                                    .color(palette().accent),
                            )
                            .wrap()
                            .selectable(true),
                        );
                    });
                    ui.add(egui::Label::new(paragraph(value)).wrap().selectable(true));
                });
            }
            Content::Code(value) => {
                egui::Frame::new()
                    .fill(palette().base)
                    .corner_radius(4.)
                    .inner_margin(7.)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(RichText::new(value).monospace().size(12.5))
                                .wrap()
                                .selectable(true),
                        );
                    });
            }
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui) -> bool {
        let opening = self.focus;
        let w = (ui.ctx().screen_rect().width() - 72.).clamp(594., 930.);
        let h = (ui.ctx().screen_rect().height() - 174.).clamp(215., 580.);
        let chapters = manual();
        ui.set_width(w);
        ui.horizontal(|ui| {
            ui.heading("Справка Tamus");
            ui.add_space(12.);
            let edit = ui.add(
                TextEdit::singleline(&mut self.search)
                    .id_salt("guide-search")
                    .desired_width(ui.available_width() - 66.)
                    .hint_text(present(
                        "Найти команду или тему    Ctrl+F",
                        cfg!(target_os = "macos"),
                    )),
            );
            if self.focus || ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::F)) {
                edit.request_focus();
                self.focus = false;
            }
            if !self.search.is_empty() && ui.button("Сброс").clicked() {
                self.search.clear();
                edit.request_focus();
            }
            if edit.changed() {
                self.title = "";
                self.requested = None;
            }
        });
        let normalized = fold(self.search.trim());
        let words = normalized.split_whitespace().take(12).collect::<Vec<_>>();
        let mut topics = chapters
            .iter()
            .filter_map(|chapter| {
                chapter
                    .relevant(&words)
                    .map(|(score, rows)| (score, chapter, rows))
            })
            .collect::<Vec<_>>();
        topics.sort_by_key(|(score, ..)| -*score);
        let mut index = topics
            .iter()
            .position(|(_, t, _)| t.title == self.title)
            .unwrap_or_default();
        let mut reveal = opening || self.title.is_empty() || self.requested.is_some();
        if ui.input(|i| i.key_pressed(Key::ArrowDown)) && index + 1 < topics.len() {
            index += 1;
            reveal = true;
        }
        if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
            index = index.saturating_sub(1);
            reveal = true;
        }
        ui.separator();
        let left = (w * 0.285).clamp(180., 250.);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(left, h), Layout::top_down(Align::Min), |ui| {
                ui.set_width(left);
                ui.spacing_mut().item_spacing.y = 4.;
                ScrollArea::vertical()
                    .id_salt("guide-chapters")
                    .auto_shrink([false, false])
                    .max_height(h)
                    .show(ui, |ui| {
                        for (n, (_, t, _)) in topics.iter().enumerate() {
                            let active = n == index;
                            let btn =
                                egui::Button::selectable(active, RichText::new(t.title).size(13.5))
                                    .wrap();
                            let r = ui.add(btn.min_size(vec2(ui.available_width() - 6., 29.)));
                            if active && reveal {
                                r.scroll_to_me(Some(Align::Center));
                            }
                            if r.clicked() {
                                index = n;
                            }
                        }
                    });
            });
            let (rule, _) = ui.allocate_exact_size(vec2(1., h), egui::Sense::hover());
            ui.painter().line_segment(
                [rule.center_top(), rule.center_bottom()],
                ui.visuals().widgets.noninteractive.bg_stroke,
            );
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), h),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(ui.available_width());
                    let Some((_, t, rows)) = topics.get(index) else {
                        ui.heading("Поиск не дал результатов");
                        ui.label(
                            "Введите одно слово или сочетание клавиш. Например, «стрелки» или F8.",
                        );
                        return;
                    };
                    self.title = t.title;
                    ui.label(bold(t.title, 17.));
                    ui.add_space(2.);
                    ScrollArea::vertical()
                        .id_salt(("guide-content", t.title, &normalized))
                        .auto_shrink([false, false])
                        .max_height(ui.available_height().clamp(125., h - 28.))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width() - 8.);
                            for (n, &i) in rows.iter().enumerate() {
                                if n > 0 {
                                    if matches!(t.rows[i].content, Content::Table(..)) {
                                        ui.separator();
                                    } else {
                                        ui.add_space(3.);
                                    }
                                }
                                let response = ui.scope(|ui| self.show_row(ui, &t.rows[i].content));
                                if self.requested == Some(i) {
                                    response.response.scroll_to_me(Some(Align::TOP));
                                    self.requested = None;
                                }
                            }
                        });
                },
            );
        });
        ui.separator();
        let mut close = ui.input(|i| i.key_pressed(Key::F1)) && !opening;
        ui.horizontal(|ui| {
            if let Some((_, t, rows)) = topics.get(index) {
                if !words.is_empty() && ui.button("Весь раздел").clicked() {
                    self.requested = rows.first().copied();
                    self.search.clear();
                }
                if ui.button("Копировать раздел").clicked() {
                    let mut lines = vec![t.title.to_owned()];
                    lines.extend(t.rows.iter().map(|r| r.content.plain()));
                    ui.ctx()
                        .copy_text(present(&lines.join("\n\n"), cfg!(target_os = "macos")));
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close |= primary(ui, "Закрыть").clicked();
                ui.label(subtle("Esc"));
            });
        });
        !close
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_links_keep_their_labels_in_each_cell_and_code_is_literal() {
        let row = "| [Схема](#дерево) | [Лист](#лист) и [Связи](#связи) | [Файл](README.md#файл) |";
        let Some(Content::Table(key, value)) = content(row, false) else {
            panic!("Ожидалась строка навигации");
        };
        assert_eq!(key, "Схема");
        assert_eq!(value, "Лист и Связи · Файл");
        assert_eq!(content(row, true).unwrap().plain(), row);
        let entry = "- [См. руководство](https://example.org/doc)";
        assert_eq!(content(entry, false).unwrap().plain(), "•  См. руководство");
        assert_eq!(content(entry, true).unwrap().plain(), entry);
    }

    #[test]
    fn every_view_resolves_to_existing_content_and_the_manual_contains_no_empty_topics() {
        let pages = manual();
        let unique = pages
            .iter()
            .map(|p| p.title)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(unique.len(), pages.len());
        for v in [
            View::Home,
            View::Diagram,
            View::Issues,
            View::Catalog,
            View::Matrix,
            View::Charts,
            View::Reports,
            View::Navigator,
            View::Versions,
            View::Search,
            View::Chat,
        ] {
            assert!(unique.contains(initial(v)), "{:?}", v);
        }
        for chapter in pages {
            assert!(!chapter.rows.is_empty(), "{}", chapter.title);
            for row in &chapter.rows {
                let text = row.content.plain();
                if !matches!(row.content, Content::Code(_)) {
                    assert!(!text.contains("]("), "{}", chapter.title);
                    assert!(!text.contains("<!--"), "{}", chapter.title);
                }
                assert!(!text.trim().is_empty(), "{}", chapter.title);
            }
        }
        let keys = pages.iter().find(|p| p.title == "Горячие клавиши").unwrap();
        assert!(
            keys.rows
                .iter()
                .filter(|r| matches!(r.content, Content::Table(..)))
                .count()
                >= 20
        );
    }

    #[test]
    fn assistant_in_the_inspector_has_chat_help_even_on_a_diagram() {
        let mut editor = Editor::new(Preferences::default());
        editor.request(Request::Demo);
        editor.switch(View::Chat);
        assert!(editor.view == View::Diagram);
        for topic in [View::Chat, View::Diagram] {
            editor.open_guide();
            let Some(Dialog::Help(guide)) = editor.dialog.take() else {
                panic!("Нет окна справки");
            };
            assert_eq!(guide.title, initial(topic));
            editor.open_properties();
        }
    }

    #[test]
    fn all_topics_fit_the_minimum_desktop_window() {
        let ctx = Context::default();
        theme::install(&ctx);
        let screen = egui::Rect::from_min_size(Pos2::ZERO, vec2(820., 560.));
        let mut guide = Guide::new(View::Home);
        for chapter in manual() {
            guide.title = chapter.title;
            let mut bounds = egui::Rect::NOTHING;
            for _ in 0..2 {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| {
                        let modal = egui::Modal::new("guide-test".into()).show(ctx, |ui| {
                            ui.set_width(420.);
                            ui.style_mut().spacing.item_spacing.y = 9.;
                            assert!(guide.show(ui));
                        });
                        bounds = modal.response.rect;
                    },
                );
            }
            assert!(
                screen.contains_rect(bounds),
                "{} вышел за пределы окна, {:?}",
                chapter.title,
                bounds
            );
        }
    }

    #[test]
    fn help_accepts_both_command_names_and_keyboard_queries_in_russian() {
        for (query, title) in [
            ("ТЁМНАЯ ТЕМА", "Первые шаги"),
            ("Ctrl+X", "Перенос между листами"),
            ("F8", "Проверка диаграмм"),
            ("Cmd+Shift+J", "Горячие клавиши"),
            ("счет подписывает", "Матрицы и два списка"),
            ("матрица Cmd+A", "Копирование и вставка связей"),
            ("матрица RACI", "Управление матрицами и метками"),
            ("матрица delete", "Клавиатура в матрице"),
            ("xlsx номер заголовок", "Связи в Excel и командной строке"),
            (
                "восстановить автосохранение",
                "Если окно закрылось с несохранёнными изменениями",
            ),
        ] {
            let q = fold(query);
            let terms = q.split_whitespace().collect::<Vec<_>>();
            assert!(
                manual()
                    .iter()
                    .any(|p| p.title == title && p.relevant(&terms).is_some()),
                "{}",
                query
            );
        }
        assert_eq!(present("Ctrl+S, Alt+←", true), "Cmd+S, Option+←");
        assert_eq!(present("Ctrl+S, Alt+←", false), "Ctrl+S, Alt+←");
    }
}
