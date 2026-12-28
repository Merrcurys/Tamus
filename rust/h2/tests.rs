use super::*;
use std::io::Write as _;
use zip::{ZipWriter, write::SimpleFileOptions};

// Generate a deterministic test from the bundled schema. For independent
// tests with the original H2 driver see checks/h2_snapshot.py.
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}
fn dump(db: &Database) -> String {
    let mut sql = String::from("CREATE USER IF NOT EXISTS SA PASSWORD '' ADMIN;\n");
    for key in ["crosspoint_sequence", "ordinates__sequence"] {
        let n = db.sequences.get(key).map_or("1", String::as_str);
        writeln!(
            sql,
            "CREATE SEQUENCE PUBLIC.RAMUS_{} START WITH {n};",
            key.to_uppercase()
        )
        .unwrap();
    }
    for table in db.tables.values() {
        let template =
            roxmltree::Document::parse(std::str::from_utf8(&db.streams[&table.path]).unwrap())
                .unwrap();
        let fields = template
            .descendants()
            .filter(|n| n.has_tag_name("field"))
            .map(|n| (n.attribute("name").unwrap(), n.attribute("type").unwrap()))
            .collect::<Vec<_>>();
        let name = format!(
            "PUBLIC.RAMUS_{}",
            table_name(&table.path).unwrap().to_uppercase()
        );
        let schema = fields
            .iter()
            .map(|(key, kind)| {
                format!(
                    "{key} {}",
                    match *kind {
                        "CHAR" => "CHAR(255)",
                        "DOUBLE" => "DOUBLE PRECISION",
                        "CLOB" => "TEXT",
                        "VARBINARY" => "BYTEA",
                        s => s,
                    }
                )
            })
            .collect::<Vec<_>>();
        writeln!(sql, "CREATE MEMORY TABLE {name}({});", schema.join(", ")).unwrap();
        if table.rows().is_empty() {
            continue;
        }
        let names = fields.iter().map(|v| v.0).collect::<Vec<_>>();
        writeln!(sql, "INSERT INTO {name}({}) VALUES", names.join(", ")).unwrap();
        let rows = table
            .rows()
            .iter()
            .map(|row| {
                let values = fields
                    .iter()
                    .map(|&(key, kind)| {
                        if !row.contains(key) {
                            return String::from("NULL");
                        }
                        let value = row.get(key);
                        match kind {
                            "CLOB" | "CHAR" => quote(value),
                            "VARBINARY" => format!(
                                "X'{}'",
                                crate::legacy::decode_hex(value)
                                    .unwrap()
                                    .iter()
                                    .map(|n| format!("{n:02x}"))
                                    .collect::<String>()
                            ),
                            "TIMESTAMP" => format!(
                                "TIMESTAMP '{}'",
                                value.trim_end_matches('Z').replace('T', " ")
                            ),
                            "BOOLEAN" => value.to_ascii_uppercase(),
                            _ => value.into(),
                        }
                    })
                    .collect::<Vec<_>>();
                format!("({})", values.join(", "))
            })
            .collect::<Vec<_>>();
        writeln!(sql, "{};", rows.join(",\n")).unwrap();
    }
    sql
}

fn archive(name: &str, body: &[u8]) -> Vec<u8> {
    let mut z = ZipWriter::new(Cursor::new(Vec::new()));
    z.start_file(name, SimpleFileOptions::default()).unwrap();
    z.write_all(body).unwrap();
    z.finish().unwrap().into_inner()
}
fn sample() -> Database {
    let mut project = Project::demo();
    let q = project.add_catalog("Магазины 'Север'").unwrap();
    project
        .add_item(q, -1, "Точка; 2 (угол) & <приёмка>")
        .unwrap();
    Database::decode(&project.rsf().unwrap()).unwrap()
}
#[test]
fn h2_script_preserves_the_model_and_only_the_expected_binary_streams() {
    let mut db = sample();
    let name = "elements/1/32/Core/file";
    let content = [0x80, 0xff, 0, 1, 39, 10];
    db.put_file(name, content.to_vec()).unwrap();
    let sql = dump(&db);
    assert!(convert(&sql, None, "UTC").is_err());
    for wrong in ["../folder/out", "data/elements.xml", "другое", "/absolute"] {
        assert!(convert(&sql, Some(&archive(wrong, &content)), "UTC").is_err());
    }
    let snapshot = convert(&sql, Some(&archive(name, &content)), "UTC").unwrap();
    let restored = Database::decode(snapshot.bytes()).unwrap();
    assert_eq!(restored.file(name), Some(content.as_slice()));
    assert_eq!(snapshot.review.files, 1);
    assert_eq!(snapshot.review.file_bytes, 6);
    assert_eq!(snapshot.review.models, 1);
    for key in db.table_names() {
        assert_eq!(db.rows(key), restored.rows(key), "{key}");
    }
    let single = format!(
        r#"{sql}
        CREATE CACHED TABLE PUBLIC.BINARY_DATA("name" TEXT NOT NULL, DATA BYTEA, CREATED_BRANCH_ID BIGINT DEFAULT 0 NOT NULL, REMOVED_BRANCH_ID BIGINT);
        INSERT INTO PUBLIC.BINARY_DATA("name", DATA, CREATED_BRANCH_ID, REMOVED_BRANCH_ID) VALUES ('/{name}', X'80ff0001270a', 0, NULL);
    "#
    );
    let embedded = convert(&single, None, "+00:00").unwrap();
    assert_eq!(embedded.bytes(), snapshot.bytes());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Новый.rsf");
    snapshot.save(&path).unwrap();
    assert!(snapshot.save(&path).is_err());
    assert_eq!(std::fs::read(path).unwrap(), snapshot.bytes());
}

