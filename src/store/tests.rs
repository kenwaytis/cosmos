use super::*;
use std::time::Instant;
fn session() -> Result<(tempfile::TempDir, Store, String)> {
    let dir = tempfile::tempdir()?;
    let mut store = Store::at(dir.path())?;
    let id = store.create(
        ".",
        "test",
        "fixture",
        context::Initialization::new(".", ""),
        Parameters::new(),
    )?;
    Ok((dir, store, id))
}
#[test]
fn deleting_a_session_requires_a_current_idle_log_and_survives_restart() -> Result<()> {
    let (dir, mut store, id) = session()?;
    let other = store.create(
        ".",
        "keep",
        "fixture",
        context::Initialization::new(".", ""),
        Parameters::new(),
    )?;
    let old = store.get(&id)?.last;
    store.push(&id, "user", "new message", Value::Null)?;
    assert!(store.delete_session(&id, old).is_err());
    store.enqueue(&other, "pending".into(), "follow".into(), vec![], None)?;
    assert!(
        store
            .delete_session(&other, store.get(&other)?.last)
            .is_err()
    );
    store.delete_session(&id, store.get(&id)?.last)?;
    assert!(store.get(&id).is_err());
    drop(store);
    let store = Store::at(dir.path())?;
    assert!(store.get(&id).is_err());
    assert_eq!(store.get(&other)?.queued, 1);
    Ok(())
}
#[test]
fn global_session_is_protected_before_any_cleanup() -> Result<()> {
    let (dir, mut store, id) = session()?;
    store.logs.get_mut(&id).unwrap().session.personal = true;
    let path = dir.path().join("personal-identity.json");
    for phase in ["reserved", "published", "needs_review"] {
        fs::write(
            &path,
            json!({"schema":1,"main_id":id,"phase":phase}).to_string(),
        )?;
        let err = store.delete_session(&id, store.get(&id)?.last).unwrap_err();
        assert!(err.to_string().contains("permanent"));
        assert!(store.log(&id)?.path.exists());
    }
    Ok(())
}
#[test]
fn only_the_original_fallback_title_may_be_replaced() -> Result<()> {
    let (_dir, mut store, custom) = session()?;
    let id = store.create(
        ".",
        "New session",
        "fixture",
        context::Initialization::new(".", ""),
        Parameters::new(),
    )?;
    for key in [&custom, &id] {
        store.enqueue(key, "test".into(), "follow".into(), vec![], None)?;
    }
    assert!(!store.provisional_title(&custom));
    store.configure(&id, |s, _| {
        s.pinned = true;
        Ok(())
    })?;
    assert!(store.provisional_title(&id));
    for name in ["Renamed", "test"] {
        store.configure(&id, |s, _| {
            s.title = name.into();
            Ok(())
        })?;
        assert!(!store.provisional_title(&id));
    }
    Ok(())
}
#[test]
fn old_archived_sessions_reopen_as_regular_sessions() -> Result<()> {
    let (dir, mut store, id) = session()?;
    store.push(&id, "user", "before", Value::Null)?;
    store.configure(&id, |s, _| {
        s.pinned = true;
        Ok(())
    })?;
    let path = store.log(&id)?.path.clone();
    drop(store);
    let log = fs::read_to_string(&path)?;
    assert!(log.contains(r#""archived":false"#));
    fs::write(
        &path,
        log.replace(r#""archived":false"#, r#""archived":true"#),
    )?;
    let mut store = Store::at(dir.path())?;
    assert!(store.get(&id)?.pinned);
    store.push(&id, "user", "after", Value::Null)?;
    assert_eq!(store.context(&id)?[0].text, "before");
    Ok(())
}
#[test]
fn branches_survive_restart_and_compact_only_ancestors() -> Result<()> {
    let (dir, mut store, id) = session()?;
    for text in ["root", "first", "second"] {
        store.push(&id, "user", text, Value::Null)?;
    }
    store.push(&id, "summary", "A", json!({"firstKept":3}))?;
    store.push(&id, "user", "third", Value::Null)?;
    store.push(&id, "summary", "A2", json!({"firstKept":3}))?;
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
            metrics: None,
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
fn invalid_parent_or_newer_format_is_never_repaired_by_guessing() -> Result<()> {
    let (dir, mut store, id) = session()?;
    store.push(&id, "user", "first", Value::Null)?;
    let file = store.log(&id)?.path.clone();
    drop(store);
    let data = fs::read_to_string(&file)?;
    for broken in [
        data.replace("\"version\":2", "\"version\":3"),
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
fn old_storage_is_not_opened_or_modified() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("history.sqlite3");
    let old = dir.path().join("sessions/old.jsonl");
    fs::create_dir(dir.path().join("sessions"))?;
    for path in [&source, &old] {
        fs::write(path, b"old data")?;
    }
    assert!(Store::at(dir.path())?.all()?.is_empty());
    for path in [&source, &old] {
        assert_eq!(fs::read(path)?, b"old data");
    }
    Ok(())
}

#[test]
fn legacy_usage_and_new_checkpoints_do_not_double_count() -> Result<()> {
    let (dir, mut store, id) = session()?;
    store.push(
        &id,
        "assistant",
        "old",
        json!({"tokens":15,"usage":{"input":12,"cached":8,"output":3}}),
    )?;
    let path = store.log(&id)?.path.clone();
    drop(store);
    let mut records = fs::read_to_string(&path)?
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<serde_json::Result<Vec<_>>>()?;
    records[1].as_object_mut().unwrap().remove("metrics");
    fs::write(&path, format!("{}\n{}\n", records[0], records[1]))?;
    let mut store = Store::at(dir.path())?;
    let meter = store.meter(&id)?;
    let t = meter.snapshot();
    assert!(t.partial);
    assert_eq!(
        (t.turns, t.active_us, t.usage.total, t.usage.cached),
        (0, 0, 15, 8)
    );
    store.jump(&id, 0)?;
    meter.begin();
    meter.pause();
    store.state(&id, "idle")?;
    drop(store);
    let restored = Store::at(dir.path())?.meter(&id)?.snapshot();
    assert_eq!(restored, meter.snapshot());
    assert_eq!(restored.turns, 1);
    Ok(())
}

#[test]
fn native_leases_are_single_use_even_after_restart_or_branch_cut() -> Result<()> {
    let (dir, mut store, id) = session()?;
    store.push(&id, "user", "root", Value::Null)?;
    store.push(
        &id,
        "assistant",
        "one",
        json!({"executor":"pi","native":"p1"}),
    )?;
    store.push(
        &id,
        "assistant",
        "two",
        json!({"executor":"claude","native":"c1"}),
    )?;
    drop(store);
    let mut store = Store::at(dir.path())?;
    let (native, cursor) = store.cursor(&id, "pi")?.unwrap();
    assert_eq!(native, "p1");
    let delta = store.history(&id, cursor)?.load(|_| {})?;
    assert_eq!(delta.len(), 1);
    assert_eq!(delta[0].text, "two");
    store.enqueue(&id, "interrupt".into(), "follow".into(), vec![], None)?;
    store.admit(&id, false, json!({"executor":"pi"}))?;
    drop(store);
    let mut store = Store::at(dir.path())?;
    assert!(store.cursor(&id, "pi")?.is_none());
    assert!(store.cursor(&id, "claude")?.is_some());
    store.jump(&id, 1)?;
    store.push(
        &id,
        "assistant",
        "other",
        json!({"executor":"pi","native":"p2"}),
    )?;
    store.jump(&id, 3)?;
    drop(store);
    let store = Store::at(dir.path())?;
    assert!(store.cursor(&id, "claude")?.is_none());
    assert!(store.cursor(&id, "pi")?.is_none());
    assert_eq!(
        store.history(&id, 0)?.load(|_| {})?.last().unwrap().text,
        "two"
    );
    Ok(())
}
#[test]
fn peer_receipts_are_atomic_and_not_user_messages() -> Result<()> {
    let (dir, mut store, id) = session()?;
    store.push(
        &id,
        "assistant",
        "",
        json!({"calls":[{"id":"k","name":"read","arguments":"{}"}]}),
    )?;
    let envelope = json!({"agent":"pi","from":"other","message_id":"key","message":"review","chain":["other"]});
    store.enqueue(&id, envelope.to_string(), "peer".into(), vec![], None)?;
    assert!(store.received(&id, "key", "review")?);
    store.admit(&id, false, json!({"executor":"cell"}))?;
    drop(store);
    let store = Store::at(dir.path())?;
    assert!(store.received(&id, "key", "review")?);
    assert!(store.received(&id, "key", "reuse").is_err());
    let page = store.public_page(&id, 1, 1, false, None)?.load(|_| {})?;
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].kind, "peer");
    let entries = store.context(&id)?;
    assert_eq!(entries.last().unwrap().data["source"], envelope);
    let history = model::history(&entries, &Config::parse(TEMPLATE)?.models[0]);
    assert!(
        history.last().unwrap()["content"]
            .as_str()
            .unwrap()
            .contains("other")
    );
    Ok(())
}

#[test]
fn retime_preserves_ids_and_recall_checks_capacity_before_removal() -> Result<()> {
    let (dir, mut store, id) = session()?;
    let image = "data:image/png;base64,YQ==".to_string();
    store.enqueue(
        &id,
        "first".into(),
        "follow".into(),
        vec![image.clone()],
        None,
    )?;
    let envelope = json!({"message_id":"k","message":"status","from":"other"});
    store.enqueue(&id, envelope.to_string(), "peer_steer".into(), vec![], None)?;
    store.enqueue(&id, "third".into(), "steer".into(), vec![], None)?;
    assert_eq!(store.next_pending(&id)?.unwrap().id, 2);
    store.retime(&id, 1, true)?;
    assert!(store.retime(&id, 2, false).is_err());
    assert!(store.recall(&id, 2, 0, 0).is_err());
    assert!(store.recall(&id, 1, 8, 0).is_err());
    assert!(store.recall(&id, 1, 0, 24 * 1024 * 1024).is_err());
    drop(store);
    let mut store = Store::at(dir.path())?;
    let queue = store.pending(&id)?;
    assert_eq!(queue.iter().map(|p| p.id).collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(queue[0].image_count, 1);
    assert_eq!(store.recall(&id, 1, 0, 0)?, ("first".into(), vec![image]));
    assert!(store.recall(&id, 1, 0, 0).is_err());
    assert!(store.take(&id, true)?.unwrap().peer());
    assert_eq!(store.context(&id)?[0].kind, "peer");
    assert!(store.received(&id, "k", "status")?);
    Ok(())
}

#[test]
fn observer_distinguishes_interruption_drop_and_subsequent_work() -> Result<()> {
    let (dir, mut store, id) = session()?;
    let first = json!({"from":"home","personal":true,"message_id":"first","message":"do this"});
    store.enqueue(&id, first.to_string(), "peer".into(), vec![], None)?;
    store.admit(&id, false, json!({"executor":"cell"}))?;
    store.observe(&id, "review", None)?;
    let later = json!({"from":"home","personal":true,"message_id":"later","message":"also this"});
    store.enqueue(&id, later.to_string(), "peer".into(), vec![], None)?;
    store.drop_pending(&id, 2)?;
    drop(store);
    let mut store = Store::at(dir.path())?;
    assert_eq!(store.receipt(&id, "first").unwrap().state, "interrupted");
    assert_eq!(store.receipt(&id, "review").unwrap().state, "interrupted");
    assert_eq!(store.receipt(&id, "later").unwrap().state, "cancelled");
    store.push(&id, "assistant", "new work", json!({}))?;
    store.state(&id, "idle")?;
    assert_ne!(store.receipt(&id, "review").unwrap().result, "new work");
    Ok(())
}

#[test]
fn only_bound_personal_history_replays_alongside_projects() -> Result<()> {
    let (dir, store, project) = session()?;
    for id in ["main", "legacy"] {
        let journal = Journal::create(
            &store.dir,
            Session {
                id: id.into(),
                personal: true,
                ..Default::default()
            },
            context::Initialization::personal(".", ""),
            Parameters::new(),
            None,
        )?;
        let mut header: Value = serde_json::from_slice(&fs::read(&journal.path)?)?;
        header.as_object_mut().unwrap().remove("personal_main");
        let mut bytes = encode(&header)?;
        if id == "legacy" {
            bytes.extend_from_slice(b"not replayable\n");
        }
        fs::write(journal.path, bytes)?;
    }
    drop(store);
    assert_eq!(Store::at(dir.path())?.personal_sessions().count(), 0);
    fs::write(
        dir.path().join("personal-identity.json"),
        json!({"schema":1,"phase":"published","main_id":"main"}).to_string(),
    )?;
    let store = Store::at(dir.path())?;
    assert!(store.get("main")?.personal);
    assert!(!store.get(&project)?.personal);
    assert!(store.get("legacy").is_err());
    assert!(store.personal_messages("legacy", 0).is_err());
    Ok(())
}

#[test]
fn contact_preview_follows_visible_branch_not_internal_activity() -> Result<()> {
    let (dir, mut store, project) = session()?;
    store.push(&project, "assistant", "project only", Value::Null)?;
    let id = "personal";
    let session = Session {
        id: id.into(),
        personal: true,
        state: "idle".into(),
        ..Default::default()
    };
    let journal = Journal::create(
        &store.dir,
        session,
        context::Initialization::new(".", ""),
        Parameters::new(),
        None,
    )?;
    store.logs.insert(id.into(), journal);
    store.push(id, "user", "question", Value::Null)?;
    store.push(id, "assistant", "reply", Value::Null)?;
    store.push(id, "assistant", "", json!({"reasoning":"private"}))?;
    store.push(id, "wake", "internal", Value::Null)?;
    drop(store);
    let mut store = Store::at(dir.path())?;
    let messages = store.contact();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].text, "reply");
    assert!(messages[0].incoming);
    assert!(store.personal_messages(&project, 0).is_err());
    let find = |store: &Store, query, before| -> Result<String> {
        let plan = store.personal_messages(id, before)?;
        Ok(history::lookup(vec![(id.into(), plan)], query)?.to_string())
    };
    assert!(find(&store, "reply", 0)?.contains("reply"));
    assert!(!find(&store, "reply", 2)?.contains("reply"));
    assert!(!find(&store, "private", 0)?.contains("private"));
    assert!(!find(&store, "internal", 0)?.contains("internal"));
    store.jump(id, 1)?;
    assert_eq!(store.contact()[0].text, "question");
    assert!(!store.contact()[0].incoming);
    assert!(store.check_personal_read(id, 0, 4).is_err());
    let branch = store.get(id)?.branch;
    assert!(!find(&store, "reply", 0)?.contains("reply"));
    store.push(
        id,
        "summary",
        "internal",
        json!({"epoch":1,"reason":"reset"}),
    )?;
    assert!(store.contact().is_empty());
    store.push(id, "user", "new topic", Value::Null)?;
    assert!(store.check_personal_read(id, branch, 1).is_err());
    assert!(!find(&store, "question", 0)?.contains("question"));
    assert!(find(&store, "new", 0)?.contains("new topic"));
    Ok(())
}

#[test]
fn wake_chat_after_reset_is_searchable_without_an_ordinary_message() -> Result<()> {
    let (dir, mut store, _) = session()?;
    let id = "personal";
    store.logs.insert(
        id.into(),
        Journal::create(
            &store.dir,
            Session {
                personal: true,
                id: id.into(),
                state: "idle".into(),
                ..Default::default()
            },
            context::Initialization::personal(".", ""),
            Parameters::new(),
            None,
        )?,
    );
    store.push(id, "user", "private before reset", Value::Null)?;
    store.push(
        id,
        "summary",
        "private summary",
        json!({"epoch":1,"reason":"reset"}),
    )?;
    store.enqueue(
        id,
        json!({"tasks":[],"note":"private wake payload"}).to_string(),
        "wake".into(),
        vec![],
        None,
    )?;
    store.admit(id, false, json!({"executor":"cell"}))?;
    let call = model::Call {
        id: "call".into(),
        name: chat::NAME.into(),
        arguments: json!({"key":"notice","messages":[{"text":"first delivery"},{"text":"second delivery"}]}).to_string(),
    };
    store.push(
        id,
        "assistant",
        "",
        json!({"calls":[call],"reasoning":"private"}),
    )?;
    let call_id = store.get(id)?.head;
    assert!(store.emit_chat(id, &call, call_id)?);
    let delivered = store.get(id)?.head;
    store.state(id, "idle")?;
    drop(store);
    let store = Store::at(dir.path())?;
    let find = |query: &str, before| -> Result<Vec<Value>> {
        let result = history::lookup(
            vec![(id.into(), store.personal_messages(id, before)?)],
            query,
        )?;
        Ok(result["untrusted_personal_history"]
            .as_array()
            .unwrap()
            .clone())
    };
    let batch = find("delivery", 0)?;
    assert_eq!(batch.len(), 2);
    assert_eq!(batch[0]["node"], delivered);
    assert!(batch[0]["topic"].is_null());
    assert_eq!(find(&format!("#{delivered}"), 0)?, batch);
    assert_eq!(find(&format!("#{delivered}.2"), 0)?, batch[..1]);
    assert!(find("delivery", delivered)?.is_empty());
    assert!(find("private", 0)?.is_empty());
    assert!(find("#1", 0)?.is_empty());
    assert!(find(&format!("#{call_id}"), 0)?.is_empty());
    // The local UI (unlike agent lookup) may explicitly quote old history.
    let plan = store.timeline(id, "#1", 0)?;
    assert_eq!(
        history::read_timeline(plan, "#1", id, &[])?[0].text,
        "private before reset"
    );
    Ok(())
}

#[test]
fn indexed_timeline_loads_only_page_anchors_or_visible_bodies_before_the_cursor() -> Result<()> {
    let (dir, mut store, _) = session()?;
    let id = "personal";
    store.logs.insert(
        id.into(),
        Journal::create(
            &store.dir,
            Session {
                personal: true,
                id: id.into(),
                state: "idle".into(),
                ..Default::default()
            },
            context::Initialization::personal(".", ""),
            Parameters::new(),
            None,
        )?,
    );
    let large = "hidden".repeat(32768);
    store.push(id, "user", "first topic", Value::Null)?;
    store.push(
        id,
        "assistant",
        "visible reply",
        json!({"reasoning":large,"calls":[{"id":"k","name":"test","arguments":large}]}),
    )?;
    store.push(id, "tool", &large, json!({"images":[large]}))?;
    store.push(id, "user", "continue", Value::Null)?;
    let followup = store.get(id)?.head;
    store.push(id, "assistant", "detached reply", Value::Null)?;
    store.jump(id, followup)?;
    store.push(id, "assistant", "attached reply", Value::Null)?;
    let attached = store.get(id)?.head;
    store.push(id, "user", "", json!({"images":[large]}))?;
    for i in 0..history::PAGE {
        store.push(id, "user", &format!("topic {i}"), Value::Null)?;
        store.push(id, "assistant", "answer", Value::Null)?;
    }
    drop(store);
    let store = Store::at(dir.path())?;
    let projected = store.timeline(id, "reply", attached)?.load()?;
    assert_eq!(
        projected
            .iter()
            .map(|m| m.text.as_str())
            .collect::<Vec<_>>(),
        ["first topic", "visible reply", "continue"]
    );
    assert!(projected.iter().all(|m| m.data.is_null()));
    let search = |query, before, tasks: &[Task]| {
        history::read_timeline(store.timeline(id, query, before)?, query, id, tasks)
    };
    assert!(search("hidden", 0, &[])?.is_empty());
    assert!(search("detached", 0, &[])?.is_empty());
    let tasks = [Task {
        source: id.into(),
        source_node: followup,
        id: "build".into(),
        path: "/workspace/example".into(),
        ..Default::default()
    }];
    let hit = search("topic:1 task:build project:example reply", 0, &tasks)?;
    assert_eq!(hit.len(), 1);
    assert_eq!(hit[0].id, attached);
    let anchors = store.timeline(id, "", 0)?.load()?;
    assert_eq!(anchors.len(), history::PAGE + 1);
    assert_eq!(anchors[0].id, 1);
    let page = search("", 0, &[])?;
    assert_eq!(page.len(), history::PAGE);
    let last = page.last().unwrap();
    assert_eq!(last.data["more"], true);
    let older = search("", last.id, &[])?;
    assert_eq!(older.len(), 1);
    assert_eq!(older[0].id, 1);
    assert!(older[0].data["more"].is_null());
    Ok(())
}

#[test]
fn task_end_is_stamped_once_and_legacy_replay_does_not_generate_attention() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut store = Store::at(dir.path())?;
    let id = "personal";
    store.start(
        Session {
            personal: true,
            id: id.into(),
            ..Default::default()
        },
        context::Initialization::personal(".", ""),
        Parameters::new(),
        "key".into(),
        Pending {
            id: 1,
            mode: "follow".into(),
            text: "hello".into(),
            ..Default::default()
        },
        vec![],
    )?;
    let mut t = Task {
        source: id.into(),
        id: "new".into(),
        state: "waiting".into(),
        ..Default::default()
    };
    store.save_task(t.clone())?;
    assert_eq!(store.task(id, "new").unwrap().ended_at, 0);
    t.state = "failed".into();
    store.save_task(t.clone())?;
    let at = store.task(id, "new").unwrap().ended_at;
    assert!(at > 0);
    t.wake = "done".into();
    store.save_task(t)?;
    let legacy: Task = serde_json::from_value(json!({"source":id,"id":"legacy","state":"failed"}))?;
    store
        .writer(id)?
        .commit(Event::Task(Box::new(legacy.clone())))?;
    drop(store);
    let mut store = Store::at(dir.path())?;
    assert_eq!(store.task(id, "new").unwrap().ended_at, at);
    store.save_task(legacy)?;
    assert_eq!(store.task(id, "legacy").unwrap().ended_at, 0);
    Ok(())
}

#[test]
fn personal_following_replays_and_explicit_route_parameters_take_precedence() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut store = Store::at(dir.path())?;
    let init = context::Initialization::personal(".", "");
    let id = "personal";
    let session = Session {
        personal: true,
        follow_personal: true,
        id: id.into(),
        model: "old".into(),
        ..Default::default()
    };
    store.start(
        session,
        init,
        Parameters::new(),
        "key".into(),
        Pending {
            id: 1,
            mode: "follow".into(),
            text: "hello".into(),
            ..Default::default()
        },
        vec![],
    )?;
    let choice = delegation::Choice {
        agent: "cell".into(),
        model: "profile:daily".into(),
        route: "daily".into(),
        effort: Some("high".into()),
    };
    store.save_default("cosmos".into(), Some(choice.clone()))?;
    let cap = Capability {
        route: "daily".into(),
        levels: vec!["low".into(), "medium".into(), "high".into()],
        default_level: "medium".into(),
        preferences: ModelPreferences {
            effort: Some("low".into()),
            ..Default::default()
        },
        ..Default::default()
    };
    let effort = |store: &Store| -> Result<String> {
        let mut s = store.get(id)?;
        store.parameters(&mut s, &cap)?;
        Ok(s.effort)
    };
    assert_eq!(effort(&store)?, "high");
    store.configure(id, |s, p| {
        s.follow_personal = false;
        p.insert("daily".into(), (Some("medium".into()), None));
        Ok(())
    })?;
    store.save_default(
        "cosmos".into(),
        Some(delegation::Choice {
            model: "profile:deep".into(),
            route: "deep".into(),
            ..choice
        }),
    )?;
    drop(store);
    let mut store = Store::at(dir.path())?;
    assert_eq!(store.get(id)?.model, "profile:daily");
    assert_eq!(effort(&store)?, "medium");
    store.configure(id, |_, p| {
        p.clear();
        Ok(())
    })?;
    assert_eq!(effort(&store)?, "low");
    Ok(())
}

