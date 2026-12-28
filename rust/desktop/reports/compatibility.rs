//! Explicit conversion, with a read-only review before the single undo step.
use super::*;
use report::{LinkReview, LinkState};

pub(in crate::desktop) struct LinkDialog {
    review: LinkReview,
    revision: u64,
    error: String,
}

impl Editor {
    pub(in crate::desktop) fn check_report_links(&mut self) {
        let Some(review) = self.result(self.project().review_report_links()) else {
            return;
        };
        let dialog = LinkDialog {
            review,
            revision: self.doc.revision(),
            error: String::new(),
        };
        self.dialog = Some(Dialog::ReportLinks(Box::new(dialog)));
    }
    fn apply_report_links(&mut self, dialog: &mut LinkDialog, xml: bool) -> bool {
        if dialog.revision != self.doc.revision() {
            dialog.error = "Проект изменился. Откройте проверку заново.".into();
            return false;
        }
        let (count, label) = if xml {
            (dialog.review.xml_catalogs(), "Связи Catalogs в XML")
        } else {
            (dialog.review.replacements, "Ссылки на отчёты по имени")
        };
        if count == 0 {
            return false;
        }
        let result = self.doc.edit(label, |p| {
            let replaced = if xml {
                p.use_xml_catalogs()?
            } else {
                p.use_report_names()?
            };
            ensure!(
                replaced == count,
                "Список ссылок изменился. Откройте проверку заново."
            );
            Ok(())
        });
        if let Err(e) = result {
            dialog.error = format!("{e:#}");
            return false;
        }
        self.notify(format!("Заменено ссылок в проекте · {count}"));
        true
    }
    pub(in crate::desktop) fn report_links_dialog(
        &mut self,
        ui: &mut Ui,
        d: &mut LinkDialog,
    ) -> bool {
        let screen = ui.ctx().screen_rect().size();
        let db = &self.project().db;
        let review = &d.review;
        ui.set_width((screen.x - 90.).clamp(420., 600.));
        ui.heading("Ссылки на отчёты для Ramus");
        let catalogs = review.xml_catalogs();
        if catalogs > 0 {
            ui.label("В старых XML встречается Qualifiers. Ramus ожидает Catalogs. Замена касается только путей от потока к классификаторам. Нажмите на отчёт, чтобы открыть его без изменений.");
        } else {
            ui.label("Ramus открывает вложенные отчёты по имени. Tamus может заменить номера в прямых вызовах. Нажмите на шаблон, чтобы проверить код без замены.");
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(bold(format!("По имени · {}", review.named), 14.));
            ui.label(
                bold(
                    format!("Можно заменить · {}", review.replacements + catalogs),
                    14.,
                )
                .color(palette().accent),
            );
            if review.warnings > 0 {
                ui.label(
                    bold(format!("Проверить · {}", review.warnings), 14.).color(palette().amber),
                );
            }
        });
        ui.separator();
        let mut open = None;
        if review.items.is_empty() {
            ui.label("Ссылок для замены нет.");
        } else {
            let mut reserve = if d.error.is_empty() { 290. } else { 355. };
            if catalogs > 0 {
                reserve += 68.;
            }
            ScrollArea::vertical()
                .id_salt("report-link-check")
                .max_height((screen.y - reserve).clamp(95., 360.))
                .auto_shrink([false, true])
                .show_rows(ui, 46., review.items.len(), |ui, range| {
                    for item in &review.items[range] {
                        let top = ui.cursor().min;
                        let name = format!("{}  ·  #{}", db.label(item.caller), item.caller);
                        let mut detail = item.detail(db);
                        if item.count > 1 {
                            detail.push_str(&format!("  ×{}", item.count));
                        }
                        let color =
                            if matches!(item.state, LinkState::Ready | LinkState::XmlCatalogs) {
                                palette().ink
                            } else {
                                palette().amber
                            };
                        let (r, hit) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 46.),
                            egui::Sense::click(),
                        );
                        theme::selectable_name(&hit, &format!("{name} · {detail}"), false);
                        if hit.hovered() {
                            ui.painter().rect_filled(r, 5., palette().select);
                        }
                        label_at(
                            ui,
                            top + vec2(5., 12.),
                            r.right() - 6.,
                            &name,
                            14.,
                            true,
                            palette().accent,
                        );
                        label_at(
                            ui,
                            top + vec2(5., 34.),
                            r.right() - 6.,
                            &detail,
                            13.5,
                            false,
                            color,
                        );
                        let hint = if item.state == LinkState::XmlMissing {
                            "Показать путь к отсутствующему файлу"
                        } else {
                            "Открыть шаблон без замены"
                        };
                        if hit
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(format!("{name}\n{detail}\n{hint}"))
                            .clicked()
                        {
                            open = Some((item.caller, item.state));
                        }
                    }
                });
            if catalogs > 0 {
                ui.label(subtle(
                    "Замены в XML и скриптах выполняются отдельно. Каждую можно отменить.",
                ));
            } else if review.warnings > 0 {
                ui.label(subtle("Строки с предупреждениями останутся без изменений."));
            }
        }
        if let Some((id, state)) = open {
            if state == LinkState::XmlMissing {
                d.error = format!(
                    "В архиве RSF отсутствует {}. Проверьте резервную копию проекта.",
                    db.report_path(id)
                );
                return true;
            }
            if matches!(state, LinkState::XmlCatalogs | LinkState::XmlManual) {
                self.report.select(id, Tab::Form);
            } else {
                self.report.preview(id);
                self.open_jssp(Some(id), false);
            }
            return false;
        }
        if !d.error.is_empty() {
            ScrollArea::vertical()
                .id_salt("report-link-error")
                .max_height(50.)
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(&d.error).color(palette().danger)).wrap(),
                    );
                });
        }
        ui.separator();
        let mut keep = true;
        ui.horizontal_wrapped(|ui| {
            if d.review.replacements > 0 || catalogs > 0 {
                if d.review.replacements > 0
                    && primary(ui, "Заменить номера на имена").clicked()
                    && self.apply_report_links(d, false)
                {
                    keep = false;
                }
                if catalogs > 0
                    && primary(ui, &format!("Qualifiers → Catalogs · {catalogs}")).clicked()
                    && self.apply_report_links(d, true)
                {
                    keep = false;
                }
                if ui.button("Отмена").clicked() {
                    keep = false;
                }
            } else if primary(ui, "Закрыть").clicked() {
                keep = false;
            }
        });
        keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app() -> Editor {
        let mut p = Project::demo();
        let id = p
            .add_jssp(-1, "Документы", "<p>Итог</p>", None, false)
            .unwrap();
        for n in 1..=12 {
            p.add_jssp(
                -1,
                &format!("Шаблон {n}"),
                &format!(r##"<%=data.getReport("#{id}")%><%=data.getReport("#99999")%>"##),
                None,
                false,
            )
            .unwrap();
        }
        let mut app = Editor::new(Preferences::default());
        app.doc = Session::new(p, true);
        app.switch(View::Reports);
        app
    }

    #[test]
    fn review_fits_a_small_window_and_converts_as_one_undo_step() {
        let mut app = app();
        let original = app.project().rsf().unwrap();
        let ctx = Context::default();
        theme::install(&ctx);
        let screen = egui::Rect::from_min_size(Pos2::ZERO, vec2(820., 560.));
        app.check_report_links();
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
        let rect = ctx
            .memory(|m| m.area_rect(egui::Id::new("dialog")))
            .unwrap();
        assert!(screen.contains_rect(rect), "{rect:?}");
        let Some(Dialog::ReportLinks(mut d)) = app.dialog.take() else {
            panic!()
        };
        assert_eq!((d.review.replacements, d.review.warnings), (12, 12));
        assert!(!app.doc.dirty());
        assert!(app.apply_report_links(&mut d, false));
        let check = app.project().db.review_report_links().unwrap();
        assert_eq!(
            (check.replacements, check.named, check.warnings),
            (0, 12, 12)
        );
        assert!(app.doc.undo());
        assert!(!app.doc.dirty());
        assert_eq!(app.project().rsf().unwrap(), original);
    }
    #[test]
    fn outdated_link_check_cannot_change_a_newer_revision() {
        let mut app = app();
        app.check_report_links();
        let Some(Dialog::ReportLinks(mut d)) = app.dialog.take() else {
            panic!()
        };
        app.doc
            .edit("Название", |p| {
                p.rename_report(p.db.report_id("Документы")?, "Отчёт за год")
            })
            .unwrap();
        let current = app.project().rsf().unwrap();
        assert!(!app.apply_report_links(&mut d, false));
        assert!(!d.error.is_empty());
        assert_eq!(app.project().rsf().unwrap(), current);
    }
}
