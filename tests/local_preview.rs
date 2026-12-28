use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};
use tamus::{
    Project,
    web::{
        WebOptions,
        preview::{Preview, Snapshot},
    },
};

fn address(server: &Preview) -> (SocketAddr, String) {
    let url = url::Url::parse(server.url()).unwrap();
    let address = url.socket_addrs(|| None).unwrap()[0];
    assert_eq!(address.ip().to_string(), "127.0.0.1");
    assert_eq!(url.path().len(), 34);
    assert!(url.query().is_none());
    (address, url.path().to_owned())
}
fn fetch(
    address: SocketAddr,
    method: &str,
    host: &str,
    path: &str,
    extra: &str,
) -> (String, String) {
    let mut connection = TcpStream::connect_timeout(&address, Duration::from_secs(3)).unwrap();
    connection
        .set_read_timeout(Some(Duration::from_secs(8)))
        .unwrap();
    write!(
        connection,
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n{extra}\r\n"
    )
    .unwrap();
    let mut response = String::new();
    connection.read_to_string(&mut response).unwrap();
    let (meta, data) = response.split_once("\r\n\r\n").unwrap();
    (meta.to_lowercase(), data.to_owned())
}

#[test]
fn local_preview_reloads_the_explicit_snapshot_without_exposing_attachments_or_writing_files() {
    let mut p = Project::demo();
    let catalog = p.add_catalog("Образцы").unwrap();
    let item = p.add_item(catalog, -1, "Только в проекте").unwrap();
    let column = p.add_column(catalog, "Документ", "File", -1).unwrap();
    p.db.attach_file(item, column, "акт.txt", b"xyz!file".to_vec())
        .unwrap();
    let expected = p.web(WebOptions::default()).unwrap();
    let server = Preview::start(Snapshot::capture(&p).unwrap()).unwrap();
    let (addr, path) = address(&server);
    let host = addr.to_string();
    let url = server.url().to_owned();
    let next = "Согласовано в декабре";
    p.add_item(catalog, -1, next).unwrap();
    let (headers, page) = fetch(addr, "GET", &host, &path, "Sec-Fetch-Site: none\r\n");
    assert!(headers.starts_with("http/1.1 200"));
    for field in [
        "no-store",
        "frame-ancestors 'none'",
        "script-src 'none'",
        "no-referrer",
        "nosniff",
        "same-origin",
        "text/html; charset=utf-8",
    ] {
        assert!(headers.contains(field), "{field}");
    }
    assert_eq!(page, expected);
    assert!(page.contains("акт.txt"));
    assert!(!page.contains("eHl6IWZpbGU=") && !page.contains(next));
    let (headers, empty) = fetch(addr, "HEAD", &host, &path, "");
    assert!(headers.starts_with("http/1.1 200"));
    assert!(headers.contains(&format!("content-length: {}", page.len())));
    assert!(empty.is_empty());
    server.replace(Snapshot::capture(&p).unwrap()).unwrap();
    assert_eq!(url, server.url());
    let (_, page) = fetch(addr, "GET", &host, &path, "Sec-Fetch-Site: same-origin\r\n");
    assert!(page.contains(next));
    assert!(!page.contains(&path));
    let pending = TcpStream::connect(addr).unwrap();
    drop(server);
    assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_err());
    drop(pending);
}

#[test]
fn local_preview_rejects_wrong_host_cross_site_guesses_and_every_write() {
    let server = Preview::start(Snapshot::capture(&Project::demo()).unwrap()).unwrap();
    let other = Preview::start(Snapshot::capture(&Project::empty()).unwrap()).unwrap();
    let (addr, path) = address(&server);
    let host = addr.to_string();
    let (_, wrong) = address(&other);
    assert_ne!(path, wrong);
    for (method, domain, target, header, status) in [
        ("GET", "other.invalid", &*path, "", 404),
        ("GET", &host, &wrong, "", 404),
        ("GET", &host, "/", "", 404),
        ("GET", &host, &format!("{path}?key=1"), "", 404),
        ("GET", &host, &format!("{path}../private.rsf"), "", 404),
        (
            "GET",
            &host,
            &path,
            "Origin: https://other.invalid\r\n",
            404,
        ),
        ("GET", &host, &path, "Sec-Fetch-Site: cross-site\r\n", 404),
        ("GET", &host, &path, "Sec-Fetch-Site: same-site\r\n", 404),
        ("PUT", &host, &path, "", 405),
        ("POST", &host, &path, "", 405),
        ("DELETE", &host, &path, "", 405),
        ("OPTIONS", &host, &path, "", 405),
    ] {
        let (headers, data) = fetch(addr, method, domain, target, header);
        assert!(
            headers.starts_with(&format!("http/1.1 {status}")),
            "{method} {status}"
        );
        assert!(!headers.contains("access-control-allow-origin"));
        assert!(data.is_empty());
    }
    let (ok, _) = fetch(addr, "GET", &host, &path, "");
    assert!(ok.starts_with("http/1.1 200"));
}

#[test]
fn preview_accepts_only_unprivileged_ports_and_never_switches_a_busy_one_silently() {
    let capture = || Snapshot::capture(&Project::demo()).unwrap();
    assert!(Preview::on_port(capture(), 80).is_err());
    let first = Preview::start(capture()).unwrap();
    let (a, path) = address(&first);
    assert!(Preview::on_port(capture(), a.port()).is_err());
    drop(first);
    let next = Preview::on_port(capture(), a.port()).unwrap();
    let (b, new_path) = address(&next);
    assert_eq!(a, b);
    assert_ne!(path, new_path);
    assert!(fetch(b, "GET", &b.to_string(), &path, "").0.contains("404"));
    assert!(
        fetch(b, "GET", &b.to_string(), &new_path, "")
            .0
            .contains("200")
    );
}