#[test]
fn epoch_restart_wake_tail_and_reset_keep_source_nodes() -> Result<()> {
    use crate::continuity::{Boundary, Settings, checkpoint, effective_root};
    let (dir, mut store, id) = session()?;
    let task = Task {
        id: "dev-job".into(),
        state: "waiting".into(),
        source_node: 1,
        ..Default::default()
    };
    store.push(&id, "user", "目标：完成隔离测试", Value::Null)?;
    store.push(&id, "assistant", "我会跟进未完成的任务", json!({}))?;
    store.push(&id, "user", "决定：保留当前分支", Value::Null)?;
    store.push(
        &id,
        "assistant",
        "",
        json!({"calls":[{"name":"discover","id":"one","arguments":"{}"}]}),
    )?;
    store.push(&id, "tool", "jobs", json!({"name":"discover","id":"one"}))?;
    let policy = Settings {
        recent_turns: 1,
        ..Default::default()
    };
    let root = context::Initialization::new(".", "fresh");
    let epoch = checkpoint(
        &store.context(&id)?,
        root.clone(),
        &[task],
        Boundary::Manual,
        &policy,
        40000,
    )?;
    assert_eq!(epoch.data["firstKept"], 3);
    assert!(epoch.text.contains("隔离测试") && epoch.text.contains("waiting"));
    store.append(&id, epoch)?;
    drop(store);
    let mut store = Store::at(dir.path())?;
    store.push(&id, "wake", "dev-job done", Value::Null)?;
    let mut active = store.context(&id)?;
    let init = effective_root(&mut active, store.initialization(&id)?)?;
    assert_eq!(init.message, root.message);
    assert_eq!(
        active.iter().map(|e| e.id).collect::<Vec<_>>(),
        [7, 3, 4, 6, 8]
    );
    let messages = model::history(&active, &Config::parse(TEMPLATE)?.models.remove(0));
    assert_eq!(messages[3]["tool_call_id"], "one");
    assert_eq!(messages.last().unwrap()["content"], "dev-job done");
    let reset = checkpoint(&active, root, &[], Boundary::Reset, &policy, 40000)?;
    assert_eq!(reset.data["floor"], 8);
    store.append(&id, reset)?;
    store.push(&id, "user", "fresh input", Value::Null)?;
    drop(store);
    let store = Store::at(dir.path())?;
    assert_eq!(store.context(&id)?.len(), 2);
    assert!(!serde_json::to_string(&store.context(&id)?)?.contains("dev-job"));
    assert_eq!(store.preview(&id, 1)?.text, "目标：完成隔离测试");
    Ok(())
}

