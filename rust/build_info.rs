//! Only validated workflow numbers and abbreviated commits can appear
//! in a support summary. Do not copy arbitrary environment values.
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Build<'a> {
    number: &'a str,
    revision: &'a str,
}

pub fn from_parts<'a>(number: Option<&'a str>, revision: Option<&'a str>) -> Option<Build<'a>> {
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

pub fn current() -> Option<Build<'static>> {
    from_parts(option_env!("GITHUB_RUN_NUMBER"), option_env!("GITHUB_SHA"))
}

pub fn credits() -> String {
    format!(
        "Tamus разработали {}.",
        env!("CARGO_PKG_AUTHORS").replace(':', " и ")
    )
}

pub fn label(build: Option<Build<'_>>) -> String {
    build.map_or_else(
        || "Сборка без номера".to_owned(),
        |b| format!("Сборка №{} · {}", b.number, b.revision),
    )
}