#[test]
fn h2_stringdecode_binary_date_and_null_use_ramus_table_conventions() {
    let sql = r#"-- lines from H2 SCRIPT
       CREATE MEMORY TABLE PUBLIC.RAMUS_TEST(A TEXT, B TIMESTAMP, C BYTEA, D CHAR(255), E TEXT);
       INSERT INTO PUBLIC.RAMUS_TEST(A,B,C,D,E) VALUES
         (STRINGDECODE('\u0420\u0443\u0441\u0020\ud83e\udd89\n1''2;3\\4'),TIMESTAMP '2024-01-01 01:30:45.93',X'0080FF',NULL,'');"#;
    let d = sql::read(sql, timezone("+03:00").unwrap()).unwrap();
    let values = &d.tables["ramus_test"].rows[0];
    assert_eq!(values[0].as_deref(), Some("Рус 🦉\n1'2;3\\4"));
    assert_eq!(values[1].as_deref(), Some("2023-12-31T22:30:45.930Z"));
    assert_eq!(values[2].as_deref(), Some("80007F"));
    assert_eq!(values[3], None);
    assert_eq!(values[4].as_deref(), Some(""));
    for wrong in ["+17:00", "-14:15", "+0a:00", "-02:60", "²³:00"] {
        assert!(timezone(wrong).is_err())
    }
    for fault in [
        sql.replace("\\udd89", ""),
        sql.replace("0080FF", "123"),
        sql.replace("0080FF", "abzx"),
        sql.replace("A,B,C", "B,A,C"),
        sql.replace("STRINGDECODE", "UNSUPPORTED"),
    ] {
        assert!(sql::read(&fault, timezone("UTC").unwrap()).is_err());
    }
}

#[test]
fn h2_rejects_partial_or_unsupported_snapshots_without_following_references() {
    let sql = dump(&sample());
    for suffix in [
        "UPDATE RAMUS_ELEMENTS SET ELEMENT_NAME='';",
        "CREATE ALIAS TEST FOR 'no';",
        "CALL 1;",
        "DELETE FROM RAMUS_STREAMS;",
        "INSERT INTO PUBLIC.RAMUS_ELEMENTS VALUES (1, 'обрыв",
        "CREATE TABLE PUBLIC.EXTRA(A INT);",
        "INSERT INTO PUBLIC.RAMUS_BRANCHES VALUES (2,'x','y',0,'core',TIMESTAMP '2024-06-10 12:00:00');",
    ] {
        assert!(
            convert(&format!("{sql}{suffix}"), None, "UTC").is_err(),
            "{suffix}"
        );
    }
    assert!(
        convert(
            &sql.replace("CROSSPOINT_SEQUENCE", "OLD_SEQUENCE"),
            None,
            "UTC"
        )
        .is_err()
    );
    assert!(
        convert(
            &sql.replace("RAMUS_QUALIFIERS(", "RAMUS_RENAMED("),
            None,
            "UTC"
        )
        .is_err()
    );
    assert!(
        convert(
            &sql.replace("ELEMENT_NAME TEXT", "ELEMENT_NAME INT"),
            None,
            "UTC"
        )
        .is_err()
    );
    assert!(convert(&sql, None, "UTC").is_ok());
}
#[test]
fn h2_import_continues_both_nextval_sequences_across_another_rsf_save() {
    // JDBCTemplate.nextVal returns the current counter and advances it.
    // These are the two persisted by FileIEngineImpl.saveToFile.
    let mut db = sample();
    db.sequences
        .insert("crosspoint_sequence".into(), "734".into());
    db.sequences
        .insert("ordinates__sequence".into(), "1708454003".into());
    let saved = convert(&dump(&db), None, "UTC").unwrap();
    let mut next = Database::decode(saved.bytes()).unwrap();
    assert_eq!(next.sequence("crosspoint_sequence").unwrap(), 734);
    assert_eq!(next.sequence("ordinates__sequence").unwrap(), 1708454003);
    assert_eq!(next.sequence("crosspoint_sequence").unwrap(), 735);
    let mut again = Database::decode(&next.encode().unwrap()).unwrap();
    assert_eq!(again.sequence("crosspoint_sequence").unwrap(), 736);
    assert_eq!(again.sequence("ordinates__sequence").unwrap(), 1708454004);
}

