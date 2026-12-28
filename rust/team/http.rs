//! HTTP/1 transport. Listen on loopback only. A deployment on a public
//! network requires a TLS reverse proxy. Project URLs never contain keys.
use super::*;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Request, Response, StatusCode,
    body::{Bytes, Incoming},
    header,
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::{convert::Infallible, net::SocketAddr, sync::Arc, time::Duration};
use tokio::{net::TcpListener, runtime::Runtime, sync::Semaphore, task::JoinHandle};

const BRANCHES: &str = "/v1/branches";
const INFO: &str = "/v1/info";
const PERSONAL_KEY: &str = "/v1/key";
pub(super) const KEY_KIND: &str = "application/vnd.tamus.key-digest";
const HISTORY: &str = "/v1/history";
const RSF: &str = "/v1/rsf";
const MAX_CONNECTIONS: usize = 8;
const SECONDS: u64 = 90;
pub(super) const MESSAGE: &str = "x-tamus-message";
type Reply = Response<Full<Bytes>>;

pub struct Server {
    address: SocketAddr,
    runtime: Runtime,
    job: JoinHandle<Result<()>>,
}

impl Server {
    /// Port zero selects a free port, useful for temporary sessions and tests.
    /// Dropping Server shuts down its listener and connection tasks.
    pub fn bind(repo: Repository, address: SocketAddr) -> Result<Self> {
        ensure!(
            address.ip().is_loopback(),
            "Сервер принимает HTTP только на локальном адресе. Для внешнего подключения настройте HTTPS."
        );
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(4)
            .enable_all()
            .build()?;
        let listener = runtime
            .block_on(TcpListener::bind(address))
            .with_context(|| format!("Не удалось открыть сервер на {address}"))?;
        let address = listener.local_addr()?;
        let job = runtime.spawn(listen(listener, repo));
        Ok(Self {
            address,
            runtime,
            job,
        })
    }
    pub fn address(&self) -> SocketAddr {
        self.address
    }
    pub fn wait(self) -> Result<()> {
        self.runtime.block_on(self.job)?
    }
}

