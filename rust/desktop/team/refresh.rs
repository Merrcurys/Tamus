//! Manual refresh reloads a verified snapshot for the same project.
//! The background check never updates a document. Pending edits, including
//! a locally saved copy, must be reviewed before accepting a new base.
use super::*;

pub(super) struct Received {
    requested: Revision,
    at: u64,
    link: Link,
}

impl Desk {
    pub(in crate::desktop) fn connected(&self) -> bool {
        self.live.is_some()
    }

    fn reload(&mut self, ctx: &Context, at: u64) {
        let Some(link) = &self.live else { return };
        let requested = link.base.clone();
        let client = link.client.clone();
        self.start(ctx,"Получаю изменения с сервера",false,move||{
            let link=Link::load(client)?;
            ensure!(link.recent.first()==Some(&link.base),Problem::Corrupt);
            ensure!(
                link.base.number>requested.number||link.base==requested,
                "Сервер вернул другую историю проекта. Сохраните локальную копию и проверьте адрес."
            );
            Ok(Reply::Reloaded(Box::new(Received{requested,at,link})))
        });
    }
}
impl Editor {
    pub(in crate::desktop) fn reload_shared(&mut self, ctx: &Context) {
        if !self.team.connected() || self.team.writing() || self.windows.busy().is_some() {
            return;
        }
        self.open_team();
        self.team.reload(ctx, self.doc.revision());
    }
    fn refresh_views(&mut self) {
        self.canvas.stop();
        self.flow = None;
        self.finder = Default::default();
        self.report.clear();
        self.charts.invalidate();
        self.invalidate_tables();
        let place = self.map.place;
        self.map = Default::default();
        if self.view == View::Navigator && !self.restore_map(place) {
            self.refresh_map()
        }
        let open = self.checks.open;
        self.checks = Default::default();
        self.checks.open = open;
        self.checks.refresh(&self.doc);
    }
    pub(super) fn received(&mut self, received: Received) -> bool {
        let Received {
            requested,
            at,
            link: new,
        } = received;
        let Some(link) = self.team.live.as_mut() else {
            return false;
        };
        if link.info.project != new.info.project
            || link.base != requested
            || link.info.member.id != new.info.member.id
            || new.base.number < link.info.head.number
        {
            self.team.error =
                Some("Подключение или версия изменились. Повторите обновление.".into());
            return true;
        }
        let edited =
            at != self.doc.revision() || link.edited(self.doc.revision()) || self.doc.dirty();
        self.team.offline = false;
        self.team.last_check = Some(Instant::now());
        self.team.more = new.recent.len() >= 100;
        link.info = new.info;
        link.recent = new.recent;
        if link.base == new.base {
            self.refresh_views();
            self.notify(if edited {
                "Новых версий нет. Локальные правки остались в редакторе."
            } else {
                "Данные актуальны. Представления обновлены."
            });
            return false;
        }
        self.team.incoming = Some((new.base, Box::new(new.original)));
        if edited {
            return true;
        }
        if self.accept_incoming() {
            self.refresh_views();
            false
        } else {
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tamus::team::{Repository, Server};

    fn complete(e: &mut Editor, ctx: &Context) -> bool {
        let task = e.team.task.take().expect("ожидалась операция обновления");
        let result = task.result.recv_timeout(Duration::from_secs(22)).unwrap();
        let keep = e.apply_reply(ctx, result);
        if !keep {
            e.dialog = None
        }
        keep
    }
    #[test]
    fn refresh_downloads_a_verified_version_once_and_keeps_edits_for_review() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = Project::demo();
        let q = p.add_catalog("Этапы").unwrap();
        let attr = p.add_column(q, "Часы", "Long", -1).unwrap();
        let id = p.add_item(q, -1, "Монтаж").unwrap();
        p.db.set_cell(id, attr, "9").unwrap();
        p.set_cell_history(q, attr, true).unwrap();
        let repo =
            Repository::init_compact(&dir.path().join("repo"), "Проверка", &p.rsf().unwrap())
                .unwrap();
        let (_, author) = repo.grant("Анна", Role::Editor).unwrap();
        let (reader, key) = repo.grant("Нина", Role::Editor).unwrap();
        let server = Server::bind(repo.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
        let mut e = Editor::new(Preferences::default());
        let ctx = Context::default();
        theme::install(&ctx);
        let path = dir.path().join("reader.tamus-key");
        key.save(&path).unwrap();
        e.team.address = format!("http://{}", server.address());
        e.team.key_file = path.display().to_string();
        e.team.join(&ctx);
        assert!(!complete(&mut e, &ctx));
        e.switch(View::Catalog);
        e.select_data_source(q);
        e.catalog.item = id;
        let mut local = Session::new(p, true);
        local
            .edit("Срок", |p| p.set_user_cell(id, attr, "47"))
            .unwrap();
        repo.publish(&author, 1, "Новые часы", &local.project().rsf().unwrap())
            .unwrap();
        e.reload_shared(&ctx);
        assert!(!complete(&mut e, &ctx));
        assert_eq!(e.view, View::Catalog);
        assert_eq!((e.catalog.q, e.catalog.item), (q, id));
        assert_eq!(e.project().db.cell(id, attr), "47");
        assert_eq!(
            e.project().db.cell_history(id, attr).unwrap(),
            local.project().db.cell_history(id, attr).unwrap()
        );
        assert_eq!(e.team.live.as_ref().unwrap().base.number, 2);
        assert!(!e.doc.dirty());
        let revision = e.doc.revision();
        repo.change_role(reader.id, Role::Viewer).unwrap();
        e.reload_shared(&ctx);
        assert!(!complete(&mut e, &ctx));
        assert_eq!(e.doc.revision(), revision);
        assert!(!e.team.live.as_ref().unwrap().can_publish());
        e.history(false);
        assert_eq!(e.project().db.cell(id, attr), "9");
        assert!(e.project().db.cell_history(id, attr).unwrap().is_empty());
        e.history(true);
        assert_eq!(e.project().db.cell_history(id, attr).unwrap().len(), 1);
        assert_eq!(e.project().db.cell(id, attr), "47");
        // A local file may be saved while a newer version is on the server.
        local
            .edit("Этап", |p| p.set_user_cell(id, attr, "52"))
            .unwrap();
        repo.publish(
            &author,
            2,
            "Уточнили время",
            &local.project().rsf().unwrap(),
        )
        .unwrap();
        e.doc
            .edit("Мои сроки", |p| p.set_user_cell(id, attr, "61"))
            .unwrap();
        e.doc.mark_saved();
        e.reload_shared(&ctx);
        assert!(complete(&mut e, &ctx));
        assert_eq!(e.team.incoming.as_ref().unwrap().0.number, 3);
        assert_eq!(e.team.live.as_ref().unwrap().base.number, 2);
        assert_eq!(e.project().db.cell(id, attr), "61");
        assert!(e.accept_incoming());
        assert_eq!(e.project().db.cell(id, attr), "52");
        assert_eq!(e.project().db.cell_history(id, attr).unwrap().len(), 2);
        e.history(false);
        assert_eq!(e.project().db.cell(id, attr), "61");
        repo.revoke(reader.id).unwrap();
        e.reload_shared(&ctx);
        assert!(complete(&mut e, &ctx));
        assert!(e.team.error.is_some());
        assert_eq!(e.project().db.cell(id, attr), "61");
    }
}