fn server_sql(db: &Database, model: crate::Id, catalog: crate::Id) -> String {
    format!(
        r#"{}
CREATE MEMORY TABLE PUBLIC.USERS("login" CHAR(60) NOT NULL,"name" TEXT NOT NULL,"password" CHAR(60) NOT NULL);
INSERT INTO PUBLIC.USERS("login","name","password") VALUES
('alex','Алексей','OLD''PASS;test'), ('admin','Лена',STRINGDECODE('OLDPASS\u0410')), ('tom','Тома','OLDPASS');
CREATE MEMORY TABLE PUBLIC.GROUPS(GROUP_NAME CHAR(60) NOT NULL,USER_ELEMENT_ID BIGINT);
INSERT INTO PUBLIC.GROUPS VALUES ('admin',NULL),('Продажи ',NULL),('Только системные',NULL);
CREATE MEMORY TABLE PUBLIC.USERS_GROUPS("login" CHAR(60) NOT NULL,GROUP_NAME CHAR(60) NOT NULL);
INSERT INTO PUBLIC.USERS_GROUPS VALUES ('alex','Продажи'),('admin','admin'),('tom','Только системные');
CREATE MEMORY TABLE PUBLIC.GROUP_QUALIFIER_ACCESS(GROUP_NAME CHAR(60) NOT NULL,QUALIFIER_ID BIGINT NOT NULL);
INSERT INTO PUBLIC.GROUP_QUALIFIER_ACCESS VALUES ('Продажи',{model}),('Продажи',{catalog}),('Только системные',777777);
"#,
        dump(db)
    )
}

#[test]
fn h2_profiles_have_no_credentials_and_keep_only_resolved_explicit_edit_rights() {
    use crate::team::Role;
    let mut db = sample();
    let personal = "user/alex/gui/session.binary";
    db.put_file(personal, b"PRIVATE".to_vec()).unwrap();
    let project = Project::from_rsf(&db.encode().unwrap()).unwrap();
    let model = &project.models[0];
    let q = project
        .catalogs()
        .into_iter()
        .find(|r| r.get("QUALIFIER_NAME").starts_with("Магазины"))
        .unwrap()
        .qualifier();
    let sql = server_sql(&db, model.qualifier, q);
    let parsed = sql::read(&sql, timezone("UTC").unwrap()).unwrap();
    assert!(
        parsed.tables["users"]
            .rows
            .iter()
            .all(|row| row[2].is_none())
    );
    let s = convert(&sql, Some(&archive(personal, b"PRIVATE")), "UTC").unwrap();
    let summary = s.review.access.as_ref().unwrap();
    assert_eq!(
        (
            summary.profiles,
            summary.groups,
            summary.without_scope,
            summary.administrators,
            summary.skipped_grants
        ),
        (3, 1, 1, 1, 1)
    );
    let json = serde_json::to_string(&s.review).unwrap();
    assert!(!json.contains("alex") && !json.contains("OLD"));
    assert_eq!(s.review.personal_files, 1);
    let local = Database::decode(s.bytes()).unwrap();
    assert_eq!(local.file(personal), Some(b"PRIVATE".as_slice()));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Отдел");
    let repo = s.create_team(&root, "Команда").unwrap();
    assert!(s.create_team(&root, "Не заменять").is_err());
    let saved = std::fs::read_to_string(root.join("team.json")).unwrap();
    assert!(!saved.contains("OLD") && !saved.contains("PASS") && !saved.contains("PRIVATE"));
    let members = repo.members().unwrap();
    assert_eq!(members.len(), 3);
    assert!(members.iter().all(|m| !m.active));
    assert!(
        members
            .iter()
            .filter(|m| m.name != "alex")
            .all(|m| m.groups.is_empty() && m.role == Role::Viewer)
    );
    let alex = members.iter().find(|m| m.name == "alex").unwrap();
    assert_eq!(alex.groups, [1]);
    let (fresh, key) = repo.grant_in(&alex.name, alex.role, &alex.groups).unwrap();
    assert_ne!(fresh.id, alex.id);
    let info = repo.info(&key).unwrap();
    assert!(info.can_edit(model) && info.can_edit_catalog(q));
    assert!(!info.can_edit_catalog(777777));
    let shared = Database::decode(&repo.read(&key, 1).unwrap()).unwrap();
    assert!(shared.file(personal).is_none());
    assert!(
        shared
            .rows("streams")
            .iter()
            .all(|r| !r.get("STREAM_ID").starts_with("/user/"))
    );
    assert_eq!(shared.rows("elements"), local.rows("elements"));
    assert!(
        repo.members()
            .unwrap()
            .iter()
            .filter(|m| m.active)
            .eq([&fresh])
    );
}

