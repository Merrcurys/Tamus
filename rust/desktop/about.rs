//! Support information is safe to paste without exposing paths, host names,
//! server addresses, access tokens or data from the open model.
use super::*;

struct Build<'a> {
    number: &'a str,
    revision: &'a str,
}

fn build<'a>(number: Option<&'a str>, revision: Option<&'a str>) -> Option<Build<'a>> {
    let number = number?;
    let revision = revision?;
    if number.is_empty()
        || number.len() > 16
        || !number.bytes().all(|v| v.is_ascii_digit())
        || !matches!(revision.len(), 40 | 64)
        || !revision.bytes().all(|v| v.is_ascii_hexdigit())
    {
        return None;
    }
    Some(Build {
        number,
        revision: &revision[..8],
    })
}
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
        build.map_or_else(
            || "Сборка без номера".to_owned(),
            |b| format!("Сборка №{} · {}", b.number, b.revision),
        ),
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
        build(option_env!("GITHUB_RUN_NUMBER"), option_env!("GITHUB_SHA")),
        &platform(std::env::consts::OS, std::env::consts::ARCH),
        ui.ctx().pixels_per_point(),
        ui.visuals().dark_mode,
    );
    ui.heading(&info[0]);
    ui.label("Редактор моделей IDEF0 и DFD на Rust");
    ui.separator();
    ui.label(bold(&info[1], 15.));
    ui.label(&info[2]);
    ui.label(subtle(&info[3]));
    ui.separator();
    ui.label("Совместимость с Ramus основана на работе Виталия Яковчука и участников проекта.");
    ui.label(subtle("GNU GPL v3 · Golos Text и Liberation, SIL OFL 1.1"));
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
