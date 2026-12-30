use super::{Workspace, channel::Request};
use crate::Project;
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

pub(super) fn tools(channel: bool, attached: bool) -> Value {
    let mut list = Vec::new();
    let mut add = |name: &str, description: &str, parameters: Value, read_only: bool| {
        list.push(json!({"name":name,"description":description,"inputSchema":parameters,
            "annotations":{"readOnlyHint":read_only,"destructiveHint":false,"idempotentHint":read_only,"openWorldHint":false}}));
    };
    for mut f in super::functions() {
        let description = if f.name == "create_diagram" && !channel && !attached {
            f.parameters["properties"]["format"] = json!({
                "type":"string","enum":["tamus","rsf"],"default":"tamus",
                "description":"Use rsf for a separate Ramus file. The host chooses the output directory."
            });
            "Create an editable IDEF0 or Gane–Sarson DFD model in a new session and write a separate .tamus file (default) or .rsf file. Use save_project or propose_changes to save subsequent edits."
        } else {
            f.description
        };
        add(f.name, description, f.parameters, f.read_only);
    }
    add(
        "preview_diagram",
        "Validate a new model and get issues and page counts. Does not change the working copy.",
        super::plan::schema(),
        true,
    );
    let no_args = json!({"type":"object","properties":{},"additionalProperties":false});
    if channel {
        add(
            "get_chat_request",
            "Read the latest pending user message in the linked Tamus chat. Call before editing. A new request starts a working copy, with a snapshot only if the user shared it. If has_draft is true, inspect and refine the draft already in memory. Returns pending=false while idle.",
            no_args,
            true,
        );
        add(
            "reply_chat",
            "Reply to the current request in Tamus, including the staged edits as a reviewable draft by default. Never applies edits automatically.",
            json!({"type":"object","required":["request_id","message"],"additionalProperties":false,"properties":{
                "request_id":{"type":"string","pattern":"^[0-9a-f]{32}$"},"message":{"type":"string","minLength":1,"maxLength":24000},"include_changes":{"type":"boolean"}
            }}),
            false,
        );
    } else {
        add(
            "propose_diagram",
            "Send a standalone new diagram plan to the editor inbox for review. Does not change the working copy.",
            super::plan::schema(),
            false,
        );
        add(
            "propose_changes",
            "Send all staged operations to the Tamus inbox. Review is required. Changes to a --project copy only apply to the matching project revision.",
            no_args.clone(),
            false,
        );
        add(
            "save_project",
            "Save a NEW file with the entire working copy in the host-selected directory, default .tamus. Use rsf for explicit Ramus export. Never overwrites.",
            json!({"type":"object","properties":{"format":{"type":"string","enum":["tamus","rsf"]}},"additionalProperties":false}),
            false,
        );
        add(
            "reset_session",
            "Discard staged changes and reload the --project source, or start empty.",
            no_args,
            false,
        );
    }
    Value::Array(list)
}

pub(super) struct Session<'a> {
    directory: &'a Path,
    source: Option<&'a Path>,
    channel: Option<&'a Path>,
    request: Option<String>,
    work: Workspace,
    tools: Value,
}

fn open(path: Option<&Path>) -> Result<Workspace> {
    if let Some(path) = path {
        Workspace::attached(Project::open(path)?, None)
    } else {
        Ok(Workspace::empty())
    }
}

fn encode(project: &Project, format: &str) -> Result<Vec<u8>> {
    match format {
        "tamus" => project.native_bytes(),
        "rsf" => project.desktop_rsf(),
        _ => bail!("Выберите формат tamus или rsf"),
    }
}

fn no_args(args: &Value) -> Result<()> {
    ensure!(
        args.as_object().is_some_and(|o| o.is_empty()),
        "Инструмент не принимает параметры"
    );
    Ok(())
}

