//! Keys stay outside project files and preferences. Bind each credential to
//! its profile, protocol and endpoint so an edited URL cannot inherit a key.
use super::*;
use keyring::{Entry as Credential, Error};
use sha2::{Digest, Sha256};

fn entry(prefs: &Preferences, p: &Profile) -> Result<Credential> {
    let dir = prefs.dir.as_ref().context("Нет каталога настроек Tamus")?;
    let identity = serde_json::to_vec(&(dir, &p.id, p.api, &p.base_url))?;
    let account = format!("{:x}", Sha256::digest(identity));
    Credential::new("Tamus.API", &account)
        .map_err(|_| anyhow::anyhow!("Недоступен Диспетчер учётных данных Windows"))
}

pub(super) fn load(prefs: &Preferences, p: &Profile) -> Result<Option<Zeroizing<String>>> {
    if prefs.dir.is_none() {
        return Ok(None);
    }
    match entry(prefs, p)?.get_secret() {
        Ok(bytes) => Ok(Some(Zeroizing::new(
            String::from_utf8(bytes)
                .map_err(|_| anyhow::anyhow!("Повреждён сохранённый ключ Tamus"))?,
        ))),
        Err(Error::NoEntry) => Ok(None),
        Err(_) => anyhow::bail!("Не удалось прочитать API-ключ из хранилища Windows"),
    }
}

fn write(prefs: &Preferences, p: &Profile, key: &str) -> Result<()> {
    let item = entry(prefs, p)?;
    if key.is_empty() {
        match item.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(_) => anyhow::bail!("Не удалось удалить API-ключ из хранилища Windows"),
        }
    } else {
        item.set_secret(key.as_bytes()).map_err(|_| {
            anyhow::anyhow!(
                "Не удалось сохранить API-ключ в хранилище Windows. Проверьте доступ и длину ключа."
            )
        })
    }
}

pub(super) fn update(
    prefs: &Preferences,
    old: Option<&Profile>,
    profile: &Profile,
    key: &str,
    remove: bool,
) -> Result<()> {
    if remove {
        if let Some(old) = old {
            write(prefs, old, "")?;
        }
        return Ok(());
    }
    if key.is_empty() && old.is_none() && prefs.dir.is_none() {
        return Ok(());
    }
    write(prefs, profile, key)?;
    if let Some(old) = old.filter(|old| old.api != profile.api || old.base_url != profile.base_url)
        && let Err(error) = write(prefs, old, "")
    {
        let _ = write(prefs, profile, "");
        return Err(error);
    }
    Ok(())
}
