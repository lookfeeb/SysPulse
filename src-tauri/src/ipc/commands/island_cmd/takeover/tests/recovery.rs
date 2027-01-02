use super::*;
use std::{env, fs, process::Command, time::Instant};
use uuid::Uuid;

const DRIVER: &str = "ipc::commands::island_cmd::takeover::tests::recovery::process_driver";
const SANDBOX: &str = "SYSORA_TEST_RECOVERY_ID";
const PARENT: &str = "SYSORA_TEST_RECOVERY_PARENT";
const TOKEN: &str = "SYSORA_TEST_RECOVERY_TOKEN";

fn driver(command: &mut Command, store: &Store) {
    command
        .args(["--ignored", "--exact", DRIVER, "--nocapture"])
        .env(SANDBOX, store.home.file_name().unwrap());
}

pub(in super::super) fn configure_helper(command: &mut Command, store: &Store, token: Uuid) {
    driver(command, store);
    command
        .env(PARENT, std::process::id().to_string())
        .env(TOKEN, token.to_string());
}

fn settings() -> OverlayConfig {
    OverlayConfig {
        windows_notifications: true,
        manage_banners: true,
        ..config()
    }
}

fn runtime(home: &Path) -> Runtime {
    Runtime::new(Store {
        file: home.join("restore.json"),
        exe: env::current_exe().unwrap(),
        home: home.to_owned(),
    })
}

#[test]
#[ignore = "isolated subprocess entry point"]
fn process_driver() {
    let id = env::var(SANDBOX).unwrap();
    Uuid::parse_str(id.strip_prefix("Sysora-Island-Test-").unwrap()).unwrap();
    let home = env::temp_dir().join(&id);
    let root = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(format!(r"Software\{id}"))
        .unwrap();
    let mut app = runtime(&home);
    if let Ok(pid) = env::var(PARENT) {
        let token = env::var(TOKEN).unwrap().parse().unwrap();
        guardian::watch(pid.parse().unwrap(), token, &app.store, &root).unwrap();
        fs::write(home.join("finished"), []).unwrap();
    } else {
        let status = app.run(&root, &settings(), true);
        // This isolated test executable has no bundled event helper.
        assert!(
            status
                .warnings
                .iter()
                .all(|s| s.contains("SysoraEvent.exe")),
            "{:?}",
            status.warnings
        );
        assert!(app.protection.ready());
        fs::write(home.join("armed"), []).unwrap();
        std::thread::sleep(Duration::from_secs(20));
        app.stop(&root);
    }
}

fn wait_for(file: &Path) {
    let start = Instant::now();
    while !file.exists() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "timeout waiting for {file:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn forced_exit_restores_then_restart_reclaims_and_clean_exit_disarms() {
    let s = Sandbox::new();
    let tray = s.icon(1, "demo.exe", Some(1));
    let banner = s.root.create_subkey(format!(r"{BANNERS}\app")).unwrap().0;
    let home = &s.store.home;
    let mut cmd = Command::new(env::current_exe().unwrap());
    driver(&mut cmd, &s.store);
    let mut parent = cmd.env_remove(PARENT).spawn().unwrap();
    wait_for(&home.join("armed"));
    assert_eq!(read(&tray, PROMOTED).unwrap(), Some(0));
    assert_eq!(read(&banner, BANNER).unwrap(), Some(0));
    parent.kill().unwrap();
    parent.wait().unwrap();
    wait_for(&home.join("finished"));
    assert_eq!(read(&tray, PROMOTED).unwrap(), Some(1));
    assert_eq!(read(&banner, BANNER).unwrap(), None);
    fs::remove_file(home.join("finished")).unwrap();

    let mut app = runtime(home);
    assert_eq!(app.run(&s.root, &settings(), true).folded, ["demo.exe"]);
    assert_eq!(read(&tray, PROMOTED).unwrap(), Some(0));
    assert_eq!(read(&banner, BANNER).unwrap(), Some(0));
    app.stop(&s.root);
    app.stop(&s.root);
    assert!(!app.protection.ready());
    assert!(home.join("finished").exists());
    assert_eq!(read(&tray, PROMOTED).unwrap(), Some(1));
    assert_eq!(read(&banner, BANNER).unwrap(), None);
}

