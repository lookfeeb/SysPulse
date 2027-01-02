//! The low seven bits of the hardware plan mirror SamplingPlan.cs.
use crate::config::{schema::SamplingMode, AppConfig, OverlayItem};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};

const SLOW_SENSORS: u8 = 1;
const SLOW_STORAGE: u8 = 2;
const SLOW_PORTS: u8 = 4;
pub const REFRESH: u8 = 8;
pub const DIAGNOSTICS: u8 = 16;
const COMPACT: u8 = 32;
pub const DEVICES: u8 = 64;
const EXTENDED: u8 = 128;
static PAGE: AtomicU8 = AtomicU8::new(0);
static BUSY: AtomicBool = AtomicBool::new(false);
static SYSTEM_REFRESH: AtomicBool = AtomicBool::new(false);
static PROCESS_CHANGE: AtomicBool = AtomicBool::new(false);
static PENDING: AtomicU8 = AtomicU8::new(0);
// Both collectors need their own permit: a hardware update cannot consume a
// pending visibility or power event intended for the CPU/network timer.
pub static SYSTEM_WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();
pub static WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();

pub fn page(payload: &str) {
    let page = match payload {
        r#""dashboard""# => 1,
        r#""hardware""# => 2,
        _ => 0,
    };
    if PAGE.swap(page, Relaxed) != page {
        demand_changed(0);
    }
}
pub fn demand_changed(bits: u8) {
    signal(bits);
    if bits & (REFRESH | DEVICES) != 0 {
        SYSTEM_REFRESH.store(true, Relaxed);
    }
    SYSTEM_WAKE.notify_one();
}
pub fn take_system_refresh() -> bool {
    SYSTEM_REFRESH.swap(false, Relaxed)
}
pub fn signal(bits: u8) {
    PENDING.fetch_or(bits, Relaxed);
    WAKE.notify_one();
}
pub fn process_changed() {
    if !PROCESS_CHANGE.swap(true, Relaxed) {
        SYSTEM_WAKE.notify_one();
    }
}

fn active_page() -> bool {
    PAGE.load(Relaxed) != 0 && crate::ipc::events::is_config_window_visible()
}

pub fn system_ms(cfg: &AppConfig, adaptive: u64) -> u64 {
    interval_ms(cfg, active_page(), adaptive)
}

// A process notification is only a hint. Probe once without extending the
// high-load hold, even when many short-lived processes start together.
pub fn wake_ms(cfg: &AppConfig) -> u64 {
    let process = PROCESS_CHANGE.swap(false, Relaxed);
    let active = active_page();
    let probe = if process {
        1000
    } else if active {
        500
    } else {
        2000
    };
    interval_ms(cfg, active, probe)
}

fn interval_ms(cfg: &AppConfig, active: bool, adaptive: u64) -> u64 {
    use SamplingMode::*;
    match cfg.general.mode() {
        Manual => cfg.general.sample_interval_ms.into(),
        Realtime => 500,
        Eco => {
            if active {
                1000
            } else {
                2000
            }
        }
        Smart if active => adaptive.min(1000),
        Smart => adaptive,
    }
}

pub fn observe(cpu: f32, traffic: u64) {
    let high = cpu >= 60. || traffic >= 5_000_000;
    if high {
        if !BUSY.swap(true, Relaxed) {
            signal(0);
        }
    } else if cpu < 40. && traffic < 2_000_000 {
        BUSY.store(false, Relaxed);
    }
}

pub fn plan(cfg: &AppConfig, safety: bool) -> u8 {
    let visible = crate::ipc::events::is_config_window_visible();
    let page = if visible { PAGE.load(Relaxed) } else { 0 };
    flags(cfg, visible, page, safety, BUSY.load(Relaxed)) | PENDING.swap(0, Relaxed)
}

fn flags(cfg: &AppConfig, visible: bool, page: u8, safety: bool, busy: bool) -> u8 {
    use OverlayItem::*;
    let mode = cfg.general.mode();
    let mut flags = EXTENDED;
    if !visible {
        flags |= COMPACT;
    }
    if page == 2 {
        flags |= DIAGNOSTICS;
    }
    let foreground = page != 0 || matches!(mode, SamplingMode::Realtime | SamplingMode::Manual);
    let mut fast = foreground
        || cfg.overlay.hardware_alerts
        || safety
        || (busy && mode == SamplingMode::Smart);
    let mut disk = foreground;
    for item in &cfg.overlay.items {
        match item {
            DiskRead | DiskWrite | DiskTemp => disk = true,
            CpuFreq | Gpu | CpuTemp | GpuTemp | GpuUsage | FanRpm | MbTemp => fast = true,
            _ => {}
        }
    }
    if !fast {
        flags |= SLOW_SENSORS;
    }
    if !disk {
        flags |= SLOW_STORAGE;
    }
    if page != 2 && !matches!(mode, SamplingMode::Realtime | SamplingMode::Manual) {
        flags |= SLOW_PORTS;
    }
    flags
}
pub fn sensor_ms(plan: u8) -> u32 {
    if plan & SLOW_SENSORS != 0 {
        2000
    } else {
        1000
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_and_explicit_modes() {
        let mut c = AppConfig::default();
        assert_eq!(c.general.mode(), SamplingMode::Smart);
        c.general.sample_interval_ms = 3700;
        assert_eq!(system_ms(&c, 1500), 3700);
        c.general.adaptive_interval = true;
        assert_eq!(c.general.mode(), SamplingMode::Smart);
        c.general.sampling_mode = Some(SamplingMode::Realtime);
        assert_eq!(system_ms(&c, 2000), 500);
        assert_eq!(flags(&c, false, 0, false, false), EXTENDED | COMPACT);
    }
    #[test]
    fn foreground_caps_only_smart_idle_and_eco_intervals() {
        let mut c = AppConfig::default();
        for (mode, expected) in [
            (SamplingMode::Smart, [500, 1000, 500, 2000]),
            (SamplingMode::Eco, [1000, 1000, 2000, 2000]),
            (SamplingMode::Manual, [1250; 4]),
            (SamplingMode::Realtime, [500; 4]),
        ] {
            c.general.sampling_mode = Some(mode);
            c.general.sample_interval_ms = 1250;
            assert_eq!(
                [
                    interval_ms(&c, true, 500),
                    interval_ms(&c, true, 2000),
                    interval_ms(&c, false, 500),
                    interval_ms(&c, false, 2000),
                ],
                expected
            );
        }
    }

    #[test]
    fn independent_demand_and_safety() {
        let mut c = AppConfig::default();
        c.overlay.items.clear();
        assert_eq!(flags(&c, false, 0, false, false), EXTENDED | COMPACT | 7);
        assert_eq!(flags(&c, true, 2, false, false), EXTENDED | DIAGNOSTICS);
        assert_eq!(sensor_ms(flags(&c, false, 0, false, true)), 1000);
        c.general.sampling_mode = Some(SamplingMode::Eco);
        assert_eq!(sensor_ms(flags(&c, false, 0, false, true)), 2000);
        assert_eq!(sensor_ms(flags(&c, false, 0, true, false)), 1000);
        c.overlay.items.push(OverlayItem::DiskTemp);
        assert_eq!(flags(&c, false, 0, false, false) & 7, 5);
        c.overlay.hardware_alerts = true;
        assert_eq!(flags(&c, false, 0, false, false) & 7, 4);
    }
}
