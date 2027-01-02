use crate::config::schema::{AppConfig, OverlayItem, CURRENT_SCHEMA_VERSION};

/// Clamp out-of-range fields and fix obvious mistakes in user-edited configs.
/// Returns true if any value was changed and should be persisted back.
pub fn normalize(cfg: &mut AppConfig) -> bool {
    let original = cfg.clone();

    if cfg.schema_version < CURRENT_SCHEMA_VERSION {
        cfg.schema_version = CURRENT_SCHEMA_VERSION;
    }

    cfg.general.sample_interval_ms = cfg.general.sample_interval_ms.clamp(500, 5000);
    cfg.history.retain_days = cfg.history.retain_days.clamp(31, 3650);

    retire_manual_scene(&mut cfg.overlay);
    if cfg.overlay.items.is_empty() {
        cfg.overlay.items = AppConfig::default().overlay.items;
    }
    normalize_overlay_item_groups(&mut cfg.overlay.items);
    let o = &mut cfg.overlay;
    let mut sections = std::collections::HashSet::new();
    for retired in [
        "smart",
        "exceptions",
        "hookCodex",
        "hookClaude",
        "hookGemini",
        "hookAgy",
        "hookCopilot",
        "phase",
        "taskMotion",
        "tokens",
        "builds",
        "errors",
        "idleAlert",
        "git",
    ] {
        o.island_options.remove(retired);
    }
    o.island_options
        .retain(|key, value| key.len() <= 200 && !value.is_empty() && value.len() <= 1024);
    while o.island_options.len() > 256 {
        o.island_options.pop_last();
    }
    o.overview_sections.retain(|key| {
        matches!(
            key.as_str(),
            "music" | "coding" | "metrics" | "apps" | "unread"
        ) && sections.insert(key.clone())
    });
    if o.overview_sections.is_empty() {
        o.overview_sections = vec!["metrics".into()];
    }
    // Retire manual screen selection without changing the dock edge or offset.
    o.monitor_mode = "follow".into();
    let mut names = std::collections::HashSet::new();
    o.scenes.retain(|p| {
        matches!(p.name.as_str(), "custom" | "office" | "game" | "coding")
            && names.insert(p.name.clone())
    });
    let mut sources = std::collections::HashSet::new();
    o.notice_rules.retain(|rule| {
        matches!(rule.duration_ms, 3000 | 4800 | 8000 | 15000)
            && valid_source(&rule.source)
            && sources.insert(rule.source.clone())
    });
    o.notice_rules.truncate(100);
    o.island_font_size = o.island_font_size.clamp(11, 18);
    o.island_icon_size = o.island_icon_size.clamp(11, 20);
    o.island_opacity = o.island_opacity.clamp(40, 100);
    o.island_radius = o.island_radius.min(32);
    o.cpu_alert_c = o.cpu_alert_c.clamp(50, 110);
    o.memory_alert_pct = o.memory_alert_pct.clamp(50, 100);
    if !matches!(o.island_font.as_str(), "system" | "mono" | "yahei") {
        o.island_font = "system".into();
    }
    if !matches!(o.island_palette.as_str(), "midnight" | "ocean" | "plum") {
        o.island_palette = "midnight".into();
    }
    let mut seen = std::collections::HashSet::new();
    // Canonicalize before deduplication and truncation so the original position wins.
    for id in &mut cfg.overlay.tray_pins {
        if crate::is_self_exe(id) {
            *id = "sysora.exe".into();
        }
    }
    cfg.overlay.tray_pins.retain(|id| {
        id.ends_with(".exe")
            && id.len() <= 256
            && !id.contains(['/', '\\'])
            && seen.insert(id.clone())
    });
    cfg.overlay.tray_pins.truncate(12);
    seen.clear();
    let pins = &cfg.overlay.tray_pins;
    cfg.overlay
        .keep_tray_icons
        .retain(|id| id != "sysora.exe" && pins.contains(id) && seen.insert(id.clone()));

    // Names are scoped by feed so muting a Windows app cannot silence a coding hook.
    seen.clear();
    cfg.overlay
        .muted_sources
        .retain(|key| valid_source(key) && seen.insert(key.clone()));
    cfg.overlay.muted_sources.truncate(100);

    if !matches!(cfg.overlay.notice_duration_ms, 3000 | 4800 | 8000 | 15000) {
        cfg.overlay.notice_duration_ms = 4800;
    }

    *cfg != original
}