#[test]
fn old_helper_cannot_restore_a_new_session_and_dead_helper_is_replaced() {
    let s = Sandbox::new();
    let tray = s.icon(1, "demo.exe", Some(1));
    let mut app = runtime(&s.store.home);
    let stale = Uuid::new_v4();
    fs::write(app.store.file.with_extension("lock"), stale.as_bytes()).unwrap();
    assert_eq!(app.run(&s.root, &config(), true).folded, ["demo.exe"]);
    assert!(guardian::recover(stale, &app.store, &s.root).is_err());
    app.protection.terminate_for_test();
    assert!(!app.protection.ready());
    app.run(&s.root, &config(), true);
    assert!(app.protection.ready());
    app.protection.terminate_for_test();
    drop(app);
    guardian::recover(stale, &s.store, &s.root).unwrap();
    assert_eq!(read(&tray, PROMOTED).unwrap(), Some(0));
    // Power loss: neither process ran cleanup. Next launch has takeover off.
    let mut next = runtime(&s.store.home);
    next.run(&s.root, &OverlayConfig::default(), false);
    assert!(!next.protection.ready());
    assert_eq!(read(&tray, PROMOTED).unwrap(), Some(1));
}

#[test]
fn unavailable_guardian_rolls_back_instead_of_leaving_icons_hidden() {
    let s = Sandbox::new();
    let tray = s.icon(1, "demo.exe", Some(1));
    s.sync(&config(), true);
    let mut app = runtime(&s.store.home);
    app.store.exe = s.store.home.join("missing.exe");
    let status = app.run(&s.root, &config(), true);
    assert!(!status.warnings.is_empty());
    assert!(!app.protection.ready());
    assert_eq!(read(&tray, PROMOTED).unwrap(), Some(1));
}

#[test]
fn desktop_registers_five_clients_and_resumes_without_rewriting_trust() {
    let s = Sandbox::new();
    let home = &s.store.home;
    let gemini = home.join(".gemini");
    fs::create_dir(&gemini).unwrap();
    let path = gemini.join("settings.json");
    fs::write(&path, r#"{"userSetting":true}"#).unwrap();
    fs::write(home.join("SysoraEvent.exe"), []).unwrap();
    let mut cfg = OverlayConfig {
        desktop: true,
        ..Default::default()
    };
    let codex = home.join(".codex");
    fs::create_dir(&codex).unwrap();
    fs::create_dir(home.join(".claude")).unwrap();
    fs::create_dir(gemini.join("antigravity-cli")).unwrap();
    let clients = [
        "Codex",
        "Claude Code",
        "Gemini CLI",
        "Antigravity",
        "VS Code Copilot",
    ];
    let make = || {
        Runtime::new(Store {
            file: s.store.file.clone(),
            home: home.clone(),
            exe: s.store.exe.clone(),
        })
    };
    let mut app = make();
    let status = app.run(&s.root, &cfg, true);
    assert!(status.warnings.is_empty(), "{:?}", status.warnings);
    assert_eq!(status.hooks, clients);
    let toml = codex.join("config.toml");
    let approved = fs::read_to_string(&toml).unwrap();
    assert_eq!(
        approved.matches("trusted_hash").count(),
        hooks::EVENTS[0].len()
    );
    let approved_at = fs::metadata(&toml).unwrap().modified().unwrap();
    assert_eq!(app.run(&s.root, &cfg, true).hooks, clients);
    let before = fs::read_to_string(&path).unwrap();
    let stamp = fs::metadata(&path).unwrap().modified().unwrap();
    app.stop(&s.root);
    drop(app);
    assert!(before.contains("SysoraEvent.exe"));
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    let mut next = make();
    assert_eq!(next.run(&s.root, &cfg, true).hooks, clients);
    assert_eq!(
        fs::metadata(&toml).unwrap().modified().unwrap(),
        approved_at
    );
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), stamp);
    let disabled = "[features]\nhooks = false\n";
    fs::write(&toml, disabled).unwrap();
    assert_eq!(next.run(&s.root, &cfg, true).hooks, clients);
    assert_eq!(fs::read_to_string(&toml).unwrap(), disabled);
    cfg.desktop = false;
    assert!(next.run(&s.root, &cfg, true).hooks.is_empty());
    assert!(!codex.join("hooks.json").exists());
    assert!(!home.join(".copilot/hooks/sysora-island.json").exists());
    assert_eq!(fs::read_to_string(&toml).unwrap(), disabled);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&fs::read(path).unwrap()).unwrap(),
        serde_json::json!({"userSetting":true})
    );
}