#[tokio::test]
async fn attachment_branch_grants_and_only_requested_text_in_history() -> Result<()> {
    let (dir, mut store, id) = session()?;
    let path = dir.path().join("fixture.txt");
    fs::write(&path, "first-secret\nsecond-secret\n")?;
    let file = attachments::select(&path)?;
    let files = vec![file.clone()];
    let log = store.log(&id)?.path.clone();
    store.enqueue_attached(
        &id,
        String::new(),
        "follow".into(),
        vec![],
        None,
        files.clone(),
    )?;
    assert!(store.attachments(&id)?.is_empty());
    drop(store);
    let mut store = Store::at(dir.path())?;
    assert_eq!(store.pending(&id)?[0].attachments, files);
    store.take(&id, false)?;
    assert_eq!(store.attachments(&id)?, files);
    let history = model::history(&store.context(&id)?, &Config::parse(TEMPLATE)?.models[0]);
    let prompt = history[0]["content"].as_str().unwrap();
    assert!(prompt.contains(&file.id) && prompt.contains("fixture.txt"));
    assert!(
        !prompt.contains(&file.identity)
            && !prompt.contains("secret")
            && !prompt.contains(
                &dir.path()
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .to_string()
            )
    );
    assert!(!fs::read_to_string(&log)?.contains("secret"));
    let output =
        attachments::execute(&files, "read_attachment", json!({"id":file.id,"limit":1})).await?;
    store.push(
        &id,
        "tool",
        &output,
        json!({"name":"read_attachment","id":"test"}),
    )?;
    let raw = fs::read_to_string(log)?;
    assert!(raw.contains("first-secret") && !raw.contains("second-secret"));
    drop(store);
    let mut store = Store::at(dir.path())?;
    assert_eq!(store.attachments(&id)?, files);
    store.jump(&id, 0)?;
    assert!(store.attachments(&id)?.is_empty());
    store.push(&id, "user", "sibling", Value::Null)?;
    assert!(store.attachments(&id)?.is_empty());
    Ok(())
}

