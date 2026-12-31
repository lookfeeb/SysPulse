use crate::config::normalize::normalize;
use crate::config::schema::AppConfig;
use crate::error::{AppError, Result};
use parking_lot::RwLock;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::broadcast;

pub struct ConfigManager {
    path: PathBuf,
    inner: RwLock<AppConfig>,
    pending_backup: AtomicBool,
    notify: broadcast::Sender<AppConfig>,
}

impl ConfigManager {
    pub fn load(path: PathBuf) -> Result<Arc<Self>> {
        let mut cfg = match std::fs::read_to_string(&path) {
            Ok(text) => match toml::from_str::<AppConfig>(&text) {
                Ok(c) => c,
                Err(e) => {
                    tracing::warn!(?e, "config file unreadable, backing up and using defaults");
                    let backup = path.with_extension(format!(
                        "toml.corrupt-{}",
                        chrono::Local::now().format("%Y%m%d-%H%M%S")
                    ));
                    let _ = std::fs::rename(&path, &backup);
                    AppConfig::default()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                tracing::info!("config file not found, using defaults");
                AppConfig::default()
            }
            Err(e) => return Err(AppError::Io(e)),
        };

        // Hard-link the original before atomic replacement. Never overwrite another backup.
        // Unsupported filesystems fall back to a flushed copy with exclusive creation.
        let legacy = matches!(cfg.overlay.scene.as_str(), "office" | "game" | "coding")
            || cfg
                .overlay
                .tray_pins
                .iter()
                .any(|id| id.eq_ignore_ascii_case("syspulse.exe"));
        let dirty = normalize(&mut cfg);
        let (tx, _rx) = broadcast::channel(16);
        let mgr = Arc::new(Self {
            path: path.clone(),
            inner: RwLock::new(cfg.clone()),
            pending_backup: AtomicBool::new(legacy),
            notify: tx,
        });

        // Persist normalized config (or initial defaults) on disk.
        if dirty || !path.exists() {
            if let Err(error) = mgr.persist(&cfg) {
                if !legacy {
                    return Err(error);
                }
                // Keep the original on disk. Later mutations retry under the write lock.
                tracing::warn!(
                    ?error,
                    "overlay migration deferred, using in-memory settings"
                );
            }
        }

        Ok(mgr)
    }

    pub fn snapshot(&self) -> AppConfig {
        self.inner.read().clone()
    }

    #[cfg(windows)]
    pub(crate) fn desktop_overlay(&self) -> bool {
        self.inner.read().overlay.desktop
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AppConfig> {
        self.notify.subscribe()
    }

    /// Replace entire config with a patch object that came from frontend.
    /// The patch is a serde_json::Value; missing fields keep current values.
    pub fn apply_patch(&self, patch: serde_json::Value) -> Result<AppConfig> {
        let mut current = self.inner.write();
        let mut current_value = serde_json::to_value(&*current)
            .map_err(|e| AppError::Config(format!("serialize current: {e}")))?;
        merge_json(&mut current_value, patch);
        let mut new_cfg: AppConfig = serde_json::from_value(current_value)
            .map_err(|e| AppError::Config(format!("apply patch: {e}")))?;
        normalize(&mut new_cfg);
        self.persist(&new_cfg)?;
        *current = new_cfg.clone();
        let _ = self.notify.send(new_cfg.clone());
        Ok(new_cfg)
    }

    /// Drag and drop edits just one pin under the config lock. Never overwrite a
    /// simultaneous anchor change or another drop with a stale WebView snapshot.
    #[cfg(windows)]
    pub(crate) fn change_tray_pin(&self, id: &str, add: bool) -> Result<bool> {
        let mut current = self.inner.write();
        let id = if crate::is_self_exe(id) {
            "sysora.exe"
        } else {
            id
        };
        if !current.overlay.desktop
            || !id.ends_with(".exe")
            || id.len() > 256
            || id.contains(['/', '\\'])
        {
            return Ok(false);
        }
        let mut cfg = current.clone();
        let pins = &mut cfg.overlay.tray_pins;
        if add {
            if pins.iter().any(|p| p == id) {
                if cfg.overlay.fold_tray || cfg.overlay.keep_tray_icons.iter().any(|p| p == id) {
                    return Ok(false);
                }
            } else {
                if pins.len() >= 12 {
                    return Err(AppError::Invalid("最多固定 12 个应用".into()));
                }
                pins.push(id.into());
            }
            cfg.overlay.fold_tray = true;
        } else {
            pins.retain(|p| p != id);
            cfg.overlay.keep_tray_icons.retain(|p| p != id);
            if pins.len() == current.overlay.tray_pins.len() {
                return Ok(false);
            }
        }
        self.persist(&cfg)?;
        *current = cfg.clone();
        let _ = self.notify.send(cfg);
        Ok(true)
    }

    /// Move a pin onto another slot without replacing concurrently changed settings.
    #[cfg(windows)]
    pub(crate) fn move_tray_pin(&self, id: &str, target: &str) -> Result<bool> {
        let mut current = self.inner.write();
        let pins = &current.overlay.tray_pins;
        if !current.overlay.desktop || id == target {
            return Ok(false);
        }
        let Some(from) = pins.iter().position(|p| p == id) else {
            return Ok(false);
        };
        let Some(to) = pins.iter().position(|p| p == target) else {
            return Ok(false);
        };
        let mut cfg = current.clone();
        let pin = cfg.overlay.tray_pins.remove(from);
        cfg.overlay.tray_pins.insert(to, pin);
        self.persist(&cfg)?;
        *current = cfg.clone();
        let _ = self.notify.send(cfg);
        Ok(true)
    }

    pub fn reset(&self) -> Result<AppConfig> {
        let mut current = self.inner.write();
        let new = AppConfig::default();
        self.persist(&new)?;
        *current = new.clone();
        let _ = self.notify.send(new.clone());
        Ok(new)
    }

    fn persist(&self, cfg: &AppConfig) -> Result<()> {
        let parent = self
            .path
            .parent()
            .ok_or_else(|| AppError::Config("config path has no parent".into()))?;
        std::fs::create_dir_all(parent)?;
        if self.pending_backup.load(Ordering::Acquire) {
            backup_before_rename(&self.path)?;
            self.pending_backup.store(false, Ordering::Release);
        }
        write_atomic(&self.path, cfg)
    }
}

fn backup_before_rename(path: &Path) -> Result<()> {
    let backup = path.with_extension("toml.pre-sysora");
    let bytes = std::fs::read(path)?;
    if backup.exists() {
        if std::fs::read(&backup)? == bytes {
            return Ok(());
        }
        // A rollback may have written a newer legacy config. Preserve both snapshots.
        return snapshot_copy(
            &path.with_extension(format!("toml.pre-sysora-{}", uuid::Uuid::new_v4())),
            &bytes,
        );
    }
    if std::fs::hard_link(path, &backup).is_err() {
        snapshot_copy(&backup, &bytes)?;
    }
    Ok(())
}
fn snapshot_copy(backup: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(backup)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

fn write_atomic(path: &Path, cfg: &AppConfig) -> Result<()> {
    let text = toml::to_string_pretty(cfg)?;
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text)?;
    // Same-volume replacement keeps the previous file intact on failure.
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn merge_json(dst: &mut serde_json::Value, patch: serde_json::Value) {
    use serde_json::Value;
    match (dst, patch) {
        (Value::Object(d), Value::Object(p)) => {
            for (k, v) in p {
                merge_json(d.entry(k).or_insert(Value::Null), v);
            }
        }
        (slot, patch_value) => {
            *slot = patch_value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::schema::CURRENT_SCHEMA_VERSION;
    use tokio::sync::broadcast;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "traffic-monitor-test-{}-{name}",
            std::process::id()
        ))
    }

    #[test]
    fn blocked_legacy_backup_keeps_original_until_retry() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let backup = dir.join("config.toml.pre-sysora");
        std::fs::create_dir_all(&backup).unwrap();
        let path = dir.join("config.toml");
        let old = "[overlay]\ntrayPins=['syspulse.exe']\n";
        std::fs::write(&path, old).unwrap();
        let mgr = ConfigManager::load(path.clone()).unwrap();
        assert_eq!(mgr.snapshot().overlay.tray_pins, ["sysora.exe"]);
        assert!(mgr.apply_patch(serde_json::json!({})).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
        std::fs::remove_dir(&backup).unwrap();
        mgr.apply_patch(serde_json::json!({})).unwrap();
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), old);
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("sysora.exe"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn legacy_pins_and_traffic_survive_repeated_upgrade() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let old="[overlay]\ndesktop=true\nislandStyle='adaptive'\ntrayPins=['a.exe','SysPulse.EXE','sysora.exe','b.exe']\nkeepTrayIcons=['a.exe','syspulse.exe']\nwindowsNotifications=true\n[overlay.anchor]\nedge='left'\nmonitorX=-960\nmonitorY=540\noffset=4260\n";
        std::fs::write(&path, old).unwrap();
        let db = dir.join("traffic.db");
        {
            let conn = rusqlite::Connection::open(&db).unwrap();
            crate::storage::migrations::v0_to_v1::run(&conn).unwrap();
            conn.execute(
                "INSERT INTO traffic_daily VALUES('2026-01-01',1,778,11)",
                [],
            )
            .unwrap();
        }
        for _ in 0..2 {
            let overlay = ConfigManager::load(path.clone())
                .unwrap()
                .snapshot()
                .overlay;
            assert_eq!(overlay.tray_pins, ["a.exe", "sysora.exe", "b.exe"]);
            assert_eq!(overlay.keep_tray_icons, ["a.exe"]);
            assert_eq!(overlay.anchor.unwrap().offset, 4260);
            assert!(overlay.windows_notifications && overlay.island_style == "adaptive");
            assert_eq!(
                std::fs::read_to_string(path.with_extension("toml.pre-sysora")).unwrap(),
                old
            );
            let store = crate::storage::TrafficStore::open(&db).unwrap();
            let sum: i64 = store
                .pool()
                .get()
                .unwrap()
                .query_row(
                    "SELECT sum(bytes_recv+bytes_sent) FROM traffic_daily",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(sum, 789);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn loads_v2_config_and_upgrades_to_v3() {
        let path = temp_path("v2.toml");
        let _ = std::fs::remove_file(&path);
        std::fs::write(
            &path,
            r##"
schemaVersion = 2

[general]
sampleIntervalMs = 1000

[overlay]
visible = true
direction = "row"
align = "left"
padding = 9
items = ["net-down", "cpu"]
fontFamily = "Microsoft YaHei UI"
fontSize = 15
fontWeight = 600
textColor = "#eeeeee"
downColor = "#112233"
upColor = "#445566"
strokeColor = "#000000"
strokeWidth = 1
bgColor = "#101010"
bgOpacity = 0.7
borderRadius = 8
clickThrough = false
doubleClickShowConfig = true

[network]
monitorMode = "all"
monitorInterfaces = []
includeLoopback = false
includeVirtual = false
thresholdEnabled = true
thresholdMonthlyGb = 50
thresholdIface = "all"

[history]
retainDays = 400
enableDiskMonitor = true
enableGpuMonitor = true

[internal]
lastSessionStartedAt = 1
lastThresholdAlertMonth = "2026-05"
"##,
        )
        .unwrap();

        let mgr = ConfigManager::load(path.clone()).unwrap();
        let cfg = mgr.snapshot();

        assert_eq!(cfg.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(
            cfg.overlay.items,
            vec![
                crate::config::schema::OverlayItem::NetDown,
                crate::config::schema::OverlayItem::NetUp,
                crate::config::schema::OverlayItem::Cpu,
            ]
        );

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn island_survives_a_reload_and_general_patches() {
        let path = temp_path("island.toml");
        std::fs::write(&path, "[overlay]\nitems=['cpu']\n").unwrap();
        let manager = ConfigManager::load(path.clone()).unwrap();
        assert!(!manager.snapshot().overlay.desktop);
        let overlay = manager
            .apply_patch(serde_json::json!({
                "overlay": {
                    "desktop": true,
                    "foldTray": false, "manageBanners":true, "codingHooks":true,
                    "trayPins": ["sysora.exe","example.exe"],
                    "codingNotifications":true, "windowsNotifications":true,
                    "anchor": {"edge": "right", "monitorX": -960, "monitorY": 540, "offset": 6000}
                }
            }))
            .unwrap()
            .overlay;
        manager
            .apply_patch(serde_json::json!({"general":{"sampleIntervalMs":2500}}))
            .unwrap();
        manager
            .apply_patch(serde_json::json!({"general":{"adaptiveInterval":true}}))
            .unwrap();
        let saved = ConfigManager::load(path.clone()).unwrap().snapshot();
        assert_eq!(saved.overlay, overlay);
        assert_eq!(saved.general.sample_interval_ms, 2500);
        assert!(saved.general.adaptive_interval);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    #[cfg(windows)]
    fn keep_tray_icon_is_scoped_to_a_pin_and_survives_restart() {
        let path = temp_path("keep-tray.toml");
        std::fs::write(
            &path,
            "[overlay]\ndesktop=true\ntrayPins=['a.exe','b.exe','sysora.exe']\n",
        )
        .unwrap();
        let mgr = ConfigManager::load(path.clone()).unwrap();
        assert!(mgr.snapshot().overlay.keep_tray_icons.is_empty());
        mgr.apply_patch(serde_json::json!({"overlay":{
            "keepTrayIcons":["a.exe","a.exe","gone.exe","sysora.exe"],"foldTray":false
        }}))
        .unwrap();
        mgr.move_tray_pin("a.exe", "b.exe").unwrap();
        let mgr = ConfigManager::load(path.clone()).unwrap();
        assert_eq!(mgr.snapshot().overlay.keep_tray_icons, ["a.exe"]);
        assert!(!mgr.change_tray_pin("a.exe", true).unwrap());
        assert!(!mgr.snapshot().overlay.fold_tray);
        assert!(mgr.change_tray_pin("c.exe", true).unwrap());
        assert!(mgr.snapshot().overlay.fold_tray);
        assert_eq!(mgr.snapshot().overlay.keep_tray_icons, ["a.exe"]);
        assert!(mgr.change_tray_pin("a.exe", false).unwrap());
        assert!(mgr.change_tray_pin("a.exe", true).unwrap());
        assert!(ConfigManager::load(path.clone())
            .unwrap()
            .snapshot()
            .overlay
            .keep_tray_icons
            .is_empty());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    #[cfg(windows)]
    fn island_drop_persists_and_only_changes_the_target_pin() {
        let path = temp_path("tray-drag.toml");
        let mgr = ConfigManager::load(path.clone()).unwrap();
        assert!(!mgr.change_tray_pin("a.exe", true).unwrap());
        mgr.apply_patch(serde_json::json!({"overlay":{"desktop":true,"foldTray":false}}))
            .unwrap();
        assert!(mgr.change_tray_pin("a.exe", true).unwrap());
        assert!(!mgr.change_tray_pin("a.exe", true).unwrap());
        mgr.apply_patch(serde_json::json!({"overlay":{"foldTray":false}}))
            .unwrap();
        assert!(mgr.change_tray_pin("a.exe", true).unwrap());
        assert!(mgr.snapshot().overlay.fold_tray);
        assert_eq!(mgr.snapshot().overlay.tray_pins, ["a.exe"]);
        assert!(!mgr.change_tray_pin("../b.exe", true).unwrap());
        for i in 0..11 {
            assert!(mgr.change_tray_pin(&format!("{i}.exe"), true).unwrap());
        }
        assert!(mgr.change_tray_pin("full.exe", true).is_err());
        assert!(mgr.change_tray_pin("a.exe", false).unwrap());
        let cfg = ConfigManager::load(path.clone())
            .unwrap()
            .snapshot()
            .overlay;
        assert_eq!(cfg.tray_pins.len(), 11);
        assert!(!cfg.tray_pins.contains(&"a.exe".into()));
        assert!(cfg.fold_tray);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn island_controls_keep_legacy_defaults_and_persist_normalized_settings() {
        let path = temp_path("island-controls.toml");
        std::fs::write(&path, "[overlay]\ndesktop=true\n").unwrap();
        let mgr = ConfigManager::load(path.clone()).unwrap();
        let old = mgr.snapshot().overlay;
        assert!(old.desktop && !old.hide_fullscreen && !old.wheel_volume && !old.hover_trends);
        assert_eq!(old.island_font_size, 13);
        mgr.apply_patch(serde_json::json!({"overlay":{
            "hideFullscreen":true, "wheelVolume":true, "hoverTrends":true,
            "islandFont":"mono","islandFontSize":20,"islandIconSize":3,
            "islandOpacity":0,"islandRadius":90,"islandPalette":"invalid"
        }}))
        .unwrap();
        let saved = ConfigManager::load(path.clone())
            .unwrap()
            .snapshot()
            .overlay;
        assert!(saved.desktop && saved.hide_fullscreen && saved.wheel_volume && saved.hover_trends);
        assert_eq!(
            (
                saved.island_font_size,
                saved.island_icon_size,
                saved.island_opacity,
                saved.island_radius
            ),
            (18, 11, 40, 32)
        );
        assert_eq!(saved.island_font, "mono");
        assert_eq!(saved.island_palette, "midnight");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn timed_quiet_and_duration_survive_restart_without_extending_deadline() {
        let path = temp_path("timed-quiet.toml");
        let mgr = ConfigManager::load(path.clone()).unwrap();
        let now = chrono::Utc::now().timestamp();
        mgr.apply_patch(serde_json::json!({"overlay":{
            "quietUntil":now + 3600, "noticeDurationMs":8000
        }}))
        .unwrap();
        let saved = ConfigManager::load(path.clone())
            .unwrap()
            .snapshot()
            .overlay;
        assert_eq!(i64::from(saved.quiet_until), now + 3600);
        assert_eq!(saved.notice_duration_ms, 8000);
        let permanent = mgr
            .apply_patch(serde_json::json!({"overlay":{"quietIsland":true}}))
            .unwrap();
        assert_eq!(permanent.overlay.quiet_until, 0);
        let expired = mgr
            .apply_patch(serde_json::json!({"overlay":{
                "quietIsland":false, "quietUntil":now - 1, "noticeDurationMs":1
            }}))
            .unwrap();
        assert_eq!(expired.overlay.quiet_until, 0);
        assert_eq!(expired.overlay.notice_duration_ms, 4800);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn island_preferences_upgrade_filter_and_reload() {
        let path = temp_path("island-preferences.toml");
        std::fs::write(&path, "[overlay]\ndesktop = true\n").unwrap();
        let mgr = ConfigManager::load(path.clone()).unwrap();
        let before = mgr.snapshot().overlay;
        assert!(
            !before.quiet_island && !before.private_previews && before.muted_sources.is_empty()
        );
        mgr.apply_patch(serde_json::json!({"overlay":{
            "quietIsland":true, "privatePreviews":true,
            "mutedSources":["coding:Codex", "windows:Codex", "coding:Codex", "windows:微信",
                            "preview:test", "windows:", "bad", "windows:line\nbreak"]
        }}))
        .unwrap();
        let cfg = ConfigManager::load(path.clone())
            .unwrap()
            .snapshot()
            .overlay;
        assert!(cfg.desktop && cfg.quiet_island && cfg.private_previews);
        assert_eq!(
            cfg.muted_sources,
            ["coding:Codex", "windows:Codex", "windows:微信"]
        );
        let many: Vec<_> = (0..110).map(|i| format!("windows:App{i}")).collect();
        let cfg = mgr
            .apply_patch(serde_json::json!({"overlay":{"mutedSources":many}}))
            .unwrap();
        assert_eq!(cfg.overlay.muted_sources.len(), 100);
        std::fs::remove_file(path).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn tray_order_survives_reload_without_reenabling_takeover() {
        let path = temp_path("tray-order.toml");
        let mgr = ConfigManager::load(path.clone()).unwrap();
        mgr.apply_patch(
            serde_json::json!({"overlay":{"desktop":true,"foldTray":false,
            "trayPins":["a.exe","b.exe","offline.exe"]}}),
        )
        .unwrap();
        let mut rx = mgr.subscribe();
        assert!(!mgr.move_tray_pin("a.exe", "missing.exe").unwrap());
        assert!(!mgr.move_tray_pin("b.exe", "b.exe").unwrap());
        assert!(rx.try_recv().is_err());
        assert!(mgr.move_tray_pin("a.exe", "offline.exe").unwrap());
        assert_eq!(
            rx.try_recv().unwrap().overlay.tray_pins,
            ["b.exe", "offline.exe", "a.exe"]
        );
        assert!(mgr.move_tray_pin("offline.exe", "b.exe").unwrap());
        let cfg = ConfigManager::load(path.clone())
            .unwrap()
            .snapshot()
            .overlay;
        assert_eq!(cfg.tray_pins, ["offline.exe", "b.exe", "a.exe"]);
        assert!(!cfg.fold_tray);
        mgr.apply_patch(serde_json::json!({"overlay":{"desktop":false}}))
            .unwrap();
        assert!(!mgr.move_tray_pin("a.exe", "offline.exe").unwrap());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn patch_does_not_change_memory_when_persist_fails() {
        let path = temp_path("blocked-dir");
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        let (tx, _rx) = broadcast::channel(1);
        let mgr = ConfigManager {
            path: path.clone(),
            inner: RwLock::new(AppConfig::default()),
            pending_backup: AtomicBool::new(false),
            notify: tx,
        };

        let before = mgr.snapshot();
        let err = mgr.apply_patch(serde_json::json!({"general": {"sampleIntervalMs": 1500}}));

        assert!(err.is_err());
        assert_eq!(mgr.snapshot(), before);

        let _ = std::fs::remove_dir_all(path);
    }
}
