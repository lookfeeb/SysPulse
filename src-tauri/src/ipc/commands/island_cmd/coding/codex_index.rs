//! Model-only hooks also occur for temporary background work. When joining an
//! unfamiliar Codex thread mid-turn, consult only the local thread index.
//! Do not read a transcript, enumerate conversations or poll the database.
use super::*;
use rusqlite::{Connection, OpenFlags, OptionalExtension};

pub(super) fn accept(event: &Event) -> bool {
    if event.tool != Tool::Codex || uuid::Uuid::parse_str(&event.session).is_err() {
        return true;
    }
    let Some(home) = dirs::home_dir() else {
        return true;
    };
    let [base, ..] = client_dirs(&home);
    // Tests supply their own isolated database directly to lookup().
    if cfg!(test) || !base.is_absolute() {
        return true;
    }
    lookup(&base.join("state_5.sqlite"), event).unwrap_or(true)
}

fn lookup(path: &Path, event: &Event) -> rusqlite::Result<bool> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(Duration::ZERO)?;
    let user = db
        .query_row(
            "SELECT archived=0 AND COALESCE(thread_source, 'user')='user'
         AND attached_thread_parent_id IS NULL AND agent_path IS NULL
         FROM threads WHERE id=?1",
            [&event.session],
            |row| row.get::<_, bool>(0),
        )
        .optional()?;
    // The first user event can precede insertion. A tool or permission
    // event also provides independent evidence of an in-progress task.
    Ok(user.unwrap_or(matches!(
        event.action,
        Action::Begin
            | Action::Tool
            | Action::ToolEnd
            | Action::Wait
            | Action::Compact
            | Action::Compacted
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_user_threads_admit_unprompted_codex_model_events() {
        let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let mut event = parse(
            0,
            br#"{"session_id":"root","hook_event_name":"PreModelRequest"}"#,
        )
        .unwrap();
        assert!(lookup(&path, &event).is_err());
        assert!(!path.exists());
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE threads(id TEXT PRIMARY KEY, archived INTEGER, thread_source TEXT,
                   attached_thread_parent_id TEXT, agent_path TEXT);
            INSERT INTO threads VALUES ('root',0,'user',NULL,NULL),
                ('second',0,'user',NULL,NULL), ('archived',1,'user',NULL,NULL),
                ('child',0,'user','root',NULL), ('agent',0,'user',NULL,'agent'),
                ('internal',0,'internal',NULL,NULL);",
        )
        .unwrap();
        for id in [
            "root",
            "second",
            "archived",
            "child",
            "agent",
            "internal",
            "transient",
        ] {
            event.session = id.into();
            assert_eq!(
                lookup(&path, &event).unwrap(),
                matches!(id, "root" | "second"),
                "{id}"
            );
        }
        event.action = Action::Begin;
        assert!(lookup(&path, &event).unwrap());
        db.execute_batch("DROP TABLE threads").unwrap();
        assert!(lookup(&path, &event).is_err());
        drop(db);
        std::fs::remove_file(path).unwrap();
    }
}
