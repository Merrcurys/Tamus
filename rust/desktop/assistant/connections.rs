use super::*;
use tamus::assistant::Proposal;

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
        "args":["mcp","--channel",dir.to_str().context("Путь к папке должен быть в UTF-8")?]
    }}});
    Ok(serde_json::to_string_pretty(&config)?)
}

fn inbox(prefs: &Preferences) -> Option<PathBuf> {
    prefs.dir.as_ref().map(|dir| dir.join("mcp"))
}

impl Chat {
    fn refresh(&mut self, dir: &Path) {
        match Proposal::list(dir) {
            Ok(list) => {
                self.inbox = list;
                self.error = None;
            }
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }
    pub(super) fn connect(&mut self, prefs: &Preferences) {
        self.screen = Screen::Connection;
        self.copied = false;
        self.error = None;
        let dir = inbox(prefs);
        if self.channel.is_none() {
            let create = || Channel::new(&std::env::temp_dir());
            let channel = dir
                .as_deref()
                .map_or_else(create, |path| Channel::new(path).or_else(|_| create()));
            match channel {
                Ok(channel) => self.channel = Some(channel),
                Err(e) => self.error = Some(format!("Не удалось создать канал чата. {e:#}")),
            }
        }
        if let Some(dir) = dir
            && self.error.is_none()
        {
            self.refresh(&dir);
        }
    }
    pub(super) fn connection_view(&mut self, ui: &mut Ui, editor: &Editor) {
        let dir = inbox(&editor.prefs);
        ui.horizontal_wrapped(|ui| {
            ui.label(bold("Подключение MCP", 21.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("К чату").clicked() {
                    self.screen = Screen::Chat;
                    self.error = None;
                }
            });
        });
        ui.add_space(12.);
        ScrollArea::vertical().id_salt("mcp-setup").auto_shrink([false,false]).show(ui,|ui|{
            card(ui,|ui|{
                ui.label(bold("Чат с внешним агентом",16.));
                ui.add_space(6.);
                ui.label("1. Добавьте конфигурацию в свой MCP-клиент и перезапустите сервер Tamus в клиенте.");
                ui.label("2. Напишите сообщение в чате Tamus. Для правок существующих листов включите «Доступ к проекту».");
                ui.label("3. Попросите агента вызвать get_chat_request, выполнить задачу и отправить результат через reply_chat.");
                ui.add_space(8.);
                if let Some(channel)=&self.channel{
                    match config(channel.path()){
                        Ok(text)=>{
                            egui::CollapsingHeader::new("Конфигурация stdio").default_open(false).show(ui,|ui|{
                                ui.add(egui::Label::new(RichText::new(&text).monospace().size(12.)).wrap().selectable(true));
                            });
                            ui.horizontal_wrapped(|ui|{
                                if primary(ui,"Скопировать конфигурацию").clicked(){
                                    ui.ctx().copy_text(text);self.copied=true;
                                }
                                if self.copied{ui.colored_label(palette().ocean,"Скопировано");}
                                if ui.button("Перейти в чат").clicked(){self.screen=Screen::Chat;self.focus=true;}
                            });
                        }
                        Err(e)=>{ui.colored_label(palette().danger,e.to_string());}
                    }
                }
                ui.add_space(6.);
                ui.label(subtle("Канал действует до закрытия проекта. Агент получает запросы через свой клиент. Файл остаётся у вас, применение требует подтверждения."));
            });
            ui.add_space(12.);
            if let Some(dir)=dir.as_deref(){
                card(ui,|ui|{
                    ui.horizontal_wrapped(|ui|{
                        ui.label(bold("Входящие черновики",16.));
                        ui.label(subtle(format!("Файлы  {}",self.inbox.len())));
                        if ui.button("Обновить список").clicked(){self.refresh(dir);}
                    });
                    ui.label(subtle("Сюда попадают предложения от автономного сервера tamus mcp без параметра --channel."));
                    if ui.link("Скопировать путь к папке").on_hover_text(dir.display().to_string()).clicked(){
                        ui.ctx().copy_text(dir.display().to_string());
                    }
                    for proposal in &self.inbox{
                        ui.separator();
                        ui.horizontal_wrapped(|ui|{
                            let time=chrono::DateTime::<chrono::Local>::from(proposal.modified);
                            ui.label(time.format("%d.%m.%Y %H:%M").to_string());
                            ui.label(subtle(&proposal.file));
                            if ui.button("Предпросмотр").clicked(){
                                match proposal.workspace(dir,editor.project()){
                                    Ok(w)=>{
                                        let mut review=Review::new(w);review.from_inbox=true;self.review=Some(review);
                                        self.screen=Screen::Review;
                                        self.error=None;
                                    }
                                    Err(e)=>self.error=Some(format!("{e:#}")),
                                }
                            }
                        });
                    }
                });
            }
            if let Some(e)=&self.error{ui.colored_label(palette().danger,e);}
        });
    }
}
