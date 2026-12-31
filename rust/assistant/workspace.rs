//! Changes are staged in memory. An external agent can send only validated
//! operations into an editor. A stale base is never silently replaced.
use super::{LIMIT, actions};
use crate::{
    Id, Project,
    validate::{Issue, Severity},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const MAX_CALLS: usize = 64;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Call {
    name: String,
    arguments: Value,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    version: u8,
    base: Option<String>,
    commands: Vec<Call>,
}

#[derive(Clone)]
pub struct Workspace {
    project: Project,
    focus: Option<Id>,
    changes: Journal,
}

fn describe_change(project: &Project, page: Id, name: &str) -> Result<Value> {
    let mut result = actions::inspect(project, Some(page), &json!({}))?;
    // Return new IDs explicitly even when the object falls outside the first page of inspection.
    if let Some(d) = project.page(page) {
        match name {
            "add_block" => result["block"] = json!(d.blocks.last().map(|b| b.id)),
            "connect_blocks" => result["arrow"] = json!(d.arrows.last().map(|a| a.id)),
            "decompose_block" => {
                result["blocks"] = json!(d.blocks.iter().map(|b| b.id).collect::<Vec<_>>())
            }
            _ => {}
        }
    }
    Ok(result)
}

/// Run against the editor's undo transaction, never a separate model.
pub fn edit_open(
    project: &mut Project,
    current: Id,
    name: &str,
    args: &Value,
) -> Result<(Id, Value)> {
    ensure!(
        args.is_object() && serde_json::to_vec(args)?.len() <= LIMIT as usize,
        "Неверные параметры команды"
    );
    let root = project.model(current).context("Лист закрыт")?.root;
    let page = if name == "create_diagram" {
        super::plan::apply_at(project, args, Some(current))?
    } else {
        let target = args["page"]
            .as_i64()
            .context("Укажите page из inspect_diagram")?;
        ensure!(
            project.model(target).is_some_and(|m| m.root == root),
            "Укажите лист открытой модели"
        );
        actions::edit(project, name, args)?
    };
    project
        .model(page)
        .context("Лист не найден")?
        .ensure_consistent()?;
    Ok((page, describe_change(project, page, name)?))
}

fn fingerprint(project: &Project) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(project.rsf()?)))
}

