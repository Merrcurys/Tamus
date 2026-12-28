//! Multi-line paste fills blank names without overwriting existing entries.
//! A one-line paste into the active text editor is handled by egui as usual.
use super::*;

fn distribute(names: &mut [String], start: usize, text: &str) -> Result<(usize, usize)> {
    let slots = names
        .iter()
        .enumerate()
        .skip(start)
        .filter_map(|(i, name)| name.trim().is_empty().then_some(i))
        .collect::<Vec<_>>();
    let items = text
        .split(['\n', '\r', '\t'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(slots.len() + 1)
        .collect::<Vec<_>>();
    anyhow::ensure!(!items.is_empty(), "В списке нет названий");
    anyhow::ensure!(
        items.len() <= slots.len(),
        "Свободных мест до конца списка · {}",
        slots.len()
    );
    let last = slots[items.len() - 1];
    for (&slot, &item) in slots.iter().zip(&items) {
        names[slot] = item.to_owned();
    }
    Ok((last, items.len()))
}

impl Form {
    pub(super) fn name_id(block: Id, n: usize) -> egui::Id {
        egui::Id::new(("process-name", block, n))
    }

    pub(super) fn receive_names(&mut self, ui: &Ui) {
        let focus = ui.memory(|m| m.focused());
        let index = (0..self.count).find(|&n| focus == Some(Self::name_id(self.block, n)));
        let from_button = self
            .paste_until
            .is_some_and(|until| ui.input(|i| i.time <= until));
        let Some(text) = ui.input_mut(|input| {
            let at = input.events.iter().position(|event| {
                let egui::Event::Paste(text) = event else {
                    return false;
                };
                let many = text.trim().contains(['\r', '\n', '\t']);
                many || from_button || focus.is_none()
            })?;
            let egui::Event::Paste(value) = input.events.remove(at) else {
                unreachable!()
            };
            Some(value)
        }) else {
            return;
        };
        let start = if from_button { 0 } else { index.unwrap_or(0) };
        self.paste_until = None;
        self.feedback = Some(match distribute(&mut self.names, start, &text) {
            Err(e) => (e.to_string(), true),
            Ok((last, n)) => {
                self.count = self.count.max(last + 1);
                self.focus = Some(last);
                (format!("Добавлено названий · {n}"), false)
            }
        });
    }

    pub(super) fn list_button(&mut self, ui: &mut Ui) {
        let shortcut = if cfg!(target_os = "macos") {
            "⌘V"
        } else {
            "Ctrl+V"
        };
        ui.horizontal(|ui| {
            let help = format!(
                "Скопируйте названия по одному на строку или выделите ячейки в таблице. \
                 Кнопка заполнит свободные поля с начала списка, {shortcut} — с выбранного поля."
            );
            if ui.button("Вставить список").on_hover_text(help).clicked() {
                self.paste_until = Some(ui.input(|i| i.time) + 1.5);
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            ui.add(egui::Label::new(subtle(shortcut)).truncate());
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_table_columns_and_lines_are_supported_without_overwriting_names() {
        let mut names = vec![String::new(); 5];
        names[2] = "Сохранить".into();
        assert_eq!(
            distribute(&mut names, 1, "  Принять  \r\n\r\nВыдать\tСписать \n").unwrap(),
            (4, 3)
        );
        assert_eq!(names, ["", "Принять", "Сохранить", "Выдать", "Списать"]);
        let previous = names.clone();
        assert!(distribute(&mut names, 0, "Первая\nВторая").is_err());
        assert_eq!(previous, names);
        assert!(distribute(&mut names, 0, "\r\n   \t").is_err());
        assert_eq!(previous, names);
    }
}