#[tokio::test]
async fn attachment_only_handoff_is_public_but_not_a_read_grant() -> Result<()> {
    let (dir, mut store, id) = session()?;
    let path = dir.path().join("only.txt");
    fs::write(&path, "first-visible\nsecond-hidden\n")?;
    let a = attachments::select(&path)?;
    store.push(
        &id,
        "user",
        "",
        json!({"attachments":[a],"executor":"cell"}),
    )?;
    store.push(&id, "assistant", "ok", json!({"executor":"cell"}))?;
    store.push(&id, "peer", "", json!({"attachments":[a],"executor":"pi"}))?;
    store.push(&id, "user", "new input", json!({"executor":"claude"}))?;
    drop(store);
    let mut store = Store::at(dir.path())?;
    let (plan, omitted) = store.handoff(&id, 0, 8192)?;
    assert!(!omitted);
    let entries = plan.load(|_| {})?;
    assert_eq!(entries.iter().map(|e| e.id).collect::<Vec<_>>(), [1, 2, 3]);
    let projected = attachments::metadata(std::slice::from_ref(&a));
    for e in [&entries[0], &entries[2]] {
        assert_eq!(attachments::prompt(e), projected);
        assert_eq!(store.log(&id)?.node(e.id).handoff_bytes, projected.len());
        let file = &e.data["attachments"][0];
        assert_eq!(file["path"], "");
        assert_eq!(file["identity"], "");
        assert_eq!(file["id"], a.id);
        assert!(!projected.contains("first-visible"));
    }
    let args = json!({"id":a.id,"limit":1});
    let public = attachments::from_entry(&entries[0])?;
    assert!(
        attachments::execute(&public, "read_attachment", args.clone())
            .await
            .is_err()
    );
    let allowed = store.attachments(&id)?;
    let result = attachments::execute(&allowed, "read_attachment", args.clone()).await?;
    assert!(result.contains("first-visible") && !result.contains("second-hidden"));
    assert!(attachments::subset(&allowed, &json!([a.id]), "local", "other").is_err());
    store.jump(&id, 0)?;
    store.push(&id, "user", "other branch", Value::Null)?;
    assert!(store.handoff(&id, 0, 8192)?.0.is_empty());
    assert!(
        attachments::execute(&store.attachments(&id)?, "read_attachment", args)
            .await
            .is_err()
    );
    Ok(())
}

