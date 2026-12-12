use super::*;
use std::time::Instant;
fn session() -> Result<(tempfile::TempDir, Store, String)> {
    let dir = tempfile::tempdir()?;
    let mut store = Store::at(dir.path())?;
    let id = store.create(".", "test", "fixture")?;
    Ok((dir, store, id))
}
#[test]
fn branches_survive_restart_and_compact_only_ancestors() -> Result<()> {
    let (dir, mut store, id) = session()?;
    for text in ["root", "first", "second"] {
        store.push(&id, "user", text, Value::Null)?;
    }
    store.push(&id, "summary", "A", json!({"firstKept":3,"retain":1}))?;
    store.push(&id, "user", "third", Value::Null)?;
    store.push(&id, "summary", "A2", json!({"firstKept":3,"retain":2}))?;
    let texts = |s: &Store| {
        s.context(&id)
            .unwrap()
            .into_iter()
            .map(|e| e.text)
            .collect::<Vec<_>>()
    };
    assert_eq!(texts(&store), ["A2", "second", "third"]);
    let cursor = store.get(&id)?.last;
    store.jump(&id, 1)?;
    store.push(&id, "user", "B", Value::Null)?;
    store.push(&id, "assistant", "B1", json!({}))?;
    store.jump(&id, 7)?;
    store.push(&id, "assistant", "B2", json!({}))?;
    let (reset, path) = store.entries(&id, cursor)?;
    assert!(reset);
    assert_eq!(path[2].parent, 7);
    assert_eq!(texts(&store), ["root", "B", "B2"]);
    assert_eq!(store.tree(&id)?.len(), 9);
    assert_eq!(store.search("SECOND")?.len(), 1);
    store.jump(&id, 6)?;
    drop(store);
    let mut store = Store::at(dir.path())?;
    assert_eq!(store.all()?.len(), 1);
    assert_eq!(store.get(&id)?.head, 6);
    assert_eq!(texts(&store), ["A2", "second", "third"]);
    assert!(store.jump(&id, 10).is_err());
    store.jump(&id, 0)?;
    assert!(texts(&store).is_empty());
    Ok(())
}
#[test]
fn partial_parallel_batch_pairs_calls_without_replaying_or_leaking_output() -> Result<()> {
    let (_dir, mut store, id) = session()?;
    store.push(&id, "user", "work", Value::Null)?;
    store.push(&id,"assistant","",json!({"calls":[{"name":"write","arguments":"{}","id":"a"},{"name":"read","arguments":"{}","id":"b"}],"output":[{"encrypted":"private"}],"blocks":[{"call":0},{"call":1}]}))?;
    store.push(&id, "tool", "B", json!({"id":"b"}))?;
    store.push(&id, "tool", "A", json!({"id":"a"}))?;
    let m = Config::parse(TEMPLATE)?.models.remove(0);
    for head in [2, 3, 4, 5, 6] {
        store.jump(&id, head)?;
        let entries = store.context(&id)?;
        let msgs = model::history(&entries, &m);
        assert_eq!(msgs.len(), head.min(4) as usize);
        if head < 4 {
            assert!(entries[1].data["output"].is_null());
            assert_eq!(
                entries[1].data["blocks"].as_array().unwrap().len(),
                (head - 2) as usize
            );
        }
        if head >= 3 {
            assert_eq!(msgs[2]["tool_call_id"], "a");
            if head != 6 {
                assert!(msgs[2]["content"].as_str().unwrap().contains("permission"));
            } else {
                assert_eq!(msgs[2]["content"], "A");
            }
        }
        if head >= 5 {
            assert_eq!(msgs[3]["content"], "B");
        }
    }
    assert_eq!(store.tree(&id)?.len(), 6);
    Ok(())
}
#[test]
fn torn_tail_recovery_pauses_queue_and_never_repeats_taken_command() -> Result<()> {
    let (dir, mut store, id) = session()?;
    for mode in ["shell", "follow"] {
        store.enqueue(&id, mode.into(), mode.into(), vec![], None)?;
    }
    assert_eq!(store.take(&id, false)?.unwrap().mode, "shell");
    assert!(store.jump(&id, 0).is_err());
    let path = store.log(&id)?.path.clone();
    drop(store);
    File::options()
        .append(true)
        .open(&path)?
        .write_all(b"{\"seq\":4,\xff")?;
    for _ in 0..2 {
        let mut store = Store::at(dir.path())?;
        assert_eq!(store.get(&id)?.state, "interrupted");
        assert_eq!(store.tree(&id)?.len(), 2);
        assert_eq!(store.pending(&id)?[0].mode, "follow");
        assert!(store.context(&id)?.is_empty());
        assert!(store.jump(&id, 0).is_err());
        assert!(
            store
                .enqueue(&id, "later".into(), "follow".into(), vec![], None)
                .is_err()
        );
    }
    assert_eq!(fs::read_dir(path.parent().unwrap())?.count(), 2);
    File::options()
        .append(true)
        .open(&path)?
        .write_all(b"bad record\n")?;
    let old = fs::read(&path)?;
    assert!(Store::at(dir.path()).is_err());
    assert_eq!(old, fs::read(&path)?);
    Ok(())
}
#[test]
fn queue_priority_and_route_parameters_round_trip() -> Result<()> {
    let (dir, mut store, id) = session()?;
    store.configure(&id, |_, prefs| {
        prefs.insert("a".into(), (Some("low".into()), Some(false)));
        Ok(())
    })?;
    for mode in ["follow", "steer"] {
        store.enqueue(&id, mode.into(), mode.into(), vec![], None)?;
    }
    assert_eq!(store.take(&id, true)?.unwrap().text, "steer");
    assert!(store.take(&id, true)?.is_none());
    drop(store);
    let store = Store::at(dir.path())?;
    let mut c = Capability {
        priority: true,
        levels: vec!["low".into(), "high".into()],
        preferences: ModelPreferences {
            fast: true,
            effort: Some("high".into()),
            ..Default::default()
        },
        ..Default::default()
    };
    for r in ["a", "b", "a"] {
        c.route = r.into();
        let mut s = store.get(&id)?;
        store.parameters(&mut s, &c)?;
        assert_eq!(s.fast, r == "b");
        assert_eq!(s.effort, if s.fast { "high" } else { "low" });
    }
    Ok(())
}
#[test]
fn large_session_index_and_delta() -> Result<()> {
    let (dir, store, id) = session()?;
    let path = store.log(&id)?.path.clone();
    drop(store);
    let mut f = std::io::BufWriter::new(File::options().append(true).open(&path)?);
    for seq in 1..=5000 {
        f.write_all(&encode(&Record {
            seq,
            at: seq,
            event: Event::Append {
                take: None,
                interrupted: false,
                nodes: vec![Entry {
                    id: seq,
                    parent: seq - 1,
                    kind: "user".into(),
                    text: format!("{} item {seq}", "z".repeat(512)),
                    ..Default::default()
                }],
            },
        })?)?;
    }
    f.flush()?;
    drop(f);
    let start = Instant::now();
    let store = Store::at(dir.path())?;
    let load = start.elapsed();
    let start = Instant::now();
    let tree = store.tree(&id)?;
    assert_eq!(tree.len(), 5000);
    assert_eq!(tree.last().unwrap().depth, 0);
    let list = start.elapsed();
    let start = Instant::now();
    let (reset, entries) = store.entries(&id, 4999)?;
    assert!(!reset);
    assert_eq!(entries.len(), 1);
    let delta = start.elapsed();
    let start = Instant::now();
    assert_eq!(store.search("item 4999")?.len(), 1);
    eprintln!(
        "5000 nodes: load {load:?}, tree {list:?}, delta {delta:?}, search {:?}",
        start.elapsed()
    );
    Ok(())
}
#[test]
fn legacy_import_keeps_projects_queue_settings_and_original() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("history.sqlite3");
    let code = r#"import sqlite3,sys
