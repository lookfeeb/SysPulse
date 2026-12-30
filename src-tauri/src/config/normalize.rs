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

    if cfg.overlay.items.is_empty() {
        cfg.overlay.items = AppConfig::default().overlay.items;
    }
    normalize_overlay_item_groups(&mut cfg.overlay.items);
    let mut seen = std::collections::HashSet::new();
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
        .retain(|id| id != "syspulse.exe" && pins.contains(id) && seen.insert(id.clone()));

    // Names are scoped by feed so muting a Windows app cannot silence a coding hook.
    seen.clear();
    cfg.overlay.muted_sources.retain(|key| {
        key.split_once(':').is_some_and(|(feed, name)| {
            matches!(feed, "windows" | "coding")
                && !name.trim().is_empty()
                && name.chars().count() <= 48
                && !name.chars().any(char::is_control)
        }) && seen.insert(key.clone())
    });
    cfg.overlay.muted_sources.truncate(100);

    // Timed quiet mode stores an absolute Unix second so restarting cannot extend it.
    if cfg.overlay.quiet_island
        || i64::from(cfg.overlay.quiet_until) <= chrono::Utc::now().timestamp()
    {
        cfg.overlay.quiet_until = 0;
    }
    if !matches!(cfg.overlay.notice_duration_ms, 3000 | 4800 | 8000 | 15000) {
        cfg.overlay.notice_duration_ms = 4800;
    }

    *cfg != original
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