impl Workspace {
    pub fn empty() -> Self {
        Self {
            project: Project::empty(),
            focus: None,
            changes: Journal {
                version: 1,
                base: None,
                commands: vec![],
            },
        }
    }
    pub fn attached(project: Project, page: Option<Id>) -> Result<Self> {
        let base = Some(fingerprint(&project)?);
        let focus = page
            .filter(|id| project.page(*id).is_some())
            .or_else(|| project.models.first().map(|m| m.root));
        Ok(Self {
            project,
            focus,
            changes: Journal {
                version: 1,
                base,
                commands: vec![],
            },
        })
    }
    pub fn project(&self) -> &Project {
        &self.project
    }
    pub fn page(&self) -> Option<Id> {
        self.focus
    }
    pub fn focus(&mut self, page: Id) -> Result<()> {
        ensure!(self.project.page(page).is_some(), "Лист не найден");
        self.focus = Some(page);
        Ok(())
    }
    pub fn changed(&self) -> bool {
        !self.changes.commands.is_empty()
    }
    pub fn edits_original(&self) -> bool {
        self.changes.base.is_some()
    }
    pub fn changes(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.changes
            .commands
            .iter()
            .map(|c| (c.name.as_str(), &c.arguments))
    }
    pub fn issues(&self) -> Vec<Issue> {
        let mut issues = self
            .project
            .models
            .iter()
            .flat_map(|m| m.issues())
            .collect::<Vec<_>>();
        issues.sort_by_key(|i| i.severity == Severity::Hint);
        issues
    }
    pub fn invoke(&mut self, name: &str, args: &Value) -> Result<Value> {
        ensure!(
            args.is_object() && serde_json::to_vec(args)?.len() <= LIMIT as usize,
            "Ожидался объект до 128 КиБ"
        );
        if name == "inspect_diagram" {
            return actions::inspect(&self.project, self.focus, args);
        }
        ensure!(
            self.changes.commands.len() < MAX_CALLS,
            "Слишком много изменений за один запрос"
        );
        let mut next = self.project.clone();
        let page = actions::edit(&mut next, name, args)?;
        let model = next
            .model(page)
            .context("Не удалось найти модель после правки")?;
        model.ensure_consistent()?;
        // Never publish a partial operation, even if inspection fails.
        let result = describe_change(&next, page, name)?;
        let mut journal = self.changes.clone();
        journal.commands.push(Call {
            name: name.into(),
            arguments: args.clone(),
        });
        ensure!(
            serde_json::to_vec(&journal)?.len() <= LIMIT as usize,
            "Слишком много данных для одного черновика"
        );
        self.project = next;
        self.focus = Some(page);
        self.changes = journal;
        Ok(result)
    }
    pub(super) fn commands(&self) -> Result<Vec<u8>> {
        ensure!(self.changed(), "В этом сеансе ещё нет изменений");
        Ok(serde_json::to_vec(&self.changes)?)
    }
    pub(super) fn read(input: Value, current: &Project) -> Result<Self> {
        if input.get("commands").is_none() {
            let mut work = Self::empty();
            work.invoke("create_diagram", &input)?;
            return Ok(work);
        }
        let journal: Journal = serde_json::from_value(input)?;
        ensure!(
            journal.version == 1 && (1..=MAX_CALLS).contains(&journal.commands.len()),
            "Неподдерживаемый черновик"
        );
        let mut work = if journal.base.is_some() {
            let work = Self::attached(current.clone(), None)?;
            ensure!(
                work.changes.base == journal.base,
                "Проект изменился после подключения агента. Передайте агенту актуальную версию."
            );
            work
        } else {
            Self::empty()
        };
        for call in &journal.commands {
            ensure!(
                call.name != "inspect_diagram",
                "В черновике допускаются только команды изменения"
            );
            work.invoke(&call.name, &call.arguments)?;
        }
        Ok(work)
    }
    pub fn check_base(&self, project: &Project) -> Result<()> {
        if let Some(key) = &self.changes.base {
            ensure!(
                *key == fingerprint(project)?,
                "Проект изменился после создания черновика. Повторите запрос для новой версии."
            );
        }
        Ok(())
    }
    /// Apply a reviewed change set on a copy owned by the undo transaction.
    /// Detached models are imported with remapped identifiers. An attached
    /// model can only change its original document at the exact base revision.
    pub fn apply_to(&self, project: &mut Project) -> Result<Id> {
        let focus = self.focus.context("Не указан лист для открытия")?;
        ensure!(self.changed(), "В черновике пока нет изменений");
        if self.edits_original() {
            self.check_base(project)?;
            let mut next = project.clone();
            for c in &self.changes.commands {
                actions::edit(&mut next, &c.name, &c.arguments)?;
            }
            for m in &next.models {
                m.ensure_consistent()?;
            }
            *project = next;
            return Ok(focus);
        }
        let mut next = project.clone();
        let mut dest = None;
        for m in &self.project.models {
            let mapped = next
                .import_model(&self.project, m.root, None, Default::default())?
                .root;
            if let Some(n) = m.tree().iter().find(|n| n.id == focus) {
                dest = next
                    .model(mapped)
                    .and_then(|m| m.tree().into_iter().find(|p| p.code == n.code))
                    .map(|n| n.id)
                    .or(Some(mapped));
            }
        }
        let target = dest.context("Нет нового листа")?;
        *project = next;
        Ok(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{End, Notation};

    fn plan() -> Value {
        json!({"notation":"idef0","title":"Обслуживание","blocks":[{"id":"p","name":"Принять заказ"}],
            "flows":[{"from":"@input","to":"p","name":"Заявка"},
                     {"from":"@control","to":"p","name":"Регламент"},
                     {"from":"p","to":"@output","name":"Заказ"}]})
    }

    #[test]
    fn one_control_feeds_three_processes_without_moving_them_or_adding_borders() {
        use crate::Side;
        use crate::hierarchy::{Interfaces, Port};
        use crate::validate::Rule;
        let mut work = Workspace::empty();
        work.invoke("create_diagram", &plan()).unwrap();
        let root = work.page().unwrap();
        let block = work.project().page(root).unwrap().blocks[0].id;
        let before = work
            .invoke(
                "decompose_block",
                &json!({"page":root,"block":block,
            "names":["Найти рейс","Оформить заказ","Оплатить билет"],
            "transitions":["Данные рейса","Заказ"]}),
            )
            .unwrap();
        let args = &before["suggested_branch"]["arguments"];
        assert_eq!(args["to_blocks"].as_array().unwrap().len(), 2);
        let original = work.project().page(block).unwrap().clone();
        let after = work.invoke("branch_control", args).unwrap();
        assert_eq!(before["sheet"]["controls"], after["sheet"]["controls"]);
        assert!(work.invoke("branch_control", args).is_err());
        let check = |p: &Project| {
            let d = p.page(block).unwrap();
            assert_eq!(d.blocks, original.blocks);
            let controls = d
                .arrows
                .iter()
                .filter(|a| matches!(a.a, End::Border(Side::Top, _)))
                .collect::<Vec<_>>();
            assert_eq!(controls.len(), 1);
            let control = controls[0];
            let model = p.model(block).unwrap();
            assert_eq!(
                Interfaces::new(model)
                    .state(Port::new(block, control.id, 0))
                    .paired()
                    .unwrap()
                    .page,
                root
            );
            for b in &d.blocks {
                assert!(d.arrows.iter().any(|a| a.stream == control.stream
                    && matches!(a.b,End::Block(id,Side::Top,_) if id==b.id)));
            }
            assert!(!model.page_issues(block).iter().any(|i| matches!(
                i.rule,
                Rule::MissingControl
                    | Rule::DetachedJoint
                    | Rule::MissingContinuation
                    | Rule::BlockCrossing
            )));
        };
        check(work.project());
        check(&Project::from_tamus(&work.project().native_bytes().unwrap()).unwrap());
    }

    #[test]
    fn child_controls_preserve_parent_ids_counts_and_distinct_ports() {
        use crate::Side;
        use crate::hierarchy::{Interfaces, Port};
        for count in [1, 3] {
            let mut work = Workspace::empty();
            work.invoke("create_diagram", &plan()).unwrap();
            let root = work.page().unwrap();
            let block = work.project().page(root).unwrap().blocks[0].id;
            for _ in 1..count {
                work.invoke(
                    "connect_blocks",
                    &json!({"page":root,"boundary":"control","to_block":block,"name":"Регламент"}),
                )
                .unwrap();
            }
            let data = work
                .invoke(
                    "decompose_block",
                    &json!({"page":root,"block":block,
                "names":["Проверить заказ","Согласовать заказ","Подтвердить заказ"]}),
                )
                .unwrap();
            assert_eq!(data["sheet"]["controls"].as_array().unwrap().len(), count);
            for name in ["Правила согласования", "Правила подтверждения"]
            {
                let target = work.project().page(block).unwrap().blocks[1].id;
                assert!(
                    work.invoke(
                        "connect_blocks",
                        &json!({"page":block,"boundary":"control","to_block":target,"name":name})
                    )
                    .is_err()
                );
            }
            let check = |p: &Project, expected| {
                let m = p.model(root).unwrap();
                let links = Interfaces::new(m);
                let child = p.page(block).unwrap();
                let controls: Vec<_> = child
                    .arrows
                    .iter()
                    .filter(|a| matches!(a.a, End::Border(Side::Top, _)))
                    .collect();
                assert_eq!(controls.len(), expected);
                let mut parents = std::collections::BTreeSet::new();
                let mut positions = Vec::new();
                for a in controls {
                    let pair = links.state(Port::new(block, a.id, 0)).paired().unwrap();
                    assert_eq!(pair.page, root);
                    assert!(parents.insert(pair.arrow));
                    let parent = p.page(root).unwrap().arrow(pair.arrow).unwrap();
                    assert_eq!(parent.stream, a.stream);
                    assert_eq!(parent.name, a.name);
                    assert!(!positions.contains(&child.pos(a.a)));
                    positions.push(child.pos(a.a));
                }
            };
            check(work.project(), count);
            check(
                &Project::from_tamus(&work.project().native_bytes().unwrap()).unwrap(),
                count,
            );
            work.invoke("connect_blocks",&json!({"page":root,"boundary":"control","to_block":block,"name":"Дополнительное управление"})).unwrap();
            check(work.project(), count + 1);
        }
    }

    #[test]
    fn inspect_edit_decompose_import_and_reopen() {
        let mut work = Workspace::empty();
        assert_eq!(
            work.invoke("inspect_diagram", &json!({})).unwrap()["models"],
            json!([])
        );
        assert!(work.commands().is_err());
        let data = work.invoke("create_diagram", &plan()).unwrap();
        let sheet = &data["sheet"];
        let page = sheet["page"].as_i64().unwrap();
        let block = sheet["objects"][0]["block"].as_i64().unwrap();
        let arrow = sheet["objects"][1]["arrow"].as_i64().unwrap();
        let changes = json!({"page":page,"size":"A3","status":"recommended","author":"И. Иванов",
            "model_author":"Иван Петров","project":"Магазин","used_at":"Касса",
            "model_title":"Приём заказов","prefix":"Z","description":"Доставка",
            "created":"2026-03-16","revised":"17.03.2026","readers":[{"name":"А. Н. Петров","date":"18.03.2026"}]});
        let data = work.invoke("update_sheet", &changes).unwrap();
        assert_eq!(data["models"][0]["project"], "Магазин");
        assert_eq!(data["sheet"]["status"], "recommended");
        assert_eq!(data["sheet"]["readers"][0]["date"], "2026-03-18");
        let data = work
            .invoke(
                "update_block",
                &json!({"page":page,"block":block,"x":340.0,"y":240.0,
            "width":185,"height":120,"fill":"#7bbada","ink":"#002233",
            "font":{"name":"Arial","size":20,"bold":true,"italic":false}}),
            )
            .unwrap();
        assert_eq!(data["sheet"]["objects"][0]["width"], 185.0);
        assert_eq!(data["sheet"]["objects"][0]["fill"], "#7BBADA");
        work.invoke(
            "update_arrow",
            &json!({"page":page,"arrow":arrow,"color":"#3155EA","width":2.5,
            "font":{"name":"Times New Roman","size":16,"italic":true},"line":"dashed"}),
        )
        .unwrap();
        let data = work
            .invoke(
                "decompose_block",
                &json!({"page":page,"block":block,
            "names":["Зарегистрировать заказ","Проверить заказ","Утвердить заказ"],
            "transitions":["Заявка","Согласованный заказ"],
            "interfaces":[{"arrow":arrow,"position":2}]}),
            )
            .unwrap();
        assert_eq!(data["sheet"]["page"], block);
        let child = work.project().page(block).unwrap();
        assert_eq!(child.blocks.len(), 3);
        assert_eq!(child.arrows.len(), 5);
        assert!(
            child
                .arrows
                .iter()
                .flat_map(|a| a.ends())
                .all(|e| !matches!(e, End::Free(_)))
        );
        assert_eq!(
            child
                .arrows
                .iter()
                .find(|a| a.name == "Заявка" && a.cross[0] >= 0)
                .unwrap()
                .b
                .block(),
            Some(child.blocks[1].id)
        );
        let copy = Workspace::read(
            serde_json::from_slice(&work.commands().unwrap()).unwrap(),
            &Project::empty(),
        )
        .unwrap();
        let mut dest = Project::demo();
        let count = dest.models.len();
        let new_page = copy.apply_to(&mut dest).unwrap();
        assert_eq!(dest.models.len(), count + 1);
        assert_eq!(dest.page(new_page).unwrap().blocks.len(), 3);
        let reopened = Project::from_tamus(&dest.native_bytes().unwrap()).unwrap();
        let m = reopened.model(new_page).unwrap();
        m.ensure_consistent().unwrap();
        let d = &m.pages[&m.root];
        assert_eq!(m.name, "Приём заказов");
        assert_eq!(m.letter, "Z");
        assert_eq!(m.description, "Доставка");
        assert_eq!(d.size, "A3");
        assert_eq!(d.readers[0].name, "А. Н. Петров");
        assert_eq!(d.author, "И. Иванов");
        assert_eq!(d.blocks[0].rect.w, 185.);
        assert_eq!(d.blocks[0].font.size, 20);
        assert_eq!(d.blocks[0].font.style & 1, 1);
        let a = d.arrows.iter().find(|a| a.name == "Заявка").unwrap();
        assert_eq!(a.width, 2.5);
        assert_eq!(a.color, 0x3155ea);
        assert_eq!(a.font.size, 16);
        assert_eq!(a.font.style & 2, 2);
        Project::from_rsf(&reopened.desktop_rsf().unwrap())
            .unwrap()
            .model(new_page)
            .unwrap()
            .ensure_consistent()
            .unwrap();
    }

    #[test]
    fn stale_edits_and_malformed_commands_never_mutate_the_project() {
        let mut p = Project::demo();
        let page = p.models[0].root;
        let block = p.page(page).unwrap().blocks[0].id;
        let mut work = Workspace::attached(p.clone(), Some(page)).unwrap();
        let prior = fingerprint(&p).unwrap();
        for (name, args) in [
            (
                "update_sheet",
                json!({"page":page,"author":"Новый","size":"B5"}),
            ),
            ("update_sheet", json!({"page":page,"created":"31.02.2026"})),
            ("update_sheet", json!({"page":page,"path":"x"})),
            (
                "update_block",
                json!({"page":page,"block":block,"name":"Удалить","fill":"#ff0"}),
            ),
            ("update_block", json!({"page":page,"block":block,"x":-8000})),
            (
                "update_block",
                json!({"page":page,"block":block,"font":{"size":9999}}),
            ),
            (
                "connect_blocks",
                json!({"page":page,"from_block":block,"to_block":block,"name":"Петля"}),
            ),
        ] {
            assert!(work.invoke(name, &args).is_err(), "{name} {args}");
            assert_eq!(prior, fingerprint(work.project()).unwrap());
        }
        assert!(!work.changed());
        work.invoke(
            "update_sheet",
            &json!({"page":page,"custom_status":"Проверено"}),
        )
        .unwrap();
        let encoded: Value = serde_json::from_slice(&work.commands().unwrap()).unwrap();
        let mut reopened = Project::from_tamus(&p.native_bytes().unwrap()).unwrap();
        let verified = Workspace::read(encoded.clone(), &reopened).unwrap();
        assert_eq!(verified.apply_to(&mut reopened).unwrap(), page);
        assert_eq!(reopened.page(page).unwrap().other_status, "Проверено");
        p.models[0].name = "Сохранить мои изменения".to_owned();
        assert!(Workspace::read(encoded, &p).is_err());
        assert!(work.apply_to(&mut p).is_err());
        assert_eq!(p.models[0].name, "Сохранить мои изменения");
        assert_ne!(p.page(page).unwrap().other_status, "Проверено");
    }

    #[test]
    fn build_and_connect_dfd_objects_in_an_existing_model() {
        let mut p = Project::empty();
        let page = p.add_model("Библиотека", Notation::Dfd).unwrap();
        let mut w = Workspace::attached(p.clone(), Some(page)).unwrap();
        let mut ids = vec![];
        for (i, (kind, name)) in [
            ("external", "Читатель"),
            ("process", "Выдать книгу"),
            ("store", "Каталог"),
        ]
        .into_iter()
        .enumerate()
        {
            let list = w
                .invoke(
                    "add_block",
                    &json!({"page":page,"kind":kind,"name":name,"x":60+220*i,"y":110}),
                )
                .unwrap();
            ids.push(list["sheet"]["objects"][i]["block"].as_i64().unwrap());
        }
        for (i, j, name) in [(0, 1, "Заявка"), (1, 2, "Запись")] {
            w.invoke(
                "connect_blocks",
                &json!({"page":page,"from_block":ids[i],"to_block":ids[j],"name":name}),
            )
            .unwrap();
        }
        assert!(
            w.invoke(
                "connect_blocks",
                &json!({"page":page,"from_block":ids[0],"to_block":ids[2],"name":"Запись"})
            )
            .is_err()
        );
        w.invoke(
            "decompose_block",
            &json!({"page":page,"block":ids[1],
            "names":["Проверить заявку","Оформить выдачу"],"transitions":["Заявка"]}),
        )
        .unwrap();
        assert!(p.page(page).unwrap().blocks.is_empty());
        assert_eq!(w.apply_to(&mut p).unwrap(), ids[1]);
        assert_eq!(p.page(ids[1]).unwrap().notation, Notation::Dfd);
        assert_eq!(p.page(page).unwrap().arrows.len(), 2);
    }
}
