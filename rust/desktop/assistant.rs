//! A model is always built in isolation. A network response, an MCP
//! proposal and a click on "Добавить модель" are three distinct events.
use super::*;
use egui::{Align, Layout, ScrollArea, TextEdit};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use tamus::assistant::{Draft, Proposal, provider};
use zeroize::Zeroizing;

const OLLAMA: &str = "http://127.0.0.1:11434/v1/chat/completions";
const STUDIO: &str = "http://127.0.0.1:1234/v1/chat/completions";
const OPENAI: &str = "https://api.openai.com/v1/chat/completions";

#[derive(Clone, Copy, PartialEq)]
enum Source {
    Api,
    Mcp,
}

struct Preview {
    draft: Draft,
    pages: Vec<model::TreeNode>,
    active: usize,
    details: bool,
    image: Option<Result<egui::TextureHandle>>,
}

impl Preview {
    fn new(draft: Draft) -> Self {
        let pages = tamus::printing::sheets(&draft.project.models[0]);
        Self {
            draft,
            active: pages.len().saturating_sub(1),
            pages,
            details: false,
            image: None,
        }
    }

    fn show(&mut self, ui: &mut Ui, height: f32) {
        let m = &self.draft.project.models[0];
        let count = self.draft.errors();
        ui.horizontal(|ui| {
            if self.pages.len() > 1 {
                for (i, p) in self.pages.iter().enumerate() {
                    if ui.selectable_value(&mut self.active, i, &p.code).changed() {
                        self.image = None;
                    }
                }
                ui.separator();
            }
            ui.selectable_value(&mut self.details, false, "Лист");
            ui.selectable_value(&mut self.details, true, "Связи");
            ui.separator();
            ui.add(egui::Label::new(bold(&m.name, 15.)).truncate())
                .on_hover_text(&m.name);
        });
        let page = self.pages[self.active].id;
        let available = (height
            - if self.draft.issues.is_empty() {
                120.
            } else {
                150.
            })
        .max(142.);
        if self.details {
            let d = &m.pages[&page];
            let label = |end: End| match end {
                End::Block(id, ..) => d.block(id).map_or("Блок", |b| b.name.as_str()),
                End::Border(Side::Left, _) => "Вход",
                End::Border(Side::Top, _) => "Управление",
                End::Border(Side::Bottom, _) => "Механизм",
                End::Border(Side::Right, _) => "Выход",
                _ => "Узел",
            };
            ScrollArea::vertical()
                .id_salt(("ai-links", page))
                .max_height(available)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_min_height(available);
                    for b in &d.blocks {
                        ui.label(bold(&b.name, 15.));
                        let mut connected = false;
                        for a in d
                            .arrows
                            .iter()
                            .filter(|a| a.a.block() == Some(b.id) || a.b.block() == Some(b.id))
                        {
                            connected = true;
                            if a.a.block() == Some(b.id) {
                                ui.label(format!("{}   →   {}", a.name, label(a.b)));
                            } else {
                                ui.label(format!("{}   ←   {}", a.name, label(a.a)));
                            }
                        }
                        if !connected {
                            ui.label(subtle("Нет связей"));
                        }
                        ui.separator();
                    }
                });
        } else {
            sheets::preview(ui, available, &mut self.image, || render::svg(m, page));
        }
        ui.horizontal(|ui| {
            let d = &m.pages[&page];
            ui.label(subtle(format!(
                "{}   ·   Блоки {}   ·   Стрелки {}",
                d.notation.title(),
                d.blocks.len(),
                d.arrows.len()
            )));
            if !self.draft.issues.is_empty() {
                ui.label(
                    bold(
                        format!(
                            "Ошибки {count}   ·   Подсказки {}",
                            self.draft.issues.len() - count
                        ),
                        13.,
                    )
                    .color(palette().amber),
                );
            }
        });
        if self.draft.issues.is_empty() {
            ui.colored_label(palette().ocean, "Структурных ошибок не обнаружено");
        } else {
            ScrollArea::vertical()
                .id_salt("ai-review")
                .max_height(50.)
                .show(ui, |ui| {
                    for issue in &self.draft.issues {
                        let page = self
                            .pages
                            .iter()
                            .find(|p| p.id == issue.page)
                            .map_or("", |p| &p.code);
                        ui.label(format!(
                            "{page} · {} · {}",
                            issue.severity.title(),
                            issue.message
                        ))
                        .on_hover_text(issue.rule.advice());
                    }
                });
        }
        ui.label(subtle(
            "Проверьте смысл схемы вручную. После добавления её можно редактировать.",
        ));
    }
}

