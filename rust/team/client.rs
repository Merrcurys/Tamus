//! Synchronous client. The desktop controller calls it on a worker thread.
//! No redirects or environment proxy for requests containing a team key.
use super::*;
use std::time::Duration;
use ureq::{
    Agent, Body,
    http::{Response, StatusCode},
    tls::TlsConfig,
};
use url::{Host, Url};

#[derive(Clone)]
pub struct Client {
    branch: u64,
    endpoint: String,
    key: Key,
    agent: Agent,
}
fn endpoint(input: &str) -> Result<String> {
    let bad = "Введите адрес сервера без пароля, параметров и фрагмента";
    let raw = input.trim();
    ensure!(
        raw.len() <= 2048 && !raw.chars().any(|c| c.is_control() || c == '\\'),
        bad
    );
    let mut url = Url::parse(raw).context(bad)?;
    ensure!(
        url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url.host().is_some(),
        bad
    );
    if url.scheme() == "http" {
        if url.host_str() == Some("localhost") {
            url.set_host(Some("127.0.0.1")).context(bad)?;
        }
        let local = match url.host() {
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            _ => false,
        };
        ensure!(local, "Для удалённого сервера нужен адрес https://");
    } else {
        ensure!(
            url.scheme() == "https",
            "Для удалённого сервера нужен адрес https://"
        );
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}
fn tls(authority: Option<&Path>) -> Result<TlsConfig> {
    use ureq::tls::{PemItem, RootCerts, parse_pem};
    let builder = TlsConfig::builder();
    #[cfg(any(windows, target_os = "macos"))]
    let builder = builder
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier);
    let Some(path) = authority else {
        return Ok(builder.build());
    };
    // A project may use its own certificate authority. Scope this trust to
    // this connection only. Never change OS trust or skip hostname checks.
    const LIMIT: u64 = 1024 * 1024;
    let mut pem = Zeroizing::new(Vec::new());
    let f =
        std::fs::File::open(path).context("Не удалось открыть сертификат центра сертификации")?;
    ensure!(f.metadata()?.is_file(), "Выберите файл сертификата");
    f.take(LIMIT + 1).read_to_end(&mut pem)?;
    ensure!(pem.len() as u64 <= LIMIT, "Файл сертификатов больше 1 МиБ");
    let mut roots = vec![];
    for item in parse_pem(&pem) {
        let PemItem::Certificate(cert) = item.context("Не удалось прочитать сертификат PEM")?
        else {
            bail!("Укажите только общедоступные сертификаты центра сертификации")
        };
        roots.push(cert);
    }
    ensure!(!roots.is_empty(), "В файле нет сертификата PEM");
    Ok(builder.root_certs(RootCerts::from(roots)).build())
}
fn read_body(mut r: Response<Body>, max: u64) -> Result<Vec<u8>> {
    let status = r.status();
    if let Some(problem) = Problem::from_status(status) {
        bail!(problem);
    }
    ensure!(
        status == StatusCode::OK,
        "Запрос отклонён сервером (HTTP {})",
        status.as_u16()
    );
    let bytes = r
        .body_mut()
        .with_config()
        .limit(max)
        .read_to_vec()
        .context("Не удалось прочитать ответ сервера")?;
    Ok(bytes)
}
fn parse<T: serde::de::DeserializeOwned>(r: Response<Body>) -> Result<T> {
    serde_json::from_slice(&read_body(r, MAX_META)?).context("Ответ не соответствует формату Tamus")
}
impl Client {
    pub fn new(address: &str, key: Key) -> Result<Self> {
        Self::with_ca(address, key, None)
    }
    pub fn with_ca(address: &str, key: Key, authority: Option<&Path>) -> Result<Self> {
        let endpoint = endpoint(address)?;
        ensure!(
            authority.is_none() || endpoint.starts_with("https://"),
            "Сертификат можно выбрать только для HTTPS"
        );
        let config = Agent::config_builder()
            .tls_config(tls(authority)?)
            .http_status_as_error(false)
            .proxy(None)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_global(Some(Duration::from_secs(95)))
            .user_agent(concat!("Tamus/", env!("CARGO_PKG_VERSION")))
            .build();
        Ok(Self {
            branch: 0,
            endpoint,
            key,
            agent: Agent::new_with_config(config),
        })
    }
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }
    fn authorization(&self) -> Result<ureq::http::HeaderValue> {
        let text = Zeroizing::new(format!("Bearer {}", self.key.text.as_str()));
        let mut v = ureq::http::HeaderValue::from_str(text.as_str())
            .map_err(|_| Problem::Authentication)?;
        v.set_sensitive(true);
        Ok(v)
    }
    /// Branch-specific requests have distinct paths. A reverse proxy or
    /// older server cannot silently treat an ignored header as the root.
    fn address(&self, resource: &str) -> String {
        if self.branch == 0 || resource == "branches" {
            format!("{}/v1/{resource}", self.endpoint)
        } else {
            format!("{}/v1/branches/{}/{resource}", self.endpoint, self.branch)
        }
    }
    pub fn branch_id(&self) -> u64 {
        self.branch
    }
    pub fn activate_branch(&self, id: u64) -> Result<Self> {
        ensure!(id < MAX_BRANCHES as u64, Problem::NotFound);
        let client = Self {
            branch: id,
            ..self.clone()
        };
        client.info()?;
        Ok(client)
    }
    pub fn branches(&self) -> Result<Vec<Branch>> {
        let rows: Vec<Branch> = parse(self.get("branches")?)?;
        ensure!(
            !rows.is_empty()
                && rows.len() <= MAX_BRANCHES
                && rows.iter().enumerate().all(|(i, b)| b.valid()
                    && b.id == i as u64
                    && b.parent
                        .is_none_or(|parent| rows[parent as usize].head >= b.origin))
                && (self.branch as usize) < rows.len(),
            Problem::Corrupt
        );
        Ok(rows)
    }
    fn edit_branch(&self, action: EditBranch) -> Result<Branch> {
        let response = self
            .agent
            .put(self.address("branches"))
            .header("authorization", self.authorization()?)
            .header("content-type", "application/json")
            .send(serde_json::to_vec(&action)?.as_slice())
            .context("Проверьте список веток перед повторной попыткой.")?;
        let b: Branch = parse(response)?;
        ensure!(
            b.valid()
                && match action {
                    EditBranch::Child {
                        parent,
                        base,
                        reason,
                    } =>
                        b.parent == Some(parent)
                            && b.origin == base
                            && b.head == 1
                            && b.reason == reason,
                    EditBranch::Comment {
                        id,
                        generation,
                        reason,
                    } =>
                        b.id == id
                            && Some(b.generation) == generation.checked_add(1)
                            && b.reason == reason,
                },
            Problem::Corrupt
        );
        Ok(b)
    }
    pub fn create_branch(&self, base: u64, reason: &str) -> Result<Branch> {
        self.edit_branch(EditBranch::Child {
            parent: self.branch,
            base,
            reason: comment(reason)?.to_owned(),
        })
    }
    pub fn edit_branch_comment(&self, generation: u64, reason: &str) -> Result<Branch> {
        self.edit_branch(EditBranch::Comment {
            id: self.branch,
            generation,
            reason: comment(reason)?.to_owned(),
        })
    }
    fn get(&self, resource: &str) -> Result<Response<Body>> {
        let r = self
            .agent
            .get(self.address(resource))
            .header("authorization", self.authorization()?)
            .call()
            .context("Не удалось подключиться к серверу Tamus")?;
        Ok(r)
    }
    pub fn info(&self) -> Result<Info> {
        let info: Info = parse(self.get("info")?)?;
        ensure!(
            info.branch == self.branch
                && info.project == self.key.project
                && info.member.id == self.key.id
                && info.member.active
                && line(&info.member.name, 96)
                && line(&info.title, 120)
                && info.head.valid()
                && info.valid_groups(),
            Problem::Corrupt
        );
        Ok(info)
    }
    pub fn history(&self, before: Option<u64>) -> Result<Vec<Revision>> {
        let path = before.map_or_else(|| "history".to_string(), |n| format!("history/{n}"));
        let list: Vec<Revision> = parse(self.get(&path)?)?;
        ensure!(
            list.len() <= MAX_HISTORY
                && list.iter().all(Revision::valid)
                && list
                    .windows(2)
                    .all(|w| w[0].number.checked_sub(1) == Some(w[1].number))
                && before.is_none_or(|n| list.iter().all(|r| r.number < n)),
            Problem::Corrupt
        );
        Ok(list)
    }
    pub fn revision(&self, number: u64) -> Result<Revision> {
        ensure!(number != 0, Problem::NotFound);
        self.history(number.checked_add(1))?
            .into_iter()
            .find(|r| r.number == number)
            .context(Problem::NotFound)
    }
    pub fn download(&self, r: &Revision) -> Result<Vec<u8>> {
        ensure!(r.valid(), Problem::Corrupt);
        let data = read_body(self.get(&format!("rsf/{}", r.number))?, r.bytes)?;
        r.verify(&data)?;
        Ok(data)
    }
    pub fn open(&self, r: &Revision) -> Result<crate::Project> {
        crate::Project::from_rsf(&self.download(r)?)
    }
    /// Persist a new key before the server can revoke the current one.
    /// No raw replacement secret is sent by the rotation request, written
    /// into the project or returned to the caller as text.
    pub fn replace_key(&self, output: &Path) -> Result<(Self, Info)> {
        ensure!(
            output.extension().is_some_and(|s| s == "tamus-key"),
            "Нужен новый файл с расширением .tamus-key"
        );
        self.info()?;
        let next = Key::generate(self.key.id, &self.key.project)?;
        let digest = hash(next.text.as_bytes());
        next.save(output)?;
        #[cfg(unix)]
        {
            let folder = output
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            std::fs::File::open(folder)?
                .sync_all()
                .context("Файл создан, но запись не подтверждена. Старый ключ остался в силе.")?;
        }
        let stored = Key::read(output)
            .context("Не удалось прочитать новый файл. Ключ на сервере не изменён.")?;
        ensure!(
            stored.text == next.text,
            "Файл изменился. Ключ на сервере не изменён."
        );
        let changed = (|| -> Result<()> {
            let response = self
                .agent
                .put(format!("{}/v1/key", self.endpoint))
                .header("authorization", self.authorization()?)
                .header("content-type", super::http::KEY_KIND)
                .send(digest.as_bytes())
                .context("Нет ответа на запрос замены ключа")?;
            ensure!(read_body(response, 32)? == b"true", Problem::Corrupt);
            Ok(())
        })();
        // A dropped reply does not tell us whether the server committed.
        // Confirm by opening a new authenticated session before reporting
        // success. Never retry a write with an obsolete key.
        let client = Self {
            key: next,
            ..self.clone()
        };
        match client.info() {
            Ok(info) => Ok((client, info)),
            Err(e) => {
                if self.info().is_ok() {
                    return Err(changed.err().unwrap_or(e)).context("Старый ключ действует. Новый файл не подтверждён сервером. Проверьте версию сервера.");
                }
                Err(e).context("Не удалось подтвердить замену. Сохраните оба файла. После восстановления связи откройте проект новым ключом, затем при необходимости прежним.")
            }
        }
    }

    pub fn publish(&self, base: u64, message: &str, data: &[u8]) -> Result<Revision> {
        let text = comment(message)?;
        ensure!(data.len() as u64 <= MAX_BYTES, Problem::TooLarge);
        ensure!(base > 0 && base < u64::MAX, Problem::Conflict);
        let response = self
            .agent
            .put(self.address("rsf"))
            .header("authorization", self.authorization()?)
            // The server checks authorization and If-Match before polling
            // the body. An eager upload can lose a 412 to a reset/broken pipe
            // while writing the remaining bytes. Let Hyper acknowledge the
            // headers first. ureq also handles proxies that omit the interim
            // response by proceeding after its bounded await-100 interval.
            .header("expect", "100-continue")
            .header("if-match", format!("\"{base}\""))
            .header("content-type", "application/octet-stream")
            .header(super::http::MESSAGE, BASE64.encode(text.as_bytes()))
            .send(data)
            .context(
                "Не удалось подтвердить публикацию. Проверьте журнал перед повторной попыткой.",
            )?;
        let revision: Revision = parse(response)?;
        ensure!(
            revision.valid()
                && (revision.number == base
                    || (revision.number == base + 1 && revision.member == self.key.id)),
            Problem::Corrupt
        );
        revision.verify(data)?;
        Ok(revision)
    }
}
