//! Self-contained read-only project browser. HTML fragment links and CSS
//! work from a local file, with scripting and all network requests disabled.
mod data;
mod diagrams;
pub mod preview;
mod results;
use crate::{Database, Id, Project, model::*, render, storage::escape};
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

const LIMIT: usize = 128 * 1024 * 1024;
const MAX_ENTRIES: usize = 50_000;

#[derive(Clone, Copy, Debug, Default)]
pub struct WebOptions {
    /// Include file attributes as explicit downloads. No other streams
    /// (e.g. private workspaces, rich text scripts) are ever embedded.
    pub attachments: bool,
}

fn budget(size: usize) -> Result<()> {
    ensure!(
        size <= LIMIT,
        "Копия для браузера превышает 128 МиБ. Исключите вложения или разделите проект"
    );
    Ok(())
}

fn text(s: &str) -> String {
    if s.trim().is_empty() {
        "Без названия".into()
    } else {
        escape(s)
    }
}
fn link(dest: &str, title: &str) -> String {
    format!("<a href=\"#{dest}\">{}</a>", text(title))
}

#[derive(Default)]
struct Book {
    html: String,
    home: String,
    nav: String,
    index: Vec<(String, String, &'static str)>,
    starts: BTreeMap<String, usize>,
}
impl Book {
    fn section(&mut self, label: &str) {
        let title = format!("<h2>{}</h2>", escape(label));
        self.nav.push_str(&title);
        self.home.push_str(&title);
    }
    fn entry(&mut self, target: &str, title: &str, depth: usize, subtitle: &str) {
        let s = format!(
            "<a href=\"#{target}\" style=\"--depth:{}\"><span>{}</span><small>{}</small></a>",
            depth.min(12),
            text(title),
            escape(subtitle)
        );
        self.nav.push_str(&s);
        self.home.push_str(&s);
    }
    fn begin(&mut self, target: &str, kind: &'static str, title: &str, trail: &str) -> Result<()> {
        budget(self.html.len() + self.home.len() + self.nav.len() + title.len())?;
        ensure!(
            self.starts
                .insert(target.to_owned(), self.html.len())
                .is_none(),
            "Повтор ссылки в проекте {target}"
        );
        ensure!(
            self.starts.len() <= MAX_ENTRIES,
            "В проекте больше 50 000 объектов для просмотра"
        );
        self.index.push((title.to_owned(), target.into(), kind));
        let trail = if trail.is_empty() {
            String::new()
        } else {
            format!(" / {trail}")
        };
        write!(
            self.html,
            "<article id=\"{target}\" tabindex=\"-1\"><div class=\"crumb\"><a href=\"#home\">Проект</a>{trail}</div><header><span>{kind}</span><h1>{}</h1></header>",
            text(title)
        )?;
        Ok(())
    }
    fn end(&mut self) -> Result<()> {
        self.html.push_str("</article>\n");
        budget(self.html.len())
    }
    /// Append the same alphabetic directory for both kinds of readers.
    fn directory(&mut self, p: &Project) -> Result<(String, usize)> {
        self.starts.insert("index".into(), self.html.len());
        let title = p
            .models
            .first()
            .map(|m| {
                if m.project.is_empty() {
                    m.name.as_str()
                } else {
                    m.project.as_str()
                }
            })
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Проект Tamus");
        let total = self.index.len();
        self.index
            .sort_by_cached_key(|(name, _, kind)| (name.to_lowercase(), *kind));
        self.html.push_str("<article id=\"index\" tabindex=\"-1\"><div class=\"crumb\"><a href=\"#home\">Проект</a></div><header><span>Поиск</span><h1>Алфавитный указатель</h1></header><p>Для поиска по названиям используйте Ctrl+F или ⌘F.</p><div class=\"index\">");
        for (name, target, kind) in self.index.drain(..) {
            write!(
                self.html,
                "<a href=\"#{target}\"><span>{}</span><small>{kind}</small></a>",
                text(&name)
            )?;
            budget(self.html.len())?;
        }
        self.html.push_str("</div></article>");
        Ok((text(title), total))
    }
    fn finish(mut self, p: &Project, options: WebOptions) -> Result<String> {
        let (title, total) = self.directory(p)?;
        let mut out = format!(
            r#"<!doctype html><html lang="ru"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'none'; font-src data:; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'; object-src 'none'"><meta name="referrer" content="no-referrer"><title>{title} · Tamus</title><style>"#
        );
        for family in render::Family::ALL {
            if family != render::Family::Sans && !self.html.contains(family.name()) {
                continue;
            }
            for (i, font) in render::FAMILIES[family as usize].iter().enumerate() {
                write!(
                    out,
                    "@font-face{{font-family:'{}';font-weight:{};font-style:{};src:url(data:font/ttf;base64,",
                    family.name(),
                    if i % 2 == 0 { 400 } else { 700 },
                    if i < 2 { "normal" } else { "italic" }
                )?;
                STANDARD.encode_string(font, &mut out);
                out.push_str(") format('truetype');}");
            }
        }
        out.push_str(include_str!("style.css"));
        out.push_str(r##"</style></head><body><div class="top"><a class="brand" href="#home" aria-label="Tamus · К проекту"><svg viewBox="0 0 32 32" width="32" height="32" aria-hidden="true"><rect width="32" height="32" rx="8" fill="#215acb"/><path d="M7 11h18M16 11v11" fill="none" stroke="white" stroke-width="2.8"/><g fill="white"><circle cx="7" cy="11" r="3"/><circle cx="25" cy="11" r="3"/><circle cx="16" cy="22" r="3"/></g></svg>Tamus</a><a href="#home">Содержание</a><a href="#index">Указатель</a><a href="#about">О файле</a></div><div class="layout"><nav aria-label="Разделы проекта">"##);
        out.push_str(&self.nav);
        out.push_str("</nav><main>");
        budget(out.len() + self.html.len() + self.home.len())?;
        out.push_str(&self.html);
        out.push_str(r##"<article id="about" tabindex="-1"><div class="crumb"><a href="#home">Проект</a></div><header><span>Tamus</span><h1>О файле</h1></header><p>Автономная копия проекта для чтения. Щёлкните по блоку или стрелке на диаграмме, чтобы открыть подробности. Кнопки браузера «Назад» и «Вперёд» возвращают к предыдущим страницам. Для печати текущего раздела используйте Ctrl+P или ⌘P.</p>"##);
        out.push_str(if options.attachments{"<p>Вложения доступны в карточках по ссылке «Скачать». Открывайте файлы только из доверенных источников.</p>"}else{"<p>Вложенные файлы не включены. В карточках приведены их имена.</p>"});
        write!(
            out,
            "<p>Создано в Tamus {} · Rust · GPL-3.0. {}</p><details><summary>Шрифты Liberation · SIL Open Font License</summary><pre>{}</pre></details></article>",
            env!("CARGO_PKG_VERSION"),
            escape(&crate::build_info::credits()),
            escape(include_str!("../fonts/LICENSE.txt"))
        )?;
        write!(
            out,
            r##"<article id="home" tabindex="-1"><header class="intro"><span>Проект · Только чтение</span><h1>{title}</h1><p>Моделей {} &nbsp; · &nbsp; Классификаторов {} &nbsp; · &nbsp; Записей в <a href="#index">указателе</a> {total}</p></header><div class="contents">"##,
            p.models.len(),
            p.catalogs().len()
        )?;
        if total == 0 {
            out.push_str("<p>В проекте нет диаграмм и данных.</p>");
        }
        out.push_str(&self.home);
        out.push_str("</div></article></main></div></body></html>");
        budget(out.len())?;
        Ok(out)
    }
}

/// Index all connections before writing any pages. HTML IDs come only
/// from internal integer keys. Names and user fields are always escaped.
struct Viewer<'a> {
    p: &'a Project,
    db: &'a Database,
    options: WebOptions,
    sheets: BTreeMap<Id, TreeNode>,
    blocks: BTreeMap<Id, Id>,
    items: BTreeMap<Id, Id>,
    flows: BTreeMap<String, Vec<(Id, &'a Arrow)>>,
    links: BTreeMap<Id, BTreeSet<(String, String, String)>>,
    matrices: BTreeSet<Id>,
    owners: crate::responsibility::Responsibilities,
}

impl<'a> Viewer<'a> {
    fn new(p: &'a Project, db: &'a Database, options: WebOptions) -> Result<Self> {
        let mut v = Self {
            p,
            db,
            options,
            sheets: BTreeMap::new(),
            blocks: BTreeMap::new(),
            items: BTreeMap::new(),
            flows: BTreeMap::new(),
            links: BTreeMap::new(),
            matrices: BTreeSet::new(),
            owners: p.responsibilities().unwrap_or_default(),
        };
        for m in &p.models {
            let nodes = m.tree();
            for node in nodes {
                if node.id == m.root || m.pages.get(&node.id).is_some_and(Page::has_content) {
                    v.sheets.insert(node.id, node);
                }
            }
            for d in m.pages.values().filter(|d| v.sheets.contains_key(&d.id)) {
                for b in &d.blocks {
                    v.blocks.insert(b.id, d.id);
                }
                for a in &d.arrows {
                    v.flows.entry(flow(a)).or_default().push((d.id, a));
                }
            }
        }
        for r in p.report_sources() {
            for row in db.items(r.qualifier()) {
                v.items.insert(row.element(), r.qualifier());
            }
        }
        ensure!(
            v.items.len() + v.flows.len() + v.sheets.len() <= MAX_ENTRIES,
            "Слишком большой проект для одного HTML-файла"
        );
        v.connect()?;
        Ok(v)
    }
    fn item(&self, id: Id) -> String {
        let title = self.db.label(id);
        if self.items.contains_key(&id) {
            link(&format!("item-{id}"), title)
        } else if self.sheets.contains_key(&id) {
            self.sheet(id)
        } else if self.flows.contains_key(&format!("flow-{id}")) {
            link(&format!("flow-{id}"), title)
        } else if !title.is_empty() {
            escape(title)
        } else {
            String::from("—")
        }
    }
    fn owner_names(&self, block: &Block) -> String {
        let ids = self.owners.get(block);
        if ids.is_empty() {
            return "—".into();
        }
        let names = ids
            .iter()
            .map(|&id| self.item(id))
            .collect::<Vec<_>>()
            .join(", ");
        if block.owner < 0 && self.owners.from_roles(block.id) {
            format!("{names} <span class=\"muted\">по ролям DFDS</span>")
        } else if block.owner < 0 {
            format!("{names} <span class=\"muted\">по механизму</span>")
        } else {
            names
        }
    }
    fn sheet(&self, id: Id) -> String {
        self.sheets.get(&id).map_or_else(String::new, |node| {
            link(
                &format!("page-{id}"),
                &format!("{}  {}", node.code, node.name),
            )
        })
    }
    fn group(&self, q: Id) -> String {
        self.db.qualifier(q).map_or_else(String::new, |r| {
            link(&format!("catalog-{q}"), r.get("QUALIFIER_NAME"))
        })
    }
}

fn flow(a: &Arrow) -> String {
    if a.stream >= 0 {
        format!("flow-{}", a.stream)
    } else {
        format!("arrow-{}", a.id)
    }
}
fn flow_name(a: &Arrow) -> String {
    if a.name.trim().is_empty() {
        format!("Стрелка №{}", a.id)
    } else {
        a.name.clone()
    }
}
fn row(html: &mut String, label: &str, value: &str) {
    if !value.trim().is_empty() {
        write!(html, "<dt>{}</dt><dd>{value}</dd>", escape(label)).unwrap();
    }
}

/// Read-only articles generated by Tamus. No network URLs, attachments,
/// user-supplied markup, JavaScript, or installed fonts are required.
/// Offsets are recorded as the article is written, never inferred from text
/// that could include an escaped example of the markup.
pub struct Articles {
    html: String,
    ranges: BTreeMap<String, std::ops::Range<usize>>,
}
impl Articles {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.ranges.get(key).map(|r| &self.html[r.clone()])
    }
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.ranges.keys().map(String::as_str)
    }
}

impl Project {
    fn book(&self, options: WebOptions) -> Result<Book> {
        let db = self.to_database()?;
        let v = Viewer::new(self, &db, options)?;
        let mut out = Book::default();
        v.diagrams(&mut out)?;
        v.catalogs(&mut out)?;
        v.results(&mut out)?;
        Ok(out)
    }

    pub fn web(&self, options: WebOptions) -> Result<String> {
        self.book(options)?.finish(self, options)
    }

    pub fn articles(&self) -> Result<Articles> {
        let mut book = self.book(WebOptions { attachments: false })?;
        let (title, total) = book.directory(self)?;
        book.starts.insert("home".into(), book.html.len());
        write!(
            book.html,
            r##"<article id="home"><h1>{title}</h1><p>Моделей {} · Классификаторов {} · Записей {total}</p><p><a href="#index">Алфавитный указатель</a></p>"##,
            self.models.len(),
            self.catalogs().len()
        )?;
        if total == 0 {
            book.html
                .push_str("<p>В проекте пока нет диаграмм и данных.</p>");
        }
        book.html.push_str(&book.home);
        book.html.push_str("</article>");
        budget(book.html.len())?;
        let mut starts = book.starts.into_iter().collect::<Vec<_>>();
        starts.sort_unstable_by_key(|(_, start)| *start);
        let mut end = book.html.len();
        let mut ranges = BTreeMap::new();
        for (key, start) in starts.into_iter().rev() {
            ranges.insert(key, start..end);
            end = start;
        }
        Ok(Articles {
            html: book.html,
            ranges,
        })
    }
}