pub(super) struct Form {
    source: Source,
    endpoint: String,
    model: String,
    key: Zeroizing<String>,
    prompt: String,
    notation: Notation,
    json: bool,
    waiting: Option<Receiver<Result<Draft>>>,
    preview: Option<Preview>,
    error: Option<String>,
    inbox: Option<PathBuf>,
    proposals: Vec<Proposal>,
    last_scan: Option<Instant>,
    copied: bool,
}

impl Form {
    fn new(inbox: Option<PathBuf>) -> Self {
        Self {
            source: Source::Api,
            endpoint: OLLAMA.into(),
            model: String::new(),
            key: Zeroizing::new(String::new()),
            prompt: String::new(),
            notation: Notation::Idef0,
            json: true,
            waiting: None,
            preview: None,
            error: None,
            inbox,
            proposals: vec![],
            last_scan: None,
            copied: false,
        }
    }

    fn start(&mut self, ctx: Context) {
        if self.waiting.is_some() {
            return;
        }
        let (endpoint, model, prompt, key, notation) = (
            self.endpoint.clone(),
            self.model.clone(),
            self.prompt.clone(),
            self.key.clone(),
            self.notation,
        );
        let generate = if self.json {
            provider::generate_json
        } else {
            provider::generate
        };
        let (tx, rx) = mpsc::channel();
        self.error = None;
        let worker=std::thread::Builder::new().name("tamus-ai".into()).spawn(move || {
            let result=generate(&endpoint,&model,&key,&prompt,notation).and_then(|plan| Draft::preview(plan).map_err(|_| anyhow::anyhow!("Модель вернула неподходящую структуру диаграммы. Уточните описание или смените модель.")));
            let _=tx.send(result);
            ctx.request_repaint();
        });
        if worker.is_ok() {
            self.waiting = Some(rx);
        } else {
            self.error = Some("Не удалось запустить запрос".into());
        }
    }