// A legacy preset was copied into the top-level fields. Save its final edits
// before restoring the personal baseline. Keep all permissions and anchors global.
fn retire_manual_scene(o: &mut super::OverlayConfig) {
    if o.scene == "custom" {
        return;
    }
    let name = std::mem::replace(&mut o.scene, "custom".into());
    if !matches!(name.as_str(), "office" | "game" | "coding") {
        return;
    }
    let Some(mut personal) = o.scenes.iter().find(|s| s.name == "custom").cloned() else {
        // Missing snapshot: no reliable way to distinguish user choices from defaults.
        return;
    };
    personal.name = name;
    macro_rules! transfer {
        ($($field:ident),*) => { $(std::mem::swap(&mut o.$field, &mut personal.$field);)* };
    }
    transfer!(
        items,
        island_font,
        island_font_size,
        island_icon_size,
        island_opacity,
        island_radius,
        island_palette,
        hide_fullscreen,
        notice_duration_ms,
        private_previews,
        muted_sources,
        notice_rules
    );
    // Migration must never reveal content that the active profile protected.
    o.private_previews |= personal.private_previews;
    for key in &personal.muted_sources {
        if !o.muted_sources.contains(key) {
            o.muted_sources.push(key.clone());
        }
    }
    o.scenes.retain(|s| s.name != personal.name);
    o.scenes.push(personal);
}

fn valid_source(key: &str) -> bool {
    key.split_once(':').is_some_and(|(feed, name)| {
        matches!(feed, "windows" | "coding")
            && !name.trim().is_empty()
            && name.chars().count() <= 48
            && !name.chars().any(char::is_control)
    })
}

fn normalize_overlay_item_groups(items: &mut Vec<OverlayItem>) {
    replace_item(items, OverlayItem::Gpu, OverlayItem::GpuUsage);
    ensure_pair(items, OverlayItem::NetDown, OverlayItem::NetUp);
    ensure_pair(items, OverlayItem::DiskRead, OverlayItem::DiskWrite);
}

fn replace_item(items: &mut Vec<OverlayItem>, old: OverlayItem, new: OverlayItem) {
    let had_old = items.contains(&old);
    items.retain(|item| *item != old);
    if had_old && !items.contains(&new) {
        items.push(new);
    }
}

