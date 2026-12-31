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
}

fn is_config_window_visible() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{IsWindow, IsWindowVisible};
        let raw = CONFIG_HWND.load(std::sync::atomic::Ordering::Acquire);
        if raw == 0 {
            return true;
        }
        let hwnd = HWND(raw as *mut _);
        unsafe { IsWindow(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool() }
    }
    #[cfg(not(windows))]
    true
}

pub fn emit_stats(app: &AppHandle, snap: &Snapshot) {
    let overlay = active_overlay_label();
    screens::broadcast(app, "stats:update", snap);
    let _ = app.emit_to(&overlay, "stats:update", snap);
    // 主窗口隐藏时跳过广播，避免闲置 WebView2 持续序列化和解析高频数据
    if is_config_window_visible() {
        let _ = app.emit_to("config", "stats:update", snap);
    }
}

pub fn emit_hw_update(app: &AppHandle, snap: &HwSnapshot) {
    let overlay = active_overlay_label();
    // 悬浮窗仅需精简标量读数，剥离主板接口拓扑与每核数组以降低序列化开销
    let compact = compact_hw_for_overlay(snap.clone());
    screens::broadcast(app, "hw:update", &compact);
    let _ = app.emit_to(&overlay, "hw:update", &compact);
    if is_config_window_visible() {
        let _ = app.emit_to("config", "hw:update", snap);
    }
}

fn compact_hw_for_overlay(mut snap: HwSnapshot) -> HwSnapshot {
    snap.memory = None;
    if let Some(cpu) = &mut snap.cpu {
        cpu.per_core_temps_c.clear();
        cpu.per_core_usage.clear();
    }
    if let Some(board) = &mut snap.motherboard {
        board.interfaces.clear();
        board.voltages_v.clear();
    }
    snap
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