impl<'a> Session<'a> {
    pub fn new(
        directory: &'a Path,
        source: Option<&'a Path>,
        channel: Option<&'a Path>,
    ) -> Result<Self> {
        ensure!(
            channel.is_none() || source.is_none(),
            "Выберите проект или канал чата"
        );
        if let Some(dir) = channel {
            ensure!(
                dir.symlink_metadata()?.is_dir(),
                "Чат закрыт. Обновите настройки MCP."
            );
        }
        Ok(Self {
            directory,
            source,
            channel,
            request: None,
            work: open(source)?,
            tools: tools(channel.is_some(), source.is_some()),
        })
    }
    pub fn tools(&self) -> &Value {
        &self.tools
    }
    fn clear(&mut self) {
        self.request = None;
        self.work = Workspace::empty();
    }
    fn chat(&mut self, dir: &Path, name: &str, args: &Value) -> Result<Value> {
        let req = Request::latest(dir)?;
        if name == "get_chat_request" {
            no_args(args)?;
            let Some(req) = req else {
                self.clear();
                return Ok(json!({"pending":false}));
            };
            if self.request.as_ref() != Some(&req.id) {
                self.clear();
                self.work = req.workspace(dir)?;
                self.request = Some(req.id.clone());
            }
            return Ok(
                json!({"pending":true,"request_id":req.id,"message":req.message,"attached":req.attached,"has_draft":req.draft.is_some(),"page":self.work.page()}),
            );
        }
        if req.is_none() || req.as_ref().map(|r| &r.id) != self.request.as_ref() {
            self.clear();
            bail!("Нет активного запроса. Вызовите get_chat_request.");
        }
        if name == "reply_chat" {
            let result = req.unwrap().reply(dir, args, &self.work)?;
            self.clear();
            return Ok(result);
        }
        self.work.invoke(name, args)
    }

