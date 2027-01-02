use crate::config::AppConfig;
use crate::hw::HwSnapshot;
use crate::ipc::commands::window_cmd::{active_overlay_label, screens};
use crate::monitor::Snapshot;
use tauri::{AppHandle, Emitter};

#[cfg(windows)]
static CONFIG_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

#[cfg(windows)]
pub fn register_config_window_hwnd(hwnd: isize) {
    CONFIG_HWND.store(hwnd, std::sync::atomic::Ordering::Release);
    notifications::install(windows::Win32::Foundation::HWND(hwnd as *mut _));
}

pub(crate) fn is_config_window_visible() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow, IsWindowVisible};
        let raw = CONFIG_HWND.load(std::sync::atomic::Ordering::Acquire);
        if raw == 0 {
            return true;
        }
        let hwnd = HWND(raw as *mut _);
        unsafe {
            IsWindow(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool()
        }
    }
    #[cfg(not(windows))]
    true
}

// Keep compact and full payloads on distinct channels. Tauri global listeners
// receive targeted emits too, and compact readings omit timestamps or metadata
// required by the dashboard.
pub fn emit_stats(app: &AppHandle, snap: &Snapshot) {
    let overlay = active_overlay_label();
    let compact = compact_stats(snap);
    screens::broadcast(app, "overlay:stats", &compact);
    let _ = app.emit_to(&overlay, "overlay:stats", &compact);
    // 主窗口隐藏时跳过广播，避免闲置 WebView2 持续序列化和解析高频数据
    if is_config_window_visible() {
        let _ = app.emit_to("config", "stats:update", snap);
    }
}

pub fn emit_hw_update(app: &AppHandle, snap: &HwSnapshot) {
    let overlay = active_overlay_label();
    // 悬浮窗仅需精简标量读数，剥离主板接口拓扑与每核数组以降低序列化开销
    let compact = compact_hw_for_overlay(snap);
    screens::broadcast(app, "overlay:hardware", &compact);
    let _ = app.emit_to(&overlay, "overlay:hardware", &compact);
    if is_config_window_visible() {
        let _ = app.emit_to("config", "hw:update", snap);
    }
}

fn compact_stats(s: &Snapshot) -> serde_json::Value {
    let total = &s.network.total;
    serde_json::json!({
        "cpu":{"usagePercent":s.cpu.usage_percent},
        "memory":{"usedPercent":s.memory.used_percent},
        "network":{"total":{"bytesRecvPerSec":total.bytes_recv_per_sec,"bytesSentPerSec":total.bytes_sent_per_sec}}
    })
}

fn compact_hw_for_overlay(s: &HwSnapshot) -> serde_json::Value {
    use serde_json::json;
    json!({
        "timestampMs":s.timestamp_ms,"sampleAgeMs":s.sample_age_ms,"storageAgeMs":s.storage_age_ms,
        "storageIntervalMs":s.storage_interval_ms,
        "cpu":s.cpu.as_ref().map(|c|json!({"packageTempC":c.package_temp_c,"frequencyMhz":c.frequency_mhz})),
        "gpus":s.gpus.iter().map(|g|json!({"tempC":g.temp_c,"usagePercent":g.usage_percent})).collect::<Vec<_>>(),
        "disks":s.disks.iter().map(|d|json!({"readBytesPerSec":d.read_bytes_per_sec,"writeBytesPerSec":d.write_bytes_per_sec,"tempC":d.temp_c})).collect::<Vec<_>>(),
        "fans":s.fans.iter().map(|f|json!({"rpm":f.rpm})).collect::<Vec<_>>(),
        "motherboard":s.motherboard.as_ref().map(|m|json!({"temperaturesC":m.temperatures_c.iter().map(|t|json!({"value":t.value})).collect::<Vec<_>>() }))
    })
}

pub fn emit_config_changed(app: &AppHandle, cfg: &AppConfig) {
    let _ = app.emit("config:changed", cfg);
}

