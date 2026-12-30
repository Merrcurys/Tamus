//! Public release metadata. Never use a URL from Markdown or a filename
//! supplied by a project. Only a stable, strictly newer Tamus release is eligible.
use anyhow::{Context, Result, anyhow, bail, ensure};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use ureq::{Agent, Body, http::Response};
use url::Url;

const LATEST: &str = "https://api.github.com/repos/Merrcurys/Tamus/releases/latest";
pub(super) const RELEASES: &str = "https://github.com/Merrcurys/Tamus/releases";
const MAX_PACKAGE: u64 = 256 * 1024 * 1024;

#[derive(Clone, Debug)]
pub(super) struct Package {
    pub name: String,
    pub size: u64,
    pub version: String,
    url: String,
    sha256: String,
}
#[derive(Clone, Debug)]
pub(super) struct Release {
    pub version: String,
    pub notes: String,
    pub url: String,
    pub package: Option<Package>,
}
#[derive(Deserialize)]
struct GitHub {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

pub(super) fn suffix(os: &str, cpu: &str, system_install: bool) -> Option<&'static str> {
    match (os, cpu, system_install) {
        ("windows", "x86_64", _) => Some("windows-x64-setup.exe"),
        ("windows", "aarch64", _) => Some("windows-arm64-setup.exe"),
        ("macos", "aarch64", false) => Some("macos-arm64.dmg"),
        ("macos", "x86_64", false) => Some("macos-x86_64.dmg"),
        ("macos", "x86_64" | "aarch64", true) => Some("macos-universal.dmg"),
        ("linux", "x86_64", true) => Some("linux-x86_64.deb"),
        ("linux", "aarch64", true) => Some("linux-aarch64.deb"),
        ("linux", "x86_64", false) => Some("linux-x86_64.tar.gz"),
        ("linux", "aarch64", false) => Some("linux-aarch64.tar.gz"),
        _ => None,
    }
}

fn parse(data: &[u8], current: &str, platform: Option<&str>) -> Result<Option<Release>> {
    let release: GitHub =
        serde_json::from_slice(data).context("Не удалось прочитать ответ GitHub Releases.")?;
    let tag = release.tag_name;
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(&tag))
        .context("GitHub вернул неверный номер версии.")?;
    if release.draft
        || release.prerelease
        || !version.pre.is_empty()
        || !version.build.is_empty()
        || version <= Version::parse(current)?
    {
        return Ok(None);
    }
    let version = version.to_string();
    let package = platform.and_then(|suffix| {
        let name = format!("Tamus-{version}-{suffix}");
        let url = format!("{RELEASES}/download/{tag}/{name}");
        let mut matches = release.assets.iter().filter(|a| a.name == name);
        let a = matches.next()?;
        if matches.next().is_some()
            || a.browser_download_url != url
            || !(1..=MAX_PACKAGE).contains(&a.size)
        {
            return None;
        }
        let hash = a.digest.as_ref()?.strip_prefix("sha256:")?;
        if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        Some(Package {
            name,
            size: a.size,
            version: version.clone(),
            url,
            sha256: hash.to_ascii_lowercase(),
        })
    });
    let notes = release
        .body
        .unwrap_or_default()
        .chars()
        .take(24000)
        .collect();
    Ok(Some(Release {
        version,
        notes,
        url: format!("{RELEASES}/tag/{tag}"),
        package,
    }))
}

fn agent(timeout: u64) -> Agent {
    let tls = ureq::tls::TlsConfig::builder();
    #[cfg(any(windows, target_os = "macos"))]
    let tls = tls
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier);
    Agent::new_with_config(
        Agent::config_builder()
            .tls_config(tls.build())
            .https_only(true)
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_global(Some(Duration::from_secs(timeout)))
            .user_agent(concat!("Tamus/", env!("CARGO_PKG_VERSION")))
            .build(),
    )
}

fn network_error(error: ureq::Error) -> anyhow::Error {
    use std::io::ErrorKind;
    let disconnected = matches!(&error,ureq::Error::Io(e) if matches!(e.kind(), ErrorKind::NetworkUnreachable | ErrorKind::NetworkDown | ErrorKind::NotConnected | ErrorKind::HostUnreachable));
    match error {
        _ if disconnected => {
            anyhow!("Нет подключения к интернету. Проверьте сеть и повторите попытку.")
        }
        ureq::Error::HostNotFound => {
            anyhow!("Не удалось найти GitHub. Проверьте подключение к интернету и настройки DNS.")
        }
        ureq::Error::Timeout(_) => anyhow!(
            "GitHub не ответил вовремя. Проверьте подключение к интернету и повторите попытку."
        ),
        ureq::Error::BodyExceedsLimit(_) => anyhow!("Ответ GitHub превышает допустимый размер."),
        _ => anyhow!(
            "Не удалось подключиться к GitHub. Проверьте интернет, настройки сети и сертификаты HTTPS."
        ),
    }
}

