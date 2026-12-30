//! Public release check on launch, explicit installation only.
mod install;
mod release;

use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};

enum Outcome {
    Checked(Option<release::Release>),
    Installed,
}

#[derive(Default)]
pub(super) struct Updater {
    pending: Option<Receiver<Result<Outcome>>>,
    release: Option<release::Release>,
    received: Arc<AtomicU64>,
    installing: bool,
    error: Option<String>,
    checked: bool,
}

impl Updater {
    fn run(&mut self, ctx: &Context, job: impl FnOnce() -> Result<Outcome> + Send + 'static) {
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let wake = ctx.clone();
        let worker = std::thread::Builder::new()
            .name("tamus-release".into())
            .spawn(move || {
                let _ = tx.send(job());
                wake.request_repaint();
            });
        if worker.is_ok() {
            self.pending = Some(rx);
            self.error = None;
        } else {
            self.installing = false;
            self.error = Some("Не удалось запустить проверку обновлений".into());
        }
    }

    pub(super) fn check(&mut self, ctx: &Context) {
        self.run(ctx, || release::check().map(Outcome::Checked));
    }

    fn install(&mut self, ctx: &Context, package: release::Package) {
        if self.pending.is_some() {
            return;
        }
        self.received = Arc::default();
        let progress = self.received.clone();
        self.installing = true;
        self.run(ctx, move || {
            release::install(package, &progress)?;
            Ok(Outcome::Installed)
        });
    }

    pub(super) fn installing(&self) -> bool {
        self.installing
    }

    fn poll(&mut self) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => {
                Err(anyhow::anyhow!("Проверка обновлений прервана."))
            }
            Err(TryRecvError::Empty) => return false,
        };
        self.pending = None;
        self.installing = false;
        self.error = None;
        match result {
            Ok(Outcome::Installed) => return true,
            Ok(Outcome::Checked(release)) => {
                self.release = release;
                self.checked = true;
            }
            Err(e) => self.error = Some(format!("{e:#}")),
        }
        false
    }
}

fn notes(ui: &mut Ui, body: &str) {
    let mut any = false;
    for line in body.lines().map(str::trim).filter(|s| !s.is_empty()) {
        // Show text only. Never fetch linked images or follow links supplied
        // in release notes, including on an automatic launch check.
        if line.starts_with('<') || line.starts_with("![") || line == "---" {
            continue;
        }
        let label = guide::link_labels(line.trim_start_matches('#').trim())
            .replace("**", "")
            .replace('`', "");
        if label.is_empty() {
            continue;
        }
        any = true;
        if line.starts_with('#') {
            ui.label(bold(label, 15.));
        } else if let Some(item) = label
            .strip_prefix("- ")
            .or_else(|| label.strip_prefix("* "))
        {
            ui.label(format!("•  {item}"));
        } else {
            ui.label(label);
        }
    }
    if !any {
        ui.label(subtle("Автор релиза не добавил описание."));
    }
}

impl Editor {
    pub(super) fn poll_updates(&mut self) {
        if self.updater.poll() {
            // A companion window may have recorded an edit while downloading.
            // Check the document again before closing.
            self.dialog = None;
            self.request(Request::Quit);
        }
    }

    pub(super) fn update_button(&mut self, ui: &mut Ui) {
        let available = self.updater.release.is_some();
        let label = if available {
            "Доступна новая версия Tamus"
        } else {
            "Проверить обновления"
        };
        let (rect, hit) = ui.allocate_exact_size(Vec2::splat(30.), egui::Sense::click());
        hit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        let p = ui.painter();
        if hit.hovered() || hit.has_focus() {
            p.rect_filled(rect, 6., palette().select);
        }
        if self.updater.pending.is_some() {
            egui::Spinner::new().size(17.).paint_at(ui, rect.shrink(5.));
        } else {
            let stroke = Stroke::new(
                1.7_f32,
                if available {
                    palette().accent
                } else {
                    palette().ink
                },
            );
            for base in [0., std::f32::consts::PI] {
                let center = rect.center();
                let point = |angle: f32| center + Vec2::angled(base + angle) * 7.6;
                let path = (0..=16).map(|i| point(0.13 + i as f32 * 0.153)).collect();
                p.add(egui::Shape::line(path, stroke));
                let tip = point(0.13 + 16. * 0.153);
                for a in [0.25, 1.73] {
                    p.line_segment([tip, tip + Vec2::angled(base + a) * 4.3], stroke);
                }
            }
        }
        if available {
            let c = rect.right_top() + vec2(-4., 5.);
            p.circle_filled(c, 5., palette().paper);
            p.circle_filled(c, 3.8, Color::from_rgb(255, 191, 35));
        }
        if hit
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(label)
            .clicked()
        {
            if !available && self.updater.error.is_none() {
                self.updater.check(ui.ctx());
            }
            self.dialog = Some(Dialog::Update);
        }
    }