fn ensure_pair(items: &mut Vec<OverlayItem>, first: OverlayItem, second: OverlayItem) {
    let first_pos = items.iter().position(|item| *item == first);
    let second_pos = items.iter().position(|item| *item == second);
    match (first_pos, second_pos) {
        (Some(i), None) => items.insert(i + 1, second),
        (None, Some(i)) => items.insert(i, first),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retired_shortcuts_do_not_affect_pinned_apps() {
        let mut config: AppConfig = toml::from_str(
            r#"
            [overlay]
            desktop = true
            trayPins = ["editor.exe"]
            [[overlay.shortcuts]]
            name = "Docs"
            kind = "url"
            target = "https://example.org"
            "#,
        )
        .unwrap();
        normalize(&mut config);
        assert!(config.overlay.desktop);
        assert_eq!(config.overlay.tray_pins, ["editor.exe"]);
        let saved = toml::to_string(&config).unwrap();
        assert!(!saved.contains("shortcuts"));
    }

    #[test]
    fn retired_island_preferences_are_ignored_on_load_and_removed_on_save() {
        for style in ["adaptive", "classic", "unknown"] {
            let mut cfg: AppConfig = serde_json::from_value(serde_json::json!({"overlay":{
                "desktop":true,"hoverApps":true,"hoverTrends":true,"islandStyle":style
            }}))
            .unwrap();
            normalize(&mut cfg);
            assert!(cfg.overlay.desktop);
            let saved = toml::to_string(&cfg).unwrap();
            for field in ["islandStyle", "hoverApps", "hoverTrends"] {
                assert!(!saved.contains(field));
            }
            assert_eq!(toml::from_str::<AppConfig>(&saved).unwrap(), cfg);
        }
    }

    #[test]
    fn island_follows_cursor_after_migrating_manual_screen_modes() {
        for mode in ["fixed", "all", "follow"] {
            let mut cfg = AppConfig::default();
            cfg.overlay.monitor_mode = mode.into();
            cfg.overlay.island_options.insert("spin".into(), "0".into());
            normalize(&mut cfg);
            assert_eq!(cfg.overlay.monitor_mode, "follow");
            assert_eq!(cfg.overlay.island_options["spin"], "0");
            assert!(!normalize(&mut cfg));
        }
    }

    #[test]
    fn island_modes_and_per_source_timeouts() {
        let overlay = serde_json::from_value(serde_json::json!({
            "monitorMode":"bad", "hoverTrends":true, "hoverApps":true,
            "noticeRules":[
                {"source":"windows:邮件", "durationMs":8000},
                {"source":"windows:邮件", "durationMs":3000},
                {"source":"coding:", "durationMs":8000},
                {"source":"windows:X", "durationMs":100}
            ]
        }))
        .unwrap();
        let mut cfg = AppConfig {
            overlay,
            ..AppConfig::default()
        };
        normalize(&mut cfg);
        assert_eq!(cfg.overlay.monitor_mode, "follow");
        assert_eq!(cfg.overlay.notice_rules.len(), 1);
        assert_eq!(cfg.overlay.notice_rules[0].duration_ms, 8000);
        let mut snapshot = serde_json::to_value(&cfg.overlay).unwrap();
        snapshot["name"] = "office".into();
        let scene: crate::config::schema::IslandScene = serde_json::from_value(snapshot).unwrap();
        cfg.overlay.scenes = vec![scene.clone(), scene];
        normalize(&mut cfg);
        assert_eq!(cfg.overlay.scenes.len(), 1);
        assert_eq!(cfg.overlay.scenes[0].notice_rules, cfg.overlay.notice_rules);
        let saved = toml::to_string(&cfg).unwrap();
        assert_eq!(toml::from_str::<AppConfig>(&saved).unwrap(), cfg);
    }

    #[test]
    fn legacy_scene_keeps_privacy_and_source_mutes_only() {
        let mut cfg = AppConfig::default();
        let mut snapshot = serde_json::to_value(&cfg.overlay).unwrap();
        snapshot["name"] = "custom".into();
        snapshot["quietIsland"] = true.into();
        snapshot["quietUntil"] = u32::MAX.into();
        snapshot["privatePreviews"] = true.into();
        snapshot["mutedSources"] = serde_json::json!(["windows:Mail"]);
        cfg.overlay
            .scenes
            .push(serde_json::from_value(snapshot).unwrap());
        cfg.overlay.scene = "office".into();
        normalize(&mut cfg);
        assert!(cfg.overlay.private_previews);
        assert_eq!(cfg.overlay.muted_sources, ["windows:Mail"]);
        let saved = toml::to_string(&cfg).unwrap();
        assert!(!saved.contains("quietIsland") && !saved.contains("quietUntil"));
    }

    #[test]
    fn legacy_game_restores_personal_settings_once() {
        let mut cfg = AppConfig::default();
        let mut snapshot = serde_json::to_value(&cfg.overlay).unwrap();
        snapshot["name"] = "custom".into();
        cfg.overlay
            .scenes
            .push(serde_json::from_value(snapshot).unwrap());
        cfg.overlay.scene = "game".into();
        cfg.overlay.private_previews = true;
        cfg.overlay.hide_fullscreen = true;
        cfg.overlay.island_font_size = 17;
        cfg.overlay.monitor_mode = "follow".into();
        assert!(normalize(&mut cfg));
        let o = &cfg.overlay;
        assert_eq!(o.scene, "custom");
        assert!(!o.hide_fullscreen && o.private_previews);
        assert_eq!(o.monitor_mode, "follow");
        assert_eq!(
            o.scenes
                .iter()
                .find(|s| s.name == "game")
                .unwrap()
                .island_font_size,
            17
        );
        let mut reloaded: AppConfig = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
        assert!(!normalize(&mut reloaded));
        assert_eq!(reloaded, cfg);
    }

    #[test]
    fn old_coding_switches_do_not_prevent_automatic_start() {
        let mut cfg: AppConfig = serde_json::from_value(serde_json::json!({
            "overlay": {"desktop": true, "codingNotifications": false, "codingHooks": false,
                "islandOptions": {"hookCodex":"0", "hookClaude":"0", "hookGemini":"0",
                    "hookAgy":"0", "hookCopilot":"0", "phase":"0", "taskMotion":"0", "tokens":"0",
                    "builds":"0", "errors":"0", "idleAlert":"0", "git":"0", "spin":"0"}}
        }))
        .unwrap();
        assert!(normalize(&mut cfg));
        assert!(cfg.overlay.desktop);
        let o = serde_json::to_value(&cfg.overlay).unwrap();
        assert!(o.get("codingNotifications").is_none() && o.get("codingHooks").is_none());
        assert_eq!(o["islandOptions"], serde_json::json!({"spin":"0"}));
        assert!(!normalize(&mut cfg));
    }

    #[test]
    fn efficiency_defaults_and_bounds() {
        let mut cfg = AppConfig {
            overlay: serde_json::from_str(r#"{"cpuAlertC":250,"memoryAlertPct":2}"#).unwrap(),
            ..AppConfig::default()
        };
        assert!(
            !cfg.overlay.hardware_alerts
                && !cfg.overlay.clipboard_history
                && !cfg.overlay.bandwidth_monitor
        );
        normalize(&mut cfg);
        assert_eq!(
            (cfg.overlay.cpu_alert_c, cfg.overlay.memory_alert_pct),
            (110, 50)
        );
    }

    #[test]
    fn normalize_upgrades_schema_and_keeps_overlay_items_only() {
        let mut cfg = AppConfig {
            schema_version: 3,
            ..Default::default()
        };
        cfg.overlay.items = vec![OverlayItem::Gpu, OverlayItem::DiskWrite];

        assert!(normalize(&mut cfg));

        assert_eq!(cfg.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(
            cfg.overlay.items,
            vec![
                OverlayItem::DiskRead,
                OverlayItem::DiskWrite,
                OverlayItem::GpuUsage,
            ]
        );
    }
}

#[test]
fn overview_order_ignores_unknown_and_duplicate_sections() {
    let mut cfg = AppConfig::default();
    cfg.overlay.overview_sections = ["coding", "apps", "apps", "invalid"]
        .map(String::from)
        .to_vec();
    normalize(&mut cfg);
    assert_eq!(cfg.overlay.overview_sections, ["coding", "apps"]);
    cfg.overlay.overview_sections.clear();
    normalize(&mut cfg);
    assert_eq!(cfg.overlay.overview_sections, ["metrics"]);
    assert!(!cfg.overlay.dock_preview && !cfg.overlay.music_spectrum);
}

#[cfg(test)]
#[test]
fn island_phase3_migration() {
    let mut cfg:AppConfig=serde_json::from_str(r#"{"overlay":{"desktop":true,"islandStyle":"adaptive","trayPins":["demo.exe"],"musicSpectrum":true}}"#).unwrap();
    normalize(&mut cfg);
    assert!(cfg.overlay.music_spectrum && cfg.overlay.island_options.is_empty());
    cfg.overlay.island_options.insert("spin".into(), "0".into());
    let value = serde_json::to_value(&cfg).unwrap();
    assert_eq!(value["overlay"]["islandOptions"]["spin"], "0");
}
