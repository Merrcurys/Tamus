//! What a report change will affect. Compute once at dialog open, so the
//! report editor never runs or reparses scripts while typing a new name.
use super::*;
use report::ReportUsage;

pub(in crate::desktop) struct ReportDialog {
    pub(super) action: ReportAction,
    pub(super) revision: u64,
    pub(super) usage: ReportUsage,
    pub(super) error: String,
    pub(super) focus: bool,
}
impl Editor {
    pub(super) fn ask_report(&mut self, action: ReportAction) {
        let usage = match &action {
            ReportAction::Rename { id, .. } | ReportAction::Delete(id) => {
                let Some(usage) = self.result(self.project().db.report_usage(*id)) else {
                    return;
                };
                usage
            }
            ReportAction::Create { .. } => ReportUsage::default(),
        };
        self.dialog = Some(Dialog::Report(Box::new(ReportDialog {
            action,
            revision: self.doc.revision(),
            usage,
            error: String::new(),
            focus: true,
        })));
    }
    pub(super) fn report_dependencies(
        &mut self,
        ui: &mut Ui,
        usage: &ReportUsage,
        delete: bool,
    ) -> bool {
        if usage.callers.is_empty() {
            return false;
        }
        ui.separator();
        let names = usage.callers.iter().map(|c| c.by_name).sum::<usize>();
        let fixed = usage.callers.iter().map(|c| c.by_id).sum::<usize>();
        let other = usage.callers.iter().any(|c| c.dynamic > 0 || c.unreadable);
        ui.horizontal_wrapped(|ui| {
            ui.label(bold("Связанные шаблоны", 14.));
            if names + fixed != 0 {
                ui.label(subtle(format!("По имени — {names}    По номеру — {fixed}")));
            }
        });
        if names > 0 && !delete {
            if usage.ambiguous {
                ui.colored_label(
                    palette().danger,
                    "Имя неоднозначно. Укажите номера в вызывающих шаблонах.",
                );
            } else {
                ui.label(subtle(
                    "При переименовании прямые ссылки по имени обновятся вместе с отчётом.",
                ));
            }
        }
        let mut open = None;
        let h = (ui.ctx().screen_rect().height() - 401.).clamp(52., 188.);
        ScrollArea::vertical()
            .id_salt("callers")
            .auto_shrink([false, true])
            .max_height(h)
            .show_rows(ui, 25., usage.callers.len(), |ui, range| {
                for c in &usage.callers[range] {
                    let mut tags = Vec::new();
                    if c.by_name > 0 {
                        tags.push(format!("имя × {}", c.by_name));
                    }
                    if c.by_id > 0 {
                        tags.push(format!("номер × {}", c.by_id));
                    }
                    if c.dynamic > 0 {
                        tags.push("выражение".to_string());
                    }
                    if c.unreadable {
                        tags.push("не распознан".to_string());
                    }
                    let uncertain = c.dynamic > 0 || c.unreadable;
                    let label = format!("{}   ·   #{}", c.name, c.id);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(subtle(tags.join("  ·  ")).color(if uncertain {
                                palette().amber
                            } else {
                                palette().muted
                            }));
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    let s = ui.add(
                                        egui::Label::new(
                                            RichText::new(&label).color(palette().accent),
                                        )
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                    );
                                    if s.on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(format!(
                                            "Открыть «{}» без применения правок",
                                            c.name
                                        ))
                                        .clicked()
                                    {
                                        open = Some(c.id);
                                    }
                                },
                            );
                        });
                    });
                }
            });
        if other {
            ui.label(subtle("Проверьте выражения и нераспознанные шаблоны вручную. В них могут быть другие ссылки.").color(palette().amber));
        }
        if let Some(id) = open {
            self.report.select(id, Tab::Preview);
            self.open_jssp(Some(id), false);
            return true;
        }
        false
    }
}

#[cfg(feature = "screenshot")]
impl Editor {
    pub(in crate::desktop) fn test_report_links(&mut self, view: &str) {
        self.switch(View::Reports);
        let id = self.project().db.reports().first().unwrap().id;
        self.report.preview(id);
        if view == "report-delete" {
            self.ask_report(ReportAction::Delete(id))
        } else {
            self.ask_report(ReportAction::Rename {
                id,
                name: self.project().db.label(id).to_owned(),
                parent: self.project().db.parent(id),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> (Editor, Id) {
        let mut p = Project::demo();
        let a = p
            .add_jssp(-1, "Поставка", "<p>Приняты материалы</p>", None, false)
            .unwrap();
        p.add_jssp(
            -1,
            "Сводка",
            r#"<%=data.getReport("Поставка")%>"#,
            None,
            false,
        )
        .unwrap();
        p.add_jssp(
            -1,
            "Акты",
            r#"<%var ref="Поставка";%><%=data.getReport(ref)%>"#,
            None,
            true,
        )
        .unwrap();
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(p, true);
        app.switch(View::Reports);
        (app, a)
    }
    #[test]
    fn report_dialog_counts_pinned_and_uncertain_names_separately() {
        let (mut app, id) = sample();
        app.ask_report(ReportAction::Delete(id));
        let Some(Dialog::Report(state)) = app.dialog.take() else {
            panic!()
        };
        assert_eq!(state.usage.callers.len(), 2);
        assert!(state.usage.allow_delete(id).is_err());
        assert_eq!(state.usage.callers[0].by_name, 1);
        assert_eq!(state.usage.callers[1].dynamic, 1);
        assert!(!app.doc.dirty());
    }
    #[test]
    fn compact_report_dialog_fits_both_dependency_lists() {
        let (mut app, id) = sample();
        let ctx = Context::default();
        theme::install(&ctx);
        let screen = egui::Rect::from_min_size(Pos2::ZERO, vec2(820., 560.));
        for a in [
            ReportAction::Delete(id),
            ReportAction::Rename {
                id,
                name: "Поставка".into(),
                parent: -1,
            },
        ] {
            app.ask_report(a);
            for _ in 0..4 {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        focused: true,
                        ..Default::default()
                    },
                    |ctx| app.show_dialog(ctx),
                );
            }
            let r = ctx
                .memory(|m| m.area_rect(egui::Id::new("dialog")))
                .unwrap();
            assert!(screen.contains_rect(r), "{r:?}");
            assert!(matches!(app.dialog, Some(Dialog::Report(_))));
            assert!(!app.doc.dirty());
        }
    }
}
