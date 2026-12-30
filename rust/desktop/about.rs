//! Support information is safe to paste without exposing paths, host names,
//! server addresses, access tokens or data from the open model.
use super::*;
use tamus::build_info::{self, Build};

fn platform(os: &str, cpu: &str) -> String {
    let os = match os {
        "macos" => "macOS",
        "linux" => "Linux",
        "windows" => "Windows",
        s => s,
    };
    let arch = match cpu {
        "x86_64" => "x64",
        "aarch64" if os == "macOS" => "Apple Silicon",
        "aarch64" => "ARM64",
        v => v,
    };
    format!("{os} {arch}")
}
fn details(build: Option<Build<'_>>, target: &str, scale: f32, dark: bool) -> [String; 4] {
    [
        format!("Tamus {}", env!("CARGO_PKG_VERSION")),
        build_info::label(build),
        target.to_owned(),
        format!(
            "Масштаб интерфейса {:.0}% · {} тема",
            scale * 100.,
            if dark {
                "Тёмная"
            } else {
                "Светлая"
            }
        ),
    ]
}
pub(super) fn show(ui: &mut Ui) -> bool {
    let info = details(
        build_info::current(),
        &platform(std::env::consts::OS, std::env::consts::ARCH),
        ui.ctx().pixels_per_point(),
        ui.visuals().dark_mode,
    );
    ui.spacing_mut().item_spacing.y = 10.;
    ui.horizontal(|ui| {
        let (logo, _) = ui.allocate_exact_size(Vec2::splat(58.), egui::Sense::hover());
        glyph(ui.painter(), logo, palette().ink, Glyph::Logo);
        ui.add_space(6.);
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label(bold("Tamus", 26.));
                egui::Frame::NONE
                    .fill(palette().select)
                    .corner_radius(6)
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.label(bold(env!("CARGO_PKG_VERSION"), 13.).color(palette().accent));
                    });
            });
            ui.label("Редактор моделей IDEF0 и DFD на Rust");
        });
    });
    egui::Frame::NONE
        .fill(palette().base)
        .corner_radius(12)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (icon, text) in [
                (Glyph::Block, &info[1]),
                (Glyph::Display, &info[2]),
                (Glyph::Fit, &info[3]),
            ] {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(18.), egui::Sense::hover());
                    glyph(ui.painter(), r, palette().accent, icon);
                    ui.label(text);
                });
            }
        });
    ui.label(build_info::credits());
    ui.label(subtle("GNU GPL v3 · Golos Text и Liberation, SIL OFL 1.1"));
    let source = egui::Button::new(bold("Исходный код на GitHub  ↗", 15.).color(palette().accent))
        .fill(palette().select)
        .corner_radius(7.)
        .min_size(vec2(ui.available_width(), 34.));
    if ui
        .add(source)
        .on_hover_text(env!("CARGO_PKG_REPOSITORY"))
        .clicked()
    {
        ui.ctx()
            .open_url(egui::OpenUrl::new_tab(env!("CARGO_PKG_REPOSITORY")));
    }
    let mut keep = true;
    ui.horizontal_wrapped(|ui| {
        if primary(ui, "Закрыть").clicked() {
            keep = false;
        }
        let id = ui.make_persistent_id("copied-build");
        let now = ui.input(|i| i.time);
        let copied = ui
            .data(|d| d.get_temp::<f64>(id))
            .is_some_and(|then| now - then < 2.);
        let button = if copied {
            "Скопировано"
        } else {
            "Скопировать сведения"
        };
        if ui
            .button(button)
            .on_hover_text(
                "Версия, номер сборки, платформа, масштаб и тема. Без путей и данных проекта.",
            )
            .clicked()
        {
            ui.ctx().copy_text(info.join("\n"));
            ui.data_mut(|d| d.insert_temp(id, now));
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(2));
        }
    });
    keep
}

#[cfg(test)]
mod tests {
    use super::*;
    use tamus::build_info::from_parts as build;
    #[test]
    fn only_a_build_number_and_abbreviated_revision_are_shown() {
        let sha = "abcdef0100000000000000000000000000000000";
        let info = details(
            build(Some("312"), Some(sha)),
            &platform("windows", "x86_64"),
            1.5,
            true,
        );
        assert_eq!(info[1], "Сборка №312 · abcdef01");
        assert_eq!(info[2], "Windows x64");
        assert!(info[3].contains("150%"));
        assert!(!info.join(" ").contains(sha));
        for n in ["", "13/project", "12345678901234567", "тест"] {
            assert!(build(Some(n), Some(sha)).is_none());
        }
        assert!(build(Some("31"), Some("путь")).is_none());
        assert!(build(None, Some(sha)).is_none());
        assert_eq!(platform("macos", "aarch64"), "macOS Apple Silicon");
        assert_eq!(platform("linux", "aarch64"), "Linux ARM64");
        assert_eq!(platform("windows", "aarch64"), "Windows ARM64");
    }
}
