use super::*;
use std::path::PathBuf;

struct Sandbox(PathBuf);
impl Sandbox {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("sysora-{}", uuid::Uuid::new_v4()));
        for dir in [
            "roaming/SysPulse",
            "local/SysPulse/ai-tools",
            "local/SysPulse/logs",
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        Self(root)
    }
    fn run(&self) -> Result<()> {
        migrate(&self.0.join("roaming"), &self.0.join("local"))
    }
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn imports_wal_databases_and_preferences_only_once() -> Result<()> {
    let sandbox = Sandbox::new();
    let root = &sandbox.0;
    let dbs = [
        ("roaming/SysPulse/traffic.db", "roaming/Sysora/sysora.db"),
        (
            "local/SysPulse/ai-tools/ai-tools.db",
            "local/Sysora/ai-tools/sysora-ai.db",
        ),
    ];
    let mut writers = Vec::new();
    for (old, _) in dbs {
        let c = Connection::open(root.join(old))?;
        c.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
            CREATE TABLE history(id INTEGER); INSERT INTO history VALUES(19);",
        )?;
        assert!(root.join(format!("{old}-wal")).exists());
        writers.push(c);
    }
    let files = [
        "roaming/SysPulse/config.toml",
        "local/SysPulse/ai-tools/mcp-oauth.json",
        "local/SysPulse/logs/app.log.2026-01-01",
        "local/SysPulse/island-restore.json",
        "local/SysPulse/cleanup-hotspots-v1.json",
    ];
    for path in files {
        fs::write(root.join(path), b"saved")?;
    }
    fs::write(root.join("local/SysPulse/SysPulse.exe"), b"skip")?;
    sandbox.run()?;
    for file in files {
        let new = root.join(file.replace("SysPulse", "Sysora"));
        assert_eq!(fs::read(&new)?, b"saved");
        fs::remove_file(new)?;
    }
    sandbox.run()?;
    for file in files {
        assert!(!root.join(file.replace("SysPulse", "Sysora")).exists());
        assert_eq!(fs::read(root.join(file))?, b"saved");
    }
    assert!(!root.join("local/Sysora/SysPulse.exe").exists());
    for (old, new) in dbs {
        for name in [old, new] {
            let c = Connection::open(root.join(name))?;
            assert_eq!(
                c.query_row("SELECT id FROM history", [], |r| r.get::<_, i64>(0))?,
                19
            );
        }
    }
    Ok(())
}

#[test]
fn retries_broken_database_without_overwriting_new_files() -> Result<()> {
    let sandbox = Sandbox::new();
    let root = &sandbox.0;
    let old = root.join("roaming/SysPulse/traffic.db");
    let new = root.join("roaming/Sysora/sysora.db");
    fs::write(&old, b"broken database")?;
    fs::write(root.join("roaming/SysPulse/config.toml"), b"first")?;
    assert!(sandbox.run().is_err());
    assert!(!new.exists());
    assert!(!new.with_file_name(DONE).exists());
    let config = root.join("roaming/Sysora/config.toml");
    fs::write(&config, b"newer")?;
    fs::remove_file(&old)?;
    Connection::open(&old)?.execute_batch("CREATE TABLE history(id INTEGER);")?;
    sandbox.run()?;
    assert!(new.exists());
    assert_eq!(fs::read(config)?, b"newer");
    assert!(publish(&new, |tmp| Ok(fs::write(tmp, b"race")?)).is_err());
    Connection::open(new)?.execute_batch("SELECT * FROM history")?;
    Ok(())
}

#[test]
fn webview_stores_are_atomic_and_skip_existing_leveldb() -> Result<()> {
    let sandbox = Sandbox::new();
    let old = sandbox
        .0
        .join("local")
        .join(OLD_ID)
        .join("EBWebView/Default");
    let new = sandbox
        .0
        .join("local")
        .join(NEW_ID)
        .join("EBWebView/Default");
    for path in [
        old.join("IndexedDB/site"),
        old.join("Local Storage"),
        new.join("Local Storage"),
    ] {
        fs::create_dir_all(path)?;
    }
    fs::write(old.join("Cookies"), b"skip")?;
    fs::write(old.join("Local Storage/old"), b"old")?;
    fs::write(new.join("Local Storage/new"), b"new")?;
    let locked = old.join("IndexedDB/site/LOCK");
    fs::write(&locked, b"lock")?;
    let guard = File::options().read(true).share_mode(0).open(locked)?;
    assert!(sandbox.run().is_err());
    assert!(!new.join("IndexedDB").exists());
    drop(guard);
    sandbox.run()?;
    assert!(new.join("IndexedDB/site/LOCK").exists());
    assert!(new.join("Local Storage/new").exists());
    assert!(!new.join("Local Storage/old").exists());
    assert!(!new.join("Cookies").exists());
    Ok(())
}