    fn receive(&mut self, result: Result<Draft>) {
        self.waiting = None;
        self.error = None;
        match result {
            Ok(draft) => self.preview = Some(Preview::new(draft)),
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }

    fn poll(&mut self) {
        if let Some(rx) = &self.waiting {
            match rx.try_recv() {
                Ok(result) => self.receive(result),
                Err(TryRecvError::Disconnected) => {
                    self.receive(Err(anyhow::anyhow!("Обработка запроса прервалась")))
                }
                Err(TryRecvError::Empty) => {}
            }
        }
    }

    fn connection(&mut self, ui: &mut Ui) {
        ui.label(bold("Подключение", 15.));
        ui.horizontal_wrapped(|ui| {
            for (name, url) in [
                ("Ollama", OLLAMA),
                ("LM Studio", STUDIO),
                ("OpenAI", OPENAI),
            ] {
                if ui.selectable_label(self.endpoint == url, name).clicked() && self.endpoint != url
                {
                    self.endpoint = url.into();
                    self.model.clear();
                    self.key = Zeroizing::new(String::new());
                    self.json = url != OPENAI;
                }
            }
        });
        ui.label(subtle("URL Chat Completions"));
        if ui
            .add(
                TextEdit::singleline(&mut self.endpoint)
                    .char_limit(2048)
                    .desired_width(f32::INFINITY),
            )
            .changed()
        {
            self.key = Zeroizing::new(String::new());
        }
        ui.label(subtle("Модель"));
        ui.add(
            TextEdit::singleline(&mut self.model)
                .char_limit(256)
                .hint_text("Идентификатор на сервере")
                .desired_width(f32::INFINITY),
        );
        ui.label(subtle("Ключ API"));
        ui.add(
            TextEdit::singleline(&mut *self.key)
                .password(true)
                .char_limit(4096)
                .desired_width(f32::INFINITY)
                .hint_text("Если нужен серверу"),
        );
        ui.checkbox(&mut self.json, "JSON без вызова функций")
            .on_hover_text("Для моделей без поддержки tools. Отправляется один запрос.");
        ui.label(subtle(
            "Ключ не записывается в настройки или проект. Для внешнего сервера требуется HTTPS.",
        ));
    }

    fn api(&mut self, ui: &mut Ui) {
        ui.columns(2, |cols| {
            self.connection(&mut cols[0]);
            let ui=&mut cols[1];
            ui.label(bold("Какой процесс показать?",15.));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.notation,Notation::Idef0,"IDEF0");
                ui.selectable_value(&mut self.notation,Notation::Dfd,"DFD · Гейн — Сарсон");
            });
            let sample=if self.notation==Notation::Dfd {
                "Клиент отправляет заявку. Оператор регистрирует её в журнале и возвращает клиенту номер."
            } else {
                "Выполнить заказ за три этапа. Принять заказ, собрать и передать его клиенту. Регламент управляет всеми работами."
            };
            ui.add(TextEdit::multiline(&mut self.prompt).desired_rows(6).char_limit(16000).desired_width(f32::INFINITY).hint_text(sample));
            if self.prompt.is_empty() && ui.link("Вставить пример").clicked(){self.prompt=sample.into();}
            ui.label(subtle("На выбранный сервер уйдут описание и правила построения. Содержимое открытого проекта не отправляется. Провайдер может взимать плату."));
        });
    }

    fn mcp(&mut self, ui: &mut Ui) {
        let Some(dir) = self.inbox.as_deref() else {
            ui.label("Папка локальных данных недоступна");
            return;
        };
        ui.label(bold("Подключите внешнего агента", 15.));
        ui.label("Добавьте сервер в настройки MCP своего клиента. Агент запустит Tamus через stdio. Сетевой порт для MCP не нужен.");
        ui.horizontal(|ui| {
            if ui.button("Скопировать конфигурацию").clicked() {
                match config(dir) {
                    Ok(json) => {
                        ui.ctx().copy_text(json);
                        self.copied = true;
                    }
                    Err(e) => self.error = Some(e.to_string()),
                }
            }
            if self.copied {
                ui.label(subtle("Скопировано"));
            }
        });
        ui.label(subtle("Папка результатов"));
        ui.add(
            egui::Label::new(dir.display().to_string())
                .selectable(true)
                .wrap(),
        );
        ui.label("Попросите агента вызвать preview_diagram для проверки, затем propose_diagram для просмотра здесь. Команда create_diagram сохраняет отдельный проект RSF в этой папке.");
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(bold("Черновики агента", 15.));
            if ui.link("Обновить").clicked() {
                self.last_scan = None;
            }
        });
        ui.ctx().request_repaint_after(Duration::from_secs(2));
        if self
            .last_scan
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
        {
            self.last_scan = Some(Instant::now());
            match Proposal::list(dir) {
                Ok(items) => self.proposals = items,
                Err(e) => self.error = Some(format!("Не удалось прочитать папку. {e}")),
            }
        }
        if self.proposals.is_empty() {
            ui.label(subtle(
                "Здесь появятся предложенные схемы. Проект изменится только после подтверждения.",
            ));
        }
        let mut pick = None;
        for proposal in &self.proposals {
            ui.horizontal(|ui| {
                let time = chrono::DateTime::<chrono::Local>::from(proposal.modified);
                ui.label(time.format("%d.%m.%Y  %H:%M:%S").to_string());
                ui.label(subtle(&proposal.file));
                if ui.button("Предпросмотр").clicked() {
                    pick = Some(proposal.preview(dir));
                }
            });
        }
        if let Some(result) = pick {
            self.receive(result);
        }
    }
}

