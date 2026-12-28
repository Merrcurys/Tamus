//! Ephemeral project preview. Only one resource exists and its contents
//! can only come from the offline exporter, without file attachments.
use super::{Project, WebOptions};
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use http_body_util::Full;
use hyper::{
    Method, Request, Response, StatusCode,
    body::{Bytes, Incoming},
    header,
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::{
    convert::Infallible,
    net::{Ipv4Addr, SocketAddr},
    sync::Arc,
    thread::JoinHandle,
    time::Duration,
};
use tokio::{
    net::TcpListener,
    sync::{Semaphore, oneshot, watch},
};

pub struct Snapshot(Bytes);

impl Snapshot {
    pub fn capture(project: &Project) -> Result<Self> {
        Ok(Self(project.web(WebOptions { attachments: false })?.into()))
    }
}

/// A link is private to this process and this particular preview. Avoid
/// deriving Debug or persisting it in recent files or diagnostic output.
pub struct Preview {
    url: String,
    data: watch::Sender<Bytes>,
    shutdown: Option<oneshot::Sender<()>>,
    worker: Option<JoinHandle<()>>,
}

impl Preview {
    pub fn start(snapshot: Snapshot) -> Result<Self> {
        Self::on_port(snapshot, 0)
    }

    /// The socket always stays on loopback. A fixed port does not replace
    /// the secret part of the address and cannot weaken the origin check.
    pub fn on_port(snapshot: Snapshot, port: u16) -> Result<Self> {
        ensure!(
            port == 0 || port >= 1024,
            "Укажите 0 или порт от 1024 до 65535"
        );
        let mut random = [0; 24];
        getrandom::fill(&mut random)
            .map_err(|e| anyhow::anyhow!("Не удалось создать приватную ссылку: {e}"))?;
        let path = format!("/{}/", URL_SAFE_NO_PAD.encode(random));
        let socket = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .context("Не удалось открыть сервер просмотра на 127.0.0.1")?;
        socket.set_nonblocking(true)?;
        let address = socket.local_addr()?;
        let url = format!("http://{address}{path}");
        let (data, source) = watch::channel(snapshot.0);
        let resource = Arc::new(Resource {
            address,
            path,
            source,
        });
        let (shutdown, stop) = oneshot::channel();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let listener = {
            let _guard = runtime.enter();
            TcpListener::from_std(socket)?
        };
        let worker = std::thread::Builder::new()
            .name("local-preview".into())
            .spawn(move || {
                runtime.spawn(listen(listener, resource));
                // Dropping the runtime cancels slow requests as well as accept().
                let _ = runtime.block_on(stop);
            })?;
        Ok(Self {
            url,
            data,
            shutdown: Some(shutdown),
            worker: Some(worker),
        })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// Keep both the port and the browser's current fragment intact.
    /// Previously loaded pages only change on a user-initiated reload.
    pub fn replace(&self, snapshot: Snapshot) -> Result<()> {
        ensure!(
            self.data.send(snapshot.0).is_ok(),
            "Локальный сервер остановлен"
        );
        Ok(())
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Resource {
    address: SocketAddr,
    path: String,
    source: watch::Receiver<Bytes>,
}

async fn listen(listener: TcpListener, resource: Arc<Resource>) {
    let gate = Arc::new(Semaphore::new(8));
    while let Ok(permit) = gate.clone().acquire_owned().await {
        let Ok((stream, peer)) = listener.accept().await else {
            // Recover from temporary file descriptor exhaustion without spinning.
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        if !peer.ip().is_loopback() {
            continue;
        }
        let resource = resource.clone();
        tokio::spawn(async move {
            let _slot = permit;
            let connection = http1::Builder::new()
                .keep_alive(false)
                .timer(TokioTimer::new())
                .header_read_timeout(Duration::from_secs(5))
                .max_headers(48)
                .max_buf_size(16384)
                .serve_connection(
                    TokioIo::new(stream),
                    service_fn(move |request| {
                        std::future::ready(Ok::<_, Infallible>(resource.serve(request)))
                    }),
                );
            let _ = tokio::time::timeout(Duration::from_secs(30), connection).await;
        });
    }
}

impl Resource {
    fn allows(&self, request: &Request<Incoming>) -> bool {
        let headers = request.headers();
        let host = self.address.to_string();
        request.uri().authority().is_none()
            && request
                .uri()
                .path_and_query()
                .is_some_and(|target| target.as_str() == self.path)
            && headers.get_all(header::HOST).iter().count() == 1
            && headers[header::HOST].as_bytes() == host.as_bytes()
            && !headers.contains_key(header::TRANSFER_ENCODING)
            && headers
                .get_all(header::CONTENT_LENGTH)
                .iter()
                .all(|length| length == "0")
            && headers
                .get_all(header::ORIGIN)
                .iter()
                .all(|origin| origin.as_bytes() == format!("http://{host}").as_bytes())
            && headers
                .get_all("sec-fetch-site")
                .iter()
                .all(|site| site == "none" || site == "same-origin")
    }

    fn serve(&self, request: Request<Incoming>) -> Response<Full<Bytes>> {
        let mut reply = Response::builder()
            .header(header::CACHE_CONTROL, "private, no-store")
            .header(header::REFERRER_POLICY, "no-referrer")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .header(header::X_FRAME_OPTIONS, "DENY")
            .header("cross-origin-resource-policy", "same-origin")
            .header(header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; script-src 'none'; font-src data:; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'; object-src 'none'; frame-ancestors 'none'");
        let data = if !self.allows(&request) {
            reply = reply.status(StatusCode::NOT_FOUND);
            Bytes::new()
        } else if !matches!(request.method(), &Method::GET | &Method::HEAD) {
            reply = reply
                .status(StatusCode::METHOD_NOT_ALLOWED)
                .header(header::ALLOW, "GET, HEAD");
            Bytes::new()
        } else {
            let bytes = self.source.borrow().clone();
            reply = reply
                .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                .header(header::CONTENT_LENGTH, bytes.len());
            if request.method() == Method::HEAD {
                Bytes::new()
            } else {
                bytes
            }
        };
        reply
            .body(Full::new(data))
            .expect("static HTTP response headers and a numeric length")
    }
}