    pub(super) fn update_dialog(&mut self, ui: &mut Ui) -> bool {
        let ctx = ui.ctx().clone();
        ui.set_width((ctx.screen_rect().width() - 64.).clamp(320., 510.));
        ui.heading("Обновление Tamus");
        ui.label(subtle(format!(
            "Установлена версия {}",
            env!("CARGO_PKG_VERSION")
        )));
        let u = &self.updater;
        ui.separator();
        if u.installing {
            let total = u
                .release
                .as_ref()
                .and_then(|r| r.package.as_ref())
                .map_or(1, |p| p.size);
            let n = u.received.load(Ordering::Relaxed);
            if n == total {
                ui.label("Проверка SHA-256 и установка…");
                ui.spinner();
            } else {
                ui.label("Загрузка обновления с GitHub…");
                ui.add(egui::ProgressBar::new(n as f32 / total as f32).show_percentage());
            }
            ui.label(subtle(
                "После установки Tamus закроется. Дождитесь завершения операции.",
            ));
            ctx.request_repaint_after(Duration::from_millis(150));
            return true;
        }
        if u.pending.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Проверяем GitHub Releases…");
            });
            return !ui.button("Закрыть").clicked();
        }
        let mut package = None;
        if let Some(error) = &u.error {
            ui.colored_label(palette().danger, error);
        }
        if let Some(r) = &u.release {
            ui.label(bold(format!("Доступна версия {}", r.version), 18.).color(palette().accent));
            egui::ScrollArea::vertical()
                .id_salt("release-notes")
                .max_height((ctx.screen_rect().height() - 372.).clamp(80., 315.))
                .show(ui, |ui| notes(ui, &r.notes));
            if let Some(p) = &r.package {
                ui.label(subtle(format!(
                    "{}   ·   {:.1} МиБ",
                    p.name,
                    p.size as f64 / 1048576.
                )));
                ui.label("Tamus проверит пакет, установит обновление и закроется.");
                if self.doc.dirty() {
                    ui.label(
                        bold("Сначала сохраните изменения в проекте.", 14.).color(palette().amber),
                    );
                } else if self.chat.locked() {
                    ui.label(
                        "Завершите запрос или проверьте черновик в чате с ИИ перед обновлением.",
                    );
                } else if self.team.writing()
                    || self.printing.busy()
                    || self.windows.busy().is_some()
                {
                    ui.label("Дождитесь завершения работы в других окнах.");
                } else {
                    package = Some(p.clone());
                }
            } else {
                ui.label("Для этой системы нет пакета с проверяемой контрольной суммой. Откройте страницу релиза.");
            }
        } else if u.error.is_none() && u.checked {
            ui.colored_label(palette().ocean, "У вас актуальная версия Tamus");
        }
        let link = u
            .release
            .as_ref()
            .map_or(release::RELEASES, |r| r.url.as_str())
            .to_owned();
        ui.separator();
        let mut keep = true;
        ui.horizontal_wrapped(|ui| {
            if let Some(package) = package {
                if primary(ui, "Обновить").clicked() {
                    self.updater.install(&ctx, package);
                }
            } else if self.doc.dirty()
                && self.updater.release.is_some()
                && primary(ui, "Сохранить проект").clicked()
            {
                keep = self.save(false);
            }
            if ui.button("Проверить снова").clicked() {
                self.updater.check(&ctx);
            }
            if ui.link("Релизы на GitHub").clicked() {
                ctx.open_url(egui::OpenUrl::new_tab(link));
            }
            if ui.button("Закрыть").clicked() {
                keep = false;
            }
        });
        keep
    }
}

#[cfg(any(test, feature = "screenshot"))]
impl Editor {
    pub(super) fn review_update(&mut self) {
        self.updater.release = Some(release::example());
        self.dialog = Some(Dialog::Update);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::test_window::Window;
    #[test]
    fn a_release_never_installs_itself_or_discards_unsaved_work() {
        let mut editor = Editor::new(Preferences::default());
        editor.request(Request::Demo);
        let mut ui = Window::new(&mut editor, vec2(912., 612.));
        editor.review_update();
        ui.redraw(&mut editor);
        assert!(ui.shows("Доступна версия") && ui.shows("Оформление диаграмм"));
        ui.click(&mut editor, "Закрыть");
        assert!(editor.updater.release.is_some() && editor.updater.pending.is_none());
        editor.edit_page("Черновик", |d| d.status = 1);
        editor.dialog = Some(Dialog::Update);
        ui.redraw(&mut editor);
        assert!(ui.shows("Сначала сохраните"));
        ui.click(&mut editor, "Закрыть");
        assert!(editor.doc.dirty() && !editor.quitting);
        editor.updater.installing = true;
        assert!(editor.defer_close());
        let (tx, rx) = mpsc::channel();
        editor.updater.pending = Some(rx);
        tx.send(Ok(Outcome::Installed)).unwrap();
        editor.poll_updates();
        assert!(matches!(
            editor.dialog,
            Some(Dialog::Confirm(Request::Quit))
        ));
    }

    #[test]
    fn home_shows_an_offline_error_and_can_close_without_network() {
        let mut editor = Editor::new(Preferences::default());
        editor.updater.error = Some("Нет подключения к интернету.".into());
        editor.dialog = Some(Dialog::Update);
        let mut w = Window::new(&mut editor, vec2(820., 560.));
        assert!(w.shows("Нет подключения к интернету.") && w.shows("Проверить снова"));
        w.click(&mut editor, "Закрыть");
        assert!(editor.dialog.is_none() && editor.updater.pending.is_none());
    }
}
