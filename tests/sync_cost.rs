use cosmos_agent::*;
use std::time::Instant;

#[test]
#[ignore = "synthetic sync wire benchmark"]
fn sync_cost() {
    for (sessions, kib) in [
        (10, 10),
        (10, 100),
        (10, 1024),
        (100, 100),
        (500, 100),
        (1000, 100),
    ] {
        for patch in [false, true] {
            bench(sessions, kib, patch);
        }
    }
}

fn bench(sessions: usize, kib: usize, patch: bool) -> usize {
    let mut s = Snapshot {
        id: "0".into(),
        sessions: (0..sessions)
            .map(|i| Session {
                id: i.to_string(),
                title: "Example project session".into(),
                state: if i == 0 { "running" } else { "idle" }.into(),
                ..Default::default()
            })
            .collect(),
        models: (0..50).map(|i| format!("model-{i}")).collect(),
        workspaces: vec!["/tmp/project".into()],
        ..Default::default()
    };
    s.live.draft = Some(Entry {
        kind: "assistant".into(),
        data: serde_json::json!({"reasoning":"","blocks":[{"text":{"start":0,"end":0}}],"calls":[]}),
        ..Default::default()
    });
    let mut projection = s.clone();
    let chunk = "x".repeat(1024);
    let (mut bytes, mut build, mut encode, mut decode, mut apply) = (0, 0, 0, 0, 0);
    for i in 1..=kib {
        s.revision = i as u64;
        let d = s.live.draft.as_mut().unwrap();
        d.text.push_str(&chunk);
        d.data["blocks"][0]["text"]["end"] = serde_json::json!(i * 1024);
        let cursor:StreamCursor=serde_json::from_value(serde_json::json!({"instance":"12345678-1234-1234-1234-123456789012","structure":1,"id":"0","contact":false,"after":1,"revision":i,"lengths":[i*1024,0],"tick":0})).unwrap();
        let start = Instant::now();
        let r = if patch {
            let mut p = LivePatch::default();
            p.id = s.id.clone();
            p.base = s.revision - 1;
            p.revision = s.revision;
            p.append(d, [(i - 1) * 1024, 0]).unwrap();
            Reply {
                patch: Some(Box::new(p)),
                cursor: Some(Box::new(cursor.clone())),
                ..Default::default()
            }
        } else {
            Reply {
                snapshot: Some(s.clone()),
                ..Default::default()
            }
        };
        build += start.elapsed().as_nanos();
        let start = Instant::now();
        let b = serde_json::to_vec(&r).unwrap();
        encode += start.elapsed().as_nanos();
        bytes += b.len();
        let start = Instant::now();
        let reply = serde_json::from_slice::<Reply>(&b).unwrap();
        decode += start.elapsed().as_nanos();
        let start = Instant::now();
        if patch {
            assert!(reply.snapshot.is_none());
            assert!(reply.patch.unwrap().apply(&mut projection));
        } else {
            projection = reply.snapshot.unwrap();
        }
        apply += start.elapsed().as_nanos();
    }
    assert_eq!(
        serde_json::to_value(&projection).unwrap(),
        serde_json::to_value(&s).unwrap()
    );
    println!(
        "patch={patch} {sessions} {kib} {bytes} {} {} {} {}",
        build / 1000,
        encode / 1000,
        decode / 1000,
        apply / 1000
    );
    bytes
}

#[test]
fn linear_wire_cost_independent_of_history() {
    let small = bench(10, 64, true);
    assert_eq!(small, bench(1000, 64, true));
    assert!(bench(10, 512, true) < small * 9);
}