fn status(code: u16) -> Result<()> {
    match code {
        200 => Ok(()),
        403 | 429 => bail!("GitHub ограничил число запросов. Повторите проверку позже."),
        404 => bail!("На GitHub не найден опубликованный релиз Tamus."),
        500..=599 => bail!("GitHub временно недоступен (HTTP {code}). Повторите попытку позже."),
        _ => bail!("GitHub вернул ошибку HTTP {code}."),
    }
}

pub(super) fn check() -> Result<Option<Release>> {
    let mut response = agent(18)
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(network_error)?;
    status(response.status().as_u16())?;
    let data = response
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_vec()
        .map_err(network_error)?;
    let target = suffix(
        std::env::consts::OS,
        std::env::consts::ARCH,
        super::install::system_install()?,
    );
    parse(&data, env!("CARGO_PKG_VERSION"), target)
}

fn trusted_redirect(raw: &str) -> bool {
    Url::parse(raw).is_ok_and(|url| {
        url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none()
            && matches!(
                url.host_str(),
                Some(
                    "release-assets.githubusercontent.com"
                        | "objects.githubusercontent.com"
                        | "github-releases.githubusercontent.com"
                )
            )
    })
}

fn fetch(package: &Package) -> Result<Response<Body>> {
    let client = agent(180);
    let mut url = package.url.clone();
    for _ in 0..4 {
        let response = client.get(&url).call().map_err(network_error)?;
        if !response.status().is_redirection() {
            status(response.status().as_u16())?;
            return Ok(response);
        }
        let target = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .context("GitHub не прислал адрес пакета.")?;
        ensure!(
            trusted_redirect(target),
            "GitHub перенаправил загрузку за пределы хранилища релизов. Загрузка остановлена."
        );
        url = target.to_owned();
    }
    bail!("Слишком много перенаправлений от GitHub.")
}

fn copy_verified(
    package: &Package,
    mut source: impl Read,
    mut out: impl Write,
    progress: &AtomicU64,
) -> Result<()> {
    let mut hash = Sha256::new();
    let mut total = 0;
    let mut buffer = [0; 32 * 1024];
    loop {
        let n = source
            .read(&mut buffer)
            .context("Загрузка с GitHub прервалась.")?;
        if n == 0 {
            break;
        }
        total += n as u64;
        ensure!(
            total <= package.size,
            "Размер файла больше указанного в релизе."
        );
        hash.update(&buffer[..n]);
        out.write_all(&buffer[..n])?;
        progress.store(total, Ordering::Relaxed);
    }
    ensure!(
        total == package.size,
        "Загрузка прервалась. Получена только часть пакета."
    );
    ensure!(
        format!("{:x}", hash.finalize()) == package.sha256,
        "Контрольная сумма SHA-256 не совпадает. Установка отменена."
    );
    Ok(())
}

pub(super) fn install(package: Package, progress: &AtomicU64) -> Result<()> {
    let dir = tempfile::Builder::new().prefix("tamus-update-").tempdir()?;
    let file = dir.path().join(&package.name);
    let mut response = fetch(&package)?;
    {
        let mut f = std::fs::File::create_new(&file)?;
        copy_verified(&package, response.body_mut().as_reader(), &mut f, progress)?;
        f.sync_all()?;
    }
    super::install::apply(&file, &package.version)?;
    // The Windows installer must survive until this process has exited.
    #[cfg(windows)]
    let _ = dir.keep();
    Ok(())
}

