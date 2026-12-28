//! Native print backends. The graphical preview never contacts a printer.
//! Only a confirmed print request reaches this module.
use anyhow::Result;
#[cfg(not(windows))]
use anyhow::{Context, ensure};
use tamus::{
    Id, Model,
    printing::{Options, Pagination},
};

#[derive(Default, Clone)]
pub(super) struct Destination {
    #[cfg(not(windows))]
    pub name: String,
    #[cfg(not(windows))]
    pub copies: u16,
}

#[cfg(any(windows, test))]
mod raster;

#[cfg(windows)]
pub(super) fn send(
    model: &Model,
    ids: &[Id],
    settings: Options,
    pagination: Pagination,
    _: &Destination,
) -> Result<Option<String>> {
    use tamus_winprint::Job;
    let output = settings.output(model, ids, pagination)?;
    let job = Job::choose(&format!("Tamus · {}", model.name))?;
    raster::submit(model, &output, job, Job::page, Job::finish)
}

#[cfg(not(windows))]
mod cups {
    use super::*;
    use std::{
        io::{Seek, Write},
        path::{Path, PathBuf},
        process::Command,
    };
    use tamus::printing::Paper;
    fn executable(name: &str) -> Result<PathBuf> {
        ["/usr/bin", "/bin", "/usr/local/bin"]
            .iter()
            .map(|dir| Path::new(dir).join(name))
            .find(|p| p.is_file())
            .context(
                "Не найден клиент печати CUPS. Проверьте установку cups-client или сохраните PDF.",
            )
    }

    pub(in crate::desktop) fn printers() -> Result<Vec<String>> {
        let list = Command::new(executable("lpstat")?)
            .arg("-e")
            .output()
            .context("Не удалось запросить список принтеров")?;
        ensure!(list.status.success(), "Служба печати CUPS недоступна");
        let mut names = String::from_utf8_lossy(&list.stdout)
            .lines()
            .map(str::trim)
            .filter(|s| valid_name(s))
            .map(str::to_string)
            .collect::<Vec<_>>();
        names.sort();
        names.dedup();
        Ok(names)
    }
    fn valid_name(name: &str) -> bool {
        !name.is_empty()
            && name.len() <= 255
            && !name.starts_with('-')
            && !name
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '#' | '/' | '\\'))
    }
    pub(in crate::desktop) fn send(
        model: &Model,
        ids: &[Id],
        settings: Options,
        pagination: Pagination,
        target: &Destination,
    ) -> Result<Option<String>> {
        let lp = executable("lp")?;
        let pdf = settings.pdf_with_layout(model, ids, pagination)?;
        submit(&lp, settings, target, &pdf).map(Some)
    }
    fn submit(lp: &Path, settings: Options, target: &Destination, pdf: &[u8]) -> Result<String> {
        ensure!(
            (1..=99).contains(&target.copies),
            "Выберите от 1 до 99 экземпляров"
        );
        let mut command = Command::new(lp);
        command
            .arg("-n")
            .arg(target.copies.to_string())
            .args(["-t", "Tamus"]);
        if !target.name.is_empty() {
            ensure!(valid_name(&target.name), "Проверьте имя принтера");
            command.arg("-d").arg(&target.name);
        }
        if settings.paper != Paper::Original {
            command
                .arg("-o")
                .arg(format!("media={}", settings.paper.title()));
        }
        // Supply a private temporary file on stdin. The spooler never sees a
        // project filename. No shell is involved, including for queue names.
        let mut source = tempfile::tempfile()?;
        source.write_all(pdf)?;
        source.rewind()?;
        let result = command
            .stdin(source)
            .output()
            .context("Не удалось передать задание CUPS")?;
        ensure!(
            result.status.success(),
            "Ошибка печати · {}",
            String::from_utf8_lossy(&result.stderr)
                .trim()
                .chars()
                .take(240)
                .collect::<String>()
        );
        let name = if target.name.is_empty() {
            "Принтер по умолчанию"
        } else {
            &target.name
        };
        Ok(format!(
            "Задание принято · {name} · экземпляров {}",
            target.copies
        ))
    }

    #[cfg(all(test, unix))]
    mod tests {
        use super::*;
        #[test]
        fn sends_pdf_and_exact_options_to_a_local_test_double_without_submitting_real_jobs() {
            use std::os::unix::fs::PermissionsExt;
            let dir = tempfile::tempdir().unwrap();
            let fake = dir.path().join("lp");
            std::fs::write(
                &fake,
                "#!/bin/sh\nset -e\nprintf '%s\\n' \"$@\" > \"$0.args\"\ncat > \"$0.pdf\"\n",
            )
            .unwrap();
            std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o700)).unwrap();
            let settings = Options {
                paper: Paper::A3,
                ..Default::default()
            };
            let p = tamus::Project::demo();
            let m = &p.models[0];
            let pdf = settings.pdf(m, &[m.root]).unwrap();
            let mut printer = Destination {
                name: "Studio".into(),
                copies: 3,
            };
            submit(&fake, settings, &printer, &pdf).unwrap();
            assert_eq!(std::fs::read(dir.path().join("lp.pdf")).unwrap(), pdf);
            assert_eq!(
                std::fs::read_to_string(dir.path().join("lp.args")).unwrap(),
                "-n\n3\n-t\nTamus\n-d\nStudio\n-o\nmedia=A3\n"
            );
            printer.name = "-d".into();
            assert!(submit(&fake, settings, &printer, &pdf).is_err());
            printer.name.clear();
            printer.copies = 0;
            assert!(submit(&fake, settings, &printer, &pdf).is_err());
            printer.copies = 1;
            std::fs::write(&fake, "#!/bin/sh\necho 'Printer offline' >&2\nexit 1\n").unwrap();
            let rejected = submit(&fake, settings, &printer, &pdf).unwrap_err();
            assert!(rejected.to_string().contains("Printer offline"));
        }
    }
}

#[cfg(not(windows))]
pub(super) use cups::{printers, send};
