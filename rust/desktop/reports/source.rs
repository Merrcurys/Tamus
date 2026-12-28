//! Text-only source viewer. Display ranges refer to the unmodified export.
//! No WebView or evaluation, including when a JSSP report is selected.
use super::*;
use egui::{FontId, TextFormat, text::LayoutJob};
use std::ops::Range;

struct Row {
    text: Range<usize>,
    indent: usize,
}

pub(super) struct Source {
    raw: String,
    pretty: bool,
    rows: Vec<Row>,
    filter: String,
    found: Vec<usize>,
}

fn fold(text: &str) -> String {
    text.to_lowercase().replace('ё', "е")
}

impl Source {
    pub fn new(raw: String) -> Self {
        let mut source = Self {
            raw,
            pretty: true,
            rows: Vec::new(),
            filter: String::new(),
            found: Vec::new(),
        };
        source.layout();
        source
    }
    fn layout(&mut self) {
        self.rows.clear();
        let mut depth: usize = 0;
        let mut start = 0;
        while start < self.raw.len() {
            let rest = &self.raw[start..];
            // Bound shaping work even on imported paragraphs without a break.
            let prefix = &rest[..rest.floor_char_boundary(768)];
            let mut end = prefix.find('\n').unwrap_or(prefix.len());
            if self.pretty
                && let Some(n) = prefix[..end].find("><")
            {
                end = n + 1;
            }
            let line = &rest[..end];
            if self.pretty
                && [
                    "</html>", "</head>", "</body>", "</table>", "</tr>", "</thead>", "</tbody>",
                ]
                .iter()
                .any(|tag| line.starts_with(tag))
            {
                depth = depth.saturating_sub(1);
            }
            self.rows.push(Row {
                text: start..start + end,
                indent: depth,
            });
            if self.pretty
                && [
                    "<html ", "<head>", "<body>", "<table ", "<tr>", "<thead>", "<tbody>",
                ]
                .iter()
                .any(|tag| line.starts_with(tag))
            {
                depth = (depth + 1).min(10);
            }
            start += end;
            if self.raw.as_bytes().get(start) == Some(&b'\n') {
                start += 1;
            }
        }
        self.find();
    }
    fn find(&mut self) {
        self.found.clear();
        let needle = fold(self.filter.trim());
        if needle.is_empty() {
            return;
        }
        // Wrapping and optional indentation must never hide a match in the
        // original HTML. Lowercase conversion can change the UTF-8 byte count.
        let mut folded = String::with_capacity(self.raw.len());
        let mut ends = Vec::with_capacity(self.rows.len());
        let mut prev = 0;
        for row in &self.rows {
            if prev != row.text.start {
                folded.push('\n');
            }
            folded.push_str(&fold(&self.raw[row.text.clone()]));
            ends.push(folded.len());
            prev = row.text.end;
        }
        let mut row = 0;
        for (start, _) in folded.match_indices(&needle) {
            while ends[row] <= start {
                row += 1;
            }
            loop {
                if self.found.last() != Some(&row) {
                    self.found.push(row);
                }
                if ends[row] >= start + needle.len() {
                    break;
                }
                row += 1;
            }
        }
    }
    fn row(&self, i: usize) -> LayoutJob {
        let row = &self.rows[i];
        let mut line = &self.raw[row.text.clone()];
        let mut job = LayoutJob::default();
        let mut add = |value: &str, color| {
            job.append(
                value,
                0.,
                TextFormat {
                    font_id: FontId::monospace(13.),
                    color,
                    ..Default::default()
                },
            );
        };
        add(
            &format!("{:>5}  {}", i + 1, "  ".repeat(row.indent)),
            palette().muted,
        );
        while let Some(open) = line.find('<') {
            let Some(end) = line[open..].find('>') else {
                break;
            };
            add(&line[..open], palette().ink);
            let stop = open + end + 1;
            add(
                &line[open..stop],
                if line[open..].starts_with("</") {
                    palette().purple
                } else {
                    palette().accent
                },
            );
            line = &line[stop..];
        }
        add(line, palette().ink);
        job
    }
    fn show(&mut self, ui: &mut Ui, focus: bool) -> bool {
        let mut refresh = false;
        ui.horizontal_wrapped(|ui| {
            let field = ui.add(
                TextEdit::singleline(&mut self.filter)
                    .desired_width(153.)
                    .hint_text("Найти в HTML")
                    .char_limit(180),
            );
            if focus {
                field.request_focus();
            }
            if field.changed() {
                self.find();
            }
            if !self.filter.is_empty() && ui.button("Сброс").clicked() {
                self.filter.clear();
                self.find();
                field.request_focus();
            }
            if ui
                .checkbox(&mut self.pretty, "Отступы")
                .on_hover_text("Разбить разметку по строкам для чтения")
                .changed()
            {
                self.layout();
            }
            if ui
                .button("Копировать HTML")
                .on_hover_text("Скопировать полный исходный текст, как в файле")
                .clicked()
            {
                ui.ctx().copy_text(self.raw.clone());
            }
            refresh = ui.button("Обновить").clicked();
        });
        let filtered = !self.filter.trim().is_empty();
        let count = if filtered {
            self.found.len()
        } else {
            self.rows.len()
        };
        ui.label(subtle(if filtered {
            format!("Найдено строк · {count} из {}", self.rows.len())
        } else {
            format!(
                "Строк · {count}    Размер HTML · {:.1} КиБ",
                self.raw.len() as f64 / 1024.
            )
        }));
        if count == 0 {
            ui.label("Совпадений нет. Измените или сбросьте фильтр.");
            return refresh;
        }
        let h = ui.text_style_height(&egui::TextStyle::Monospace).max(17.);
        ScrollArea::both()
            .id_salt(("report-source", &self.filter, self.pretty))
            .auto_shrink([false, false])
            .show_rows(ui, h, count, |ui, visible| {
                for n in visible {
                    let i = if filtered { self.found[n] } else { n };
                    ui.add(egui::Label::new(self.row(i)).extend().selectable(true));
                }
            });
        refresh
    }
}
impl Editor {
    pub(super) fn report_source(&mut self, ui: &mut Ui) {
        let revision = self.doc.revision();
        if self
            .report
            .source
            .as_ref()
            .is_none_or(|(v, _)| *v != revision)
        {
            let generated = self
                .project()
                .generate_report(self.report.id, &self.report.selection())
                .map(|doc| Source::new(doc.html()))
                .map_err(|e| format!("{e:#}"));
            self.report.source = Some((revision, generated));
        }
        let focus = std::mem::take(&mut self.report.focus_source);
        let refresh = match &mut self.report.source.as_mut().unwrap().1 {
            Ok(source) => source.show(ui, focus),
            Err(msg) => {
                ui.colored_label(palette().amber, msg.as_str());
                ui.button("Обновить").clicked()
            }
        };
        if refresh {
            self.report.source = None;
            ui.ctx().request_repaint();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filtering_includes_every_line_of_a_split_match() {
        let mut s = Source::new(format!("İ{}Отчёт</p><p>Дальше\n\nТекст", "a".repeat(762)));
        s.filter = "отчет".into();
        s.find();
        assert_eq!(s.found, vec![0, 1]);
        s.filter = "</p><p>".into();
        s.find();
        assert_eq!(s.found, vec![1, 2]);
        s.filter = "ТЕКСТ".into();
        s.find();
        assert_eq!(s.found, vec![4]);
        s.filter = "ДальшеТекст".into();
        s.find();
        assert!(s.found.is_empty());
    }
    #[test]
    fn formatting_and_filtering_preserve_original_source_and_character_boundaries() {
        let text = format!(
            "<html lang=\"ru\"><body>\n<table style=\"\"><tr><td>Счёт</td><td>{}</td></tr></table>\n</body></html>",
            "ПроцессЫ".repeat(900)
        );
        let mut s = Source::new(text.clone());
        s.filter = "СЧЕТ".into();
        s.find();
        assert_eq!(s.found.len(), 1);
        assert!(s.row(s.found[0]).text.contains("<td>Счёт</td>"));
        assert!(s.rows[s.found[0]].indent >= 3);
        for pretty in [false, true] {
            s.pretty = pretty;
            s.layout();
            assert_eq!(s.found.len(), 1);
            assert!(s.rows.iter().all(|r| r.text.len() <= 768));
            let joined = s
                .rows
                .iter()
                .map(|r| &s.raw[r.text.clone()])
                .collect::<String>();
            assert_eq!(joined, text.replace('\n', ""));
            assert_eq!(s.raw, text);
        }
    }
}
