//! Install only after a successful download and verification. No shell
//! interprets a path or a command from a release or project.
use anyhow::{Context, Result, ensure};
use std::path::Path;
use std::process::Command;

#[cfg(target_os = "linux")]
pub(super) fn system_install() -> Result<bool> {
    Ok(std::env::current_exe()? == Path::new("/usr/bin/tamus"))
}

#[cfg(target_os = "linux")]
pub(super) fn apply(file: &Path, version: &str) -> Result<()> {
    let exe = std::env::current_exe()?;
    if system_install()? {
        ensure!(
            Path::new("/usr/bin/pkexec").is_file(),
            "Для обновления системного пакета нужен PolicyKit. Установите DEB со страницы релиза."
        );
        let status = Command::new("/usr/bin/pkexec")
            .args(["/usr/bin/dpkg", "--install"])
            .arg(file)
            .status()
            .context("Не удалось запустить установщик DEB.")?;
        ensure!(
            status.success(),
            "Установка DEB отменена или завершилась ошибкой. Проверьте права администратора."
        );
        return Ok(());
    }
    let entry = format!(
        "Tamus-{version}-linux-{}/usr/bin/tamus",
        std::env::consts::ARCH
    );
    portable(&exe, file, &entry, version)
}

#[cfg(target_os = "linux")]
fn portable(exe: &Path, file: &Path, entry: &str, version: &str) -> Result<()> {
    use std::{fs, os::unix::fs::PermissionsExt};
    let parent = exe.parent().context("Не найдена папка Tamus")?;
    let staged = tempfile::Builder::new()
        .prefix(".tamus-update-")
        .tempfile_in(parent)
        .context(
            "Нет прав на обновление этой копии. Установите Tamus в доступную для записи папку.",
        )?;
    // Only the executable is needed. Ignore all other archive paths, links,
    // mode bits, documentation and any user changes to sample projects.
    let status = Command::new("/usr/bin/tar")
        .env_remove("TAR_OPTIONS")
        .env_remove("GZIP")
        .arg("-xOzf")
        .arg(file)
        .arg("--")
        .arg(entry)
        .stdout(staged.reopen()?)
        .status()
        .context("Не удалось открыть пакет TAR.GZ")?;
    ensure!(
        status.success() && staged.as_file().metadata()?.len() > 0,
        "В архиве отсутствует исполняемый файл Tamus."
    );
    staged.as_file().sync_all()?;
    fs::set_permissions(staged.path(), fs::Permissions::from_mode(0o755))?;
    let path = staged.into_temp_path();
    let result = Command::new(&path)
        .arg("--version")
        .output()
        .context("Полученный пакет не запускается на этой системе.")?;
    ensure!(
        result.status.success()
            && String::from_utf8_lossy(&result.stdout).trim() == format!("tamus {version}"),
        "Пакет содержит другую версию приложения."
    );
    path.persist(exe)
        .context("Не удалось заменить приложение. Исходная версия сохранена.")?;
    Ok(())
}

#[cfg(target_os = "macos")]
pub(super) fn system_install() -> Result<bool> {
    // Preserve both slices when the user chose the universal application.
    use std::io::Read;
    let mut magic = [0; 4];
    std::fs::File::open(std::env::current_exe()?)?.read_exact(&mut magic)?;
    Ok(matches!(
        u32::from_be_bytes(magic),
        0xcafebabe | 0xcafebabf | 0xbebafeca | 0xbfbafeca
    ))
}