#[test]
fn h2_partial_or_damaged_memberships_cannot_become_whole_project_grants() {
    let db = sample();
    let local = convert(&dump(&db), None, "UTC").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Команда");
    assert!(local.create_team(&root, "Тест").is_err());
    assert!(!root.exists());
    let sql = server_sql(&db, 15, 16);
    for broken in [
        sql.replace("'tom','Только системные'", "'tom','неизвестно'"),
        sql.replace("'alex','Продажи'", "'пропуск','Продажи'"),
        sql.replace("'alex','Алексей'", "'Admin','Алексей'"),
        sql.replace("('admin',NULL)", "('продажи',NULL)"),
        sql.split("CREATE MEMORY TABLE PUBLIC.GROUPS")
            .next()
            .unwrap()
            .to_string(),
    ] {
        let error = convert(&broken, None, "UTC").err().unwrap();
        assert!(!format!("{error:#}").contains("PASS"));
    }
}

#[test]
fn h2_preview_links_omitted_grants_to_their_groups_without_activating_accounts() {
    use crate::team::Role;
    let db = sample();
    let local = convert(&dump(&db), None, "UTC").unwrap();
    assert!(local.access_plan().is_none());
    let p = Project::from_rsf(local.bytes()).unwrap();
    let model = &p.models[0];
    let shops = "Магазины 'Север'";
    let q = p
        .catalogs()
        .into_iter()
        .find(|r| r.get("QUALIFIER_NAME") == shops)
        .unwrap()
        .qualifier();
    let sql = server_sql(&db, model.qualifier, q)
        .replace("('alex','Продажи')", "('alex','Продажи'),('alex','admin')")
        .replace(
            "('Только системные',777777)",
            "('Только системные',777777),('Продажи',888888),('admin',999999)",
        );
    let snapshot = convert(&sql, None, "UTC").unwrap();
    let review = snapshot.review.access.as_ref().unwrap();
    assert_eq!(review.administrators, 2);
    assert_eq!(review.skipped_grants, 2);
    let public = serde_json::to_string(&snapshot.review).unwrap();
    assert!(!public.contains("alex") && !public.contains("Продажи"));
    let plan = snapshot.access_plan().unwrap();
    let named = serde_json::to_string(plan).unwrap();
    assert!(named.contains("alex") && named.contains("Продажи"));
    assert!(!named.contains("OLD") && !named.contains("PASS"));
    assert!(!named.contains("Алексей") && !named.contains("password"));
    assert_eq!(plan.source.len(), 3);
    assert_eq!(plan.groups.len(), 1);
    let find = |name: &str| plan.source.iter().find(|g| g.name == name).unwrap();
    let kept = find("Продажи");
    let group = plan.target(kept).unwrap();
    assert_eq!(group.models[0].root, model.root);
    assert_eq!(group.catalogs, [q]);
    assert_eq!(plan.labels[&q], shops);
    assert_eq!(plan.labels[&model.qualifier], model.name);
    assert_eq!(kept.omitted, [888888]);
    let user = plan.member(kept.members[0]).unwrap();
    assert_eq!(user.name, "alex");
    assert_eq!(user.groups, [group.id]);
    assert_eq!(user.role, Role::Editor);
    let ignored = find("Только системные");
    assert!(plan.target(ignored).is_none());
    assert_eq!(ignored.omitted, [777777]);
    let reader = plan.member(ignored.members[0]).unwrap();
    assert_eq!(reader.name, "tom");
    assert_eq!(reader.role, Role::Viewer);
    let admin = find("admin");
    assert!(admin.administrator && plan.target(admin).is_none());
    assert!(admin.members.contains(&user.id));
    assert_eq!(admin.omitted, [999999]);
    assert!(plan.member(0).is_none() && plan.member(u64::MAX).is_none());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Новая база");
    let repo = snapshot.create_team(&path, "Тест").unwrap();
    let members = repo.members().unwrap();
    assert_eq!(members, plan.profiles);
    assert!(members.iter().all(|m| !m.active));
}
