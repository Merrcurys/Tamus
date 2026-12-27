use super::*;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::thread;

fn respond(
    status: &'static str,
    headers: &'static str,
    body: &[u8],
) -> (Address, thread::JoinHandle<String>) {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let target = Address::parse(&format!(
        "http://{}/books/start.html?view=1#part",
        socket.local_addr().unwrap()
    ))
    .unwrap();
    let data = body.to_vec();
    let server = thread::spawn(move || {
        let (mut stream, _) = socket.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(8)))
            .unwrap();
        let mut reader = BufReader::new(&stream);
        let mut input = String::new();
        loop {
            let read = reader.read_line(&mut input).unwrap();
            if read <= 2 {
                break;
            }
        }
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n\r\n",
            data.len()
        );
        let _ = stream.write_all(&data);
        input
    });
    (target, server)
}

#[test]
fn browser_home_uses_offline_articles_and_keeps_the_project_untouched() {
    let mut app = Editor::new(Preferences::default());
    app.request(Request::Demo);
    let revision = app.doc.revision();
    app.open_browser();
    let Some(Dialog::Browser(mut form)) = app.dialog.take() else {
        panic!()
    };
    form.wait().unwrap();
    assert!(app.preview.is_none() && !app.doc.dirty());
    let p = app.project();
    let initial = form.address.clone();
    assert_eq!(initial, "tamus://project/#home");
    assert_eq!(
        form.trail.current().unwrap().document.title,
        p.models[0].project
    );
    let href = format!("#page-{}", p.models[0].root);
    form.follow_link(p, &href).unwrap();
    form.wait().unwrap();
    assert!(form.trail.current().unwrap().document.picture.is_some());
    assert!(form.follow_link(p, "https://external.invalid").is_err());
    form.home(p).unwrap();
    assert_eq!(form.address, initial);
    assert!(form.pending.is_none());
    form.back();
    assert_eq!(form.address, format!("{}{}", trail::HOME, href));
    assert_eq!(app.doc.revision(), revision);
    assert!(!app.doc.dirty());
}

#[test]
fn browser_back_restores_filter_scroll_and_page_after_a_failed_visit() {
    let p = Project::demo();
    let mut form = Form::default();
    form.home(&p).unwrap();
    form.wait().unwrap();
    assert!(!form.trail.can_back());
    let v = form.trail.current_mut().unwrap();
    v.filter = "заказ".into();
    form.filter(true);
    assert!(!form.matches.is_empty());
    form.trail.current_mut().unwrap().offset = 72.;
    form.follow_link(&p, "#index").unwrap();
    form.wait().unwrap();
    assert!(form.trail.current().unwrap().filter.is_empty());
    form.back();
    let v = form.trail.current().unwrap();
    assert_eq!(v.offset, 72.);
    assert_eq!(v.filter, "заказ");
    let previous = v.location.clone();
    form.follow_link(&p, "#absent").unwrap();
    assert!(form.wait().is_err());
    assert_eq!(form.trail.current().unwrap().location, previous);
    assert!(form.trail.can_forward());
}

#[test]
fn browser_forward_reuses_the_original_document_and_changes_branch_only_on_success() {
    let p = Project::demo();
    let mut f = Form::default();
    let cached = Arc::new(Document::plain("Без запроса").unwrap());
    let b = Location::parse("https://example.invalid/").unwrap();
    f.trail.visit(Visit::new(
        Location::parse("#home").unwrap(),
        Arc::clone(&cached),
    ));
    f.trail.visit(Visit::new(b.clone(), Arc::clone(&cached)));
    f.back();
    f.forward();
    assert_eq!(f.trail.current().unwrap().location, b);
    assert!(Arc::ptr_eq(&cached, &f.trail.current().unwrap().document));
    assert!(f.pending.is_none());
    f.back();
    f.follow_link(&p, "#index").unwrap();
    f.wait().unwrap();
    assert!(!f.trail.can_forward());
    f.forward();
    assert_eq!(f.address, "tamus://project/#index");
    for i in 0..70 {
        f.trail.visit(Visit::new(
            Location::Local(format!("chart-{i}")),
            Arc::clone(&cached),
        ));
    }
    let mut visits = 1;
    while f.trail.back() {
        visits += 1;
    }
    assert_eq!(visits, 48);
}

