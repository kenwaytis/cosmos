use crate::*;
use rusqlite::{Connection, OptionalExtension, params};

pub struct Store(pub Connection);
const SESSION_COLUMNS:&str="SELECT id,path,title,model,state,updated,archived,pinned,tokens,parent,
 (SELECT count(*) FROM queue WHERE sid=s.id),coalesce((SELECT max(seq) FROM entries WHERE sid=s.id),0),effort,fast,usage FROM sessions s";
fn session(r: &rusqlite::Row) -> rusqlite::Result<Session> {
    Ok(Session {
        id: r.get(0)?,
        path: r.get(1)?,
        title: r.get(2)?,
        model: r.get(3)?,
        state: r.get(4)?,
        updated: r.get(5)?,
        archived: r.get(6)?,
        pinned: r.get(7)?,
        tokens: r.get(8)?,
        parent: r.get(9)?,
        activity: String::new(),
        queued: r.get(10)?,
        last: r.get(11)?,
        effort: r.get(12)?,
        fast: r.get(13)?,
        custom_parameters: false,
        usage: serde_json::from_str(&r.get::<_, String>(14)?).unwrap_or_default(),
    })
}
fn entry(r: &rusqlite::Row) -> rusqlite::Result<Entry> {
    let data: String = r.get(4)?;
    Ok(Entry {
        seq: r.get(0)?,
        at: r.get(1)?,
        kind: r.get(2)?,
        text: r.get(3)?,
        data: serde_json::from_str(&data).unwrap_or_default(),
    })
}
impl Store {
    pub fn open() -> Result<Self> {
        Self::setup(Connection::open(home().join("history.sqlite3"))?)
    }
    fn setup(db: Connection) -> Result<Self> {
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;
            CREATE TABLE IF NOT EXISTS sessions(id TEXT PRIMARY KEY,path TEXT NOT NULL,title TEXT NOT NULL,model TEXT NOT NULL,state TEXT DEFAULT 'idle',updated INTEGER,archived INTEGER DEFAULT 0,pinned INTEGER DEFAULT 0,tokens INTEGER DEFAULT 0,parent TEXT);
            CREATE TABLE IF NOT EXISTS entries(seq INTEGER PRIMARY KEY AUTOINCREMENT,sid TEXT REFERENCES sessions,at INTEGER,kind TEXT,text TEXT,data TEXT);
            CREATE INDEX IF NOT EXISTS timeline ON entries(sid,seq);
            CREATE TABLE IF NOT EXISTS queue(id INTEGER PRIMARY KEY AUTOINCREMENT,sid TEXT REFERENCES sessions,text TEXT,mode TEXT);
            CREATE TABLE IF NOT EXISTS overrides(sid TEXT REFERENCES sessions,route TEXT NOT NULL,effort TEXT,fast INTEGER,PRIMARY KEY(sid,route));
            CREATE INDEX IF NOT EXISTS pending ON queue(sid,id);")?;
        let tx = db.unchecked_transaction()?;
        for (table, field, definition) in [
            ("sessions", "effort", "TEXT NOT NULL DEFAULT ''"),
            ("sessions", "fast", "INTEGER NOT NULL DEFAULT 0"),
            ("sessions", "usage", "TEXT NOT NULL DEFAULT 'null'"),
            ("queue", "images", "TEXT NOT NULL DEFAULT '[]'"),
        ] {
            let exists: bool = db.query_row(
                "SELECT EXISTS (SELECT 1 FROM pragma_table_info(?) WHERE name=?)",
                params![table, field],
                |r| r.get(0),
            )?;
            if !exists {
                db.execute(
                    &format!("ALTER TABLE {table} ADD COLUMN {field} {definition}"),
                    [],
                )?;
            }
        }
        tx.commit()?;
        let store = Store(db);
        for s in store.all()? {
            if s.state == "running" {
                store.push(&s.id,"error","Host stopped before this turn finished. Check any side effects before resuming.",Value::Null)?;
                store.state(&s.id, "interrupted")?;
            }
        }
        Ok(store)
    }
    pub fn all(&self) -> Result<Vec<Session>> {
        Ok(self
            .0
            .prepare(&format!(
                "{SESSION_COLUMNS} ORDER BY pinned DESC,updated DESC,rowid DESC"
            ))?
            .query_map([], session)?
            .collect::<rusqlite::Result<_>>()?)
    }
    pub fn get(&self, id: &str) -> Result<Session> {
        self.0
            .query_row(&format!("{SESSION_COLUMNS} WHERE id=?"), [id], session)
            .context("unknown session")
    }
    // Legacy sessions used a single effort/fast pair. Preserve it before the first edit.
    pub fn remember_legacy(&self, s: &Session, c: &Capability) -> Result<()> {
        if !s.effort.is_empty() || s.fast {
            self.0.execute(
                "INSERT OR IGNORE INTO overrides(sid,route,effort,fast) VALUES(?,?,nullif(?,''),?)",
                params![s.id, c.route, s.effort, s.fast.then_some(true)],
            )?;
            self.0
                .execute("UPDATE sessions SET effort='',fast=0 WHERE id=?", [&s.id])?;
        }
        Ok(())
    }
    pub fn resolve_sessions(
        &self,
        sessions: &mut [Session],
        cat: &Catalog,
        cfg: &Config,
    ) -> Result<()> {
        let mut rows = self
            .0
            .prepare_cached("SELECT sid,route,effort,fast FROM overrides")?;
        let mut saved = rows
            .query_map([], |r| {
                Ok((
                    (r.get::<_, String>(0)?, r.get::<_, String>(1)?),
                    (r.get(2)?, r.get(3)?),
                ))
            })?
            .collect::<rusqlite::Result<std::collections::HashMap<_, _>>>()?;
        for s in sessions {
            s.model = providers::canonical(&s.model, cfg);
            if let Some(c) = cat.metadata.get(&s.model) {
                let pair = if saved.is_empty() {
                    (None, None)
                } else {
                    saved
                        .remove(&(s.id.clone(), c.route.clone()))
                        .unwrap_or_default()
                };
                Self::apply_parameters(s, c, pair);
                if s.usage["route"]
                    .as_str()
                    .is_some_and(|route| route != c.route)
                {
                    s.usage = Value::Null;
                }
            }
        }
        Ok(())
    }
    pub fn parameters(&self, s: &mut Session, c: &Capability) -> Result<()> {
        let pair = self
            .0
            .query_row(
                "SELECT effort,fast FROM overrides WHERE sid=? AND route=?",
                params![s.id, c.route],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .unwrap_or_default();
        Self::apply_parameters(s, c, pair);
        Ok(())
    }
    fn apply_parameters(
        s: &mut Session,
        c: &Capability,
        (effort, fast): (Option<String>, Option<bool>),
    ) {
        s.custom_parameters = effort.is_some() || fast.is_some() || !s.effort.is_empty() || s.fast;
        s.effort = c.level(effort.as_deref().unwrap_or(&s.effort)).to_owned();
        s.fast = c.priority && fast.unwrap_or(s.fast || c.preferences.fast);
    }
    pub fn create(&self, path: &str, title: &str, model: &str) -> Result<String> {
        let id = uuid::Uuid::new_v4().simple().to_string()[..12].to_string();
        self.0.execute(
            "INSERT INTO sessions(id,path,title,model,updated) VALUES(?,?,?,?,?)",
            params![id, path, title, model, now()],
        )?;
        Ok(id)
    }
    pub fn fork(&self, source: &Session, through: i64) -> Result<String> {
        let tx = self.0.unchecked_transaction()?;
        let id = self.create(
            &source.path,
            &format!("{} · branch", source.title),
            &source.model,
        )?;
        self.0.execute(
            "UPDATE sessions SET parent=?, effort=?,fast=? WHERE id=?",
            params![source.id, source.effort, source.fast, id],
        )?;
        self.0.execute("INSERT INTO entries(sid,at,kind,text,data) SELECT ?,at,kind,text,data FROM entries WHERE sid=? AND (?=0 OR seq<=?) ORDER BY seq",params![id,source.id,through,through])?;
        self.0.execute(
            "INSERT INTO overrides SELECT ?,route,effort,fast FROM overrides WHERE sid=?",
            params![id, source.id],
        )?;
        tx.commit()?;
        Ok(id)
    }
    pub fn state(&self, id: &str, state: &str) -> Result<()> {
        self.0.execute(
            "UPDATE sessions SET state=?,updated=? WHERE id=?",
            params![state, now(), id],
        )?;
        Ok(())
    }
    pub fn entries(&self, id: &str, after: i64) -> Result<Vec<Entry>> {
        Ok(self
            .0
            .prepare(
                "SELECT seq,at,kind,text,data FROM entries WHERE sid=? AND seq>? ORDER BY seq",
            )?
            .query_map(params![id, after], entry)?
            .collect::<rusqlite::Result<_>>()?)
    }
    /// Read only the active projection. Full history is retained for export and branching.
    pub fn context(&self, id: &str) -> Result<Vec<Entry>> {
        let first: i64 = self.0.query_row(
            "SELECT coalesce(max(seq),1) FROM entries WHERE sid=? AND kind='summary'",
            [id],
            |r| r.get(0),
        )?;
        let mut active=self.0.prepare("SELECT seq,at,kind,text,data FROM entries WHERE sid=? AND seq>=? AND kind IN ('user','assistant','summary','tool') ORDER BY seq")?.query_map(params![id,first],entry)?.collect::<rusqlite::Result<Vec<_>>>()?;
        if let Some(n) = active
            .first()
            .filter(|e| e.kind == "summary")
            .and_then(|e| e.data["retain"].as_i64())
            && n > 0
        {
            let mut tail=self.0.prepare("SELECT seq,at,kind,text,data FROM entries WHERE sid=? AND seq<? AND kind IN ('user','assistant','tool') ORDER BY seq DESC LIMIT ?")?.query_map(params![id,first,n],entry)?.collect::<rusqlite::Result<Vec<_>>>()?;
            tail.reverse();
            active.splice(1..1, tail);
        }
        Ok(active)
    }
    pub fn search(&self, q: &str) -> Result<Vec<(String, Entry)>> {
        Ok(self.0.prepare("SELECT seq,at,kind,substr(text,max(1,instr(lower(text),lower(?1))-60),220),'null',sid FROM entries WHERE instr(lower(text),lower(?1))>0 ORDER BY seq DESC LIMIT 100")?.query_map([q],|r|Ok((r.get(5)?,entry(r)?)))?.collect::<rusqlite::Result<_>>()?)
    }
    pub fn append(&self, id: &str, entry: Entry) -> Result<()> {
        self.0.execute(
            "INSERT INTO entries(sid,at,kind,text,data) VALUES(?,?,?,?,?)",
            params![id, entry.at, entry.kind, entry.text, entry.data.to_string()],
        )?;
        Ok(())
    }
    pub fn push(&self, id: &str, kind: &str, text: &str, data: Value) -> Result<()> {
        self.append(
            id,
            Entry {
                kind: kind.into(),
                text: text.into(),
                at: now(),
                data,
                ..Default::default()
            },
        )
    }
    pub fn pending(&self, id: &str) -> Result<Vec<Pending>> {
        Ok(self
            .0
            .prepare("SELECT id,text,mode FROM queue WHERE sid=? ORDER BY mode='steer' DESC,id")?
            .query_map([id], |r| {
                Ok(Pending {
                    id: r.get(0)?,
                    text: r.get(1)?,
                    mode: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }
    pub fn take(&self, id: &str, steer_only: bool) -> Result<Option<Pending>> {
        let tx = self.0.unchecked_transaction()?;
        let mut images = String::new();
        let next=self.0.query_row("DELETE FROM queue WHERE id=(SELECT id FROM queue WHERE sid=? AND (NOT ? OR mode='steer') ORDER BY mode='steer' DESC,id LIMIT 1) RETURNING id,text,mode,images",params![id,steer_only],|r|{images=r.get(3)?;Ok(Pending{id:r.get(0)?,text:r.get(1)?,mode:r.get(2)?})}).optional()?;
        if let Some(item) = &next {
            self.push(
                id,
                match item.mode.as_str() {
                    "shell" => "command",
                    "compact" => "notice",
                    _ => "user",
                },
                &item.text,
                if images == "[]" {
                    Value::Null
                } else {
                    serde_json::json!({"images":serde_json::from_str::<Value>(&images)?})
                },
            )?;
        }
        tx.commit()?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crash_recovery_does_not_replay_a_mutating_turn() -> Result<()> {
        let db = Store::setup(Connection::open_in_memory()?)?;
        let id = db.create(".", "work", "model")?;
        db.state(&id, "running")?;
        db.push(&id, "command", "potential side effect", Value::Null)?;
        db.0.execute(
            "INSERT INTO queue(sid,text,mode) VALUES(?,?,?)",
            params![id, "later", "follow"],
        )?;
        let db = Store::setup(db.0)?;
        let s = db.get(&id)?;
        assert_eq!(s.state, "interrupted");
        assert_eq!(s.queued, 1);
        let db = Store::setup(db.0)?;
        assert_eq!(db.entries(&id, 0)?.len(), 2);
        assert!(db.context(&id)?.is_empty());
        Ok(())
    }
    #[test]
    fn queue_branch_and_search() -> Result<()> {
        let db = Store::setup(Connection::open_in_memory()?)?;
        let id = db.create(".", "test", "local")?;
        for mode in ["follow", "steer"] {
            db.0.execute(
                "INSERT INTO queue(sid,text,mode) VALUES(?,?,?)",
                params![id, mode, mode],
            )?;
        }
        assert_eq!(db.take(&id, true)?.unwrap().text, "steer");
        assert!(db.take(&id, true)?.is_none());
        let s = db.get(&id)?;
        assert_eq!(s.queued, 1);
        db.take(&id, false)?;
        let fork = db.fork(&s, s.last)?;
        assert_eq!(db.entries(&fork, 0)?.len(), 1);
        assert_eq!(db.search("STEER")?.len(), 2);
        assert_eq!(db.entries(&id, s.last)?.len(), 1);
        Ok(())
    }
    #[test]
    fn parameters_are_independent_per_route_and_explicit_off_survives_fork() -> Result<()> {
        let db = Store::setup(Connection::open_in_memory()?)?;
        let id = db.create(".", "example", "OpenAI/example")?;
        let mut c = Capability {
            route: "account-a".into(),
            priority: true,
            levels: vec!["low".into(), "high".into()],
            default_level: "low".into(),
            preferences: ModelPreferences {
                effort: Some("high".into()),
                fast: true,
                ..Default::default()
            },
            ..Default::default()
        };
        db.0.execute("UPDATE sessions SET effort='low' WHERE id=?", [&id])?;
        db.remember_legacy(&db.get(&id)?, &c)?;
        db.0.execute("UPDATE overrides SET fast=0 WHERE sid=?", [&id])?;
        let fork = db.fork(&db.get(&id)?, 0)?;
        for sid in [id, fork] {
            for route in ["account-a", "account-b", "account-a"] {
                c.route = route.into();
                let mut s = db.get(&sid)?;
                db.parameters(&mut s, &c)?;
                assert_eq!(s.custom_parameters, route == "account-a");
                assert_eq!(s.fast, route == "account-b");
                assert_eq!(s.effort, if s.fast { "high" } else { "low" });
            }
        }
        Ok(())
    }
    #[test]
    fn retained_tail_survives_fork_and_migration() -> Result<()> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("CREATE TABLE sessions(id TEXT PRIMARY KEY,path TEXT,title TEXT,model TEXT,state TEXT DEFAULT 'idle',updated INTEGER,archived INTEGER DEFAULT 0,pinned INTEGER DEFAULT 0,tokens INTEGER DEFAULT 0,parent TEXT);INSERT INTO sessions(id,path,title,model,updated) VALUES('legacy','.','kept','local',1);")?;
        let db = Store::setup(conn)?;
        assert_eq!(db.get("legacy")?.title, "kept");
        for t in ["old", "recent"] {
            db.push("legacy", "user", t, Value::Null)?;
        }
        db.push(
            "legacy",
            "summary",
            "summary",
            serde_json::json!({"retain":1}),
        )?;
        let fork = db.fork(&db.get("legacy")?, 0)?;
        for id in ["legacy", &fork] {
            let ctx = db.context(id)?;
            assert_eq!(ctx.len(), 2);
            assert_eq!(ctx[1].text, "recent");
            assert_eq!(db.entries(id, 0)?.len(), 3);
        }
        Ok(())
    }
}