#[cfg(target_os = "macos")]
pub(super) fn apply(file: &Path, version: &str) -> Result<()> {
    use std::fs;
    let exe = std::env::current_exe()?;
    let app = exe
        .ancestors()
        .nth(3)
        .filter(|app| {
            app.extension().is_some_and(|s| s == "app") && exe.ends_with("Contents/MacOS/tamus")
        })
        .context("Обновление доступно для установленного Tamus.app.")?;
    ensure!(
        !app.starts_with("/Volumes")
            && !app
                .components()
                .any(|c| c.as_os_str() == "AppTranslocation"),
        "Перетащите Tamus в «Программы» и откройте оттуда."
    );
    let dir = tempfile::Builder::new()
        .prefix(".tamus-update-")
        .tempdir_in(app.parent().context("Не найдена папка приложения")?)
        .context(
            "Нужны права на замену Tamus.app. Переместите приложение в личную папку «Программы».",
        )?;
    let mount = dir.path().join("volume");
    fs::create_dir(&mount)?;
    let status = Command::new("/usr/bin/hdiutil")
        .args(["attach", "-readonly", "-nobrowse", "-mountpoint"])
        .arg(&mount)
        .arg(file)
        .status()?;
    ensure!(
        status.success(),
        "macOS не удалось открыть образ обновления."
    );
    let staged = dir.path().join("Tamus.app");
    let copy = Command::new("/usr/bin/ditto")
        .arg(mount.join("Tamus.app"))
        .arg(&staged)
        .status();
    let detach = Command::new("/usr/bin/hdiutil")
        .arg("detach")
        .arg(&mount)
        .status();
    if !detach.is_ok_and(|s| s.success()) {
        // Never traverse a volume which is still mounted during cleanup.
        let _ = dir.keep();
        anyhow::bail!(
            "macOS не удалось отключить образ. Закройте его в Finder и повторите обновление."
        );
    }
    ensure!(
        copy?.success(),
        "Не удалось скопировать приложение из образа."
    );
    let verified = Command::new("/usr/bin/codesign")
        .args(["--verify", "--all-architectures", "--strict"])
        .arg(&staged)
        .status()?;
    ensure!(
        verified.success(),
        "Подпись пакета для macOS не прошла проверку."
    );
    for (field, expected) in [
        ("CFBundleIdentifier", "org.tamus.Tamus"),
        ("CFBundleShortVersionString", version),
    ] {
        let v = Command::new("/usr/libexec/PlistBuddy")
            .args(["-c", &format!("Print :{field}")])
            .arg(staged.join("Contents/Info.plist"))
            .output()?;
        ensure!(
            v.status.success() && String::from_utf8_lossy(&v.stdout).trim() == expected,
            "Образ не соответствует выбранному релизу Tamus."
        );
    }
    let backup = dir.path().join("previous.app");
    fs::rename(app, &backup).context("Не удалось переместить прежний Tamus.app.")?;
    if let Err(e) = fs::rename(&staged, app) {
        if fs::rename(&backup, app).is_err() {
            let _ = dir.keep();
            anyhow::bail!(
                "Не удалось вернуть приложение. Предыдущий Tamus.app находится в {}",
                backup.display()
            );
        }
        anyhow::bail!("Не удалось установить новую версию. Предыдущая версия восстановлена. {e}");
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn system_install() -> Result<bool> {
    Ok(std::env::current_exe()?
        .with_file_name("Uninstall.exe")
        .is_file())
}

#[cfg(windows)]
pub(super) fn apply(file: &Path, _version: &str) -> Result<()> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe()?;
    let target = exe.parent().context("Не найдена папка Tamus")?;
    ensure!(
        target.join("Tamus.exe").is_file() && target.join("tamus-cli.exe").is_file(),
        "Запустите установленную версию Tamus или распакуйте весь ZIP."
    );
    let mut setup = Command::new(file);
    setup.args(["/S", &format!("/WAITPID={}", std::process::id())]);
    if !system_install()? {
        setup.arg("/PORTABLE");
    }
    // NSIS requires /D to be the final argument with no enclosing quotes.
    let mut directory = std::ffi::OsString::from("/D=");
    directory.push(target);
    setup
        .raw_arg(directory)
        .spawn()
        .context("Windows не удалось запустить установщик Tamus.")?;
    Ok(())
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub(super) fn system_install() -> Result<bool> {
    Ok(false)
}
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub(super) fn apply(_file: &Path, _version: &str) -> Result<()> {
    anyhow::bail!("Для этой платформы нужен ручной установщик.")
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn portable_install_checks_the_staged_version_before_replacement() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let exe = base.join("installed");
        let archive = base.join("sample.tar.gz");
        fs::write(&exe, b"old").unwrap();
        fs::write(base.join("tamus"), b"#!/bin/sh\necho 'tamus 0.4.0'\n").unwrap();
        assert!(
            Command::new("/usr/bin/tar")
                .arg("-czf")
                .arg(&archive)
                .arg("-C")
                .arg(base)
                .arg("tamus")
                .status()
                .unwrap()
                .success()
        );
        assert!(portable(&exe, &archive, "tamus", "0.5.0").is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"old");
        portable(&exe, &archive, "tamus", "0.4.0").unwrap();
        assert_eq!(
            fs::read(&exe).unwrap(),
            fs::read(base.join("tamus")).unwrap()
        );
    }
}