#[test]
fn browser_opens_an_explicit_url_handles_relative_links_and_never_fetches_passive_resources() {
    let markup = r##"<html><head><title>Страница 1</title><style>body{display:none}</style><script>doNotExecute()</script></head><body>
<h1>Начало</h1><p id="part">Заказы &amp; склад</p>
<a href="../more?q=2">Дальше</a><a href="#part">Начало раздела</a>
<img src="https://invalid.invalid/pixel" alt="Логотип"><svg><title>Чужой рисунок</title></svg><iframe>not visible</iframe></body></html>"##;
    let (address, server) = respond(
        "200 OK",
        "Content-Type: text/html; charset=UTF-8\r\nSet-Cookie: token=private",
        markup.as_bytes(),
    );
    let p = Project::demo();
    let mut f = Form::default();
    let location = Location::parse(address.as_str()).unwrap();
    f.go_to_url(&p, location, false).unwrap();
    f.wait().unwrap();
    let request = server.join().unwrap().to_lowercase();
    assert!(request.starts_with("get /books/start.html?view=1 http/1.1"));
    for key in [
        "referer:",
        "authorization:",
        "cookie:",
        "#part",
        "tamus://",
        "заказ",
    ] {
        assert!(!request.contains(key), "{key}");
    }
    let page = f.trail.current().unwrap();
    assert!(page.first > 0);
    let doc = &page.document;
    assert!(doc.picture.is_none());
    assert_eq!(doc.title, "Страница 1");
    let visible = doc
        .rows
        .iter()
        .map(|r| r.text())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        visible.contains("Заказы & склад") && visible.contains("Логотип"),
        "{visible}"
    );
    for value in [
        "Чужой рисунок",
        "doNotExecute",
        "display:none",
        "not visible",
    ] {
        assert!(!visible.contains(value));
    }
    let link = doc
        .rows
        .iter()
        .flat_map(|r| r.runs.iter())
        .find_map(|s| s.href.clone())
        .unwrap();
    f.follow_link(&p, &link).unwrap();
    let (target, redirect) = f.prompt.as_ref().unwrap();
    assert!(!redirect && target.as_str().ends_with("/more?q=2"));
    assert!(f.pending.is_none());
    f.follow_link(&p, "#top").unwrap();
    assert!(f.pending.is_none() && f.prompt.is_none());
    assert!(f.address.ends_with("#top"));
    f.back();
    assert!(f.address.ends_with("#part"));
    f.forward();
    assert!(f.address.ends_with("#top"));
    assert!(f.pending.is_none());
}

#[test]
fn redirects_require_a_choice_and_files_credentials_scripts_and_binary_payloads_are_refused() {
    for target in [
        "file:///etc/hosts",
        "data:text/plain,abc",
        "javascript:alert(1)",
        "ftp://host/file",
        "https://user:pass@example.org",
        "http://host/\r\nbad",
        "bad",
    ] {
        assert!(Address::parse(target).is_err(), "{target}");
    }
    let (address, server) = respond(
        "302 Found",
        "Location: https://example.invalid/next",
        b"redirect",
    );
    let mut f = Form::default();
    let p = Project::demo();
    f.go_to_url(&p, Location::Web(address), false).unwrap();
    f.wait().unwrap();
    server.join().unwrap();
    let (proposed, redirect) = f.prompt.take().unwrap();
    assert!(redirect && proposed.as_str() == "https://example.invalid/next");
    assert!(f.pending.is_none() && f.trail.current().is_none());
    for (status, headers, bytes) in [
        ("403 Forbidden", "Content-Type: text/html", b"no".as_slice()),
        ("200 OK", "Content-Type: application/octet-stream", b"bin"),
        ("200 OK", "Content-Type: text/plain", b"nul\0"),
        ("302 Found", "Location: file:///tmp/a", b""),
    ] {
        let (address, server) = respond(status, headers, bytes);
        assert!(remote::fetch(&address).is_err());
        server.join().unwrap();
    }
}

#[test]
fn windows_text_long_unicode_and_preformatted_addresses_are_readable_without_a_browser_engine() {
    let (data, _, _) = encoding_rs::WINDOWS_1251
        .encode("<meta charset=\"windows-1251\"><h1>Заказы</h1><p>Описание</p>");
    let (address, server) = respond("200 OK", "Content-Type: text/html", &data);
    let remote::Response::View(page) = remote::fetch(&address).unwrap() else {
        panic!()
    };
    server.join().unwrap();
    assert_eq!(page.title, "Заказы");
    let marker = "Наш раздел";
    let link = address.resolve(&format!("#{marker}")).unwrap();
    let d = Document::html(
        &format!("<p>Введение</p><pre id=\"{marker}\">  Проверка\n    адресов</pre>"),
        false,
    )
    .unwrap();
    let line = d.anchor(link.fragment().unwrap()).unwrap();
    assert_eq!(d.rows[line].text(), "  Проверка");
    let input = "Ж😀".repeat(90_000);
    let d = Document::plain(&input).unwrap();
    assert_eq!(d.rows.iter().map(|r| r.text()).collect::<String>(), input);
}

