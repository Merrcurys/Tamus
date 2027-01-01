//! Searchable, bounded menus. Keep the existing egui popup handles, focus
//! and change responses used by the inspector and the modal editors.
use super::theme::{Glyph, glyph, palette, subtle};
use eframe::egui::{
    self, Atom, Button, ComboBox, Id, InnerResponse, Response, Ui, Vec2, WidgetText,
};
use std::ops::{Deref, DerefMut};

pub(super) trait OptionsMenu {
    fn choices<R>(
        self,
        ui: &mut Ui,
        icon: Glyph,
        contents: impl FnOnce(&mut Items<'_>) -> R,
    ) -> InnerResponse<Option<R>>;
}

#[derive(Default, Clone)]
struct Filter {
    count: usize,
    query: String,
}

impl OptionsMenu for ComboBox {
    fn choices<R>(
        self,
        ui: &mut Ui,
        icon: Glyph,
        contents: impl FnOnce(&mut Items<'_>) -> R,
    ) -> InnerResponse<Option<R>> {
        let id = ui.next_auto_id().with("picker");
        let mut filter = ui
            .data_mut(|d| d.get_temp::<Filter>(id))
            .unwrap_or_default();
        let reply = self
            .height(242.)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                let width = ui.available_width().clamp(182., 420.);
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 3.;
                let search = filter.count > 6;
                let mut list = egui::ScrollArea::vertical()
                    .id_salt(id)
                    .max_height(188.)
                    .auto_shrink([false, true]);
                if search {
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut filter.query)
                            .hint_text("Найти вариант…")
                            .desired_width(f32::INFINITY),
                    );
                    if edit.changed() {
                        list = list.vertical_scroll_offset(0.);
                    }
                }
                list.show(ui, |ui| {
                    let mut rows = Items {
                        ui,
                        icon,
                        query: filter.query.trim().to_lowercase(),
                        count: 0,
                        shown: 0,
                    };
                    let result = contents(&mut rows);
                    filter.count = rows.count;
                    if rows.shown == 0 && !rows.query.is_empty() {
                        rows.ui.label(subtle("Нет совпадений"));
                    }
                    if !search && filter.count > 6 {
                        rows.ui.ctx().request_repaint();
                    }
                    result
                })
                .inner
            });
        if reply.inner.is_none() {
            filter.query.clear();
        }
        if filter.count > 0 {
            ui.data_mut(|d| d.insert_temp(id, filter));
        }
        reply
    }
}

pub(super) struct Items<'a> {
    ui: &'a mut Ui,
    icon: Glyph,
    query: String,
    count: usize,
    shown: usize,
}
impl Deref for Items<'_> {
    type Target = Ui;
    fn deref(&self) -> &Ui {
        self.ui
    }
}
impl DerefMut for Items<'_> {
    fn deref_mut(&mut self) -> &mut Ui {
        self.ui
    }
}

pub(super) fn icon_button(ui: &mut Ui, button: Button<'_>, icon: Glyph, active: bool) -> Response {
    let layout = button.atom_ui(ui);
    if let Some(rect) = layout.rect(Id::NULL) {
        let tint = if active || layout.response.hovered() {
            palette().accent
        } else {
            palette().muted
        };
        glyph(ui.painter(), rect, tint, icon);
    }
    layout.response
}
pub(super) fn mark() -> Atom<'static> {
    Atom::custom(Id::NULL, Vec2::splat(17.))
}

impl Items<'_> {
    pub(super) fn selectable_value<T: PartialEq>(
        &mut self,
        current: &mut T,
        value: T,
        text: impl Into<WidgetText>,
    ) -> Response {
        let mut response = self.selectable_label(*current == value, text);
        if response.clicked() && *current != value {
            *current = value;
            response.mark_changed();
        }
        response
    }
    pub(super) fn selectable_label(
        &mut self,
        selected: bool,
        text: impl Into<WidgetText>,
    ) -> Response {
        let text = text.into();
        self.count += 1;
        if !self.query.is_empty() && !text.text().to_lowercase().contains(&self.query) {
            return self.ui.interact(
                egui::Rect::NOTHING,
                self.ui.id().with(("hidden", self.count)),
                egui::Sense::hover(),
            );
        }
        self.shown += 1;
        let icon = if selected {
            Glyph::Check
        } else {
            symbol(text.text(), self.icon)
        };
        let title = text.text().to_owned();
        let button = Button::selectable(selected, (mark(), text))
            .truncate()
            .min_size(egui::vec2(self.ui.available_width(), 28.));
        let response = icon_button(self.ui, button, icon, selected).on_hover_text(title);
        if response.clicked() {
            self.ui.close();
        }
        response
    }
}