#[cfg(any(test, feature = "screenshot"))]
pub(super) fn example() -> Release {
    Release{
        version:"0.3.0".into(),
        notes:"## Оформление диаграмм\n- Удобное сохранение проектов и экспорт изображений.\n- Встроенный чат и редактирование через MCP.".into(),
        url:RELEASES.into(),
        package:Some(Package{name:"Tamus · демоверсия".into(),size:17*1024*1024,version:"0.3.0".into(),url:String::new(),sha256:String::new()}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    const TARGET: &str = "macos-arm64.dmg";
    fn response() -> Value {
        let name = format!("Tamus-0.10.0-{TARGET}");
        json!({"tag_name":"v0.10.0","draft":false,"prerelease":false,
          "body":"## Сохранение\n- Исправлена проверка",
          "assets":[{"name":name,"size":4,"digest":format!("sha256:{:x}",Sha256::digest(b"data")),
          "browser_download_url":format!("{RELEASES}/download/v0.10.0/{name}")}]})
    }
    fn parsed(value: &Value, current: &str) -> Option<Release> {
        parse(&serde_json::to_vec(value).unwrap(), current, Some(TARGET)).unwrap()
    }

    #[test]
    fn only_a_new_stable_version_is_offered() {
        let mut v = response();
        let r = parsed(&v, "0.9.9").unwrap();
        assert_eq!(r.version, "0.10.0");
        assert!(r.notes.contains("проверка"));
        assert!(r.package.is_some());
        assert!(parsed(&v, "0.10.0").is_none());
        assert!(parsed(&v, "0.11.0").is_none());
        v["prerelease"] = json!(true);
        assert!(parsed(&v, "0.1.0").is_none());
        v["prerelease"] = json!(false);
        v["tag_name"] = json!("v0.4.0-rc.2");
        assert!(parsed(&v, "0.1.0").is_none());
    }
    #[test]
    fn foreign_ambiguous_or_unverifiable_assets_are_never_installed() {
        for (field, bad) in [
            ("digest", Value::Null),
            ("digest", json!("sha256:123")),
            ("size", json!(0)),
            ("size", json!(MAX_PACKAGE + 1)),
            ("name", json!("../other")),
            ("browser_download_url", json!("https://example.net/pkg")),
        ] {
            let mut r = response();
            r["assets"][0][field] = bad;
            assert!(parsed(&r, "0.1.0").unwrap().package.is_none());
        }
        let mut r = response();
        r["assets"] = json!([r["assets"][0], r["assets"][0]]);
        assert!(parsed(&r, "0.1.0").unwrap().package.is_none());
        for url in [
            "https://objects.githubusercontent.com.fake.invalid/x",
            "http://release-assets.githubusercontent.com/p",
            "https://name@objects.githubusercontent.com/",
        ] {
            assert!(!trusted_redirect(url));
        }
        assert!(trusted_redirect(
            "https://release-assets.githubusercontent.com/path?token=temp"
        ));
    }
    #[test]
    fn truncated_and_corrupted_downloads_fail_before_installation() {
        let p = parsed(&response(), "0.2.0").unwrap().package.unwrap();
        let n = AtomicU64::default();
        for bytes in [&b"dat"[..], &b"DATA"[..], &b"data2"[..]] {
            assert!(copy_verified(&p, bytes, Vec::new(), &n).is_err());
        }
        let mut out = vec![];
        copy_verified(&p, &b"data"[..], &mut out, &n).unwrap();
        assert_eq!(out, b"data");
        assert_eq!(n.load(Ordering::Relaxed), 4);
    }
    #[test]
    fn known_platforms_choose_their_own_packages() {
        for (os, arch, system, expected) in [
            ("macos", "aarch64", false, "macos-arm64.dmg"),
            ("macos", "x86_64", false, "macos-x86_64.dmg"),
            ("macos", "aarch64", true, "macos-universal.dmg"),
            ("windows", "x86_64", false, "windows-x64-setup.exe"),
            ("windows", "aarch64", true, "windows-arm64-setup.exe"),
            ("linux", "aarch64", true, "linux-aarch64.deb"),
            ("linux", "x86_64", false, "linux-x86_64.tar.gz"),
        ] {
            assert_eq!(suffix(os, arch, system), Some(expected));
        }
        assert_eq!(suffix("windows", "x86", false), None);
    }
    #[test]
    fn separates_offline_rate_limit_and_github_service_errors() {
        let offline = ureq::Error::Io(std::io::ErrorKind::NetworkUnreachable.into());
        assert!(
            network_error(offline)
                .to_string()
                .contains("Нет подключения")
        );
        assert!(
            status(503)
                .unwrap_err()
                .to_string()
                .contains("GitHub временно недоступен")
        );
        assert!(
            status(429)
                .unwrap_err()
                .to_string()
                .contains("число запросов")
        );
    }
}