fn config(dir: &Path) -> Result<String> {
    let path = std::env::current_exe()?;
    #[cfg(windows)]
    let path = if cfg!(feature = "windowed") {
        let cli = path.with_file_name("tamus-cli.exe");
        ensure!(
            cli.is_file(),
            "Для MCP установите tamus-cli.exe рядом с Tamus.exe"
        );
        cli
    } else {
        path
    };
    let config = serde_json::json!({"mcpServers":{"tamus":{
        "command":path.to_str().context("Путь к приложению должен быть в UTF-8")?,
        "args":["mcp","--output-dir",dir.to_str().context("Путь к папке должен быть в UTF-8")?]
    }}});
    Ok(serde_json::to_string_pretty(&config)?)
}

impl Editor {
    pub(super) fn open_assistant(&mut self) {
        let inbox = self.prefs.dir.as_ref().map(|dir| dir.join("mcp"));
        self.dialog = Some(Dialog::Assistant(Box::new(Form::new(inbox))));
    }

    pub(super) fn assistant_dialog(&mut self, ui: &mut Ui, form: &mut Form) -> bool {
        form.poll();
        let size = ui.ctx().screen_rect().size();
        let reviewing = form.preview.is_some();
        let limit = if reviewing {
            680.
        } else if form.source == Source::Mcp {
            390.
        } else {
            330.
        };
        let height = (size.y - 180.).clamp(220., limit);
        ui.set_width((size.x - 76.).clamp(520., 870.));
        let busy = form.waiting.is_some();
        ui.horizontal(|ui| {
            ui.heading(if reviewing {
                "Предпросмотр схемы"
            } else {
                "Схема с ИИ"
            });
            if !reviewing && !busy {
                ui.separator();
                for (mode, label) in [(Source::Api, "Модель API"), (Source::Mcp, "Агент MCP")]
                {
                    if ui.selectable_value(&mut form.source, mode, label).changed() {
                        form.error = None;
                        form.last_scan = None;
                    }
                }
            }
        });
        ui.separator();
        ScrollArea::vertical().id_salt(("assistant",reviewing,form.source==Source::Mcp)).max_height(height).auto_shrink([false,false]).show(ui,|ui|{
            ui.set_min_height(height-2.);
            if let Some(preview)=&mut form.preview {
                preview.show(ui,height);
            } else if busy {
                ui.vertical_centered(|ui|{
                    ui.add_space(height*0.32);
                    ui.spinner();
                    ui.label("Модель готовит схему…");
                    ui.label(subtle("Запрос уже отправлен. Если закрыть окно, результат не попадёт в проект."));
                });
            } else if form.source==Source::Api {
                form.api(ui);
            } else {
                form.mcp(ui);
            }
        });
        ui.separator();
        if let Some(message) = &form.error {
            ui.add(egui::Label::new(RichText::new(message).color(palette().danger)).truncate())
                .on_hover_text(message);
        }
        let mut keep = true;
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 32.),
            Layout::right_to_left(Align::Center),
            |ui| {
                if let Some(preview) = &form.preview {
                    if primary(ui, "Добавить модель").clicked() {
                        let result = self.doc.edit("Добавление модели", |project| {
                            let root = preview.draft.insert(project)?;
                            Ok(project
                                .model(root)
                                .and_then(|m| {
                                    tamus::printing::sheets(m).get(preview.active).map(|p| p.id)
                                })
                                .unwrap_or(root))
                        });
                        match result {
                            Ok(page) => {
                                self.go_tab(page, None, true);
                                self.canvas.fit();
                                self.checks.open = !preview.draft.issues.is_empty();
                                self.notify("Модель добавлена. Действие можно отменить.");
                                keep = false;
                            }
                            Err(e) => form.error = Some(format!("{e:#}")),
                        }
                    }
                    if ui.button("Назад").clicked() {
                        form.preview = None;
                        form.error = None;
                    }
                } else if form.source == Source::Api && !busy {
                    let ready = [&form.model, &form.endpoint, &form.prompt]
                        .iter()
                        .all(|v| !v.trim().is_empty());
                    if ui
                        .add_enabled_ui(ready, |ui| primary(ui, "Построить"))
                        .inner
                        .on_disabled_hover_text("Укажите адрес, модель и описание процесса")
                        .clicked()
                    {
                        form.start(ui.ctx().clone());
                    }
                }
                if ui.button("Закрыть").clicked() {
                    keep = false;
                }
            },
        );
        keep
    }
}