c=sqlite3.connect(sys.argv[1]);c.executescript('''
CREATE TABLE sessions(id,path,title,model,state,updated,pinned,archived,tokens,parent);
INSERT INTO sessions VALUES('old','/project','kept','m','stopped',55,1,0,17,NULL);
CREATE TABLE entries(seq,sid,at,kind,text,data);
INSERT INTO entries VALUES(7,'old',12,'user','question','null'),(9,'old',14,'summary','sum','{"retain":1}');
CREATE TABLE queue(id,sid,text,mode,images);
INSERT INTO queue VALUES(33,'old','pending','follow','["image"]');
CREATE TABLE overrides(sid,route,effort,fast);
INSERT INTO overrides VALUES('old','x','low',0);
''');c.close()"#;
    let python = if cfg!(windows) { "python" } else { "python3" };
    assert!(
        std::process::Command::new(python)
            .args(["-I", "-c", code])
            .arg(&db)
            .status()?
            .success()
    );
    let raw = fs::read(&db)?;
    let mut store = Store::at(dir.path())?;
    let s = store.get("old")?;
    assert_eq!(s.path, "/project");
    assert!(s.pinned);
    assert_eq!(s.updated, 55);
    assert_eq!(s.tokens, 17);
    assert_eq!(s.queued, 1);
    assert_eq!(store.context("old")?[1].text, "question");
    assert_eq!(store.log("old")?.overrides["x"].1, Some(false));
    assert_eq!(store.take("old", false)?.unwrap().id, 33);
    assert_eq!(store.context("old")?[2].data["images"][0], "image");
    drop(store);
    let mut restored = Store::at(dir.path())?;
    assert_eq!(restored.get("old")?.queued, 0);
    restored.enqueue("old", "later".into(), "follow".into(), vec![], None)?;
    assert!(restored.pending("old")?[0].id > 33);
    assert!(restored.drop_pending("old", 33).is_err());
    assert_eq!(raw, fs::read(&db)?);
    Ok(())
}
#[test]
fn invalid_parent_or_newer_format_is_never_repaired_by_guessing() -> Result<()> {
    let (dir, mut store, id) = session()?;
    store.push(&id, "user", "first", Value::Null)?;
    let file = store.log(&id)?.path.clone();
    drop(store);
    let data = fs::read_to_string(&file)?;
    for broken in [
        data.replace("\"version\":1", "\"version\":2"),
        data.replace("\"parentId\":0", "\"parentId\":5"),
        data.replace("\"seq\":1", "\"seq\":8"),
    ] {
        fs::write(&file, &broken)?;
        assert!(Store::at(dir.path()).is_err());
        assert_eq!(fs::read_to_string(&file)?, broken);
    }
    Ok(())
}
#[test]
fn failed_import_does_not_publish_a_partial_directory() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("history.sqlite3");
    fs::write(&source, b"invalid database")?;
    assert!(Store::at(dir.path()).is_err());
    assert!(!dir.path().join("sessions").exists());
    assert_eq!(fs::read(&source)?, b"invalid database");
    Ok(())
}