async fn listen(listener: TcpListener, repo: Repository) -> Result<()> {
    let gate = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let permit = gate.clone().acquire_owned().await?;
        let (stream, remote) = listener.accept().await?;
        if !remote.ip().is_loopback() {
            continue;
        }
        let local = repo.clone();
        tokio::spawn(async move {
            let _slot = permit;
            let connection = http1::Builder::new()
                .keep_alive(false)
                .timer(TokioTimer::new())
                .header_read_timeout(Duration::from_secs(8))
                .max_headers(40)
                .max_buf_size(32768)
                .serve_connection(
                    TokioIo::new(stream),
                    service_fn(move |request| handle(local.clone(), request)),
                );
            let _ = tokio::time::timeout(Duration::from_secs(SECONDS), connection).await;
        });
    }
}
fn response(status: StatusCode, mime: &str, data: Vec<u8>) -> Reply {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, "private, no-store")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(Full::new(Bytes::from(data)))
        .expect("static response header")
}
fn json<T: Serialize>(v: &T) -> Result<Reply> {
    Ok(response(
        StatusCode::OK,
        "application/json",
        serde_json::to_vec(v)?,
    ))
}
impl Problem {
    pub(super) fn status(&self) -> StatusCode {
        match self {
            Self::Authentication => StatusCode::UNAUTHORIZED,
            Self::Permission => StatusCode::FORBIDDEN,
            Self::Scope => StatusCode::CONFLICT,
            Self::Conflict => StatusCode::PRECONDITION_FAILED,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::Invalid => StatusCode::UNPROCESSABLE_ENTITY,
            Self::Quota => StatusCode::INSUFFICIENT_STORAGE,
            Self::Busy => StatusCode::SERVICE_UNAVAILABLE,
            Self::Corrupt => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
    pub(super) fn from_status(code: StatusCode) -> Option<Self> {
        [
            Self::Authentication,
            Self::Permission,
            Self::Scope,
            Self::Conflict,
            Self::NotFound,
            Self::TooLarge,
            Self::Invalid,
            Self::Quota,
            Self::Busy,
            Self::Corrupt,
        ]
        .into_iter()
        .find(|p| p.status() == code)
    }
}
async fn handle(repo: Repository, r: Request<Incoming>) -> Result<Reply, Infallible> {
    let result = process(repo, r).await.unwrap_or_else(|e| {
        // Never echo filesystem paths, uploaded data, or tracebacks to a client.
        let (code, text) = if let Some(problem) = e.downcast_ref::<Problem>() {
            (problem.status(), problem.to_string())
        } else {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Ошибка хранилища проекта".to_string(),
            )
        };
        response(code, "text/plain; charset=utf-8", text.into_bytes())
    });
    Ok(result)
}
fn number(s: &str) -> Result<u64> {
    ensure!(
        !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()),
        Problem::Invalid
    );
    s.parse::<u64>().map_err(|_| Problem::Invalid.into())
}
fn resource<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
    path.strip_prefix(prefix)?.strip_prefix('/')
}
fn route(path: &str) -> Result<(u64, String)> {
    if let Some(fields) = resource(path, BRANCHES) {
        let (raw, operation) = fields.split_once('/').context(Problem::NotFound)?;
        let id = number(raw)?;
        ensure!(id > 0 && id < MAX_BRANCHES as u64, Problem::NotFound);
        return Ok((id, format!("/v1/{operation}")));
    }
    Ok((0, path.to_owned()))
}
fn read(repo: Repository, key: Key, branch: u64, path: &str) -> Result<Reply> {
    if path == BRANCHES && branch == 0 {
        return json(&repo.branches(&key)?);
    }
    if path == INFO {
        return json(&repo.branch_info(&key, branch)?);
    }
    if path == HISTORY {
        return json(&repo.branch_history(&key, branch, None)?);
    }
    if let Some(n) = resource(path, HISTORY) {
        return json(&repo.branch_history(&key, branch, Some(number(n)?))?);
    }
    if let Some(n) = resource(path, RSF) {
        let data = repo.read_branch(&key, branch, number(n)?)?;
        return Ok(response(StatusCode::OK, "application/octet-stream", data));
    }
    bail!(Problem::NotFound)
}
async fn process(repo: Repository, request: Request<Incoming>) -> Result<Reply> {
    let (meta, body) = request.into_parts();
    ensure!(
        meta.uri.query().is_none() && !meta.headers.contains_key(header::ORIGIN),
        Problem::Invalid
    );
    let get = |h: &str| {
        let mut values = meta.headers.get_all(h).iter();
        let value = values.next()?.to_str().ok()?;
        values.next().is_none().then_some(value)
    };
    let token = get("authorization")
        .and_then(|s| s.strip_prefix("Bearer "))
        .context(Problem::Authentication)?;
    let key = Key::parse(token)?;
    let (branch, path) = route(meta.uri.path())?;
    if meta.method == hyper::Method::GET {
        return tokio::task::spawn_blocking(move || read(repo, key, branch, &path)).await?;
    }
    if meta.method == hyper::Method::PUT && path == BRANCHES && branch == 0 {
        ensure!(
            get("content-type") == Some("application/json"),
            Problem::Invalid
        );
        let len = number(get("content-length").context(Problem::Invalid)?)?;
        ensure!(len <= 4096, Problem::Invalid);
        let bytes = Limited::new(body, 4096)
            .collect()
            .await
            .map_err(|_| Problem::Invalid)?
            .to_bytes();
        ensure!(bytes.len() as u64 == len, Problem::Invalid);
        let request = serde_json::from_slice::<EditBranch>(&bytes).map_err(|_| Problem::Invalid)?;
        return tokio::task::spawn_blocking(move || json(&repo.edit_branch(&key, request)?))
            .await?;
    }
    if meta.method == hyper::Method::PUT && path == PERSONAL_KEY && branch == 0 {
        ensure!(
            get("content-type") == Some(KEY_KIND) && get("content-length") == Some("64"),
            Problem::Invalid
        );
        let data = Limited::new(body, 64)
            .collect()
            .await
            .map_err(|_| Problem::Invalid)?
            .to_bytes();
        return tokio::task::spawn_blocking(move || {
            let replacement = std::str::from_utf8(&data).map_err(|_| Problem::Invalid)?;
            repo.replace_personal_key(&key, replacement)?;
            json(&true)
        })
        .await?;
    }
    ensure!(
        meta.method == hyper::Method::PUT && path == RSF,
        Problem::NotFound
    );
    let base = get("if-match")
        .and_then(|s| s.strip_prefix('"'))
        .and_then(|s| s.strip_suffix('"'))
        .context(Problem::Conflict)
        .and_then(number)?;
    let msg = get(MESSAGE)
        .filter(|s| s.len() <= MAX_MESSAGE * 6)
        .context(Problem::Invalid)?;
    let message = String::from_utf8(BASE64.decode(msg).map_err(|_| Problem::Invalid)?)
        .map_err(|_| Problem::Invalid)?;
    let len = number(get("content-length").context(Problem::Invalid)?)?;
    ensure!(len <= MAX_BYTES, Problem::TooLarge);
    let (repo, key) = tokio::task::spawn_blocking(move || -> Result<_> {
        repo.preflight(&key, branch, base)?;
        Ok((repo, key))
    })
    .await??;
    let data = Limited::new(body, MAX_BYTES as usize)
        .collect()
        .await
        .map_err(|_| Problem::TooLarge)?
        .to_bytes();
    ensure!(data.len() as u64 == len, Problem::Invalid);
    tokio::task::spawn_blocking(move || json(&repo.accept(&key, branch, base, &message, &data)?))
        .await?
}