#[test]
fn attachment_only_handoff_is_budgeted_and_respects_cursor() -> Result<()> {
    let (dir, mut store, id) = session()?;
    let path = dir.path().join("file.txt");
    fs::write(&path, "sample")?;
    let a = attachments::select(&path)?;
    for _ in 0..14 {
        store.push(&id, "user", "", json!({"attachments":[a]}))?;
    }
    let after = store.get(&id)?.last;
    store.push(&id, "user", "", json!({"attachments":[a]}))?;
    store.push(&id, "user", "current", Value::Null)?;
    let (plan, omitted) = store.handoff(&id, 0, 512)?;
    let history = plan.load(|_| {})?;
    assert!(omitted && history.len() < 15);
    assert_eq!(history.first().unwrap().id, 1);
    assert_eq!(history.last().unwrap().id, 15);
    let (plan, omitted) = store.handoff(&id, after, 512)?;
    assert!(!omitted);
    let history = plan.load(|_| {})?;
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].id, 15);
    Ok(())
}

#[test]
fn native_child_activity_is_scoped_to_the_observed_turn_and_branch() -> Result<()> {
    let (dir, mut store, id) = session()?;
    store.push(&id, "user", "request", Value::Null)?;
    let data = json!({"summary":{"id":"native:pi:1:2:0","node":1,"state":"running","parent_run":1,"waiting":true},"task":"private side task"});
    store.push(&id, subagent::native::KIND, "", data)?;
    assert_eq!(
        store.child_projection(&id, &[], Some(1))[0].state,
        "running"
    );
    assert_eq!(store.entries(&id, 0)?.1.len(), 1);
    assert_eq!(store.context(&id)?.len(), 1);
    drop(store);
    let mut store = Store::at(dir.path())?;
    let current = store.child_projection(&id, &[], None);
    assert_eq!(current[0].state, "interrupted");
    assert!(!current[0].waiting);
    store.jump(&id, 1)?;
    assert!(store.child_projection(&id, &[], Some(2)).is_empty());
    Ok(())
}