#[cfg(any(test, feature = "screenshot"))]
fn sample_plan() -> serde_json::Value {
    serde_json::json!({"title":"Приём заявок","notation":"dfd",
            "blocks":[{"id":"u","kind":"external","name":"Клиент"},
                      {"id":"p","name":"Принять заявку"}],
            "flows":[{"from":"u","to":"p","name":"Заявка"},
                     {"from":"p","to":"u","name":"Ответ"}]})
}

#[cfg(feature = "screenshot")]
impl Editor {
    pub(super) fn test_assistant(&mut self, view: &str) {
        self.open_assistant();
        let Some(Dialog::Assistant(form)) = &mut self.dialog else {
            unreachable!()
        };
        if view == "assistant-review" {
            form.receive(Draft::preview(sample_plan()));
        } else if view == "assistant-mcp" {
            form.source = Source::Mcp;
            form.inbox = Some(PathBuf::from("Tamus/mcp"));
            form.last_scan = Some(Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::test_window::Window;
    use serde_json::{Value, json};

    #[test]
    fn home_to_agent_preview_confirmation_and_undo() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("mcp");
        let mut app = Editor::new(Preferences::from_dir(temp.path().to_owned()));
        let mut w = Window::new(&mut app, vec2(1024., 720.));
        w.click(&mut app, "Схема с ИИ…");
        w.click(&mut app, "Агент MCP");
        w.click(&mut app, "Скопировать конфигурацию");
        let config: Value = serde_json::from_str(&w.copied[0]).unwrap();
        let server = &config["mcpServers"]["tamus"];
        assert_eq!(server["args"], json!(["mcp", "--output-dir", dir]));
        assert!(Path::new(server["command"].as_str().unwrap()).is_absolute());
        let requests = [
            json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"editor","version":"1"}}}),
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"propose_diagram","arguments":sample_plan()}}),
        ];
        let lines = requests.map(|r| r.to_string()).join("\n") + "\n";
        tamus::assistant::mcp::serve(lines.as_bytes(), Vec::new(), &dir).unwrap();
        w.click(&mut app, "Обновить");
        w.click(&mut app, "Предпросмотр");
        assert!(w.shows("Приём заявок"));
        w.click(&mut app, "Связи");
        assert!(w.shows("Ответ   →   Клиент"));
        w.click(&mut app, "Лист");
        assert!(app.project().models.is_empty());
        w.click(&mut app, "Назад");
        assert!(app.project().models.is_empty());
        w.click(&mut app, "Предпросмотр");
        w.click(&mut app, "Добавить модель");
        assert!(app.dialog.is_none() && app.view == View::Diagram);
        assert!(app.doc.dirty());
        assert_eq!(app.doc.page().unwrap().arrows.len(), 2);
        app.history(false);
        w.redraw(&mut app);
        assert!(app.project().models.is_empty());
        app.history(true);
        assert_eq!(app.project().models[0].name, "Приём заявок");
    }

    #[test]
    fn menu_and_async_response_preserve_current_project_until_accepted() {
        let mut app = Editor::new(Preferences::default());
        app.request(Request::Demo);
        let before = app.project().models[0].clone();
        let mut w = Window::new(&mut app, vec2(1100., 745.));
        w.menu(&mut app, "Модель", "Схема с ИИ…");
        w.click(&mut app, "DFD · Гейн — Сарсон");
        w.click(&mut app, "Вставить пример");
        let Some(Dialog::Assistant(form)) = &mut app.dialog else {
            panic!()
        };
        assert_eq!(form.notation, Notation::Dfd);
        assert!(!form.prompt.is_empty());
        let (tx, rx) = mpsc::channel();
        form.waiting = Some(rx);
        w.redraw(&mut app);
        assert!(w.shows("Модель готовит схему"));
        tx.send(Draft::preview(sample_plan())).unwrap();
        w.redraw(&mut app);
        assert_eq!(app.project().models.len(), 1);
        w.click(&mut app, "Добавить модель");
        assert_eq!(app.project().models.len(), 2);
        assert_eq!(app.project().models[0], before);
        assert_eq!(app.doc.page().unwrap().notation, Notation::Dfd);
        app.history(false);
        assert_eq!(app.project().models, [before]);
    }
}
