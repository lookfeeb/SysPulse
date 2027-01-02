//! One short-lived checkpoint per root task. No transcript, raw IDs, paths,
//! command arguments or responses. The callback only opens an existing cache
//! when the pipe is down. No background reader or polling.
use super::*;
use rusqlite::{params, Connection, OpenFlags, Result};
use sha2::{Digest, Sha256};

pub(super) fn key(session: &str) -> String {
    format!("{:x}", Sha256::digest(session.as_bytes()))
}
fn file() -> PathBuf {
    crate::paths::data_local_dir().join("island-activity-v1.db")
}
pub(super) fn mask(cfg: &crate::config::OverlayConfig) -> u8 {
    if cfg.desktop {
        (1 << super::super::hooks::EVENTS.len()) - 1
    } else {
        0
    }
}
pub(super) struct Cache {
    db: Connection,
    enabled: u8,
}
impl Cache {
    pub(super) fn open(enabled: u8) -> Result<Self> {
        Self::at(&file(), enabled)
    }
    pub(super) fn at(path: &Path, enabled: u8) -> Result<Self> {
        let db = Connection::open(path)?;
        db.busy_timeout(Duration::from_millis(100))?;
        db.execute_batch("PRAGMA synchronous=NORMAL;
            CREATE TABLE IF NOT EXISTS preferences(id INTEGER PRIMARY KEY, mask INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS activity(client INTEGER, tag TEXT, stamp INTEGER, phase INTEGER, PRIMARY KEY(client,tag));")?;
        let mut cache = Self {
            db,
            enabled: u8::MAX,
        };
        cache.configure(enabled)?;
        Ok(cache)
    }
    pub(super) fn configure(&mut self, enabled: u8) -> Result<()> {
        if self.enabled == enabled {
            return Ok(());
        }
        let tx = self.db.transaction()?;
        tx.execute("INSERT OR REPLACE INTO preferences VALUES(1,?1)", [enabled])?;
        tx.execute(
            "DELETE FROM activity WHERE (?1 & (1 << client))=0 OR stamp < ?2 OR stamp > ?3",
            params![
                enabled,
                chrono::Utc::now().timestamp_millis() - 900_000,
                chrono::Utc::now().timestamp_millis()
            ],
        )?;
        tx.commit()?;
        self.enabled = enabled;
        Ok(())
    }
    pub(super) fn save(&mut self, event: &Event) -> Result<()> {
        write(&mut self.db, event)
    }
    pub(super) fn checkpoints(&self, now: i64) -> Result<Vec<Event>> {
        let mut query=self.db.prepare("SELECT client,tag,stamp,phase FROM activity
            WHERE stamp > ?1 AND stamp <= ?2 AND (?3 & (1 << client)) != 0 ORDER BY stamp DESC LIMIT 64")?;
        let rows = query.query_map(params![now - 900_000, now, self.enabled], |row| {
            let i: usize = row.get(0)?;
            let tool = *[
                Tool::Codex,
                Tool::Claude,
                Tool::Gemini,
                Tool::Antigravity,
                Tool::Copilot,
            ]
            .get(i)
            .ok_or(rusqlite::Error::InvalidQuery)?;
            let session: String = row.get(1)?;
            if session.len() != 64 || !session.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(rusqlite::Error::InvalidQuery);
            }
            Ok(Event {
                tool,
                session,
                action: match row.get::<_, i64>(3)? {
                    0 => Action::End,
                    1 => Action::Begin,
                    2 => Action::Wait,
                    _ => return Err(rusqlite::Error::InvalidQuery),
                },
                at: row.get(2)?,
                turn: String::new(),
                child: false,
                cwd: None,
                usage: None,
                command: None,
                call: None,
                success: None,
                issue: None,
                reply: None,
            })
        })?;
        rows.collect()
    }
}

fn write(db: &mut Connection, e: &Event) -> Result<()> {
    if e.child || e.action == Action::Session {
        return Ok(());
    }
    let phase = match e.action {
        Action::End | Action::Cancel | Action::Stop | Action::Failed => 0,
        Action::Wait => 2,
        _ => 1,
    };
    let tx = db.transaction()?;
    // A final state is a tombstone against a late offline callback.
    let changed = tx.execute(
        "INSERT INTO activity(client,tag,stamp,phase)
        SELECT ?1,?2,?3,?4 FROM preferences WHERE id=1 AND (mask & (1 << ?1)) != 0
        ON CONFLICT(client,tag) DO UPDATE SET stamp=excluded.stamp,phase=excluded.phase
        WHERE excluded.stamp>=stamp AND (excluded.phase!=phase OR excluded.stamp-stamp>=15000)",
        params![e.tool as u8, key(&e.session), e.at, phase],
    )?;
    if changed > 0 {
        tx.execute(
            "DELETE FROM activity WHERE stamp < ?1 OR rowid IN
            (SELECT rowid FROM activity ORDER BY stamp DESC LIMIT -1 OFFSET 64)",
            [e.at - 900_000],
        )?;
    }
    tx.commit()
}

pub(in crate::ipc::commands::island_cmd) fn offline(e: &Event) {
    if e.child || e.action == Action::Session {
        return;
    }
    if let Ok(mut db) = Connection::open_with_flags(file(), OpenFlags::SQLITE_OPEN_READ_WRITE) {
        let _ = db.busy_timeout(Duration::from_millis(100));
        let _ = write(&mut db, e);
    }
}
pub(in crate::ipc::commands::island_cmd) fn disable() {
    if file().is_file() {
        let _ = Cache::open(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_merge_is_bounded_private_and_respects_opt_out() {
        let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let now = chrono::Utc::now().timestamp_millis();
        let mut e=parse(0,br#"{"session_id":"private-id","hook_event_name":"UserPromptSubmit","prompt":"secret"}"#).unwrap();
        e.at = now - 500;
        let mut first = Cache::at(&path, 1).unwrap();
        first.save(&e).unwrap();
        drop(first);
        let mut writer = Connection::open(&path).unwrap();
        let mut wait = e.clone();
        wait.action = Action::Wait;
        wait.at += 100;
        write(&mut writer, &wait).unwrap();
        write(&mut writer, &e).unwrap();
        let mut next = Cache::at(&path, 1).unwrap();
        let active = next.checkpoints(now).unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].action, Action::Wait);
        assert_eq!(active[0].session, key(&e.session));
        assert!(!String::from_utf8_lossy(&std::fs::read(&path).unwrap()).contains("private-id"));
        assert!(next.checkpoints(now + 900_000).unwrap().is_empty());
        wait.action = Action::Stop;
        wait.reply = Reply::excerpt("memory-only-reply");
        wait.at += 100;
        write(&mut writer, &wait).unwrap();
        write(&mut writer, &e).unwrap();
        let restored = next.checkpoints(now).unwrap();
        assert_eq!(restored[0].action, Action::End);
        assert!(restored[0].reply.is_none());
        assert!(
            !String::from_utf8_lossy(&std::fs::read(&path).unwrap()).contains("memory-only-reply")
        );
        for i in 0..100 {
            e.session = i.to_string();
            next.save(&e).unwrap();
        }
        assert_eq!(next.checkpoints(now).unwrap().len(), 64);
        assert_eq!(
            writer
                .query_row("SELECT COUNT(*) FROM activity", [], |r| r
                    .get::<_, usize>(0))
                .unwrap(),
            64
        );
        next.configure(0).unwrap();
        write(&mut writer, &e).unwrap();
        next.configure(1).unwrap();
        assert!(next.checkpoints(now).unwrap().is_empty());
        drop((writer, next));
        std::fs::remove_file(path).unwrap();
    }
}