#[test]
fn browser_refresh_replaces_the_page_without_extending_navigation_history() {
    let (url, server) = respond(
        "200 OK",
        "Content-Type: text/plain; charset=UTF-8",
        "Обновлено".as_bytes(),
    );
    let first = Location::Web(url.clone());
    let next = Location::Web(url.resolve("#chapter").unwrap());
    let old = Arc::new(Document::plain("Старая версия").unwrap());
    let mut f = Form::default();
    f.trail.visit(Visit::new(first.clone(), old.clone()));
    f.trail.visit(Visit::new(next.clone(), old.clone()));
    f.back();
    f.go_to_url(&Project::demo(), first, true).unwrap();
    f.wait().unwrap();
    assert!(
        server
            .join()
            .unwrap()
            .starts_with("GET /books/start.html?view=1 ")
    );
    assert_eq!(
        f.trail.current().unwrap().document.rows[0].text(),
        "Обновлено"
    );
    let new = f.trail.cache(&next).unwrap();
    assert!(!Arc::ptr_eq(&new, &old));
    assert!(!f.trail.can_back() && f.trail.can_forward());
    f.forward();
    assert!(Arc::ptr_eq(&old, &f.trail.current().unwrap().document));
    f.back();
    assert!(Arc::ptr_eq(&new, &f.trail.current().unwrap().document));
}

#[test]
fn browser_window_address_search_history_and_close_keep_the_file_unchanged() {
    let mut app = Editor::new(Preferences::default());
    app.request(Request::Demo);
    let bytes = app.project().rsf().unwrap();
    app.open_browser();
    let mut window = crate::desktop::test_window::Window::new(&mut app, vec2(1160., 780.));
    let wait = |app: &mut Editor, window: &mut crate::desktop::test_window::Window| {
        let Some(Dialog::Browser(form)) = app.dialog.as_mut() else {
            panic!("Ожидается просмотр страниц")
        };
        form.wait().unwrap();
        assert!(form.error.is_empty(), "{}", form.error);
        window.redraw(app);
    };
    wait(&mut app, &mut window);
    assert!(window.shows("Только чтение"));
    window.key(&mut app, Key::L, egui::Modifiers::COMMAND);
    window.text(&mut app, "#index");
    window.click(&mut app, "Перейти");
    wait(&mut app, &mut window);
    window.key(&mut app, Key::F, egui::Modifiers::COMMAND);
    window.text(&mut app, "заказ");
    let Some(Dialog::Browser(form)) = &app.dialog else {
        panic!()
    };
    assert_eq!(form.trail.current().unwrap().filter, "заказ");
    assert_eq!(form.address, "tamus://project/#index");
    window.click(&mut app, "Проект");
    wait(&mut app, &mut window);
    window.key(&mut app, Key::ArrowLeft, egui::Modifiers::ALT);
    let Some(Dialog::Browser(form)) = &app.dialog else {
        panic!()
    };
    assert_eq!(form.trail.current().unwrap().filter, "заказ");
    assert_eq!(form.address, "tamus://project/#index");
    window.click(&mut app, "Закрыть");
    assert!(app.dialog.is_none());
    assert_eq!(app.project().rsf().unwrap(), bytes);
}

#[test]
fn refresh_button_loads_new_text_once_into_the_same_history_entry() {
    let (url, server) = respond(
        "200 OK",
        "Content-Type: text/plain; charset=UTF-8",
        "Обновлено".as_bytes(),
    );
    let old = Arc::new(Document::plain("Старая версия").unwrap());
    let mut form = Form::default();
    form.trail.visit(Visit::new(Location::Web(url), old));
    form.selected();
    let mut app = Editor::new(Preferences::default());
    app.request(Request::Demo);
    let revision = app.doc.revision();
    app.dialog = Some(Dialog::Browser(Box::new(form)));
    let mut w = crate::desktop::test_window::Window::new(&mut app, vec2(1024., 800.));
    assert!(w.shows("Старая версия"));
    w.click(&mut app, "Обновить");
    let Some(Dialog::Browser(form)) = app.dialog.as_mut() else {
        panic!()
    };
    form.wait().unwrap();
    assert_eq!(
        form.trail.current().unwrap().document.rows[0].text(),
        "Обновлено"
    );
    assert!(!form.trail.can_back() && !form.trail.can_forward());
    w.redraw(&mut app);
    assert!(w.shows("Обновлено") && !w.shows("Старая версия"));
    assert!(
        server
            .join()
            .unwrap()
            .starts_with("GET /books/start.html?view=1 ")
    );
    assert_eq!(app.doc.revision(), revision);
}