pub fn emit_overlay_config_changed(app: &AppHandle, cfg: &AppConfig) {
    let overlay = active_overlay_label();
    let view = super::commands::island_cmd::scene::effective(cfg.overlay.clone());
    screens::broadcast(app, "overlay:config-changed", &view);
    let _ = app.emit_to(&overlay, "overlay:config-changed", &view);
}

#[cfg(windows)]
mod notifications {
    use crate::hw::policy::{demand_changed as signal, DEVICES, REFRESH};
    use windows::{
        core::GUID,
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            UI::{
                Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
                WindowsAndMessaging::*,
            },
        },
    };
    #[link(name = "user32")]
    extern "system" {
        fn RegisterPowerSettingNotification(hwnd: HWND, setting: *const GUID, flags: u32) -> isize;
        fn UnregisterPowerSettingNotification(handle: isize) -> i32;
    }
    pub(super) fn install(hwnd: HWND) {
        const POWER_SCHEME: GUID = GUID::from_u128(0x245d8541_3943_4422_b025_13a784f679b7);
        unsafe {
            let handle = RegisterPowerSettingNotification(hwnd, &POWER_SCHEME, 0);
            if !SetWindowSubclass(hwnd, Some(events), 0x53594d4f, handle as usize).as_bool() {
                if handle != 0 {
                    UnregisterPowerSettingNotification(handle);
                }
                tracing::warn!("monitor notifications unavailable; falling back to timers");
            }
        }
    }
    unsafe extern "system" fn events(
        hwnd: HWND,
        msg: u32,
        w: WPARAM,
        l: LPARAM,
        id: usize,
        data: usize,
    ) -> LRESULT {
        match msg {
            // DBT_DEVNODES_CHANGED, DEVICEARRIVAL, DEVICEREMOVECOMPLETE.
            WM_DEVICECHANGE if matches!(w.0, 7 | 0x8000 | 0x8004) => signal(DEVICES),
            WM_DISPLAYCHANGE => signal(DEVICES),
            // Resume, AC/battery transition, power plan change.
            WM_POWERBROADCAST if matches!(w.0, 6 | 7 | 10 | 18 | 0x8013) => signal(REFRESH),
            WM_SHOWWINDOW => signal(0),
            WM_SIZE => {
                // Only minimize/restore transitions matter. Drag-resizing sends
                // many WM_SIZE notifications and must not cause a burst of reads.
                use std::sync::atomic::{AtomicBool, Ordering};
                static MINIMIZED: AtomicBool = AtomicBool::new(false);
                let minimized = w.0 == SIZE_MINIMIZED as usize;
                if MINIMIZED.swap(minimized, Ordering::Relaxed) != minimized {
                    signal(0);
                }
            }
            WM_NCDESTROY => {
                if data != 0 {
                    UnregisterPowerSettingNotification(data as isize);
                }
                let _ = RemoveWindowSubclass(hwnd, Some(events), id);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlay_wire_size() {
        use crate::hw::snapshot::*;
        let mut stats = Snapshot::default();
        stats.network.interfaces = vec![Default::default(); 4];
        stats.network.total.bytes_sent_per_sec = 123;
        let compact = compact_stats(&stats);
        assert_eq!(compact["network"]["total"]["bytesSentPerSec"], 123);
        let hw = HwSnapshot {
            cpu: Some(CpuHw {
                package_temp_c: Some(55.),
                ..Default::default()
            }),
            fans: vec![FanHw::default(); 3],
            disks: vec![DiskHw::default(); 2],
            gpus: vec![GpuHw::default()],
            ..Default::default()
        };
        let mini = compact_hw_for_overlay(&hw);
        assert_eq!(mini["cpu"]["packageTempC"], 55.);
        // Reference is the prior overlay format with arrays already stripped.
        let before =
            serde_json::to_vec(&stats).unwrap().len() + serde_json::to_vec(&hw).unwrap().len();
        let after = compact.to_string().len() + mini.to_string().len();
        println!("overlay bytes {before} -> {after}");
        assert!(after * 10 < before * 6);
    }
}
