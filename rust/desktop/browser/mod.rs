//! Native read-only browser. Local articles never imply HTTP access.
//! An external page can offer a link, but cannot load it on its own.
use super::*;
use article::Document;
use picture::ImageView;
use remote::Address;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
    mpsc::{self, TryRecvError},
};
use tamus::web::Articles;
use trail::{Location, Trail, Visit};

mod article;
mod controls;
mod picture;
mod remote;
#[cfg(test)]
mod tests;
mod trail;

enum Loaded {
    Local(Arc<Articles>, Document),
    Remote(remote::Response),
}
struct Job {
    location: Location,
    result: mpsc::Receiver<Result<Loaded>>,
}

// Each event loop owns its outstanding jobs, including cancelled ones.
thread_local! {
    static WORKERS: Arc<AtomicUsize> = Arc::new(AtomicUsize::new(0));
}
struct Slot(Arc<AtomicUsize>);
impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}
impl Job {
    fn run(
        location: Location,
        load: impl FnOnce() -> Result<Loaded> + Send + 'static,
    ) -> Result<Self> {
        // Cancelling detaches the receiver. Keep rapid repeated cancellations
        // from leaving unbounded work, even across closed dialogs.
        let slot = Slot(WORKERS.with(Arc::clone));
        let running = slot.0.fetch_add(1, Ordering::Relaxed);
        ensure!(running < 4, "Дождитесь завершения предыдущих запросов");
        let (send, result) = mpsc::channel();
        std::thread::Builder::new()
            .name("reader".into())
            .spawn(move || {
                let value = load();
                drop(slot);
                let _ = send.send(value);
            })
            .context("Не удалось начать загрузку")?;
        Ok(Self { location, result })
    }
}

#[derive(Default)]
pub(super) struct Form {
    book: Option<Arc<Articles>>,
    trail: Trail,
    pending: Option<Job>,
    prompt: Option<(Address, bool)>,
    address: String,
    error: String,
    image: ImageView,
    matches: Vec<usize>,
    restore: bool,
    focus_address: bool,
}

impl Form {
    fn home(&mut self, p: &Project) -> Result<()> {
        self.go_to_url(p, Location::Local("home".into()), false)
    }
    fn go_to_url(&mut self, p: &Project, location: Location, refresh: bool) -> Result<()> {
        self.pending = None;
        self.prompt = None;
        self.error.clear();
        if !refresh && let Some(document) = self.trail.cache(&location) {
            self.trail.visit(Visit::new(location, document));
            self.selected();
            return Ok(());
        }
        let job = match location.clone() {
            Location::Local(key) => {
                let existing = self.book.clone();
                let project = existing.is_none().then(|| p.clone());
                Job::run(location, move || {
                    let book = if let Some(book) = existing {
                        book
                    } else {
                        Arc::new(project.context("Нет проекта")?.articles()?)
                    };
                    let source = book
                        .get(&key)
                        .context("Такого раздела нет в этом проекте")?;
                    let doc = Document::html(source, true)?;
                    Ok(Loaded::Local(book, doc))
                })?
            }
            Location::Web(url) => {
                Job::run(location, move || Ok(Loaded::Remote(remote::fetch(&url)?)))?
            }
        };
        self.address = job.location.label();
        self.pending = Some(job);
        Ok(())
    }

    fn follow_link(&mut self, project: &Project, href: &str) -> Result<()> {
        let here = self.trail.current().context("Нет страницы")?;
        match &here.location {
            Location::Local(_) => {
                ensure!(
                    href.starts_with('#'),
                    "Из проекта можно перейти только к его разделам"
                );
                self.go_to_url(project, Location::parse(href)?, false)
            }
            Location::Web(source) => {
                let address = source.resolve(href)?;
                if source.same_document(&address) {
                    self.go_to_url(project, Location::Web(address), false)
                } else {
                    self.prompt = Some((address, false));
                    self.error.clear();
                    Ok(())
                }
            }
        }
    }

    fn receive(&mut self, location: Location, loaded: Result<Loaded>) -> Result<()> {
        let doc = match loaded? {
            Loaded::Local(book, page) => {
                self.book = Some(book);
                page
            }
            Loaded::Remote(remote::Response::View(page)) => page,
            Loaded::Remote(remote::Response::Redirect(url)) => {
                self.prompt = Some((url, true));
                return Ok(());
            }
        };
        self.trail.visit(Visit::new(location, Arc::new(doc)));
        self.selected();
        Ok(())
    }

    fn poll(&mut self, ctx: &Context) {
        let Some(job) = &self.pending else {
            return;
        };
        let result = match job.result.try_recv() {
            Ok(value) => value,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("Загрузка прервалась")),
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(55));
                return;
            }
        };
        let request = self.pending.take().unwrap();
        if let Err(e) = self.receive(request.location, result) {
            self.error = format!("{e:#}");
        }
    }

    fn selected(&mut self) {
        self.pending = None;
        self.prompt = None;
        self.error.clear();
        self.image = ImageView::default();
        self.address = self
            .trail
            .current()
            .map_or_else(String::new, |v| v.location.label());
        self.filter(false);
    }
    fn filter(&mut self, changed: bool) {
        self.matches.clear();
        self.restore = true;
        let Some(v) = self.trail.current_mut() else {
            return;
        };
        if changed {
            v.first = 0;
            v.offset = 0.;
        }
        let query = v.filter.trim().to_lowercase();
        if query.is_empty() {
            self.matches.extend(0..v.document.rows.len());
        } else {
            self.matches.extend(
                v.document
                    .rows
                    .iter()
                    .enumerate()
                    .filter_map(|(id, r)| r.text().to_lowercase().contains(&query).then_some(id)),
            );
        }
    }
    fn back(&mut self) {
        if self.trail.back() {
            self.selected();
        }
    }
    fn forward(&mut self) {
        if self.trail.forward() {
            self.selected();
        }
    }

    // Only deterministic tests wait on the current thread. The live
    // window always polls and remains usable while a document loads.
    #[cfg(any(test, feature = "screenshot"))]
    fn wait(&mut self) -> Result<()> {
        if let Some(job) = self.pending.take() {
            let result = job.result.recv_timeout(Duration::from_secs(90))?;
            self.receive(job.location, result)?;
        }
        Ok(())
    }
}

impl Editor {
    pub(super) fn open_browser(&mut self) {
        self.canvas.stop();
        let mut f = Form::default();
        if let Err(e) = f.home(self.project()) {
            f.error = format!("{e:#}");
        }
        self.dialog = Some(Dialog::Browser(Box::new(f)));
    }

    #[cfg(feature = "screenshot")]
    pub(super) fn test_browser(&mut self, view: &str) {
        self.open_browser();
        let Some(Dialog::Browser(mut form)) = self.dialog.take() else {
            panic!("Не удалось открыть встроенный браузер")
        };
        form.wait().unwrap();
        if view == "browser-sheet" {
            form.follow_link(self.project(), &format!("#page-{}", self.doc.page_id()))
                .unwrap();
            form.wait().unwrap();
        } else if view == "browser-index" {
            form.follow_link(self.project(), "#index").unwrap();
            form.wait().unwrap();
            form.trail.current_mut().unwrap().filter = "заказ".into();
            form.filter(true);
        }
        self.dialog = Some(Dialog::Browser(form));
    }
}