pub(super) fn symbol(name: &str, fallback: Glyph) -> Glyph {
    use Glyph::*;
    match name {
        "Добавить модель…" => return Plus,
        "Копировать модель в файл…" => return Save,
        "Вставить модель из файла…" => return Folder,
        "Параметры проекта…" => return Settings,
        "Чат с ИИ" => return Robot,
        "Навигатор" => return Links,
        "Разрабатывается" => return Brush,
        "Черновик" => return Note,
        "Рекомендовано" => return Inspect,
        "Публикация" => return Report,
        "Другое" => return Rows,
        "IDEF0" => return Tree,
        "DFD" => return Arrow,
        "DFDS" => return Links,
        "Альбомная" => return Display,
        "Книжная" => return Report,
        _ => {}
    }
    let lower = name.to_lowercase();
    for (terms, g) in [
        ("отменить", Undo),
        ("повторить", Redo),
        ("сохран|экспорт", Save),
        ("удал|закрыть|выход|снять", Remove),
        ("провер|готов|утверж", Check),
        ("совместн|участник|групп", Chat),
        ("справка|руководство|программе", Report),
        ("фото|изображение|jpeg|png|svg|браузер", Display),
        ("проект tamus|проект ramus", Save),
        ("выделить", Select),
        ("функции|команду|отладчик", Note),
        ("поиск|найти|переход", Search),
        ("диаграм|модел|ветк|уров|idef", Tree),
        ("график|число", Chart),
        ("стрел|поток|линия|dfd", Arrow),
        ("копир|дубл|вставить", Copy),
        ("новы|добавить|создать", Plus),
        ("таблиц|матриц|сетка", Matrix),
        ("чат|комментар", Chat),
        ("классифик|список", Rows),
        ("параметр|настрой", Inspect),
        ("открыть|папк|импорт", Folder),
        ("лист|отчёт|pdf|печать", Report),
        ("текст|строка|подпис", Note),
        ("связ|ссыл", Links),
        ("блок|процесс", Block),
    ] {
        if terms.split('|').any(|word| lower.contains(word)) {
            return g;
        }
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, PointerButton, Pos2, RawInput, Rect};
    #[test]
    fn search_and_select_a_distant_russian_entry() {
        let ctx = Context::default();
        super::super::theme::install(&ctx);
        let mut current = 0;
        let mut popup = Id::NULL;
        let mut field = Pos2::ZERO;
        let mut option = Pos2::ZERO;
        let mut count = 0;
        let mut frame = |events: Vec<Event>, open: bool| {
            let input = RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(820., 560.))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let reply = ComboBox::from_id_salt("long")
                        .selected_text("Проект")
                        .choices(ui, Glyph::Tree, |rows| {
                            for i in 0..100 {
                                let name = if i == 99 {
                                    "Заказы".to_owned()
                                } else {
                                    format!("Пункт {i}")
                                };
                                let row = rows.selectable_value(&mut current, i, name);
                                if i == 0 && row.rect.is_positive() {
                                    field = row.rect.center() - egui::vec2(0., 29.);
                                }
                                if i == 99 {
                                    option = row.rect.center();
                                }
                            }
                            count = rows.shown;
                        });
                    popup = reply.response.id.with("popup");
                    if open {
                        egui::Popup::open_id(ctx, popup);
                    }
                });
            });
            (
                field,
                option,
                count,
                current,
                egui::Popup::is_id_open(&ctx, popup),
            )
        };
        let click = |pos, pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]
        };
        for _ in 0..4 {
            frame(vec![], true);
        }
        let (search, _, n, _, _) = frame(vec![], false);
        assert_eq!(n, 100);
        frame(click(search, true), false);
        frame(click(search, false), false);
        let (_, pos, n, _, open) = frame(vec![Event::Text("зАК".into())], false);
        assert!(open);
        assert_eq!(n, 1);
        frame(click(pos, true), false);
        let (_, _, _, picked, open) = frame(click(pos, false), false);
        assert_eq!(picked, 99);
        assert!(!open);
    }
}