    pub fn call(&mut self, name: &str, args: &Value) -> Result<Value> {
        if name == "preview_diagram" {
            return super::preview(self.directory, args, false);
        }
        if let Some(dir) = self.channel {
            return self.chat(dir, name, args);
        }
        match name {
            "propose_diagram" => super::preview(self.directory, args, true),
            "create_diagram" if self.source.is_none() => {
                let mut next = Workspace::empty();
                let mut plan = args.clone();
                let format = match plan.as_object_mut().and_then(|o| o.remove("format")) {
                    None => "tamus",
                    Some(Value::String(s)) if s == "tamus" => "tamus",
                    Some(Value::String(s)) if s == "rsf" => "rsf",
                    _ => bail!("Выберите формат tamus или rsf"),
                };
                let data = next.invoke(name, &plan)?;
                let issues = next.issues();
                let mut report = super::report(next.project(), &issues, &args["notation"]);
                ensure!(
                    report["errors"] == 0,
                    "Исправьте схему перед записью проекта. {}",
                    report["issues"]
                );
                let file = super::output(self.directory, format, &encode(next.project(), format)?)?;
                report["file"] = json!(file);
                report["sheet"] = data["sheet"].clone();
                report["models"] = data["models"].clone();
                self.work = next;
                Ok(report)
            }
            "propose_changes" => {
                no_args(args)?;
                let file = super::output(self.directory, "json", &self.work.commands()?)?;
                Ok(json!({"file":file,"changes":self.work.changes().count(),"needs_review":true}))
            }
            "save_project" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Save {
                    format: Option<String>,
                }
                let options = Save::deserialize(args)?;
                let project = self.work.project();
                self.work
                    .page()
                    .context("Сначала создайте или откройте проект")?;
                let format = options.format.as_deref().unwrap_or("tamus");
                let bytes = encode(project, format)?;
                let issues = self.work.issues();
                let file = super::output(self.directory, format, &bytes)?;
                Ok(
                    json!({"file":file,"format":format,"issue_count":issues.len(),"issues":issues.iter().take(32).collect::<Vec<_>>()}),
                )
            }
            "reset_session" => {
                no_args(args)?;
                self.work = open(self.source)?;
                Ok(json!({"page":self.work.page(),"attached":self.work.edits_original()}))
            }
            _ => self.work.invoke(name, args),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::{Proposal, channel::Channel};

    #[test]
    fn chat_shares_only_the_confirmed_snapshot_and_discards_stale_requests() {
        let dir = tempfile::tempdir().unwrap();
        let mut channel = Channel::new(dir.path()).unwrap();
        let path = channel.path().to_owned();
        let mut host = Session::new(dir.path(), None, Some(&path)).unwrap();
        let tools = host.tools().as_array().unwrap();
        assert!(tools.iter().any(|t| t["name"] == "reply_chat"));
        assert!(!tools.iter().any(|t| t["name"] == "save_project"));
        assert!(host.call("inspect_diagram", &json!({})).is_err());
        assert_eq!(
            host.call("get_chat_request", &json!({})).unwrap()["pending"],
            false
        );
        let mut p = Project::demo();
        let page = p.models[0].root;
        channel.send("Что такое DFD?", None, Some(page)).unwrap();
        let req = host.call("get_chat_request", &json!({})).unwrap();
        assert!(req["page"].is_null());
        assert_eq!(req["attached"], false);
        assert_eq!(
            host.call("inspect_diagram", &json!({})).unwrap()["models"],
            json!([])
        );
        assert!(
            host.call("reply_chat", &json!({"request_id":"../bad","message":"x"}))
                .is_err()
        );
        host.call(
            "reply_chat",
            &json!({"request_id":req["request_id"],"message":"Диаграмма потоков данных"}),
        )
        .unwrap();
        assert!(
            !host.call("get_chat_request", &json!({})).unwrap()["pending"]
                .as_bool()
                .unwrap()
        );
        let reply = channel.receive(&p).unwrap().unwrap();
        assert!(reply.draft.is_none());
        assert_eq!(reply.message, "Диаграмма потоков данных");
        channel
            .send("Поменяй формат", Some(&p), Some(page))
            .unwrap();
        let req = host.call("get_chat_request", &json!({})).unwrap();
        assert_eq!(req["page"], page);
        assert_eq!(req["attached"], true);
        host.call(
            "update_sheet",
            &json!({"page":page,"size":"A3","author":"Анна"}),
        )
        .unwrap();
        assert_eq!(host.call("get_chat_request", &json!({})).unwrap(), req);
        let res = host
            .call(
                "reply_chat",
                &json!({"request_id":req["request_id"],"message":"Готово"}),
            )
            .unwrap();
        assert_eq!(res["included_changes"], true);
        let draft = channel.receive(&p).unwrap().unwrap().draft.unwrap();
        assert_ne!(p.page(page).unwrap().author, "Анна");
        draft.apply_to(&mut p).unwrap();
        assert_eq!(p.page(page).unwrap().author, "Анна");
        channel.send("Отмена", Some(&p), None).unwrap();
        let req = host.call("get_chat_request", &json!({})).unwrap();
        channel.cancel();
        assert!(host.call("inspect_diagram", &json!({})).is_err());
        assert!(
            host.call(
                "reply_chat",
                &json!({"request_id":req["request_id"],"message":"Ок"})
            )
            .is_err()
        );
        assert_eq!(path.read_dir().unwrap().count(), 0);
        drop(channel);
        assert!(!path.exists());
    }

    #[test]
    fn attached_server_exports_copies_and_never_changes_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let project = Project::demo();
        let page = project.models[0].root;
        let source = dir.path().join("original.tamus");
        let bytes = project.native_bytes().unwrap();
        crate::storage::write_new(&source, &bytes).unwrap();
        let mut host = Session::new(dir.path(), Some(&source), None).unwrap();
        host.call("update_sheet", &json!({"page":page,"author":"Новый автор"}))
            .unwrap();
        assert!(
            host.call("save_project", &json!({"path":"../replaced.tamus"}))
                .is_err()
        );
        for (args, ext) in [(json!({}), "tamus"), (json!({"format":"rsf"}), "rsf")] {
            let report = host.call("save_project", &args).unwrap();
            let copy = dir.path().join(report["file"].as_str().unwrap());
            assert_eq!(copy.extension().unwrap(), ext);
            assert_eq!(
                Project::open(&copy).unwrap().page(page).unwrap().author,
                "Новый автор"
            );
        }
        let info = host.call("propose_changes", &json!({})).unwrap();
        assert_eq!(info["changes"], 1);
        let inbox = Proposal::list(dir.path()).unwrap();
        let draft = inbox[0].workspace(dir.path(), &project).unwrap();
        assert_eq!(draft.project().page(page).unwrap().author, "Новый автор");
        assert_eq!(std::fs::read(&source).unwrap(), bytes);
        host.call("reset_session", &json!({})).unwrap();
        assert!(host.call("propose_changes", &json!({})).is_err());
        assert_ne!(
            host.call("inspect_diagram", &json!({})).unwrap()["sheet"]["author"],
            "Новый автор"
        );
    }
}
